// Feature: world-train-atlas, Property 24
// Property 24: www redirect preserves path and query.
// **Validates: Requirements 13.5**
import * as vm from "vm";
import fc from "fast-check";
import { EDGE_FUNCTION_PATH, loadEdgeFunctionCode } from "../lib/edge-function-code";

type QsEntry = { value: string; multiValue?: { value: string }[] };
type Qs = Record<string, QsEntry>;
type CfRequest = {
  method: string;
  uri: string;
  querystring: Qs;
  headers: Record<string, { value: string }>;
};
type CfResponse = {
  statusCode: number;
  statusDescription?: string;
  headers: Record<string, { value: string }>;
};
type Handler = (event: { request: CfRequest }) => CfRequest | CfResponse;

// eslint-disable-next-line @typescript-eslint/no-require-imports
const { handleRequest } = require(EDGE_FUNCTION_PATH) as { handleRequest: Handler };

const RUNS = { numRuns: 256 };
const SANDBOX_RUNS = { numRuns: 100 };

// ---------- generators ----------

/** Randomly upper/lower-cases each character of `s`. */
const randomCase = (s: string) =>
  fc
    .array(fc.boolean(), { minLength: s.length, maxLength: s.length })
    .map((flags) => [...s].map((c, i) => (flags[i] ? c.toUpperCase() : c)).join(""));

const hex = fc.constantFrom(..."0123456789ABCDEF".split(""));
const pctEncoded = fc.tuple(hex, hex).map(([a, b]) => `%${a}${b}`);
const urlSafeChar = fc.constantFrom(
  ..."abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789-_~".split(""),
);
/** URL-safe or percent-encoded token, no dots (dots are added via extensions). */
const token = (minLength: number) =>
  fc
    .array(fc.oneof({ weight: 4, arbitrary: urlSafeChar }, { weight: 1, arbitrary: pctEncoded }), {
      minLength,
      maxLength: 8,
    })
    .map((cs) => cs.join(""));

const segment = fc.tuple(
  token(1),
  fc.option(fc.constantFrom("html", "json", "wasm", "js", "css", "png", "topojson"), { nil: undefined }),
).map(([base, ext]) => (ext ? `${base}.${ext}` : base));

/** Arbitrary URI path: "/", or segments with/without extensions and trailing slash. */
const anyUri = fc
  .tuple(fc.array(segment, { minLength: 0, maxLength: 5 }), fc.boolean())
  .map(([segs, trailing]) => {
    if (segs.length === 0) return "/";
    return "/" + segs.join("/") + (trailing ? "/" : "");
  });

const nonMcpUri = anyUri.filter((u) => !u.startsWith("/mcp"));

const mcpUri = fc
  .tuple(fc.constantFrom("", "/", "/sse", "-x", "foo"), fc.array(segment, { maxLength: 3 }), fc.boolean())
  .map(([head, segs, trailing]) => {
    const tail = segs.length ? "/" + segs.join("/") : "";
    return "/mcp" + head + tail + (trailing ? "/" : "");
  });

/** Query value as CloudFront provides it (still percent-encoded); may be empty. */
const qsValue = fc.oneof({ weight: 1, arbitrary: fc.constant("") }, { weight: 4, arbitrary: token(1) });

const qsEntry: fc.Arbitrary<QsEntry> = fc.oneof(
  qsValue.map((value) => ({ value })),
  fc.array(qsValue, { minLength: 2, maxLength: 4 }).map((vals) => ({
    value: vals[0],
    multiValue: vals.map((value) => ({ value })),
  })),
);

const querystring: fc.Arbitrary<Qs> = fc
  .uniqueArray(fc.tuple(token(1), qsEntry), { maxLength: 5, selector: ([k]) => k })
  .map((pairs) => Object.fromEntries(pairs));

const wwwHost = randomCase("www.anirab.com");
const apexHost = randomCase("anirab.com");

const event = (host: string, uri: string, qs: Qs) => ({
  request: { method: "GET", uri, querystring: qs, headers: { host: { value: host } } } as CfRequest,
});

// ---------- oracles ----------

