// Production Content-Security-Policy (CONTENT_SECURITY_POLICY in
// infra/lib/distribution.ts), which e2e/server.mjs sends on every response.
export const CSP_EXPECTED = [
  "default-src 'self'",
  "img-src 'self' data:",
  "style-src 'self'",
  "script-src 'self' 'wasm-unsafe-eval'",
  "connect-src 'self'",
  "frame-ancestors 'none'",
  "base-uri 'self'",
].join("; ");
