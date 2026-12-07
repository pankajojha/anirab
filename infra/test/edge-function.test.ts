import * as vm from "vm";
import { Template } from "aws-cdk-lib/assertions";
import { EDGE_FUNCTION_PATH, loadEdgeFunctionCode } from "../lib/edge-function-code";
import { SiteStack } from "../lib/site-stack";
import { testApp, testEnv } from "./context";

// Example tests for the CloudFront Function (task 14.4, Req 13.5).
// The property test for the www redirect is task 14.5.

type QsEntry = { value: string; multiValue?: { value: string }[] };
type CfRequest = {
  method: string;
  uri: string;
  querystring: Record<string, QsEntry>;
  headers: Record<string, { value: string }>;
};
type CfResponse = {
  statusCode: number;
  statusDescription?: string;
  headers: Record<string, { value: string }>;
};
type Handler = (event: { request: CfRequest }) => CfRequest | CfResponse;

// eslint-disable-next-line @typescript-eslint/no-require-imports
const { handleRequest, handler } = require(EDGE_FUNCTION_PATH) as {
  handleRequest: Handler;
  handler: Handler;
};

function event(host: string, uri: string, querystring: Record<string, QsEntry> = {}) {
  return {
    request: { method: "GET", uri, querystring, headers: { host: { value: host } } },
  };
}

describe("www redirect", () => {
  test("redirects www to apex with 301 and same path", () => {
    const res = handleRequest(event("www.anirab.com", "/country/jp")) as CfResponse;
    expect(res.statusCode).toBe(301);
    expect(res.headers.location.value).toBe("https://anirab.com/country/jp");
  });

  test("host match is case-insensitive", () => {
    const res = handleRequest(event("WWW.Anirab.COM", "/")) as CfResponse;
    expect(res.statusCode).toBe(301);
    expect(res.headers.location.value).toBe("https://anirab.com/");
  });

  test("preserves query string including multi-value and encoded values", () => {
    const res = handleRequest(
      event("www.anirab.com", "/trains", {
        q: { value: "s%C3%A3o%20paulo" },
        type: {
          value: "high_speed",
          multiValue: [{ value: "high_speed" }, { value: "maglev" }],
        },
        empty: { value: "" },
      }),
    ) as CfResponse;
    expect(res.headers.location.value).toBe(
      "https://anirab.com/trains?q=s%C3%A3o%20paulo&type=high_speed&type=maglev&empty=",
    );
  });

  test("does not rewrite the path when redirecting", () => {
    const res = handleRequest(event("www.anirab.com", "/deals/")) as CfResponse;
    expect(res.headers.location.value).toBe("https://anirab.com/deals/");
  });
});

describe("index rewrite on the apex", () => {
  const cases: [string, string][] = [
    ["/", "/"],
    ["/deals/", "/deals/index.html"],
    ["/country/jp", "/country/jp/index.html"],
    ["/in-development", "/in-development/index.html"],
    ["/data/prices.json", "/data/prices.json"],
    ["/assets/site-abc123.wasm", "/assets/site-abc123.wasm"],
    ["/404.html", "/404.html"],
  ];
  test.each(cases)("%s -> %s", (uri, expected) => {
    const res = handleRequest(event("anirab.com", uri)) as CfRequest;
    expect("statusCode" in res).toBe(false);
    expect(res.uri).toBe(expected);
  });

  test("keeps the querystring object untouched", () => {
    const qs = { sort: { value: "speed" } };
    const res = handleRequest(event("anirab.com", "/trains", qs)) as CfRequest;
    expect(res.uri).toBe("/trains/index.html");
    expect(res.querystring).toEqual(qs);
  });
});

describe("/mcp guard", () => {
  test.each(["/mcp", "/mcp/", "/mcp/sse"])("%s is never rewritten or redirected", (uri) => {
    for (const host of ["anirab.com", "www.anirab.com"]) {
      const res = handleRequest(event(host, uri)) as CfRequest;
      expect("statusCode" in res).toBe(false);
      expect(res.uri).toBe(uri);
    }
  });
});

describe("deployed code", () => {
  const code = loadEdgeFunctionCode();

  test("export block is stripped and handler is a plain top-level function", () => {
    expect(code).not.toMatch(/module\.exports|typeof module/);
    expect(code).not.toMatch(/CF-EXPORTS-(START|END)/);
    expect(code).toMatch(/^function handler\(event\)/m);
  });

  test("stripped code runs as a plain script with no module system", () => {
    const sandbox: { handler?: Handler } = {};
    vm.runInNewContext(code, sandbox);
    const res = sandbox.handler!(event("www.anirab.com", "/x", { a: { value: "1" } })) as CfResponse;
    expect(res.statusCode).toBe(301);
    expect(res.headers.location.value).toBe("https://anirab.com/x?a=1");
  });

  test("handler delegates to handleRequest", () => {
    const res = handler(event("anirab.com", "/country/fr")) as CfRequest;
    expect(res.uri).toBe("/country/fr/index.html");
  });

  test("stack attaches a cloudfront-js-2.0 viewer-request function to the default behavior only", () => {
    const stack = new SiteStack(testApp(), "EdgeFnStack", { env: testEnv });
    const template = Template.fromStack(stack);
    template.resourceCountIs("AWS::CloudFront::Function", 1);
    const fns = template.findResources("AWS::CloudFront::Function");
    const fn = Object.values(fns)[0] as {
      Properties: { FunctionConfig: { Runtime: string }; FunctionCode: string };
    };
    expect(fn.Properties.FunctionConfig.Runtime).toBe("cloudfront-js-2.0");
    expect(fn.Properties.FunctionCode).toBe(code);

    const dists = template.findResources("AWS::CloudFront::Distribution");
    const cfg = (Object.values(dists)[0] as {
      Properties: {
        DistributionConfig: {
          DefaultCacheBehavior: { FunctionAssociations?: { EventType: string }[] };
          CacheBehaviors?: { PathPattern: string; FunctionAssociations?: unknown[] }[];
        };
      };
    }).Properties.DistributionConfig;
    expect(cfg.DefaultCacheBehavior.FunctionAssociations).toEqual([
      expect.objectContaining({ EventType: "viewer-request" }),
    ]);
    const mcp = cfg.CacheBehaviors?.find((b) => b.PathPattern === "/mcp*");
    expect(mcp).toBeDefined();
    expect(mcp?.FunctionAssociations ?? []).toHaveLength(0);
  });
});
