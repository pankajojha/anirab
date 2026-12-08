// Run with `npm test` (Node's built-in test runner strips the types).
import assert from "node:assert/strict";
import { test } from "node:test";
import { escapeHtml } from "../src/html.ts";
import { handleIndia } from "../src/india.ts";
import { stationPage, trainPage } from "../src/pages-india.ts";
import { FALLBACK_SHELL, fillShell } from "../src/shell.ts";
import {
  buildIndex,
  findBetween,
  parseCode,
  parseNumber,
  parseQuery,
  searchIndex,
  sortStationTrains,
  type Station,
  type StationTrain,
} from "../src/timetable.ts";
import { buildStatements, insertStatements, normalize } from "../scripts/timetable/lib.mjs";

test("escapeHtml escapes markup, quotes and null", () => {
  assert.equal(escapeHtml(`<img src=x onerror="a('b')">&\``), "&lt;img src=x onerror=&quot;a(&#39;b&#39;)&quot;&gt;&amp;&#96;");
  assert.equal(escapeHtml(null), "");
  assert.equal(escapeHtml(12951), "12951");
});

test("input validation is strict", () => {
  assert.equal(parseCode("ndls"), "NDLS");
  assert.equal(parseCode("XX-BECE"), "XX-BECE");
  for (const bad of ["", "TOOLONGX", "ND LS", "ND'LS", "A;B", "../x", null, undefined]) assert.equal(parseCode(bad as string), null, String(bad));
  assert.equal(parseNumber("12951"), "12951");
  assert.equal(parseNumber("11039-Slip"), "11039-Slip");
  for (const bad of ["1295", "129511", "abcde", "12951; DROP", "12951-", null]) assert.equal(parseNumber(bad as string), null, String(bad));
  assert.equal(parseQuery("  rajdhani \n express "), "rajdhani express");
  assert.equal(parseQuery(""), null);
  assert.equal(parseQuery("x".repeat(41)), null);
});

// number, name, stopIndex, arrives, departs, day
const AT_A: StationTrain[] = [
  ["10001", "Early", 0, null, "06:00", 1],
  ["10002", "Reverse", 3, "09:00", "09:05", 1],
  ["10003", "Overnight", 1, "22:00", "22:10", 1],
  ["10004", "Other line", 0, null, "05:00", 1],
];
const AT_B: StationTrain[] = [
  ["10001", "Early", 4, "08:30", "08:35", 1],
  ["10002", "Reverse", 1, "07:00", "07:05", 1],
  ["10003", "Overnight", 5, "01:15", "01:20", 2],
];

test("findBetween keeps only trains that reach B after A, with run time and stops between", () => {
  const rows = findBetween(AT_A, AT_B);
  assert.deepEqual(rows.map((r) => r.number), ["10001", "10003"]);
  assert.equal(rows[0]!.duration_min, 150);
  assert.equal(rows[0]!.stops_between, 3);
  assert.equal(rows[1]!.duration_min, 3 * 60 + 5); // crosses midnight: day 1 22:10 -> day 2 01:15
  assert.deepEqual(findBetween(AT_B, AT_A).map((r) => r.number), ["10002"]); // only the train that runs B -> A
});

test("sortStationTrains orders by departure, number or name and does not mutate", () => {
  const input = [...AT_A];
  assert.deepEqual(sortStationTrains(input, "dep").map((t) => t[0]), ["10004", "10001", "10002", "10003"]);
  assert.deepEqual(sortStationTrains(input, "name").map((t) => t[1]), ["Early", "Other line", "Overnight", "Reverse"]);
  assert.deepEqual(input, AT_A);
});

