// Pure normalization and SQL generation (no I/O), so tests can import it.
const TIME = /^([01]\d|2[0-3]):[0-5]\d$/;
const MAX_STATEMENT_BYTES = 90_000; // D1 limit is 100,000 bytes per statement

const toMinutes = (day, t) => (day == null || !t ? null : day * 1440 + Number(t.slice(0, 2)) * 60 + Number(t.slice(3, 5)));

const CHUNK_BYTES = 60_000;
/** Groups lines into newline-joined chunks under CHUNK_BYTES (one row each). */
function chunkLines(lines) {
  const chunks = [];
  let cur = [];
  let size = 0;
  for (const l of lines) {
    const b = Buffer.byteLength(l) + 1;
    if (cur.length && size + b > CHUNK_BYTES) {
      chunks.push(cur.join("\n"));
      cur = [];
      size = 0;
    }
    cur.push(l);
    size += b;
  }
  if (cur.length) chunks.push(cur.join("\n"));
  return chunks;
}

/**
 * Validates and reshapes provider output. Bad rows are kept and counted in
 * `report` rather than dropped, because the source is a snapshot we cannot
 * fix; only unusable values (malformed times, days < 1) are cleared.
 */
export function normalize({ source, stations, trains }) {
  const report = { null_day_stops: 0, bad_time_cleared: 0, non_monotonic_trains: 0, unknown_stations: 0, trains_without_stops: 0, duplicate_trains: 0 };
  const stationMap = new Map();
  for (const s of stations) if (s.code && !stationMap.has(s.code)) stationMap.set(s.code, { ...s });
  const cleanTime = (t) => {
    if (t == null) return null;
    if (TIME.test(t)) return t;
    report.bad_time_cleared++;
    return null;
  };
  const seen = new Set();
  const outTrains = [];
  const stationTrains = new Map();
  for (const t of trains) {
    if (!t.number || seen.has(t.number)) {
      report.duplicate_trains++;
      continue;
    }
    seen.add(t.number);
    if (t.stops.length === 0) report.trains_without_stops++;
    let last = -1;
    let monotonic = true;
    const stops = t.stops.map((s, i) => {
      if (!stationMap.has(s.code)) {
        // Unknown station code: keep it, named from the schedule row.
        stationMap.set(s.code, { code: s.code, name: s.name || s.code, state: null, zone: null, lat: null, lon: null });
        report.unknown_stations++;
      }
      const a = cleanTime(s.arr);
      const d = cleanTime(s.dep);
      let day = s.day;
      if (day != null && !(Number.isInteger(day) && day >= 1)) day = null;
      if (day == null) report.null_day_stops++;
      const m = toMinutes(day, a ?? d);
      if (m != null) {
        if (m < last) monotonic = false;
        last = m;
      }
      const st = stationTrains.get(s.code) ?? [];
      st.push([t.number, t.name, i, a, d, day]);
      stationTrains.set(s.code, st);
      return { c: s.code, a, d, day };
    });
    if (!monotonic) report.non_monotonic_trains++;
    outTrains.push({ ...t, departs: cleanTime(t.departs), arrives: cleanTime(t.arrives), stops });
  }
  const outStations = [...stationMap.values()].sort((a, b) => (a.code < b.code ? -1 : 1));
  const index = {
    trains: chunkLines(outTrains.map((t) => `${t.number}|${t.name}|${t.from_code ?? ""}|${t.to_code ?? ""}`)),
    stations: chunkLines(outStations.map((s) => `${s.code}|${s.name}|${s.state ?? ""}|${stationTrains.get(s.code)?.length ?? 0}`)),
  };
  return { source, stations: outStations, trains: outTrains, stationTrains, index, report };
}

const lit = (v) => {
  if (v == null) return "NULL";
  if (typeof v === "number") return Number.isFinite(v) ? String(v) : "NULL";
  return `'${String(v).replace(/\u0000/g, "").replace(/'/g, "''")}'`;
};

/** Multi-row INSERT OR REPLACE statements, each under MAX_STATEMENT_BYTES. */
export function insertStatements(table, cols, rows) {
  const head = `INSERT OR REPLACE INTO ${table} (${cols.join(",")}) VALUES `;
  const out = [];
  let cur = [];
  let size = head.length;
  for (const row of rows) {
    const tuple = `(${row.map(lit).join(",")})`;
    const bytes = Buffer.byteLength(tuple) + 1;
    if (bytes + head.length > MAX_STATEMENT_BYTES) throw new Error(`${table}: single row of ${bytes} bytes exceeds the statement limit`);
    if (cur.length && size + bytes > MAX_STATEMENT_BYTES) {
      out.push(head + cur.join(","));
      cur = [];
      size = head.length;
    }
    cur.push(tuple);
    size += bytes;
  }
  if (cur.length) out.push(head + cur.join(","));
  return out;
}

/** Rebuilds `tt_types` (train count per type) from `tt_trains`. Run after the train rows are final. */
export function typeSummaryStatements(country) {
  const c = lit(country);
  return [
    `DELETE FROM tt_types WHERE country=${c}`,
    `INSERT INTO tt_types (country, type, trains) SELECT country, COALESCE(type,''), count(*) FROM tt_trains WHERE country=${c} GROUP BY country, COALESCE(type,'')`,
  ];
}
/** Full import as an ordered list of SQL statements (no trailing semicolons). */
export function buildStatements(n, importedAt) {
  const { source: s, stations, trains, stationTrains, index } = n;
  const sid = s.id;
  const c = s.country;
  const stmts = [
    ...insertStatements("tt_sources", ["id", "country", "name", "url", "license", "snapshot_date", "imported_at"], [
      [sid, c, s.name, s.url, s.license, s.snapshot_date, importedAt],
    ]),
    ...insertStatements("tt_stations", ["country", "code", "name", "state", "zone", "lat", "lon", "source_id"],
      stations.map((x) => [c, x.code, x.name, x.state, x.zone, x.lat, x.lon, sid])),
    ...insertStatements("tt_trains",
      ["country", "number", "name", "type", "zone", "from_code", "to_code", "departs", "arrives", "duration_min", "distance_km", "classes", "return_number", "stop_count", "stops", "source_id"],
      trains.map((t) => [c, t.number, t.name, t.type, t.zone, t.from_code, t.to_code, t.departs, t.arrives, t.duration_min, t.distance_km,
        JSON.stringify(t.classes), t.return_number, t.stops.length, JSON.stringify(t.stops), sid])),
    ...insertStatements("tt_station_trains", ["country", "code", "trains", "source_id"],
      [...stationTrains].map(([code, list]) => [c, code, JSON.stringify(list), sid])),
    ...insertStatements("tt_index", ["country", "kind", "chunk", "body", "source_id"],
      ["trains", "stations"].flatMap((k) => index[k].map((body, i) => [c, k, i, body, sid]))),
  ];
  // Remove rows left over from an earlier source for this country.
  for (const t of ["tt_stations", "tt_trains", "tt_station_trains", "tt_index"]) {
    stmts.push(`DELETE FROM ${t} WHERE country=${lit(c)} AND source_id<>${lit(sid)}`);
  }
  return stmts;
}

/** Rows each table will hold for this import (the rows-written estimate). */
export function rowCounts(n) {
  return { tt_sources: 1, tt_stations: n.stations.length, tt_trains: n.trains.length, tt_station_trains: n.stationTrains.size, tt_index: n.index.trains.length + n.index.stations.length, tt_types: new Set(n.trains.map((t) => t.type ?? "")).size };
}
