import assert from "node:assert/strict";
import { test } from "node:test";
import {
  buildEmail,
  discoveryDocument,
  handleDiscovery,
  handleSupport,
  isAllowedOrigin,
  memoryLimit,
  validateSupport,
  type SupportEnv,
} from "../src/support.ts";

const good = { name: "Ann", email: "ann@example.com", message: "Hello, the data is wrong." };

function fakeEnv(opts: { fail?: boolean; rate?: boolean } = {}) {
  const sent: any[] = [];
  const env: SupportEnv = {
    SUPPORT_TO: "owner@example.com",
    EMAIL: {
      async send(m: any) {
        if (opts.fail) throw Object.assign(new Error("nope"), { code: "E_DELIVERY_FAILED" });
        sent.push(m);
        return { messageId: "id-1" };
      },
    },
    ...(opts.rate === false ? { SUPPORT_RATE: { limit: async () => ({ success: false }) } } : {}),
  };
  return { env, sent };
}
let ipN = 0;
function post(body: string, type: string, headers: Record<string, string> = {}) {
  return new Request("https://anirab.com/api/support", {
    method: "POST",
    body,
    headers: { "Content-Type": type, "CF-Connecting-IP": `10.0.0.${++ipN}`, ...headers },
  });
}
const form = (o: Record<string, string>, h?: Record<string, string>) =>
  post(new URLSearchParams(o).toString(), "application/x-www-form-urlencoded", h);
const json = (o: unknown, h?: Record<string, string>) => post(JSON.stringify(o), "application/json", h);

test("validation limits", () => {
  const bad = (o: object) => assert.equal(validateSupport({ ...good, ...o }).ok, false);
  assert.equal(validateSupport(good).ok, true);
  bad({ name: "" });
  bad({ name: "x".repeat(101) });
  bad({ email: "nope" });
  bad({ email: `${"a".repeat(196)}@b.co` });
  bad({ message: "short" });
  bad({ message: "x".repeat(5001) });
  bad({ topic: "spam" });
  bad({ train: "Bad Slug" });
  bad({ train: "a".repeat(51) });
  bad({ page: "https://evil.com/" });
  bad({ page: "//evil.com" });
  bad({ page: "/" + "a".repeat(200) });
  assert.equal(validateSupport({ ...good, message: "x".repeat(5000), name: "n".repeat(100) }).ok, true);
  const v = validateSupport({ ...good, train: "n700s", page: "/train/n700s", topic: "" });
  assert.ok(v.ok && !v.honeypot && v.value.topic === "general" && v.value.train === "n700s");
  for (const topic of ["general", "data-correction", "mcp", "bug", "other"]) assert.equal(validateSupport({ ...good, topic }).ok, true);
});

test("origin allow list", () => {
  assert.ok(isAllowedOrigin(null));
  assert.ok(isAllowedOrigin("https://anirab.com"));
  assert.ok(isAllowedOrigin("https://www.anirab.com"));
  assert.ok(isAllowedOrigin("http://localhost:8788"));
  assert.ok(!isAllowedOrigin("https://evil.com"));
  assert.ok(!isAllowedOrigin("https://anirab.com.evil.com"));
  assert.ok(!isAllowedOrigin("null"));
});

test("form POST redirects to /support/sent and sends one email to the owner only", async () => {
  const { env, sent } = fakeEnv();
  const res = await handleSupport(form({ ...good, topic: "bug" }, { Origin: "https://anirab.com" }), env);
  assert.equal(res.status, 303);
  assert.equal(res.headers.get("Location"), "/support/sent");
  assert.equal(sent.length, 1);
  assert.equal(sent[0].to, "owner@example.com");
  assert.equal(sent[0].replyTo.email, "ann@example.com");
  assert.equal(sent[0].from.email, "support@anirab.com");
  assert.equal(sent[0].cc, undefined);
  assert.equal(sent[0].bcc, undefined);
});

test("multipart is parsed", async () => {
  const fd = new FormData();
  for (const [k, v] of Object.entries(good)) fd.set(k, v);
  const { env, sent } = fakeEnv();
  const res = await handleSupport(new Request("https://anirab.com/api/support", { method: "POST", body: fd }), env);
  assert.equal(res.status, 303);
  assert.equal(sent.length, 1);
});

test("invalid form redirects with reason=invalid, send failure to /support/error", async () => {
  const a = fakeEnv();
  const res = await handleSupport(form({ ...good, message: "x" }), a.env);
  assert.equal(res.headers.get("Location"), "/support/error?reason=invalid");
  assert.equal(a.sent.length, 0);
  const b = fakeEnv({ fail: true });
  const res2 = await handleSupport(form(good), b.env);
  assert.equal(res2.status, 303);
  assert.equal(res2.headers.get("Location"), "/support/error");
});

