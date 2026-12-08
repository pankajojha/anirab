// Run with `npm test` (Node's built-in test runner strips the types).
import assert from "node:assert/strict";
import { test } from "node:test";

import { cacheControlFor, isMcpPath, redirectTarget } from "../src/http.ts";

test("www redirects to the apex with path and query intact", () => {
  assert.equal(
    redirectTarget(new URL("https://WWW.anirab.com/country/jp?x=1&y=%20z")),
    "https://anirab.com/country/jp?x=1&y=%20z",
  );
  assert.equal(redirectTarget(new URL("https://www.anirab.com/")), "https://anirab.com/");
});

test("plain HTTP on the apex redirects to HTTPS", () => {
  assert.equal(redirectTarget(new URL("http://anirab.com/trains?q=ice")), "https://anirab.com/trains?q=ice");
});

test("HTTPS apex and workers.dev are served directly", () => {
  assert.equal(redirectTarget(new URL("https://anirab.com/deals")), null);
  assert.equal(redirectTarget(new URL("https://train-atlas.pankajojha.workers.dev/")), null);
});

test("only /mcp and /mcp/ are the MCP endpoint", () => {
  assert.ok(isMcpPath("/mcp"));
  assert.ok(isMcpPath("/mcp/"));
  assert.ok(!isMcpPath("/mcpx"));
  assert.ok(!isMcpPath("/mcp/other"));
});

test("hashed bundles are immutable, everything else is short-lived", () => {
  assert.equal(cacheControlFor("/assets/site-259e75b088aabc91.js", 200), "public, max-age=31536000, immutable");
  assert.equal(cacheControlFor("/assets/site_bg-7f8d9e78c5986c6d.wasm", 200), "public, max-age=31536000, immutable");
  assert.equal(cacheControlFor("/assets/boot.js", 200), "public, max-age=300");
  assert.equal(cacheControlFor("/country/jp", 200), "public, max-age=300");
  assert.equal(cacheControlFor("/nope", 404), "public, max-age=60");
});
