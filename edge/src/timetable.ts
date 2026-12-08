// Timetable data access (D1 `TIMETABLE`) and pure helpers. Queries are
// parameterized and tuned to the free plan: a page reads a handful of rows
// (one train row, one station-trains row) instead of thousands of stop rows.

export const COUNTRY = "in";

/** Labelling shown by every India page and API response. */
export const SOURCE = {
  name: "datameet Indian Railways",
  url: "https://github.com/datameet/railways",
  license: "CC0-1.0",
  snapshot: "2016",
  note: "2016 snapshot, not current. Schedules, trains and stations may have changed.",
} as const;

// Codes: 1-6 alphanumerics; the source also has a few `XX-ABCD` placeholders.
const CODE = /^[A-Z0-9]{1,6}(?:-[A-Z0-9]{1,6})?$/;
// Numbers: 5 digits; the source has 69 like `11039-Slip` (slip coaches).
const NUMBER = /^[0-9]{5}(?:-[A-Za-z]{1,8})?$/;

export function parseCode(v: string | null | undefined): string | null {
  const s = (v ?? "").trim().toUpperCase();
  return CODE.test(s) ? s : null;
}
export function parseNumber(v: string | null | undefined): string | null {
  const s = (v ?? "").trim();
  return NUMBER.test(s) ? s : null;
}
/** Search text: 1-40 chars, control characters removed. */
export function parseQuery(v: string | null | undefined): string | null {
  // eslint-disable-next-line no-control-regex
  const s = (v ?? "").replace(/[\u0000-\u001f\u007f]/g, " ").trim().replace(/\s+/g, " ");
  return s.length >= 1 && s.length <= 40 ? s : null;
}

export interface Stop {
  c: string;
  a: string | null;
  d: string | null;
  day: number | null;
}
export interface Station {
  code: string;
  name: string;
  state: string | null;
  zone: string | null;
  lat: number | null;
  lon: number | null;
}
export interface TrainRow {
  number: string;
  name: string;
  type: string | null;
  zone: string | null;
  from_code: string | null;
  to_code: string | null;
  departs: string | null;
  arrives: string | null;
  duration_min: number | null;
  distance_km: number | null;
  classes: string[];
  return_number: string | null;
  stop_count: number;
}
/** [number, name, stopIndex, arrives, departs, day] */
export type StationTrain = [string, string, number, string | null, string | null, number | null];

export interface BetweenRow {
  number: string;
  name: string;
  departs: string | null;
  departs_day: number | null;
  arrives: string | null;
  arrives_day: number | null;
  stops_between: number;
  duration_min: number | null;
}

const minutes = (day: number | null, t: string | null): number | null =>
  day == null || !t ? null : day * 1440 + Number(t.slice(0, 2)) * 60 + Number(t.slice(3, 5));

/** Trains that stop at `from` and later at `to`, ordered by departure from `from`. */
export function findBetween(from: StationTrain[], to: StationTrain[]): BetweenRow[] {
  const dest = new Map<string, StationTrain>();
  for (const t of to) dest.set(t[0], t);
  const out: BetweenRow[] = [];
  for (const f of from) {
    const t = dest.get(f[0]);
    if (!t || t[2] <= f[2]) continue;
    const dep = f[4] ?? f[3];
    const arr = t[3] ?? t[4];
    const m0 = minutes(f[5], dep);
    const m1 = minutes(t[5], arr);
    out.push({
      number: f[0],
      name: f[1],
      departs: dep,
      departs_day: f[5],
      arrives: arr,
      arrives_day: t[5],
      stops_between: t[2] - f[2] - 1,
      duration_min: m0 != null && m1 != null && m1 >= m0 ? m1 - m0 : null,
    });
  }
  return out.sort((a, b) => (a.departs ?? "99:99").localeCompare(b.departs ?? "99:99") || a.number.localeCompare(b.number));
}

export function sortStationTrains(list: StationTrain[], sort: "dep" | "number" | "name"): StationTrain[] {
  const time = (t: StationTrain) => t[4] ?? t[3] ?? "99:99";
  const copy = [...list];
  if (sort === "number") return copy.sort((a, b) => a[0].localeCompare(b[0]));
  if (sort === "name") return copy.sort((a, b) => a[1].localeCompare(b[1]) || a[0].localeCompare(b[0]));
  return copy.sort((a, b) => time(a).localeCompare(time(b)) || a[0].localeCompare(b[0]));
}

// ---------------------------------------------------------------------------
// D1 reads
// ---------------------------------------------------------------------------

const TRAIN_COLS =
  "number,name,type,zone,from_code,to_code,departs,arrives,duration_min,distance_km,classes,return_number,stop_count";

function toTrain(r: Record<string, unknown>): TrainRow {
  const { stops: _stops, ...rest } = r;
  return { ...(rest as unknown as TrainRow), classes: JSON.parse(String(r.classes ?? "[]")) as string[] };
}

