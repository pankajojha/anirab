// Routes for the India timetable: JSON API under /api/v1/countries/in and HTML
// pages under /in. Returns null for paths it does not own.
import { CORS_HEADERS, withHeaders } from "./http.ts";
import {
  betweenPage,
  homePage,
  notFoundPage,
  parseSort,
  searchPage,
  stationPage,
  trainPage,
  typePage,
  typeQuery,
  typesPage,
  type Page,
} from "./pages-india.ts";
import { renderPage } from "./shell.ts";
import {
  COUNTRY,
  SOURCE,
  getBetween,
  getStation,
  getTrain,
  parseCode,
  parseNumber,
  parseQuery,
  search,
  sortStationTrains,
} from "./timetable.ts";
import { PAGE_SIZE, getTypeCounts, getTypePage, parsePage, parseTypeSlug, parseTypeSort } from "./types.ts";

export interface TimetableEnv {
  ASSETS: Fetcher;
  TIMETABLE: D1Database;
}

const API = `/api/v1/countries/${COUNTRY}`;
const OK_CACHE = "public, max-age=3600";

function json(body: unknown, status = 200): Response {
  return withHeaders(new Response(JSON.stringify(body), { status }), {
    "Access-Control-Allow-Origin": "*",
    "Content-Type": "application/json; charset=utf-8",
    "Cache-Control": status === 200 ? OK_CACHE : "public, max-age=60",
  });
}
const err = (status: number, error: string, message: string) => json({ error, message }, status);

function redirect(location: string): Response {
  return withHeaders(new Response(null, { status: 302, headers: { Location: location } }), {
    "Cache-Control": "public, max-age=3600",
  });
}

export function isIndiaPath(pathname: string): boolean {
  return pathname === "/in" || pathname.startsWith("/in/") || pathname.startsWith("/api/");
}

const seg = (p: string, prefix: string) => (p.startsWith(prefix) ? decodeSeg(p.slice(prefix.length)) : null);
function decodeSeg(s: string): string | null {
  if (s.includes("/")) return null;
  try {
    return decodeURIComponent(s);
  } catch {
    return null;
  }
}

// ---------------------------------------------------------------------------
// API
// ---------------------------------------------------------------------------

