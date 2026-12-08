// Run with `npm test`. Train types: label map, code validation, pagination, sort whitelist, brand detection.
import assert from "node:assert/strict";
import { test } from "node:test";
import { SLUG_LABEL, TYPE_ABOUT, aboutForType, brandSlug } from "../src/brands.ts";
import { handleIndia } from "../src/india.ts";
import { PAGE_SIZE, TYPES, TYPE_SORTS, paginate, parsePage, parseTypeSlug, parseTypeSort, typeForDb } from "../src/types.ts";

test("type label map covers every source code once", () => {
  const codes = ["Pass", "Exp", "SF", "MEMU", "Hyd", "GR", "Raj", "Drnt", "SKr", "JShtb", "Shtb", "Mail", "", "Toy", "Del", "DEMU", "Klkt"];
  assert.deepEqual([...TYPES.map((t) => t.db)].sort(), [...codes].sort());
  assert.equal(new Set(TYPES.map((t) => t.slug)).size, TYPES.length);
  const label = (c: string) => typeForDb(c)!.label;
  assert.equal(label("Pass"), "Passenger");
  assert.equal(label("MEMU"), "MEMU (mainline EMU)");
  assert.equal(label("Hyd"), "Hyderabad MMTS suburban");
  assert.equal(label("GR"), "Garib Rath");
  assert.equal(label("SKr"), "Sampark Kranti");
  assert.equal(label("JShtb"), "Jan Shatabdi");
  assert.equal(label("Toy"), "Toy train (hill railway)");
  assert.equal(label("Del"), "Delhi suburban");
  assert.equal(label("Klkt"), "Kolkata suburban");
  assert.equal(label(""), "Other");
  assert.equal(typeForDb(null)!.slug, "other");
  assert.equal(typeForDb("Nope"), null);
  assert.ok(TYPES.every((t) => t.description.length > 10 && !/[<>]/.test(t.description)));
});

test("type code validation is case-insensitive and rejects unknown codes", () => {
  assert.equal(parseTypeSlug("raj")!.db, "Raj");
  assert.equal(parseTypeSlug("RAJ")!.db, "Raj");
  assert.equal(parseTypeSlug("JShtb")!.db, "JShtb");
  assert.equal(parseTypeSlug("other")!.db, "");
  for (const bad of ["", "xyz", "other ", "ra j", "__proto__", "constructor", "raj'--", null, undefined]) {
    if (bad === "other ") assert.equal(parseTypeSlug(bad)!.db, ""); // trimmed
    else assert.equal(parseTypeSlug(bad as string), null, String(bad));
  }
});

test("pagination math", () => {
  assert.equal(PAGE_SIZE, 100);
  assert.deepEqual(paginate(2459, 25), { page: 25, pages: 25, offset: 2400, limit: 100, total: 2459 });
  assert.equal(paginate(2459, 26).page, 25); // past the end clamps to the last page
  assert.equal(paginate(2400, 24).pages, 24);
  assert.equal(paginate(2401, 1).pages, 25);
  assert.deepEqual(paginate(0, 3), { page: 1, pages: 1, offset: 0, limit: 100, total: 0 });
  assert.equal(parsePage(null), 1);
  assert.equal(parsePage("7"), 7);
  for (const bad of ["0", "-1", "1.5", "abc", "99999999", "1e3", " 2", "0x10"]) assert.equal(parsePage(bad), 1, bad);
});

test("sort is a whitelist; ORDER BY text never comes from input", () => {
  assert.deepEqual(Object.keys(TYPE_SORTS), ["number", "name", "departs", "distance"]);
  for (const k of Object.keys(TYPE_SORTS)) assert.equal(parseTypeSort(k), k);
  for (const bad of ["", "stops", "NAME", "number; DROP TABLE tt_trains", "toString", "__proto__", "constructor", null, undefined]) {
    assert.equal(parseTypeSort(bad as string), "number", String(bad));
  }
  assert.ok(Object.values(TYPE_SORTS).every((s) => /^[a-z_ ,A-Z]+$/.test(s.order)));
});

test("brand names map to catalog slugs", () => {
  const cases: [string, string | null][] = [
    ["Howrah-Patna Jan Shatabdi", "jan-shatabdi"],
    ["HabibGanj Bhopal-Jabalpur JanShatabdi", "jan-shatabdi"],
    ["New Delhi-Bhopal Shatabdi Express", "shatabdi-express"],
    ["August Kranti Rajdhani Express", "rajdhani-express"],
    ["Sealdah Duronto", "duronto-express"],
    ["SECUNDERABAD - YESVANTPUR Garib Rath Exp", "garib-rath"],
    ["Garibrath Express", "garib-rath"],
    ["Humsafar Express", "humsafar-express"],
    ["Tejas Express", "tejas-express"],
    ["Rajasthan Sampark Kranti Express", "sampark-kranti-express"],
    ["JABALPUR - DELHI H NIZAMUDDIN S Kranti Exp", "sampark-kranti-express"],
    ["Vande Bharat Express", "vande-bharat"],
    ["Gatimaan Express", "gatimaan-express"],
    ["Garib Nawaz Express", null],
    ["Sapt Kranti SF Express", null],
    ["Sampoorna Kranti Express", null],
    ["Tejaswini Express", null],
    ["Mumbai CST-Chennai Mail", null],
  ];
  for (const [name, slug] of cases) assert.equal(brandSlug(name), slug, name);
  assert.equal(brandSlug(null), null);
});

