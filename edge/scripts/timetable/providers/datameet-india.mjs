// Provider: datameet Indian Railways data (CC0, 2016 snapshot).
// https://github.com/datameet/railways
//
// A provider is `{ id, country, fetch() }`. fetch() resolves to the
// normalized shape consumed by import.mjs:
//   source:   { id, country, name, url, license, snapshot_date }
//   stations: [{ code, name, state, zone, lat, lon }]
//   trains:   [{ number, name, type, zone, from_code, to_code, departs, arrives,
//                duration_min, distance_km, classes[], return_number,
//                stops: [{ code, name, arr, dep, day }] }]   // in running order
// Times are "HH:MM" or null; day is an integer >= 1 or null.
import { existsSync, readFileSync } from "node:fs";
import { mkdir, writeFile } from "node:fs/promises";
import { join } from "node:path";

const BASE = "https://raw.githubusercontent.com/datameet/railways/master";
const FILES = ["trains", "stations", "schedules"];
const DIR = process.env.DATAMET_DIR ?? "/tmp/datameet";

async function load(name) {
  const path = join(DIR, `${name}.json`);
  if (!existsSync(path)) {
    await mkdir(DIR, { recursive: true });
    const res = await fetch(`${BASE}/${name}.json`);
    if (!res.ok) throw new Error(`download ${name}.json: HTTP ${res.status}`);
    await writeFile(path, Buffer.from(await res.arrayBuffer()));
  }
  return JSON.parse(readFileSync(path, "utf8"));
}

const time = (v) => (typeof v === "string" && /^\d{2}:\d{2}/.test(v) ? v.slice(0, 5) : null);
const CLASS_FLAGS = [["first_ac", "1A"], ["second_ac", "2A"], ["third_ac", "3A"], ["sleeper", "SL"], ["chair_car", "CC"], ["first_class", "FC"]];

export default {
  id: "datameet-india",
  country: "in",
  async fetch() {
    const [trains, stations, schedules] = await Promise.all(FILES.map(load));
    const byTrain = new Map();
    for (const r of schedules) {
      if (!byTrain.has(r.train_number)) byTrain.set(r.train_number, []);
      byTrain.get(r.train_number).push(r);
    }
    return {
      source: {
        id: "datameet-in-2016",
        country: "in",
        name: "datameet Indian Railways (2016 snapshot, not current)",
        url: "https://github.com/datameet/railways",
        license: "CC0-1.0",
        snapshot_date: "2016",
      },
      stations: stations.features.map((f) => ({
        code: f.properties.code,
        name: f.properties.name,
        state: f.properties.state ?? null,
        zone: f.properties.zone ?? null,
        lon: f.geometry?.coordinates?.[0] ?? null,
        lat: f.geometry?.coordinates?.[1] ?? null,
      })),
      trains: trains.features.map(({ properties: p }) => ({
        number: p.number,
        name: p.name,
        type: p.type ?? null,
        zone: p.zone ?? null,
        from_code: p.from_station_code ?? null,
        to_code: p.to_station_code ?? null,
        departs: time(p.departure),
        arrives: time(p.arrival),
        duration_min: Number.isFinite(p.duration_h) ? p.duration_h * 60 + (p.duration_m ?? 0) : null,
        distance_km: Number.isFinite(p.distance) ? p.distance : null,
        classes: CLASS_FLAGS.filter(([k]) => p[k]).map(([, c]) => c),
        return_number: p.return_train || null,
        // Schedule rows are in id order within a train; file order is not.
        stops: (byTrain.get(p.number) ?? [])
          .sort((a, b) => a.id - b.id)
          .map((r) => ({ code: r.station_code, name: r.station_name, arr: time(r.arrival), dep: time(r.departure), day: r.day ?? null })),
      })),
    };
  },
};