async function api(url: URL, env: TimetableEnv): Promise<Response> {
  const p = url.pathname.replace(/\/$/, "");
  const q = url.searchParams;
  if (p.startsWith(`${API}/trains/`)) {
    const number = parseNumber(seg(p, `${API}/trains/`));
    if (!number) return err(400, "invalid_number", "Train numbers are five digits, for example 12951.");
    const r = await getTrain(env.TIMETABLE, number);
    if (!r) return err(404, "not_found", `No train ${number}.`);
    const stops = r.stops.map((s, i) => {
      const st = r.stations.get(s.c);
      return {
        index: i,
        code: s.c,
        station: st ? { name: st.name, lat: st.lat, lon: st.lon } : null,
        arrives: s.a,
        departs: s.d,
        day: s.day,
      };
    });
    return json({ country: COUNTRY, source: SOURCE, train: r.train, stops }, 200);
  }
  if (p.startsWith(`${API}/stations/`)) {
    const code = parseCode(seg(p, `${API}/stations/`));
    if (!code) return err(400, "invalid_code", "Station codes are 1-6 letters or digits, for example NDLS.");
    const r = await getStation(env.TIMETABLE, code);
    if (!r) return err(404, "not_found", `No station ${code}.`);
    return json(
      {
        country: COUNTRY,
        source: SOURCE,
        station: r.station,
        trains: sortStationTrains(r.trains, "dep").map((t) => ({ number: t[0], name: t[1], stop_index: t[2], arrives: t[3], departs: t[4], day: t[5] })),
      },
    );
  }
  if (p === `${API}/between`) {
    const from = parseCode(q.get("from"));
    const to = parseCode(q.get("to"));
    if (!from || !to) return err(400, "invalid_code", "Query parameters from and to must be station codes, for example from=NDLS&to=BCT.");
    if (from === to) return err(400, "same_station", "from and to must differ.");
    const r = await getBetween(env.TIMETABLE, from, to);
    if (!r.from || !r.to) return err(404, "not_found", `Unknown station ${!r.from ? from : to}.`);
    return json({ country: COUNTRY, source: SOURCE, from: r.from, to: r.to, count: r.rows.length, trains: r.rows }, 200);
  }
  if (p === `${API}/search`) {
    const text = parseQuery(q.get("q"));
    if (!text) return err(400, "invalid_query", "Query parameter q must be 1-40 characters.");
    return json({ country: COUNTRY, source: SOURCE, q: text, ...(await search(env.TIMETABLE, text)) }, 200);
  }
  if (p === `${API}/types`) {
    const types = await getTypeCounts(env.TIMETABLE);
    return json({
      country: COUNTRY,
      source: SOURCE,
      types: types.map((t) => ({ code: t.slug, label: t.label, description: t.description, trains: t.trains, url: `/in/type/${t.slug}` })),
    });
  }
  if (p.startsWith(`${API}/types/`)) {
    const type = parseTypeSlug(seg(p, `${API}/types/`));
    if (!type) return err(404, "not_found", "Unknown train type. See /api/v1/countries/in/types for the codes.");
    const sort = parseTypeSort(q.get("sort"));
    const total = (await getTypeCounts(env.TIMETABLE)).find((t) => t.slug === type.slug)?.trains ?? 0;
    const r = await getTypePage(env.TIMETABLE, type, parsePage(q.get("page")), sort, total);
    const name = (c: string | null) => (c ? { code: c, name: r.names.get(c) ?? null } : null);
    return json({
      country: COUNTRY,
      source: SOURCE,
      type: { code: type.slug, label: type.label, description: type.description },
      sort,
      page: r.page,
      pages: r.pages,
      per_page: PAGE_SIZE,
      total,
      trains: r.trains.map((t) => ({ number: t.number, name: t.name, from: name(t.from_code), to: name(t.to_code), departs: t.departs, arrives: t.arrives, distance_km: t.distance_km, stops: t.stop_count })),
    });
  }
  return err(404, "not_found", "Unknown API path.");
}

// ---------------------------------------------------------------------------
// Pages
// ---------------------------------------------------------------------------

async function pages(request: Request, url: URL, env: TimetableEnv, ): Promise<Response> {
  const p = url.pathname.replace(/(?<=.)\/$/, "");
  const q = url.searchParams;
  const send = (page: Page) => renderPage(env.ASSETS, request, page);

  if (p === "/in") return send(homePage(undefined, await getTypeCounts(env.TIMETABLE)));
  if (p === "/in/types") return send(typesPage(await getTypeCounts(env.TIMETABLE)));
  if (p.startsWith("/in/type/")) {
    const type = parseTypeSlug(seg(p, "/in/type/"));
    if (!type) return send(notFoundPage("We have no train type with that code."));
    const sort = parseTypeSort(q.get("sort"));
    const total = (await getTypeCounts(env.TIMETABLE)).find((t) => t.slug === type.slug)?.trains ?? 0;
    const r = await getTypePage(env.TIMETABLE, type, parsePage(q.get("page")), sort, total);
    return send(typePage({ type, sort, ...r }));
  }

  if (p === "/in/train") {
    const number = parseNumber(q.get("number"));
    return number ? redirect(`/in/train/${encodeURIComponent(number)}`) : send(homePage("Enter a five-digit train number, for example 12951."));
  }
  if (p.startsWith("/in/train/")) {
    const number = parseNumber(seg(p, "/in/train/"));
    const r = number ? await getTrain(env.TIMETABLE, number) : null;
    return send(r ? trainPage(r.train, r.stops, r.stations) : notFoundPage("We have no train with that number."));
  }

  if (p === "/in/station") {
    const code = parseCode(q.get("code"));
    return code ? redirect(`/in/station/${encodeURIComponent(code)}`) : send(homePage("Enter a station code, for example NDLS."));
  }
  if (p.startsWith("/in/station/")) {
    const code = parseCode(seg(p, "/in/station/"));
    const r = code ? await getStation(env.TIMETABLE, code) : null;
    if (!r) return send(notFoundPage("We have no station with that code."));
    const sort = parseSort(q.get("sort"));
    return send(stationPage(r.station, sortStationTrains(r.trains, sort), sort));
  }

  if (p === "/in/between") {
    const fromRaw = parseQuery(q.get("from"));
    const toRaw = parseQuery(q.get("to"));
    if (!fromRaw || !toRaw) return send(homePage("Enter both a from and a to station."));
    const from = parseCode(fromRaw);
    const to = parseCode(toRaw);
    if (from && to && from === to) return send({ ...homePage("Choose two different stations."), status: 400 });
    if (from && to) {
      const r = await getBetween(env.TIMETABLE, from, to);
      if (r.from && r.to) return send(betweenPage(r.from, r.to, r.rows));
    }
    // Not both known codes: treat the input as names, resolve to codes, redirect to the canonical URL.
    const resolve = async (raw: string, code: string | null): Promise<string | null> => {
      if (code && (await getStation(env.TIMETABLE, code))) return code;
      return (await search(env.TIMETABLE, raw, 1)).stations[0]?.code ?? null;
    };
    const [a, b] = await Promise.all([resolve(fromRaw, from), resolve(toRaw, to)]);
    if (!a || !b) return send({ ...homePage("We could not find one of those stations. Try a station code such as NDLS."), status: 404 });
    return redirect(`/in/between?from=${encodeURIComponent(a)}&to=${encodeURIComponent(b)}`);
  }

  if (p === "/in/search") {
    const text = parseQuery(q.get("q"));
    if (!text) return send(homePage("Enter something to search for."));
    return send(searchPage(text, await search(env.TIMETABLE, text)));
  }

  return send(notFoundPage("That page does not exist."));
}

