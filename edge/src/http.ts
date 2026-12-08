// Pure request helpers, kept out of the Worker module so tests can import
// them without the Wasm core.

export const APEX = "anirab.com";
export const PRICES_KEY = "prices.json";
export const PRICES_PATH = "/data/prices.json";

/**
 * The AWS design's policy (infra/lib/distribution.ts) plus Cloudflare Web
 * Analytics: Cloudflare injects its free RUM beacon into HTML on this zone,
 * so the beacon script and its reporting endpoint are allowed.
 */
export const CONTENT_SECURITY_POLICY =
  "default-src 'self'; img-src 'self' data:; style-src 'self'; " +
  "script-src 'self' 'wasm-unsafe-eval' https://static.cloudflareinsights.com; " +
  "connect-src 'self' https://cloudflareinsights.com; " +
  "frame-ancestors 'none'; base-uri 'self'";

export const SECURITY_HEADERS: Record<string, string> = {
  "Strict-Transport-Security": "max-age=63072000; includeSubDomains; preload",
  "Content-Security-Policy": CONTENT_SECURITY_POLICY,
  "X-Content-Type-Options": "nosniff",
  "Referrer-Policy": "strict-origin-when-cross-origin",
  "X-Frame-Options": "DENY",
};

export const CORS_HEADERS: Record<string, string> = {
  "Access-Control-Allow-Origin": "*",
  "Access-Control-Allow-Methods": "POST, GET, OPTIONS",
  "Access-Control-Allow-Headers": "Content-Type, Accept, Authorization, Mcp-Session-Id, Mcp-Protocol-Version",
  "Access-Control-Max-Age": "86400",
};

/** Content-hashed bundles from `dx build` never change under one name. */
const HASHED_ASSET = /^\/assets\/[^/]+-[0-9a-f]{16}\.(?:js|wasm|css)$/;

/** `www` → apex and HTTP → HTTPS, preserving path and query exactly. */
export function redirectTarget(url: URL): string | null {
  const host = url.hostname.toLowerCase();
  if (host === `www.${APEX}`) return `https://${APEX}${url.pathname}${url.search}`;
  if (url.protocol === "http:" && host === APEX) return `https://${APEX}${url.pathname}${url.search}`;
  return null;
}

export function isMcpPath(pathname: string): boolean {
  return pathname === "/mcp" || pathname === "/mcp/";
}

export function cacheControlFor(pathname: string, status: number): string {
  if (status === 404) return "public, max-age=60";
  if (HASHED_ASSET.test(pathname)) return "public, max-age=31536000, immutable";
  return "public, max-age=300";
}

export function withHeaders(res: Response, extra: Record<string, string>): Response {
  const out = new Response(res.body, res);
  for (const [k, v] of Object.entries(SECURITY_HEADERS)) out.headers.set(k, v);
  for (const [k, v] of Object.entries(extra)) out.headers.set(k, v);
  return out;
}
