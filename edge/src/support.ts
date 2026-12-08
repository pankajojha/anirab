// POST /api/support: the /support form sends one email to the site owner via
// the Workers `send_email` binding (no API key). Pure helpers are exported so
// tests can run them without the Wasm core.
import { escapeHtml } from "./html.ts";
import { withHeaders } from "./http.ts";

export const TOPICS = ["general", "data-correction", "mcp", "bug", "other"] as const;
export const MAX_BODY_BYTES = 20_000;
export const SUPPORT_FROM = "support@anirab.com";
export const SUPPORT_FROM_NAME = "i love train support";
const SITE = "https://anirab.com";
const ALLOWED_ORIGINS = new Set([SITE, "https://www.anirab.com"]);
const LOCAL_ORIGIN = /^http:\/\/(?:localhost|127\.0\.0\.1)(?::\d+)?$/;

export interface SupportEnv {
  EMAIL: Pick<SendEmail, "send">;
  SUPPORT_TO: string;
  /** Workers Rate Limiting binding; absent => per-isolate in-memory fallback. */
  SUPPORT_RATE?: RateLimit;
}

export interface SupportInput {
  name: string;
  email: string;
  topic: (typeof TOPICS)[number];
  message: string;
  train?: string;
  page?: string;
}

export type Validation =
  | { ok: true; honeypot: false; value: SupportInput }
  | { ok: true; honeypot: true }
  | { ok: false; error: string };