test("searchIndex matches number prefix, name substring and station code or name", () => {
  const idx = buildIndex([
    { kind: "trains", body: "12951|Mumbai Rajdhani|BCT|NDLS\n12952|New Delhi Rajdhani|NDLS|BCT\n22222|Other|A|B" },
    { kind: "stations", body: "NDLS|NEW DELHI|Delhi|230\nBCT|Mumbai Central|Maharashtra|90\nDAZ|DELHI AZADPUR|Delhi|4\nDLI|DELHI|Delhi|60" },
  ]);
  assert.deepEqual(searchIndex(idx, "1295").trains.map((t) => t.number), ["12951", "12952"]);
  assert.deepEqual(searchIndex(idx, "rajdhani").trains.map((t) => t.number), ["12951", "12952"]);
  assert.deepEqual(searchIndex(idx, "ndls").stations.map((s) => s.code), ["NDLS"]);
  assert.deepEqual(searchIndex(idx, "central").stations.map((s) => s.code), ["BCT"]);
  // exact name first, then prefix by train count, then other substrings
  assert.deepEqual(searchIndex(idx, "delhi").stations.map((s) => s.code), ["DLI", "DAZ", "NDLS"]);
  assert.equal(searchIndex(idx, "rajdhani", 1).trains.length, 1);
});

const STATION: Station = { code: "X1", name: "<b>Evil</b> & Co", state: null, zone: null, lat: 1.5, lon: 2.5 };
const TRAIN = {
  number: "12951", name: `<script>alert(1)</script>`, type: "Raj", zone: "WR", from_code: "X1", to_code: "X1",
  departs: "16:40", arrives: "08:30", duration_min: 950, distance_km: 1384, classes: ["1A", `"><x>`], return_number: "12952", stop_count: 1,
};

test("pages escape dynamic text and use no inline script or style", () => {
  const pages = [
    trainPage(TRAIN, [{ c: "X1", a: null, d: "16:40", day: 1 }], new Map([["X1", STATION]])),
    stationPage(STATION, [["12951", "<script>x</script>", 0, null, "16:40", 1]], "dep"),
  ];
  for (const p of pages) {
    const html = p.body;
    assert.ok(!html.includes("<script"), "raw script tag");
    assert.ok(!html.includes("<b>Evil"), "raw station markup");
    assert.ok(!/\sstyle=/.test(html), "inline style");
    assert.ok(!/\son[a-z]+=/i.test(html.replace(/&quot;/g, "")), "event handler attribute");
    assert.ok(html.includes("2016 snapshot"), "dataset label");
    assert.ok(!fillShell(FALLBACK_SHELL, p.title, p.body).includes("<title><script"), "raw title markup");
    assert.ok(html.includes('role="region" tabindex="0"'), "scroll region");
  }
});

test("fillShell substitutes the title (escaped, `$` literal) and the content once", () => {
  const out = fillShell(FALLBACK_SHELL, "A & $& B", "<p>hi</p>");
  assert.ok(out.includes("<title>A &amp; $&amp; B |"));
  assert.ok(out.includes('<main id="main" class="site-container flex-1 py-6"><p>hi</p></main>'));
  assert.ok(!out.includes("{{TITLE}}") && !out.includes("<!--PAGE-CONTENT-->"));
});

// --- routes, with a fake D1 -------------------------------------------------

type Row = Record<string, unknown>;
function fakeDb(rowsFor: (sql: string, args: unknown[]) => Row[]): D1Database {
  const stmt = (sql: string, args: unknown[] = []) => ({
    bind: (...a: unknown[]) => stmt(sql, a),
    first: async () => rowsFor(sql, args)[0] ?? null,
    all: async () => ({ results: rowsFor(sql, args) }),
  });
  return {
    prepare: (sql: string) => stmt(sql),
    batch: async (list: { all: () => Promise<{ results: Row[] }> }[]) => Promise.all(list.map((s) => s.all())),
  } as unknown as D1Database;
}
const assets = { fetch: async () => new Response("not found", { status: 404 }) } as unknown as Fetcher;
const ctx = { waitUntil() {} } as unknown as ExecutionContext;
const call = (db: D1Database, path: string, init?: RequestInit) =>
  handleIndia(new Request(`https://anirab.com${path}`, init), { ASSETS: assets, TIMETABLE: db }, ctx);

test("/in/train?number= redirects to /in/train/{number}", async () => {
  const res = await call(fakeDb(() => []), "/in/train?number=12951");
  assert.equal(res.status, 302);
  assert.equal(res.headers.get("Location"), "/in/train/12951");
});

