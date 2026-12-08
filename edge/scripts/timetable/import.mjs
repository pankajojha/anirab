#!/usr/bin/env node
// Usage (from edge/): node scripts/timetable/import.mjs <provider-id> [--db <uuid>] [--local] [--dry-run] [--init]
//   <provider-id>  file name in providers/ without .mjs (e.g. datameet-india)
//   --init         also run schema.sql first
//   --dry-run      only write out/<id>.sql and print counts
//   --local        load into the local D1 simulation used by `cf dev`
// Uses `cf d1 query --batch`, so each HTTP request carries many statements
// instead of one request per row.
import { execFileSync } from "node:child_process";
import { mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { buildStatements, normalize, rowCounts } from "./lib.mjs";

const here = dirname(fileURLToPath(import.meta.url));
const DEFAULT_DB = "a19e3add-2dff-4b94-8b71-b3d2f856ef23"; // train-atlas-timetable
const REQUEST_BYTES = 600_000; // SQL bytes per `cf d1 query` call

const args = process.argv.slice(2);
const flag = (n) => args.includes(n);
const opt = (n, d) => (args.includes(n) ? args[args.indexOf(n) + 1] : d);
const providerId = args.find((a, i) => !a.startsWith("-") && args[i - 1] !== "--db");
if (!providerId) {
  console.error("usage: import.mjs <provider-id> [--db uuid] [--local] [--dry-run] [--init]");
  process.exit(2);
}
const db = opt("--db", DEFAULT_DB);
const cf = (extra) =>
  execFileSync("npx", ["cf", "d1", "query", db, ...(flag("--local") ? ["--local"] : []), ...extra], {
    cwd: join(here, "../.."),
    encoding: "utf8",
    maxBuffer: 64 << 20,
  });

const provider = (await import(`./providers/${providerId}.mjs`)).default;
console.log(`provider ${provider.id} (country ${provider.country})`);
const n = normalize(await provider.fetch());
console.log("source:", n.source.name, "|", n.source.license, "| snapshot", n.source.snapshot_date);
console.log("validation report:", JSON.stringify(n.report));
console.log("rows:", JSON.stringify(rowCounts(n)));

const stmts = buildStatements(n, new Date().toISOString());
const outDir = join(here, "out");
mkdirSync(outDir, { recursive: true });
writeFileSync(join(outDir, `${provider.id}.sql`), `${stmts.join(";\n")};\n`);
console.log(`${stmts.length} statements, max ${Math.max(...stmts.map((s) => Buffer.byteLength(s)))} bytes -> out/${provider.id}.sql`);
if (flag("--dry-run")) process.exit(0);

if (flag("--init")) {
  const schema = readFileSync(join(here, "schema.sql"), "utf8");
  const batch = schema
    .split(";")
    .map((s) => s.replace(/^\s*--.*$/gm, "").trim())
    .filter(Boolean)
    .map((sql) => ({ sql }));
  writeFileSync(join(outDir, "schema.batch.json"), JSON.stringify(batch));
  cf(["--batch", `@${join(outDir, "schema.batch.json")}`]);
  console.log(`schema applied (${batch.length} statements)`);
}

let batch = [];
let bytes = 0;
let requests = 0;
let rowsWritten = 0;
const flush = () => {
  if (!batch.length) return;
  const file = join(outDir, "batch.json");
  writeFileSync(file, JSON.stringify(batch));
  const out = cf(["--batch", `@${file}`]);
  requests++;
  // Sum D1's own rows_written counters (what the free-plan limit counts).
  for (const m of out.matchAll(/"rows_written":\s*(\d+)/g)) rowsWritten += Number(m[1]);
  process.stdout.write(`\r${requests} requests, ${rowsWritten} rows written`);
  batch = [];
  bytes = 0;
};
for (const sql of stmts) {
  const b = Buffer.byteLength(sql);
  if (bytes + b > REQUEST_BYTES) flush();
  batch.push({ sql });
  bytes += b;
}
flush();
console.log(`\nloaded ${stmts.length} statements in ${requests} requests into ${db}; D1 reported ${rowsWritten} rows written`);