test("type to catalog mapping uses published slug shapes", () => {
  assert.deepEqual(aboutForType("raj"), ["rajdhani-express"]);
  assert.equal(aboutForType("toy").length, 4);
  assert.deepEqual(aboutForType("pass"), []);
  for (const slug of Object.values(TYPE_ABOUT).flat()) assert.match(slug, /^[a-z0-9-]+$/);
  for (const slug of TYPE_ABOUT.toy!) assert.ok(SLUG_LABEL[slug], slug); // several links need a name each
});

// --- routes with a fake D1 ------------------------------------------------------
type Row = Record<string, unknown>;
const queries: { sql: string; args: unknown[] }[] = [];
function fakeDb(): D1Database {
  const rowsFor = (sql: string, args: unknown[]): Row[] => {
    queries.push({ sql, args });
    if (sql.includes("FROM tt_types")) return [{ type: "Raj", trains: 2 }, { type: "", trains: 1 }];
    if (sql.includes("FROM tt_trains")) {
      return [
        { number: "12301", name: `Howrah <b>"Rajdhani"</b>`, from_code: "HWH", to_code: "NDLS", departs: "16:55", arrives: "10:05", distance_km: 1450, stop_count: 7 },
        { number: "12302", name: "x", from_code: null, to_code: "NDLS", departs: null, arrives: null, distance_km: null, stop_count: 2 },
      ];
    }
    if (sql.includes("FROM tt_stations")) return [{ code: "HWH", name: "Howrah <Jn>" }, { code: "NDLS", name: "New Delhi" }];
    return [];
  };
  const stmt = (sql: string, args: unknown[] = []) => ({
    bind: (...a: unknown[]) => stmt(sql, a),
    first: async () => rowsFor(sql, args)[0] ?? null,
    all: async () => ({ results: rowsFor(sql, args) }),
  });
  return { prepare: (sql: string) => stmt(sql), batch: async () => [] } as unknown as D1Database;
}
const assets = { fetch: async () => new Response("", { status: 404 }) } as unknown as Fetcher;
const ctx = { waitUntil() {} } as unknown as ExecutionContext;
const get = (path: string) => handleIndia(new Request(`https://anirab.com${path}`), { ASSETS: assets, TIMETABLE: fakeDb() }, ctx);

test("/in/type/{code}: escapes, labels the data, links, queries summary columns only", async () => {
  queries.length = 0;
  const res = await get("/in/type/RAJ?sort=name");
  assert.equal(res.status, 200);
  const html = await res.text();
  assert.ok(html.includes("2016 snapshot, not current"));
  assert.ok(html.includes("Howrah &lt;b&gt;&quot;Rajdhani&quot;&lt;/b&gt;") && !html.includes("<b>"));
  assert.ok(html.includes("Howrah &lt;Jn&gt;"));
  assert.ok(html.includes('href="/in/train/12301"') && html.includes('href="/in/station/HWH"'));
  assert.ok(html.includes('href="/train/rajdhani-express"') && html.includes("About this service, photos and videos →"));
  assert.ok(html.includes("tt-table-wrap") && html.includes('aria-label="Pagination"'));
  assert.ok(!/<script|\sstyle=|\son[a-z]+=/i.test(html.replace(/<head>[\s\S]*<\/head>/, "")));
  const q = queries.find((x) => x.sql.includes("FROM tt_trains"))!;
  assert.ok(!/stops/i.test(q.sql.replace("stop_count", "")) && q.sql.includes("ORDER BY name COLLATE NOCASE, number LIMIT ?3 OFFSET ?4"));
  assert.deepEqual(q.args, ["in", "Raj", 100, 0]);
  assert.equal(queries.filter((x) => x.sql.includes("FROM tt_stations")).length, 1); // one batched lookup
});

test("unknown type is 404 without touching D1; JSON endpoints carry the label", async () => {
  queries.length = 0;
  assert.equal((await get("/in/type/xyz")).status, 404);
  assert.equal((await get("/api/v1/countries/in/types/xyz")).status, 404);
  assert.equal(queries.length, 0);
  const list = (await (await get("/api/v1/countries/in/types")).json()) as { source: { note: string }; types: { code: string; trains: number }[] };
  assert.match(list.source.note, /2016 snapshot, not current/);
  assert.equal(list.types.length, 17);
  assert.equal(list.types[0]!.code, "raj");
  const one = (await (await get("/api/v1/countries/in/types/raj?page=9")).json()) as { source: unknown; page: number; pages: number; trains: { from: { name: string } }[] };
  assert.ok(one.source);
  assert.equal(one.page, 1);
  assert.equal(one.trains[0]!.from.name, "Howrah <Jn>"); // JSON is data, not markup
  const types = await (await get("/in/types")).text();
  assert.ok(types.includes('href="/in/type/raj"') && types.includes("2016 snapshot, not current") && types.includes("Hyderabad MMTS suburban"));
});

test("train page: type badge links to the type page, premium names link to the catalog", async () => {
  const { trainPage } = await import("../src/pages-india.ts");
  const train = { number: "12301", name: "Howrah-New Delhi Rajdhani Express", type: "Raj", zone: null, from_code: null, to_code: null, departs: null, arrives: null, duration_min: null, distance_km: null, classes: [], return_number: null, stop_count: 0 };
  const html = trainPage(train, [], new Map()).body;
  assert.ok(html.includes('<a class="tt-badge tt-link" href="/in/type/raj">Raj</a>'));
  assert.ok(html.includes('href="/train/rajdhani-express"'));
  const plain = trainPage({ ...train, name: "Ordinary", type: "Pass" }, [], new Map()).body;
  assert.ok(plain.includes('href="/in/type/pass"') && !plain.includes('href="/train/'));
});