test("API validates input before touching D1", async () => {
  const db = fakeDb(() => {
    throw new Error("D1 must not be queried");
  });
  for (const path of ["/api/v1/countries/in/trains/abc", "/api/v1/countries/in/stations/a'b", "/api/v1/countries/in/between?from=NDLS", "/api/v1/countries/in/search?q="]) {
    const res = await call(db, path);
    assert.equal(res.status, 400, path);
    assert.equal(res.headers.get("Access-Control-Allow-Origin"), "*");
    assert.equal(((await res.json()) as { error: string }).error.startsWith("invalid"), true);
  }
});

test("API returns 404 JSON for unknown train and 200 with headers for a known one", async () => {
  const miss = await call(fakeDb(() => []), "/api/v1/countries/in/trains/99999");
  assert.equal(miss.status, 404);
  assert.equal(((await miss.json()) as { error: string }).error, "not_found");

  const db = fakeDb((sql) =>
    sql.includes("FROM tt_trains")
      ? [{ ...TRAIN, classes: '["1A"]', stops: '[{"c":"X1","a":null,"d":"16:40","day":1}]' }]
      : [{ code: "X1", name: "Evil", state: null, zone: null, lat: 1.5, lon: 2.5 }],
  );
  const res = await call(db, "/api/v1/countries/in/trains/12951");
  assert.equal(res.status, 200);
  assert.equal(res.headers.get("Cache-Control"), "public, max-age=3600");
  assert.equal(res.headers.get("Access-Control-Allow-Origin"), "*");
  assert.ok(res.headers.get("Content-Security-Policy"));
  const body = (await res.json()) as { source: { snapshot: string }; stops: { station: { name: string } }[] };
  assert.equal(body.source.snapshot, "2016");
  assert.equal(body.stops[0]!.station.name, "Evil");
});

test("HTML pages carry security headers and a 404 for unknown trains", async () => {
  const res = await call(fakeDb(() => []), "/in/train/99999");
  assert.equal(res.status, 404);
  assert.match(res.headers.get("Content-Type")!, /^text\/html; charset=utf-8/);
  assert.ok(res.headers.get("X-Content-Type-Options"));
  const home = await call(fakeDb(() => []), "/in");
  assert.equal(home.status, 200);
  assert.ok((await home.text()).includes("2016 snapshot"));
});

// --- importer ----------------------------------------------------------------

test("importer: unknown station codes are kept, bad days counted, statements stay under 100 KB", () => {
  const n = normalize({
    source: { id: "s", country: "xx", name: "n", url: "u", license: "CC0", snapshot_date: "2016" },
    stations: [{ code: "AAA", name: "O'Brien", state: null, zone: null, lat: null, lon: null }],
    trains: [
      {
        number: "00001", name: "T", type: null, zone: null, from_code: "AAA", to_code: "ZZZ", departs: "10:00", arrives: "11:00",
        duration_min: 60, distance_km: 1, classes: [], return_number: null,
        stops: [
          { code: "AAA", name: "O'Brien", arr: null, dep: "10:00", day: 1 },
          { code: "ZZZ", name: "Zed Town", arr: "25:99", dep: null, day: 0 },
        ],
      },
    ],
  });
  assert.equal(n.report.unknown_stations, 1);
  assert.equal(n.report.bad_time_cleared, 1);
  assert.equal(n.report.null_day_stops, 1);
  assert.equal(n.stations.find((s: { code: string }) => s.code === "ZZZ")!.name, "Zed Town");
  const stmts = buildStatements(n, "2026-01-01T00:00:00Z");
  assert.ok(stmts.every((s: string) => Buffer.byteLength(s) < 100_000));
  assert.ok(stmts.some((s: string) => s.includes("'O''Brien'")));

  const many = insertStatements("t", ["a"], Array.from({ length: 5000 }, (_, i) => ["x".repeat(100) + i]));
  assert.ok(many.length > 1 && many.every((s: string) => Buffer.byteLength(s) < 90_000));
});