const str = (v: unknown) => (typeof v === "string" ? v.trim() : "");
/** Replace CR, LF and other control characters so a value is safe in a header. */
export const oneLine = (s: string) => s.replace(/[\u0000-\u001f\u007f\u2028\u2029]+/g, " ").replace(/\s+/g, " ").trim();
const EMAIL_RE = /^[^\s@<>",;:()\\]+@[^\s@<>",;:()\\]+\.[^\s@<>",;:()\\]+$/;
const TRAIN_RE = /^[a-z0-9-]{1,50}$/;

export function validateSupport(raw: Record<string, unknown>): Validation {
  if (str(raw.website) !== "") return { ok: true, honeypot: true };
  const name = oneLine(str(raw.name));
  if (name.length < 1 || name.length > 100) return { ok: false, error: "name must be 1 to 100 characters" };
  const email = str(raw.email);
  if (email.length > 200 || !EMAIL_RE.test(email)) return { ok: false, error: "email is not valid" };
  const topic = str(raw.topic) || "general";
  if (!(TOPICS as readonly string[]).includes(topic)) return { ok: false, error: "unknown topic" };
  const message = str(raw.message);
  if (message.length < 10 || message.length > 5000) return { ok: false, error: "message must be 10 to 5000 characters" };
  const train = str(raw.train);
  if (train && !TRAIN_RE.test(train)) return { ok: false, error: "train is not valid" };
  const page = str(raw.page);
  if (page && (page.length > 200 || !page.startsWith("/") || page.startsWith("//") || /[\u0000-\u001f\u007f\\]/.test(page))) {
    return { ok: false, error: "page must be a same-site path" };
  }
  return {
    ok: true,
    honeypot: false,
    value: { name, email, topic: topic as SupportInput["topic"], message, train: train || undefined, page: page || undefined },
  };
}

export function isAllowedOrigin(origin: string | null): boolean {
  return origin === null || ALLOWED_ORIGINS.has(origin) || LOCAL_ORIGIN.test(origin);
}

export class BodyError extends Error {
  status: 400 | 413 | 415;
  constructor(status: 400 | 413 | 415) {
    super(String(status));
    this.status = status;
  }
}

/** Reads form, multipart or JSON bodies, refusing more than MAX_BODY_BYTES. */
export async function parseBody(request: Request): Promise<Record<string, unknown>> {
  const declared = Number(request.headers.get("Content-Length") ?? 0);
  if (declared > MAX_BODY_BYTES) throw new BodyError(413);
  const buf = await request.arrayBuffer();
  if (buf.byteLength > MAX_BODY_BYTES) throw new BodyError(413);
  const type = (request.headers.get("Content-Type") ?? "").toLowerCase();
  try {
    if (type.startsWith("application/json")) {
      const v: unknown = JSON.parse(new TextDecoder().decode(buf));
      if (typeof v !== "object" || v === null || Array.isArray(v)) throw new BodyError(400);
      return v as Record<string, unknown>;
    }
    if (type.startsWith("application/x-www-form-urlencoded") || type.startsWith("multipart/form-data")) {
      const form = await new Response(buf, { headers: { "Content-Type": request.headers.get("Content-Type")! } }).formData();
      const out: Record<string, unknown> = {};
      for (const [k, v] of form.entries()) if (typeof v === "string") out[k] = v;
      return out;
    }
  } catch (e) {
    if (e instanceof BodyError) throw e;
    throw new BodyError(400);
  }
  throw new BodyError(415);
}

export function wantsJson(request: Request): boolean {
  const type = request.headers.get("Content-Type") ?? "";
  return type.toLowerCase().startsWith("application/json") || (request.headers.get("Accept") ?? "").includes("application/json");
}

export function trainLink(train: string): string {
  return /^\d{5}$/.test(train) ? `${SITE}/in/train/${train}` : `${SITE}/train/${train}`;
}

export function buildEmail(v: SupportInput, to: string, now: Date, country: string) {
  const subject = oneLine(`[i love train] ${v.topic}: ${oneLine(v.message).slice(0, 60)}`);
  const when = now.toISOString().replace(/\.\d+Z$/, "Z");
  const link = v.train ? trainLink(v.train) : "";
  const text = [
    `Topic: ${v.topic}`,
    `From: ${v.name} <${v.email}>`,
    v.train ? `Train: ${v.train} (${link})` : "",
    v.page ? `Page: ${SITE}${v.page}` : "",
    `Time (UTC): ${when}`,
    `Country: ${country}`,
  ]
    .filter(Boolean)
    .join("\n")
    .concat("\n\n", v.message);
  const row = (k: string, val: string) => `<tr><th align="left">${k}</th><td>${val}</td></tr>`;
  const html =
    `<table>` +
    row("Topic", escapeHtml(v.topic)) +
    row("From", `${escapeHtml(v.name)} &lt;${escapeHtml(v.email)}&gt;`) +
    (v.train ? row("Train", `<a href="${escapeHtml(link)}">${escapeHtml(v.train)}</a>`) : "") +
    (v.page ? row("Page", escapeHtml(v.page)) : "") +
    row("Time (UTC)", escapeHtml(when)) +
    row("Country", escapeHtml(country)) +
    `</table><p style="white-space:pre-wrap">${escapeHtml(v.message)}</p>`;
  return {
    to,
    from: { email: SUPPORT_FROM, name: SUPPORT_FROM_NAME },
    replyTo: { email: v.email, name: v.name },
    subject,
    text,
    html,
  };
}

/** shortcut: per-isolate counters, not shared across isolates or regions; used only when the SUPPORT_RATE binding is missing. */
const hits = new Map<string, number[]>();
export function memoryLimit(key: string, now = Date.now(), limit = 3, windowMs = 60_000): boolean {
  const recent = (hits.get(key) ?? []).filter((t) => now - t < windowMs);
  if (recent.length >= limit) {
    hits.set(key, recent);
    return false;
  }
  recent.push(now);
  hits.set(key, recent);
  if (hits.size > 1000) for (const [k, ts] of hits) if (!ts.some((t) => now - t < windowMs)) hits.delete(k);
  return true;
}

function respond(request: Request, status: number, ok: boolean, error: string | undefined, redirect: string): Response {
  const headers = { "Cache-Control": "no-store" };
  if (wantsJson(request)) {
    return withHeaders(
      new Response(JSON.stringify(error ? { ok, error } : { ok }), { status, headers: { "Content-Type": "application/json" } }),
      headers,
    );
  }
  return withHeaders(new Response(null, { status: 303, headers: { Location: redirect } }), headers);
}

const log = (topic: string, outcome: string, messageId?: string) =>
  console.log(JSON.stringify({ event: "support", topic, outcome, message_id: messageId ?? null }));

export async function handleSupport(request: Request, env: SupportEnv, now = new Date()): Promise<Response> {
  const plain = (status: number, body: string, extra: Record<string, string> = {}) =>
    withHeaders(new Response(body, { status }), { "Cache-Control": "no-store", "Content-Type": "text/plain; charset=utf-8", ...extra });
  if (request.method !== "POST") return plain(405, "Method Not Allowed", { Allow: "POST" });
  if (!isAllowedOrigin(request.headers.get("Origin"))) {
    log("-", "bad_origin");
    return plain(403, "Forbidden");
  }
  const ip = request.headers.get("CF-Connecting-IP") ?? "unknown";
  const allowed = env.SUPPORT_RATE ? (await env.SUPPORT_RATE.limit({ key: ip })).success : memoryLimit(ip);
  if (!allowed) {
    log("-", "rate_limited");
    return respond(request, 429, false, "Too many requests, try again in a minute", "/support/error");
  }
  let raw: Record<string, unknown>;
  try {
    raw = await parseBody(request);
  } catch (e) {
    const status = e instanceof BodyError ? e.status : 400;
    log("-", status === 413 ? "too_large" : "bad_body");
    if (status === 413) return plain(413, "Payload Too Large");
    return respond(request, 400, false, "Could not read the request", "/support/error?reason=invalid");
  }
  const v = validateSupport(raw);
  if (!v.ok) {
    log("-", "invalid");
    return respond(request, 400, false, v.error, "/support/error?reason=invalid");
  }
  if (v.honeypot) {
    log("-", "honeypot");
    return respond(request, 200, true, undefined, "/support/sent");
  }
  const country = (request as Request & { cf?: { country?: string } }).cf?.country ?? "unknown";
  try {
    const res = await env.EMAIL.send(buildEmail(v.value, env.SUPPORT_TO, now, country));
    log(v.value.topic, "sent", res.messageId);
    return respond(request, 200, true, undefined, "/support/sent");
  } catch (e) {
    log(v.value.topic, `send_failed:${(e as { code?: string }).code ?? "unknown"}`);
    return respond(request, 502, false, "Could not send your message", "/support/error");
  }
}

export function discoveryDocument() {
  const tool = (name: string, description: string) => ({ name, description, readOnly: true });
  return {
    name: "ilovetrain",
    title: "i love train",
    url: `${SITE}/mcp`,
    transport: "streamable-http",
    auth: { type: "none" },
    tools: [
      tool("search_trains", "Search operating trains and trains in development by text, country, type and speed."),
      tool("get_country", "Get all trains for one country by ISO 3166-1 alpha-2 code."),
      tool("get_train", "Get full details of one train by slug."),
      tool("list_deals", "List current fare deals."),
      tool("list_in_development", "List trains and rail lines in development."),
    ],
    docs: `${SITE}/docs`,
    support: `${SITE}/support`,
  };
}

export function handleDiscovery(request: Request): Response {
  if (request.method !== "GET" && request.method !== "HEAD") {
    return withHeaders(new Response("Method Not Allowed", { status: 405 }), { Allow: "GET, HEAD", "Access-Control-Allow-Origin": "*" });
  }
  return withHeaders(new Response(request.method === "HEAD" ? null : JSON.stringify(discoveryDocument())), {
    "Content-Type": "application/json",
    "Access-Control-Allow-Origin": "*",
    "Cache-Control": "public, max-age=3600",
  });
}