test("JSON body gets JSON answers: 200, 400, 502", async () => {
  const { env, sent } = fakeEnv();
  const ok = await handleSupport(json(good), env);
  assert.equal(ok.status, 200);
  assert.deepEqual(await ok.json(), { ok: true });
  assert.equal(sent.length, 1);
  const bad = await handleSupport(json({ ...good, email: "x" }), env);
  assert.equal(bad.status, 400);
  const body = (await bad.json()) as { ok: boolean; error: string };
  assert.equal(body.ok, false);
  assert.ok(body.error);
  const fail = await handleSupport(json(good), fakeEnv({ fail: true }).env);
  assert.equal(fail.status, 502);
  const viaAccept = await handleSupport(form(good, { Accept: "application/json" }), env);
  assert.equal(viaAccept.status, 200);
});

test("honeypot pretends success and sends nothing", async () => {
  const { env, sent } = fakeEnv();
  const res = await handleSupport(form({ ...good, website: "http://spam" }), env);
  assert.equal(res.status, 303);
  assert.equal(res.headers.get("Location"), "/support/sent");
  const j = await handleSupport(json({ ...good, website: "x" }), env);
  assert.equal(j.status, 200);
  assert.equal(sent.length, 0);
});

test("bad origin is 403 and sends nothing; GET is 405; big body is 413", async () => {
  const { env, sent } = fakeEnv();
  assert.equal((await handleSupport(form(good, { Origin: "https://evil.com" }), env)).status, 403);
  assert.equal((await handleSupport(new Request("https://anirab.com/api/support"), env)).status, 405);
  assert.equal((await handleSupport(json({ ...good, message: "x".repeat(25_000) }), env)).status, 413);
  assert.equal((await handleSupport(post("x", "text/plain", { Accept: "application/json" }), env)).status, 400);
  assert.equal(sent.length, 0);
});

test("rate limit: binding denial gives 429; fallback allows 3 per minute", async () => {
  const res = await handleSupport(json(good), fakeEnv({ rate: false }).env);
  assert.equal(res.status, 429);
  const t = 1_000_000;
  assert.deepEqual([1, 2, 3, 4].map(() => memoryLimit("ip-a", t)), [true, true, true, false]);
  assert.equal(memoryLimit("ip-a", t + 61_000), true);
  const { env } = fakeEnv();
  const headers = { "CF-Connecting-IP": "9.9.9.9" };
  const codes = [];
  for (let i = 0; i < 4; i++) codes.push((await handleSupport(json(good, headers), env)).status);
  assert.deepEqual(codes, [200, 200, 200, 429]);
});

test("CR/LF cannot reach the subject and user input is escaped in HTML", () => {
  const v = validateSupport({
    name: "Eve\r\nBcc: x@y.z",
    email: "eve@example.com",
    topic: "bug",
    message: "line one\r\nBcc: victim@example.com <script>alert(1)</script>",
    train: "n700s",
    page: "/a?x=<b>",
  });
  assert.ok(v.ok && !v.honeypot);
  if (!v.ok || v.honeypot) return;
  const m = buildEmail(v.value, "owner@example.com", new Date("2026-12-08T01:02:03.456Z"), "FR<");
  assert.doesNotMatch(m.subject, /[\r\n]/);
  assert.doesNotMatch(m.replyTo.name, /[\r\n]/);
  assert.ok(m.subject.startsWith("[i love train] bug: line one Bcc:"));
  assert.ok(m.subject.length <= "[i love train] bug: ".length + 60);
  assert.doesNotMatch(m.html, /<script>|<b>/);
  assert.match(m.html, /&lt;script&gt;/);
  assert.match(m.html, /FR&lt;/);
  assert.match(m.html, /href="https:\/\/anirab\.com\/train\/n700s"/);
  assert.match(m.text, /2026-12-08T01:02:03Z/);
});

test("train link uses /in/train for 5-digit numbers", () => {
  const v = validateSupport({ ...good, train: "12951" });
  assert.ok(v.ok && !v.honeypot);
  if (!v.ok || v.honeypot) return;
  assert.match(buildEmail(v.value, "o@e.com", new Date(), "IN").html, /https:\/\/anirab\.com\/in\/train\/12951/);
});

test("discovery document", async () => {
  const d = discoveryDocument();
  assert.equal(d.name, "ilovetrain");
  assert.equal(d.title, "i love train");
  assert.equal(d.url, "https://anirab.com/mcp");
  assert.equal(d.transport, "streamable-http");
  assert.deepEqual(d.auth, { type: "none" });
  assert.equal(d.tools.length, 5);
  assert.ok(d.tools.every((t) => t.readOnly));
  assert.equal(d.docs, "https://anirab.com/docs");
  assert.equal(d.support, "https://anirab.com/support");
  const res = handleDiscovery(new Request("https://anirab.com/.well-known/mcp.json"));
  assert.equal(res.headers.get("Access-Control-Allow-Origin"), "*");
  assert.equal(res.headers.get("Cache-Control"), "public, max-age=3600");
  assert.deepEqual(await res.json(), d);
});
