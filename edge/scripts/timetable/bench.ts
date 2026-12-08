// CPU benchmark for the timetable routes against a local SQLite copy of the
// D1 data (Node 24: `node scripts/timetable/bench.ts <file.sqlite>`). Measures
// handler time with a fake D1 backed by node:sqlite, so it covers JSON.parse,
// rendering and escaping but not D1 network time (which is not Worker CPU).
import { DatabaseSync } from "node:sqlite";
import { handleIndia } from "../../src/india.ts";

const file = process.argv[2];
if (!file) throw new Error("usage: bench.ts <sqlite file>");
const sqlite = new DatabaseSync(file, { readOnly: true });
const run = (sql: string, args: unknown[]) => sqlite.prepare(sql).all(...(args as never[])) as Record<string, unknown>[];
const stmt = (sql: string, args: unknown[] = []) => ({
  bind: (...a: unknown[]) => stmt(sql, a),
  first: async () => run(sql, args)[0] ?? null,
  all: async () => ({ results: run(sql, args) }),
});
const db = {
  prepare: (sql: string) => stmt(sql),
  batch: async (list: { all: () => Promise<unknown> }[]) => Promise.all(list.map((s) => s.all())),
} as unknown as D1Database;
const assets = { fetch: async () => new Response("", { status: 404 }) } as unknown as Fetcher;
const ctx = { waitUntil() {} } as unknown as ExecutionContext;
const hit = async (path: string) => {
  const res = await handleIndia(new Request(`https://anirab.com${path}`), { ASSETS: assets, TIMETABLE: db }, ctx);
  return (await res.text()).length;
};

const longest = run("SELECT number FROM tt_trains ORDER BY stop_count DESC LIMIT 1", [])[0]!.number as string;
const biggest = run("SELECT code FROM tt_station_trains ORDER BY length(trains) DESC LIMIT 1", [])[0]!.code as string;
const cases: [string, string][] = [
  ["home (type grid)", "/in"],
  ["types index page", "/in/types"],
  ["types index API", "/api/v1/countries/in/types"],
  ["type pass p1 page", "/in/type/pass"],
  ["type pass p25 by distance page", "/in/type/pass?page=25&sort=distance"],
  ["type exp by name page", "/in/type/exp?sort=name"],
  ["type raj page", "/in/type/raj"],
  ["type pass p1 API", "/api/v1/countries/in/types/pass"],
  [`train 12951 (202 stops) page`, "/in/train/12951"],
  [`longest train ${longest} page`, `/in/train/${longest}`],
  [`longest train ${longest} API`, `/api/v1/countries/in/trains/${longest}`],
  [`biggest station ${biggest} page`, `/in/station/${biggest}`],
  [`biggest station ${biggest} API`, `/api/v1/countries/in/stations/${biggest}`],
  ["between NDLS-BCT page", "/in/between?from=NDLS&to=BCT"],
  ["between NDLS-HWH API", "/api/v1/countries/in/between?from=NDLS&to=HWH"],
  ["search 'express' (cold index)", "/api/v1/countries/in/search?q=express"],
  ["search 'kolkata' (warm index)", "/api/v1/countries/in/search?q=kolkata"],
];
console.log("route".padEnd(44), "first ms".padStart(9), "median ms".padStart(10), "bytes".padStart(8));
for (const [label, path] of cases) {
  let t = performance.now();
  const bytes = await hit(path);
  const first = performance.now() - t;
  const times: number[] = [];
  for (let i = 0; i < 20; i++) {
    t = performance.now();
    await hit(path);
    times.push(performance.now() - t);
  }
  times.sort((a, b) => a - b);
  console.log(label.padEnd(44), first.toFixed(2).padStart(9), times[10]!.toFixed(2).padStart(10), String(bytes).padStart(8));
}