/** Query rebuilt in key order, multiValue expanded, bare keys as "k=". */
function expectedQuery(qs: Qs): string {
  const parts: string[] = [];
  for (const [k, e] of Object.entries(qs)) {
    if (e.multiValue && e.multiValue.length > 0) {
      for (const mv of e.multiValue) parts.push(`${k}=${mv.value}`);
    } else {
      parts.push(`${k}=${e.value}`);
    }
  }
  return parts.join("&");
}

function expectedLocation(uri: string, qs: Qs): string {
  const q = expectedQuery(qs);
  return "https://anirab.com" + uri + (q ? "?" + q : "");
}

/** Independent reference for the apex index rewrite. */
function expectedRewrite(uri: string): string {
  if (uri === "/") return uri;
  if (uri.endsWith("/")) return uri + "index.html";
  const last = uri.split("/").pop() ?? "";
  return last.includes(".") ? uri : uri + "/index.html";
}

const isResponse = (r: CfRequest | CfResponse): r is CfResponse => "statusCode" in r;

// ---------- properties ----------

function assertRedirect(h: Handler, host: string, uri: string, qs: Qs) {
  const res = h(event(host, uri, qs));
  expect(isResponse(res)).toBe(true);
  const r = res as CfResponse;
  expect(r.statusCode).toBe(301);
  expect(r.headers.location.value).toBe(expectedLocation(uri, qs));
}

function assertApexRewrite(h: Handler, host: string, uri: string, qs: Qs) {
  const qsCopy = JSON.parse(JSON.stringify(qs));
  const res = h(event(host, uri, qs));
  expect(isResponse(res)).toBe(false);
  const req = res as CfRequest;
  expect(req.uri).toBe(expectedRewrite(uri));
  // Only "index.html" (or "/index.html") is ever appended.
  expect(req.uri === uri || req.uri === uri + "index.html" || req.uri === uri + "/index.html").toBe(true);
  expect(req.querystring).toEqual(qsCopy);
  // Idempotent: rewriting a rewritten request leaves it unchanged.
  const again = h(event(host, req.uri, qs)) as CfRequest;
  expect(isResponse(again)).toBe(false);
  expect(again.uri).toBe(req.uri);
}

function assertMcpUntouched(h: Handler, host: string, uri: string, qs: Qs) {
  const res = h(event(host, uri, qs));
  expect(isResponse(res)).toBe(false);
  expect((res as CfRequest).uri).toBe(uri);
}

describe("Property 24: www redirect preserves path and query (handleRequest)", () => {
  test("www host (any case) -> 301 to apex with exact path and rebuilt query", () => {
    fc.assert(
      fc.property(wwwHost, nonMcpUri, querystring, (host, uri, qs) => assertRedirect(handleRequest, host, uri, qs)),
      RUNS,
    );
  });

  test("apex host is never redirected; rewrite only appends index.html and is idempotent", () => {
    fc.assert(
      fc.property(apexHost, nonMcpUri, querystring, (host, uri, qs) =>
        assertApexRewrite(handleRequest, host, uri, qs),
      ),
      RUNS,
    );
  });

  test("/mcp* is returned untouched for both hosts", () => {
    fc.assert(
      fc.property(fc.oneof(wwwHost, apexHost), mcpUri, querystring, (host, uri, qs) =>
        assertMcpUntouched(handleRequest, host, uri, qs),
      ),
      RUNS,
    );
  });
});

describe("Property 24 against the stripped deployed code (vm sandbox)", () => {
  const sandbox: { handler?: Handler } = {};
  vm.runInNewContext(loadEdgeFunctionCode(), sandbox);
  const deployed = sandbox.handler!;

  test("www redirect", () => {
    fc.assert(
      fc.property(wwwHost, nonMcpUri, querystring, (host, uri, qs) => assertRedirect(deployed, host, uri, qs)),
      SANDBOX_RUNS,
    );
  });

  test("apex rewrite", () => {
    fc.assert(
      fc.property(apexHost, nonMcpUri, querystring, (host, uri, qs) => assertApexRewrite(deployed, host, uri, qs)),
      SANDBOX_RUNS,
    );
  });

  test("/mcp* untouched", () => {
    fc.assert(
      fc.property(fc.oneof(wwwHost, apexHost), mcpUri, querystring, (host, uri, qs) =>
        assertMcpUntouched(deployed, host, uri, qs),
      ),
      SANDBOX_RUNS,
    );
  });
});
