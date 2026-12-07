// Tiny static server that emulates the production CloudFront distribution
// for the Playwright tests (task 16.1):
// - URI rewrite from infra/lib/edge-function.js (extension-less paths and
//   "/foo/" -> ".../index.html"; "/" -> index.html as defaultRootObject);
// - unmatched paths -> /404.html with HTTP 404 (Req 13.11);
// - the production security headers, including the exact CSP;
// - `/data/prices.json` from e2e/fixtures/prices.mjs, stamped at start-up so
//   every price is fresh and at least one record is a Deal.
//
// Usage: node server.mjs [--port 4173] [--root ../crates/site/dist]

import fs from "node:fs";
import http from "node:http";
import path from "node:path";
import { createRequire } from "node:module";
import { fileURLToPath } from "node:url";
import { buildPriceDataset } from "./fixtures/prices.mjs";

const here = path.dirname(fileURLToPath(import.meta.url));
const require = createRequire(import.meta.url);
const { rewriteUri } = require("../infra/lib/edge-function.js");

function arg(name, fallback) {
  const i = process.argv.indexOf(`--${name}`);
  return i > 0 && process.argv[i + 1] ? process.argv[i + 1] : fallback;
}

const PORT = Number(arg("port", process.env.PORT ?? "4173"));
const ROOT = path.resolve(here, arg("root", "../crates/site/dist"));

// Same value as CONTENT_SECURITY_POLICY in infra/lib/distribution.ts.
export const CSP = [
  "default-src 'self'",
  "img-src 'self' data:",
  "style-src 'self'",
  "script-src 'self' 'wasm-unsafe-eval'",
  "connect-src 'self'",
  "frame-ancestors 'none'",
  "base-uri 'self'",
].join("; ");

const TYPES = {
  ".html": "text/html; charset=utf-8",
  ".js": "text/javascript; charset=utf-8",
  ".mjs": "text/javascript; charset=utf-8",
  ".css": "text/css; charset=utf-8",
  ".json": "application/json",
  ".wasm": "application/wasm",
  ".svg": "image/svg+xml",
  ".png": "image/png",
  ".ico": "image/x-icon",
  ".txt": "text/plain; charset=utf-8",
  ".md": "text/markdown; charset=utf-8",
  ".xml": "application/xml",
  ".webmanifest": "application/manifest+json",
};

const prices = JSON.stringify(buildPriceDataset(new Date()));

function securityHeaders(res) {
  res.setHeader("Content-Security-Policy", CSP);
  res.setHeader("Strict-Transport-Security", "max-age=63072000; includeSubDomains; preload");
  res.setHeader("X-Content-Type-Options", "nosniff");
  res.setHeader("Referrer-Policy", "strict-origin-when-cross-origin");
  res.setHeader("X-Frame-Options", "DENY");
}

/** Resolves a rewritten URI to a file inside ROOT, or null. */
function resolveFile(uri) {
  let decoded;
  try {
    decoded = decodeURIComponent(uri);
  } catch {
    return null;
  }
  const rel = decoded === "/" || decoded === "" ? "/index.html" : decoded;
  const file = path.resolve(ROOT, "." + rel);
  if (file !== ROOT && !file.startsWith(ROOT + path.sep)) return null;
  try {
    return fs.statSync(file).isFile() ? file : null;
  } catch {
    return null;
  }
}

function send(req, res, status, type, body) {
  res.statusCode = status;
  res.setHeader("Content-Type", type);
  res.setHeader("Content-Length", Buffer.byteLength(body));
  res.end(req.method === "HEAD" ? undefined : body);
}

function handle(req, res) {
  securityHeaders(res);
  if (req.method !== "GET" && req.method !== "HEAD") {
    return send(req, res, 405, "text/plain", "method not allowed");
  }
  const url = new URL(req.url ?? "/", "http://localhost");
  if (url.pathname === "/data/prices.json") {
    res.setHeader("Cache-Control", "no-store");
    return send(req, res, 200, TYPES[".json"], prices);
  }
  const file = resolveFile(rewriteUri(url.pathname));
  if (!file) {
    const notFound = resolveFile("/404.html");
    const body = notFound ? fs.readFileSync(notFound) : "Not found";
    return send(req, res, 404, TYPES[".html"], body);
  }
  const type = TYPES[path.extname(file).toLowerCase()] ?? "application/octet-stream";
  send(req, res, 200, type, fs.readFileSync(file));
}

// Loopback only, on both IPv4 and IPv6 so `localhost` works either way.
for (const host of ["127.0.0.1", "::1"]) {
  const server = http.createServer(handle);
  server.on("error", (e) => {
    if (host === "::1" && (e.code === "EADDRNOTAVAIL" || e.code === "EAFNOSUPPORT")) return;
    console.error(`e2e server (${host}):`, e.message);
    process.exit(1);
  });
  server.listen(PORT, host, () => console.log(`e2e server: http://${host.includes(":") ? `[${host}]` : host}:${PORT} -> ${ROOT}`));
}