export async function getTrain(
  db: D1Database,
  number: string,
): Promise<{ train: TrainRow; stops: Stop[]; stations: Map<string, Station> } | null> {
  const row = await db
    .prepare(`SELECT ${TRAIN_COLS},stops FROM tt_trains WHERE country=?1 AND number=?2`)
    .bind(COUNTRY, number)
    .first<Record<string, unknown>>();
  if (!row) return null;
  const stops = JSON.parse(String(row.stops)) as Stop[];
  const codes = [...new Set(stops.map((s) => s.c))];
  // One bound parameter regardless of stop count (D1 allows 100 per query).
  const { results } = await db
    .prepare(
      "SELECT code,name,state,zone,lat,lon FROM tt_stations WHERE country=?1 AND code IN (SELECT value FROM json_each(?2))",
    )
    .bind(COUNTRY, JSON.stringify(codes))
    .all<Station>();
  return { train: toTrain(row), stops, stations: new Map(results.map((s) => [s.code, s])) };
}

export async function getStation(
  db: D1Database,
  code: string,
): Promise<{ station: Station; trains: StationTrain[] } | null> {
  const [st, tr] = await db.batch<Record<string, unknown>>([
    db.prepare("SELECT code,name,state,zone,lat,lon FROM tt_stations WHERE country=?1 AND code=?2").bind(COUNTRY, code),
    db.prepare("SELECT trains FROM tt_station_trains WHERE country=?1 AND code=?2").bind(COUNTRY, code),
  ]);
  const station = st!.results[0] as unknown as Station | undefined;
  if (!station) return null;
  const t = tr!.results[0]?.trains;
  return { station, trains: t ? (JSON.parse(String(t)) as StationTrain[]) : [] };
}

export async function getBetween(
  db: D1Database,
  from: string,
  to: string,
): Promise<{ from: Station | null; to: Station | null; rows: BetweenRow[] }> {
  const [st, a, b] = await db.batch<Record<string, unknown>>([
    db
      .prepare("SELECT code,name,state,zone,lat,lon FROM tt_stations WHERE country=?1 AND code IN (?2,?3)")
      .bind(COUNTRY, from, to),
    db.prepare("SELECT trains FROM tt_station_trains WHERE country=?1 AND code=?2").bind(COUNTRY, from),
    db.prepare("SELECT trains FROM tt_station_trains WHERE country=?1 AND code=?2").bind(COUNTRY, to),
  ]);
  const stations = st!.results as unknown as Station[];
  const parse = (r: Record<string, unknown> | undefined) => (r?.trains ? (JSON.parse(String(r.trains)) as StationTrain[]) : []);
  return {
    from: stations.find((s) => s.code === from) ?? null,
    to: stations.find((s) => s.code === to) ?? null,
    rows: findBetween(parse(a!.results[0]), parse(b!.results[0])),
  };
}

// ---------------------------------------------------------------------------
// Search: the text index (tt_index) is read once per isolate
// ---------------------------------------------------------------------------

interface SearchIndex {
  at: number;
  trains: { number: string; name: string; lc: string; from: string; to: string }[];
  stations: { code: string; name: string; lc: string; state: string; trains: number }[];
}
let indexCache: SearchIndex | null = null;
const INDEX_TTL_MS = 600_000;

export function buildIndex(rows: { kind: string; body: string }[]): SearchIndex {
  const idx: SearchIndex = { at: Date.now(), trains: [], stations: [] };
  for (const r of rows) {
    for (const line of r.body.split("\n")) {
      const p = line.split("|");
      if (r.kind === "trains") idx.trains.push({ number: p[0]!, name: p[1]!, lc: p[1]!.toLowerCase(), from: p[2] ?? "", to: p[3] ?? "" });
      else idx.stations.push({ code: p[0]!, name: p[1]!, lc: p[1]!.toLowerCase(), state: p[2] ?? "", trains: Number(p[3] ?? 0) });
    }
  }
  return idx;
}

async function loadIndex(db: D1Database): Promise<SearchIndex> {
  if (indexCache && Date.now() - indexCache.at < INDEX_TTL_MS) return indexCache;
  const { results } = await db
    .prepare("SELECT kind,body FROM tt_index WHERE country=?1 ORDER BY kind,chunk")
    .bind(COUNTRY)
    .all<{ kind: string; body: string }>();
  indexCache = buildIndex(results);
  return indexCache;
}

export function searchIndex(idx: SearchIndex, q: string, limit = 20) {
  const lq = q.toLowerCase();
  const uq = q.toUpperCase();
  const digits = /^[0-9]+$/.test(q);
  const trains = digits
    ? idx.trains.filter((t) => t.number.startsWith(q))
    : idx.trains.filter((t) => t.lc.includes(lq) || t.number.startsWith(q));
  // Exact code, then exact name, then name prefix, then busier stations first.
  const score = (s: { code: string; lc: string }) => (s.code === uq ? 3 : s.lc === lq ? 2 : s.lc.startsWith(lq) ? 1 : 0);
  const stations = digits
    ? []
    : idx.stations.filter((s) => s.code === uq || s.lc.includes(lq)).sort((a, b) => score(b) - score(a) || b.trains - a.trains);
  return {
    trains: trains.slice(0, limit).map((t) => ({ number: t.number, name: t.name, from: t.from, to: t.to })),
    stations: stations.slice(0, limit).map((s) => ({ code: s.code, name: s.name, state: s.state, trains: s.trains })),
  };
}

export async function search(db: D1Database, q: string, limit = 20) {
  return searchIndex(await loadIndex(db), q, limit);
}
