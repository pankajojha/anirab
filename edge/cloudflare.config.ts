// World Train Atlas on Cloudflare (free plan): one Worker with Static
// Assets, KV for the published prices, D1 for price history, and a daily
// Cron Trigger. See docs/architecture/cloudflare-architecture.html.
import { bindings, defineConfig, triggers } from "cf/config";
import * as entrypoint from "./src/worker.ts" with { type: "cf-worker" };

// Set CF_DOMAINS=0 for a workers.dev-only deploy (used before the apex and
// www DNS records were handed over to the Worker).
const attachDomains = process.env.CF_DOMAINS !== "0";

export default defineConfig({
  worker: {
    name: "train-atlas",
    entrypoint,
    compatibilityDate: "2026-12-01",
    env: {
      ASSETS: bindings.assets(),
      PRICES: bindings.kv({ id: "1d15c3dac6a742c7910d64b8ce0a006e" }),
      HISTORY: bindings.d1({ id: "aa188c43-2a07-4337-b7c4-ee2360b4ed7e", name: "train-atlas-history" }),
      // India timetable (datameet 2016 snapshot): see scripts/timetable/.
      TIMETABLE: bindings.d1({ id: "a19e3add-2dff-4b94-8b71-b3d2f856ef23", name: "train-atlas-timetable" }),
      DEAL_THRESHOLD_PCT: bindings.text("15"),
      // /support form mail: Email Sending binding locked to one recipient and
      // sender; no API key. SUPPORT_TO must match destinationAddress.
      EMAIL: bindings.sendEmail({ destinationAddress: "pankajojha@hotmail.com", allowedSenderAddresses: ["support@anirab.com"] }),
      SUPPORT_TO: bindings.text("pankajojha@hotmail.com"),
      // 3 submissions per 60 s per IP (free Workers Rate Limiting).
      SUPPORT_RATE: bindings.rateLimit({ namespace: "1001", simple: { limit: 3, period: 60 } }),
    },
    assets: {
      // `/country/jp` serves `country/jp/index.html`, matching the site's links.
      htmlHandling: "drop-trailing-slash",
      notFoundHandling: "404-page",
      // Only these paths run the Worker. Everything else is a static asset
      // request, which is free and unlimited; its headers come from
      // public/_headers. `www` → apex is a zone redirect rule.
      runWorkerFirst: ["/mcp", "/mcp/", "/data/*", "/in", "/in/*", "/api/*", "/.well-known/*"],
    },
    domains: attachDomains ? ["anirab.com", "www.anirab.com"] : [],
    workersDev: true,
    // Daily price refresh at 06:17 UTC.
    triggers: [triggers.scheduled({ schedule: "17 6 * * *" })],
    observability: { enabled: true, logs: { enabled: true, invocationLogs: true } },
  },
});
