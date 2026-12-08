-- Timetable store (D1 database `train-atlas-timetable`). One row per train,
-- station and station index, keyed by country. WITHOUT ROWID keeps each
-- row to a single written row (no separate primary-key index).
CREATE TABLE IF NOT EXISTS tt_sources (
  id TEXT PRIMARY KEY, country TEXT NOT NULL, name TEXT NOT NULL, url TEXT NOT NULL,
  license TEXT NOT NULL, snapshot_date TEXT NOT NULL, imported_at TEXT NOT NULL
) WITHOUT ROWID;
CREATE TABLE IF NOT EXISTS tt_stations (
  country TEXT NOT NULL, code TEXT NOT NULL, name TEXT NOT NULL, state TEXT, zone TEXT,
  lat REAL, lon REAL, source_id TEXT NOT NULL, PRIMARY KEY (country, code)
) WITHOUT ROWID;
-- stops: JSON [{"c":code,"a":"HH:MM"|null,"d":"HH:MM"|null,"day":n|null}] in running order.
CREATE TABLE IF NOT EXISTS tt_trains (
  country TEXT NOT NULL, number TEXT NOT NULL, name TEXT NOT NULL, type TEXT, zone TEXT,
  from_code TEXT, to_code TEXT, departs TEXT, arrives TEXT, duration_min INTEGER,
  distance_km INTEGER, classes TEXT NOT NULL DEFAULT '[]', return_number TEXT,
  stop_count INTEGER NOT NULL, stops TEXT NOT NULL, source_id TEXT NOT NULL,
  PRIMARY KEY (country, number)
) WITHOUT ROWID;
-- trains: JSON [[number,name,stopIndex,"arr"|null,"dep"|null,day|null], ...]
-- Type pages (/in/type/{code}) read only summary columns. This covering index
-- (country, type, then every column the list shows) answers a page, any sort
-- and the OFFSET from the index alone, never touching the `stops` blobs
-- (without it each uncached page scans all 5,208 train rows). Cost: one index
-- row per train, about 5,208 rows written once, and again on each re-import.
CREATE INDEX IF NOT EXISTS tt_trains_type ON tt_trains
  (country, type, number, name, from_code, to_code, departs, arrives, distance_km, stop_count);
-- Train count per type, so /in and /in/types read 17 rows instead of 5,208
-- index rows. Rebuilt by the importer (see lib.mjs `typeSummaryStatements`).
CREATE TABLE IF NOT EXISTS tt_types (
  country TEXT NOT NULL, type TEXT NOT NULL, trains INTEGER NOT NULL, PRIMARY KEY (country, type)
) WITHOUT ROWID;
CREATE TABLE IF NOT EXISTS tt_station_trains (
  country TEXT NOT NULL, code TEXT NOT NULL, trains TEXT NOT NULL, source_id TEXT NOT NULL,
  PRIMARY KEY (country, code)
) WITHOUT ROWID;
-- Search index: per country, kind 'trains' or 'stations', a few ~60 KB chunks
-- of text with one entry per line ("number|name|from|to", "code|name|state"),
-- so a name search reads a handful of rows instead of scanning ~14k.
CREATE TABLE IF NOT EXISTS tt_index (
  country TEXT NOT NULL, kind TEXT NOT NULL, chunk INTEGER NOT NULL, body TEXT NOT NULL,
  source_id TEXT NOT NULL, PRIMARY KEY (country, kind, chunk)
) WITHOUT ROWID;
-- Future work (availability notifications). Created empty, nothing writes it yet.
CREATE TABLE IF NOT EXISTS tt_alerts (
  id INTEGER PRIMARY KEY AUTOINCREMENT, country TEXT NOT NULL, train_number TEXT NOT NULL,
  station_from TEXT NOT NULL, station_to TEXT NOT NULL, travel_date TEXT NOT NULL,
  class TEXT, email_hash TEXT NOT NULL, created_at TEXT NOT NULL
);