// ---------------------------------------------------------------------------
// Entry: method handling and the edge cache
// ---------------------------------------------------------------------------

/** Cache key URL. Type routes keep only their two parameters, so `?x=1` variants share one entry. */
function cacheUrl(url: URL): string {
  if (!/^\/(?:in\/types?|api\/v1\/countries\/in\/types)(?:\/|$)/.test(url.pathname)) return url.toString();
  const k = new URL(url.origin + url.pathname);
  k.search = typeQuery(parseTypeSort(url.searchParams.get("sort")), parsePage(url.searchParams.get("page")));
  return k.toString();
}
/** Handles /in, /in/* and /api/*; call only when `isIndiaPath` is true. */
export async function handleIndia(request: Request, env: TimetableEnv, ctx: ExecutionContext): Promise<Response> {
  const url = new URL(request.url);
  const isApi = url.pathname.startsWith("/api/");
  if (request.method === "OPTIONS" && isApi) {
    return withHeaders(new Response(null, { status: 204 }), { ...CORS_HEADERS, "Access-Control-Allow-Origin": "*" });
  }
  if (request.method !== "GET" && request.method !== "HEAD") {
    return withHeaders(new Response("Method Not Allowed", { status: 405 }), { Allow: "GET, HEAD, OPTIONS", "Cache-Control": "no-store" });
  }
  const head = request.method === "HEAD";
  // Edge cache (per data centre) so repeat views do not touch D1 or CPU.
  const cache = typeof caches === "undefined" ? null : (caches as unknown as { default: Cache }).default;
  const key = new Request(cacheUrl(url), { method: "GET" });
  const hit = cache ? await cache.match(key) : undefined;
  if (hit) return head ? new Response(null, hit) : hit;

  let res: Response;
  try {
    res = isApi ? await api(url, env) : await pages(request, url, env);
  } catch (e) {
    console.error(JSON.stringify({ event: "timetable_failed", path: url.pathname, error: String(e) }));
    return isApi ? err(500, "internal", "Internal error.") : withHeaders(new Response("Internal error", { status: 500 }), { "Cache-Control": "no-store" });
  }
  if (cache && (res.status === 200 || res.status === 302)) ctx.waitUntil(cache.put(key, res.clone()));
  return head ? new Response(null, res) : res;
}
