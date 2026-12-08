// World Train Atlas on Cloudflare Workers.
//
// One Worker serves everything on anirab.com:
// - static pages and assets from Workers Static Assets (the prerendered
//   Dioxus site in crates/site/dist), with security and cache headers;
// - `www.anirab.com` → 301 to the apex, and HTTP → HTTPS;
// - `/mcp`: the stateless MCP server for the GPT connector, implemented in
//   the Rust edge core (crates/edge) compiled to Wasm;
// - `/data/prices.json`: the published price dataset from Workers KV;
// - a daily Cron Trigger that refreshes prices and appends a history
//   snapshot to D1;
// - `/in/*` and `/api/*`: the India timetable (D1 `TIMETABLE`), see india.ts.

import wasm from "./edge.wasm";
import { handleIndia, isIndiaPath } from "./india.ts";
import { EdgeCore } from "./core";
import { handleDiscovery, handleSupport, type SupportEnv } from "./support.ts";
import {
  CORS_HEADERS,
  PRICES_KEY,
  PRICES_PATH,
  cacheControlFor,
  isMcpPath,
  redirectTarget,
  withHeaders,
} from "./http";

export interface Env extends SupportEnv {
  ASSETS: Fetcher;
  PRICES: KVNamespace;
  HISTORY: D1Database;
  TIMETABLE: D1Database;
  DEAL_THRESHOLD_PCT: string;
}

const core = new EdgeCore(wasm);

// ---------------------------------------------------------------------------
// Prices (KV) with a short per-isolate cache
// ---------------------------------------------------------------------------

let pricesCache: { text: string | null; at: number } | null = null;
const PRICES_CACHE_MS = 60_000;

async function readPrices(env: Env): Promise<string | null> {
  const now = Date.now();
  if (pricesCache && now - pricesCache.at < PRICES_CACHE_MS) return pricesCache.text;
  const text = await env.PRICES.get(PRICES_KEY);
  pricesCache = { text, at: now };
  return text;
}

// ---------------------------------------------------------------------------
// Refresh (Cron Trigger; also seeds an empty KV on first request)
// ---------------------------------------------------------------------------

interface HistorySnapshot {
  date: string;
  records: unknown[];
}

interface RefreshOutput {
  dataset: unknown | null;
  snapshot: HistorySnapshot | null;
  report: Record<string, unknown> & { published: boolean };
}

const HISTORY_RETENTION_DAYS = 400;

function isoDate(d: Date): string {
  return d.toISOString().slice(0, 10);
}

async function refresh(env: Env, now = new Date()): Promise<RefreshOutput> {
  await env.HISTORY.exec(
    "CREATE TABLE IF NOT EXISTS price_history (date TEXT PRIMARY KEY, body TEXT NOT NULL, updated_at TEXT NOT NULL)",
  );
  const today = isoDate(now);
  const since = isoDate(new Date(now.getTime() - 30 * 86_400_000));
  const previous = await env.PRICES.get(PRICES_KEY);
  const { results } = await env.HISTORY.prepare(
    "SELECT date, body FROM price_history WHERE date >= ? ORDER BY date",
  )
    .bind(since)
    .all<{ date: string; body: string }>();
  const snaps = results.map((r) => JSON.parse(r.body) as HistorySnapshot);
  const history = snaps.filter((s) => s.date < today);
  const todaySnap = snaps.find((s) => s.date === today) ?? null;
  const threshold = Number.parseFloat(env.DEAL_THRESHOLD_PCT);

  const out = core.call<RefreshOutput>({
    op: "refresh",
    previous,
    history,
    today: todaySnap,
    now: now.toISOString(),
    deal_threshold_pct: Number.isFinite(threshold) ? threshold : null,
  });

  if (out.dataset && out.snapshot) {
    const text = JSON.stringify(out.dataset);
    await env.PRICES.put(PRICES_KEY, text, { metadata: { generated_at: now.toISOString() } });
    pricesCache = { text, at: Date.now() };
    const cutoff = isoDate(new Date(now.getTime() - HISTORY_RETENTION_DAYS * 86_400_000));
    await env.HISTORY.batch([
      env.HISTORY.prepare(
        "INSERT INTO price_history (date, body, updated_at) VALUES (?1, ?2, ?3) " +
          "ON CONFLICT(date) DO UPDATE SET body = excluded.body, updated_at = excluded.updated_at",
      ).bind(out.snapshot.date, JSON.stringify(out.snapshot), now.toISOString()),
      env.HISTORY.prepare("DELETE FROM price_history WHERE date < ?").bind(cutoff),
    ]);
    console.log(JSON.stringify({ event: "price_refresh", ...out.report }));
  } else {
    // Alert: nothing was published (all providers failed). Visible in
    // Workers Logs; the previous dataset stays in place.
    console.error(JSON.stringify({ event: "price_refresh_failed", alert: "all_failed", ...out.report }));
  }
  return out;
}

