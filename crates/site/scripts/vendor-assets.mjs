// Copies self-hosted static assets from npm packages into assets/:
//   - world-atlas v2 TopoJSON: assets/geo/countries-110m.json, countries-50m.json
//   - flag-icons 4x3 SVGs for catalog countries only: assets/flags/{code}.svg
// The copied files are committed; rerun after adding a country to the catalog.
import { copyFileSync, mkdirSync, readFileSync, readdirSync, rmSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const here = dirname(fileURLToPath(import.meta.url));
const site = join(here, "..");
const modules = join(site, "node_modules");
const assets = join(site, "assets");

const geoDir = join(assets, "geo");
mkdirSync(geoDir, { recursive: true });
for (const file of ["countries-110m.json", "countries-50m.json"]) {
  copyFileSync(join(modules, "world-atlas", file), join(geoDir, file));
}

const countries = JSON.parse(readFileSync(join(site, "../../data/catalog/countries.json"), "utf8"));
const flagsDir = join(assets, "flags");
rmSync(flagsDir, { recursive: true, force: true });
mkdirSync(flagsDir, { recursive: true });
const available = new Set(readdirSync(join(modules, "flag-icons", "flags", "4x3")));
for (const { code } of countries) {
  const file = `${code.toLowerCase()}.svg`;
  if (!available.has(file)) throw new Error(`flag-icons has no flag for ${code}`);
  copyFileSync(join(modules, "flag-icons", "flags", "4x3", file), join(flagsDir, file));
}

console.log(`vendored 2 TopoJSON files and ${countries.length} flags`);
