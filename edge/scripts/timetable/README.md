# Timetable importer

Loads train timetables into the D1 database `train-atlas-timetable`
(id `a19e3add-2dff-4b94-8b71-b3d2f856ef23`, binding `TIMETABLE`). Today that is
India only, from the datameet 2016 snapshot (CC0,
https://github.com/datameet/railways). **The data is not current.** Every page
and API response says so, and a current source should replace it.

## Re-import India

Run from `edge/`, signed in with `npx cf auth` (account d97e9af2…).

```bash
node scripts/timetable/import.mjs datameet-india            # load into the remote D1
node scripts/timetable/import.mjs datameet-india --init     # also create tables (first run only)
node scripts/timetable/import.mjs datameet-india --dry-run  # write out/datameet-india.sql, load nothing
```

- The provider reads `/tmp/datameet/{trains,stations,schedules}.json`
  (override with `DATAMET_DIR`) and downloads them from GitHub if missing.
- The importer validates and normalizes, writes `out/<provider>.sql` (ignored by
  git), then loads it with `cf d1 query --batch @file`: about 86 requests of
  roughly 600 KB each, 548 statements, each under 90 KB (D1 limit 100 KB).
- It is idempotent. Rows are written with `INSERT OR REPLACE`, then rows from an
  older source id for the same country are deleted.
- It prints the validation report and D1's own `rows_written` count.
  One India import is **22,746 rows written**. The Workers Free limit is
  100,000 rows written per day (resets 00:00 UTC), so do not import more than
  three times a day. Rows are kept to one write each by using `WITHOUT ROWID`
  tables and one covering index (see "Index decision" below, which adds about 5,200 writes per import).

### Validation report (India, 2016)

| Counter | Value | Meaning |
| --- | --- | --- |
| `null_day_stops` | 22,561 | Stops with no day in the source (they also have no times). Kept, shown as "–". |
| `non_monotonic_trains` | 250 | Trains whose times go backwards. Kept as published. |
| `unknown_stations` | 0 | Stop codes missing from the station list. Such stations are kept, named from the schedule. |
| `bad_time_cleared` | 0 | Times not matching `HH:MM` (cleared to null). |

Known source issues: some schedules look wrong (train 12951 lists 202 stops,
including suburban stations). 69 train numbers look like `11039-Slip`, and 24
station codes look like `XX-BECE`. The API accepts both forms.

## Local development

`cf dev` runs the Worker with an empty local D1. `cf d1 query --local` is not
supported by the local explorer, so load the generated SQL into the local SQLite
file directly (stop `cf dev` first):

```bash
F=$(ls .cloudflare/state/v3/d1/miniflare-D1DatabaseObject/*.sqlite | grep -v metadata)   # the TIMETABLE database; request /api/... once to create it
sqlite3 $F < scripts/timetable/schema.sql
sqlite3 $F < scripts/timetable/out/datameet-india.sql
rm -rf .cloudflare/state/v3/cache      # the Worker caches responses for an hour
```

`node --no-warnings scripts/timetable/bench.ts <file.sqlite>` measures handler CPU
time against that file (the file needs `tt_types`; apply `schema.sql` first).

## Add a country or replace the source

1. Create `providers/<id>.mjs` with a default export
   `{ id, country, fetch() }`. `country` is a lowercase ISO 3166-1 alpha-2 code.
   `fetch()` resolves to:

   ```js
   {
     source:   { id, country, name, url, license, snapshot_date },
     stations: [{ code, name, state, zone, lat, lon }],
     trains:   [{ number, name, type, zone, from_code, to_code, departs, arrives,
                  duration_min, distance_km, classes: [], return_number,
                  stops: [{ code, name, arr, dep, day }] }]   // running order
   }
   ```

   Times are `"HH:MM"` or `null`. `day` is an integer ≥ 1 (day of the journey)
   or `null`.
2. Run `node scripts/timetable/import.mjs <id> --dry-run`, check the report, then
   run it without `--dry-run`.
3. Add the country to the Worker: `COUNTRY` and `SOURCE` in `src/timetable.ts`
   are India-only constants today, and the routes in `src/india.ts` are under
   `/in` and `/api/v1/countries/in`. Generalize them when a second country
   arrives.
4. Replacing the India source: import with a new `source.id`. Rows from the old
   id are deleted at the end of the run. Update `SOURCE` in `src/timetable.ts`
   so the label no longer says "2016 snapshot".

## Tables

See `schema.sql`. In short: `tt_sources`, `tt_stations`, `tt_trains` (stops as
JSON), `tt_station_trains` (trains per station as JSON), `tt_index` (name search
text), `tt_types` (train count per type) and `tt_alerts` (empty, reserved for
availability alerts). `tt_trains` also has the covering index `tt_trains_type`.

## Train types (`/in/types`, `/in/type/{code}`)

Routes: `/in/types`, `/in/type/{code}?sort=number|name|departs|distance&page=N`
(100 per page), `GET /api/v1/countries/in/types` and
`GET /api/v1/countries/in/types/{code}?page=N&sort=…`. Codes are
case-insensitive. The lowercase source type is the URL code (`raj`, `jshtb`),
and the empty type is `other`. Unknown codes return 404 before any query.
Code: `src/types.ts` (labels, validation, paging, sort whitelist, D1 reads),
`src/brands.ts` (catalog links), `src/pages-india.ts` (HTML).

Counts (2016 data): Pass 2459, Exp 1288, SF 719, MEMU 297, Hyd 121, GR 52,
Raj 48, Drnt 48, SKr 42, JShtb 40, Shtb 31, Mail 19, other (empty) 15, Toy 14,
Del 8, DEMU 4, Klkt 3. Sample trains show that `Hyd` is Hyderabad MMTS locals,
`Del` is the 8 Nizamuddin "Parikrama" EMUs on the Delhi ring, and `Klkt` is 3
Kolkata ladies-special locals. `Toy` is Matheran and Darjeeling only.

### Queries and cost

- Page: `SELECT number,name,from_code,to_code,departs,arrives,distance_km,stop_count
  FROM tt_trains WHERE country=? AND type=? ORDER BY <whitelisted> LIMIT 100 OFFSET ?`.
  Without an index SQLite searches the primary key by `country` only, so every
  uncached page reads all 5,208 train rows (and their `stops` blobs) and sorts
  them in a temp b-tree. With `tt_trains_type` the plan is
  `SEARCH tt_trains USING COVERING INDEX tt_trains_type (country=? AND type=?)`;
  `stops` is never read. Sort by `number` needs no sort step.
- Stations: one query per page,
  `… code IN (SELECT value FROM json_each(?))` over the page's distinct codes.
- Counts: `SELECT type, trains FROM tt_types` (17 rows), used by `/in`,
  `/in/types` and as the page total.
- Measured on remote D1 (`rows_read`): Rajdhani page 49, last Passenger page by
  number 2,460, by distance 4,919, counts 17, two station names 6. Deep pages
  cost more because OFFSET still walks the index, but they are cached.
- Responses use the existing Cache API pattern (200s, one hour). For type
  routes the cache key keeps only valid `sort` and `page`, so `?x=…` variants
  share one entry.

### Index decision

`CREATE INDEX tt_trains_type ON tt_trains (country, type, number, name,
from_code, to_code, departs, arrives, distance_km, stop_count)` is **worth it**.
It cost **5,209 rows written** once on the remote database (about 5% of the
daily 100k) and adds about 0.4 MB. It cuts an uncached page from 5,208 row
reads plus the `stops` blobs to at most about 2 reads per row of that type. It
is covering, so there is no table lookup.

The cost repeats: a re-import now writes about 5,200 more rows (about 28,000
instead of 22,746), so still do not import more than three times a day.
`tt_types` is a 17-row table that the importer rebuilds after the trains
(`typeSummaryStatements` in `lib.mjs`): 17 rows written.

Limit: a train with a NULL type would be counted as `other` in `tt_types` but
not listed by `/in/type/other`. The source uses an empty string, and none are NULL.

### Applying to an existing database

The index and table are in `schema.sql`. To add them without re-importing, run
the two `CREATE` statements, then
`INSERT INTO tt_types (country,type,trains) SELECT country, COALESCE(type,''), count(*) FROM tt_trains WHERE country='in' GROUP BY 1,2`,
with `cf d1 query <id> --batch`. For the local copy run
`sqlite3 $F < scripts/timetable/schema.sql` and the same INSERT.

### Catalog links

`src/brands.ts` is the only place that names catalog slugs (`/train/{slug}`,
built by the static site). Type pages link Raj, Shtb, Drnt, GR, JShtb and SKr to
one slug each and Toy to the four hill railways. Train pages link by name: Jan
Shatabdi, Shatabdi, Rajdhani, Duronto, Garib Rath, Humsafar, Tejas, Sampark
Kranti, Vande Bharat, Gatimaan. If the site does not publish a slug, delete it
from `TYPE_ABOUT`, `BRAND_PATTERNS` and `SLUG_LABEL`. Humsafar, Tejas, Vande
Bharat and Gatimaan do not occur in the 2016 data, so those links appear only
with a newer source.

## Future work

- Seat availability and notifications: Worker stores alerts in `tt_alerts`, a Cron
  Trigger checks an availability source and sends mail (Cloudflare Email
  Service), with a Queue if volume grows. See `docs/architecture/candidate.archify.md`.
- A read-only MCP tool (for example `get_timetable`) over the same queries.
  Not built.
