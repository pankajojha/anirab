// Train categories ("types") of the India timetable: labels, URL codes,
// pagination and sorting for /in/type/{code}, plus the D1 reads behind them.
// Pure helpers come first so they can be unit tested without a database.
import { COUNTRY } from "./timetable.ts";

export interface TypeInfo {
  /** URL code, lower case. `other` is the empty source type. */
  slug: string;
  /** Value stored in `tt_trains.type`. */
  db: string;
  label: string;
  /** One plain sentence. Checked against sample trains for Hyd, Del, Klkt. */
  description: string;
}

export const TYPES: readonly TypeInfo[] = [
  { slug: "pass", db: "Pass", label: "Passenger", description: "Slow trains that stop at most stations, mostly on short and regional routes." },
  { slug: "exp", db: "Exp", label: "Express", description: "Long-distance trains that skip minor stations." },
  { slug: "sf", db: "SF", label: "Superfast", description: "Faster express trains with fewer stops, charged a superfast supplement." },
  { slug: "memu", db: "MEMU", label: "MEMU (mainline EMU)", description: "Electric multiple-unit commuter trains on mainline routes, with no separate locomotive." },
  { slug: "hyd", db: "Hyd", label: "Hyderabad MMTS suburban", description: "Local MMTS trains around Hyderabad, mainly Lingampalli, Hyderabad, Secunderabad and Falaknuma." },
  { slug: "gr", db: "GR", label: "Garib Rath", description: "Budget all air-conditioned express trains with low fares." },
  { slug: "raj", db: "Raj", label: "Rajdhani", description: "Fast air-conditioned trains linking Delhi with state capitals and major cities." },
  { slug: "drnt", db: "Drnt", label: "Duronto", description: "Non-stop or very few-stop long-distance express trains." },
  { slug: "skr", db: "SKr", label: "Sampark Kranti", description: "Superfast trains that connect state capitals with Delhi by the quickest route." },
  { slug: "jshtb", db: "JShtb", label: "Jan Shatabdi", description: "Day trains on medium distances with chair cars at lower fares than Shatabdi." },
  { slug: "shtb", db: "Shtb", label: "Shatabdi", description: "Fast, air-conditioned day trains between cities, with chair cars." },
  { slug: "mail", db: "Mail", label: "Mail", description: "Express trains that historically carried the post, mostly long overnight routes." },
  { slug: "toy", db: "Toy", label: "Toy train (hill railway)", description: "Narrow-gauge hill railways: Matheran and Darjeeling in this data." },
  { slug: "del", db: "Del", label: "Delhi suburban", description: "Nizamuddin Parikrama: local EMU trains on the Delhi ring route." },
  { slug: "demu", db: "DEMU", label: "DEMU", description: "Diesel multiple-unit local trains, here Jammu Tawi to Udhampur." },
  { slug: "klkt", db: "Klkt", label: "Kolkata suburban", description: "Kolkata area local EMU services, here three ladies-special trains." },
  { slug: "other", db: "", label: "Other", description: "Trains with no type in the source, such as some superfast and Garib Rath services." },
];

const BY_SLUG = new Map(TYPES.map((t) => [t.slug, t]));
const BY_DB = new Map(TYPES.map((t) => [t.db, t]));

/** Case-insensitive URL code to a known type, or null (the page then answers 404). */
export function parseTypeSlug(v: string | null | undefined): TypeInfo | null {
  return BY_SLUG.get((v ?? "").trim().toLowerCase()) ?? null;
}

/** The type of a stored `tt_trains.type` value (null and "" are `other`), or null if unknown. */
export function typeForDb(type: string | null | undefined): TypeInfo | null {
  return BY_DB.get(type ?? "") ?? null;
}

export const PAGE_SIZE = 100;
const MAX_PAGE = 10_000;

/** `?page=`: a positive integer, anything else is page 1. */
export function parsePage(v: string | null | undefined): number {
  if (!v || !/^[0-9]{1,5}$/.test(v)) return 1;
  const n = Number(v);
  return n >= 1 && n <= MAX_PAGE ? n : 1;
}

/** Clamps the requested page into 1..pages (at least one page, even when empty). */
export function paginate(total: number, requested: number, size = PAGE_SIZE) {
  const pages = Math.max(1, Math.ceil(total / size));
  const page = Math.min(Math.max(1, requested), pages);
  return { page, pages, offset: (page - 1) * size, limit: size, total };
}

// ORDER BY fragments are fixed strings chosen by key, never built from input.
// `number` is the last key everywhere so pages are stable. Nulls sort last.
export const TYPE_SORTS = {
  number: { label: "Number", order: "number" },
  name: { label: "Name", order: "name COLLATE NOCASE, number" },
  departs: { label: "Departs", order: "departs IS NULL, departs, number" },
  distance: { label: "Distance (longest first)", order: "distance_km IS NULL, distance_km DESC, number" },
} as const;
export type TypeSort = keyof typeof TYPE_SORTS;
export const parseTypeSort = (v: string | null | undefined): TypeSort =>
  v && Object.hasOwn(TYPE_SORTS, v) ? (v as TypeSort) : "number";

// ---------------------------------------------------------------------------
// D1 reads
// ---------------------------------------------------------------------------
export interface TypeCount extends TypeInfo {
  trains: number;
}
export interface TypeTrain {
  number: string;
  name: string;
  from_code: string | null;
  to_code: string | null;
  departs: string | null;
  arrives: string | null;
  distance_km: number | null;
  stop_count: number;
}

/** All types with their train count, largest first. Reads 17 rows of `tt_types`. */
export async function getTypeCounts(db: D1Database): Promise<TypeCount[]> {
  const { results } = await db
    .prepare("SELECT type, trains FROM tt_types WHERE country=?1")
    .bind(COUNTRY)
    .all<{ type: string | null; trains: number }>();
  const counts = new Map(results.map((r) => [r.type ?? "", r.trains]));
  // Known types with no trains are still listed (count 0); stored types we have no label for are not.
  return TYPES.map((t) => ({ ...t, trains: counts.get(t.db) ?? 0 })).sort((a, b) => b.trains - a.trains || a.label.localeCompare(b.label));
}

/**
 * One page of a type's trains plus the station names for that page, in two
 * queries (one batch). Both read only summary columns, never `stops`: the
 * covering index `tt_trains_type` answers the first, the station lookup is a
 * single IN over a JSON array of the page's distinct codes.
 */
export async function getTypePage(db: D1Database, type: TypeInfo, requestedPage: number, sort: TypeSort, total: number) {
  const p = paginate(total, requestedPage);
  const trains = await db
    .prepare(
      `SELECT number,name,from_code,to_code,departs,arrives,distance_km,stop_count FROM tt_trains WHERE country=?1 AND type=?2 ORDER BY ${TYPE_SORTS[sort].order} LIMIT ?3 OFFSET ?4`,
    )
    .bind(COUNTRY, type.db, p.limit, p.offset)
    .all<TypeTrain>();
  const codes = [...new Set(trains.results.flatMap((t) => [t.from_code, t.to_code]).filter((c): c is string => !!c))];
  const names = new Map<string, string>();
  if (codes.length) {
    const st = await db
      .prepare("SELECT code,name FROM tt_stations WHERE country=?1 AND code IN (SELECT value FROM json_each(?2))")
      .bind(COUNTRY, JSON.stringify(codes))
      .all<{ code: string; name: string }>();
    for (const s of st.results) names.set(s.code, s.name);
  }
  return { ...p, trains: trains.results, names };
}