let seeding: Promise<unknown> | null = null;

async function handlePrices(request: Request, env: Env): Promise<Response> {
  let text = await readPrices(env);
  if (text === null) {
    // First request after deploy: publish the curated dataset now.
    seeding ??= refresh(env).finally(() => {
      seeding = null;
    });
    await seeding.catch((e) => console.error(JSON.stringify({ event: "price_seed_failed", error: String(e) })));
    text = pricesCache?.text ?? (await env.PRICES.get(PRICES_KEY));
  }
  if (text === null) {
    return withHeaders(new Response("Prices are temporarily unavailable", { status: 503 }), {
      "Cache-Control": "no-store",
      "Content-Type": "text/plain; charset=utf-8",
    });
  }
  return withHeaders(new Response(request.method === "HEAD" ? null : text), {
    "Content-Type": "application/json",
    "Cache-Control": "public, max-age=300, s-maxage=3600",
  });
}

// ---------------------------------------------------------------------------
// MCP
// ---------------------------------------------------------------------------

function jsonResponse(body: unknown, status = 200): Response {
  return withHeaders(new Response(JSON.stringify(body), { status }), {
    ...CORS_HEADERS,
    "Content-Type": "application/json",
    "Cache-Control": "no-store",
  });
}

async function handleMcp(request: Request, env: Env): Promise<Response> {
  if (request.method === "OPTIONS") {
    return withHeaders(new Response(null, { status: 204 }), CORS_HEADERS);
  }
  if (request.method !== "POST") {
    // Stateless server: no SSE stream to open (allowed by the MCP spec).
    return withHeaders(new Response("Method Not Allowed", { status: 405 }), { ...CORS_HEADERS, Allow: "POST, OPTIONS" });
  }
  let message: unknown;
  try {
    message = await request.json();
  } catch {
    return jsonResponse({ jsonrpc: "2.0", id: null, error: { code: -32700, message: "Parse error" } }, 400);
  }
  const prices = await readPrices(env);
  const { response } = core.call<{ response: unknown }>({
    op: "mcp",
    request: message,
    prices,
    now: new Date().toISOString(),
  });
  if (response === null) {
    return withHeaders(new Response(null, { status: 202 }), CORS_HEADERS);
  }
  return jsonResponse(response);
}

// ---------------------------------------------------------------------------
// Entry points
// ---------------------------------------------------------------------------

export default {
  async fetch(request, env, ctx): Promise<Response> {
    const url = new URL(request.url);
    const target = redirectTarget(url);
    if (target && !isMcpPath(url.pathname)) {
      return withHeaders(new Response(null, { status: 301, headers: { Location: target } }), {
        "Cache-Control": "public, max-age=3600",
      });
    }
    try {
      if (isMcpPath(url.pathname)) return await handleMcp(request, env);
      if (url.pathname === "/api/support") return await handleSupport(request, env);
      if (url.pathname === "/.well-known/mcp.json") return handleDiscovery(request);
      if (url.pathname === PRICES_PATH) return await handlePrices(request, env);
    } catch (err) {
      console.error(JSON.stringify({ event: "request_failed", path: url.pathname, error: String(err) }));
      return jsonResponse({ jsonrpc: "2.0", id: null, error: { code: -32603, message: "Internal error" } }, 500);
    }
    if (isIndiaPath(url.pathname)) return await handleIndia(request, env, ctx);
    const res = await env.ASSETS.fetch(request);
    void ctx;
    return withHeaders(res, { "Cache-Control": cacheControlFor(url.pathname, res.status) });
  },

  async scheduled(_controller, env, ctx): Promise<void> {
    ctx.waitUntil(refresh(env));
  },
} satisfies ExportedHandler<Env>;
