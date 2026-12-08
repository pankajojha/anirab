# How does World Train Atlas run on Cloudflare's free plan? {#cloudflare-architecture}

One Cloudflare Worker named `train-atlas` serves all of anirab.com. Static pages come from Workers Static Assets, prices live in KV, price history lives in D1, and a daily Cron Trigger refreshes them. **Running cost is $0** within the free limits.

- Page and asset requests never run the Worker, so they are free and unlimited.[](source:assets-billing)
- Only `/mcp`, `/data/prices.json`, the India timetable (`/in`, `/api/*`) run code. The Rust core runs inside the Worker as a 1 MB Wasm module.
- One KV write and one D1 row per day stay far below the free quotas.[](source:kv-limits)
- Deploying is one command, `make deploy`, which builds, uploads and smoke-tests the site.

@answer scope="Cloudflare account d97e9af2… · zone anirab.com · Workers Free plan · deployed 2026-12-07"
@meta locale=en
@source assets-billing title="Workers Static Assets: billing and limitations" url=https://developers.cloudflare.com/workers/static-assets/billing-and-limitations/
@source workers-limits title="Workers platform limits" url=https://developers.cloudflare.com/workers/platform/limits/
@source kv-limits title="Workers KV limits" url=https://developers.cloudflare.com/kv/platform/limits/
@source d1-limits title="D1 limits" url=https://developers.cloudflare.com/d1/platform/limits/
@source headers-doc title="Static Assets custom headers (_headers)" url=https://developers.cloudflare.com/workers/static-assets/headers/
@source cron-doc title="Cron Triggers" url=https://developers.cloudflare.com/workers/configuration/cron-triggers/

## Which Cloudflare parts serve each request? {#components}

@architecture id=edge-map title="anirab.com on Cloudflare"
| role frontend | Client |
| role external | AI host |
| role security | Zone edge |
| role cloud | Static Assets |
| role backend | Worker code |
| role database | Storage |
| role messagebus | Schedule |
| visitor | Browser | frontend |
| gpt | ChatGPT connector | external |
| zone | anirab.com zone | security |
| assets | Site pages and assets | cloud |
| worker | train-atlas Worker | backend |
| core | Rust core in Wasm | backend |
| kv | KV prices.json | database |
| d1 | D1 price_history | database |
| cron | Daily cron | messagebus |
| visitor > zone | HTTPS |
| gpt > zone | POST /mcp |
| zone > assets | pages | emphasis |
| zone > worker | /mcp, /data |
| worker > core | JSON call |
| worker > kv | prices |
| cron > worker | 06:17 UTC |
| worker > d1 | history |

@steps id=edge-steps
| s-zone | anirab.com zone | Cloudflare DNS and TLS. A redirect rule sends `www.anirab.com` to the apex with path and query kept. Always Use HTTPS upgrades plain HTTP. | edge-map | zone |
| s-assets | Site pages and assets | 62 prerendered files from `crates/site/dist`. A generated `_headers` file adds the security headers and cache rules. | edge-map | assets |
| s-worker | train-atlas Worker | Runs only for `/mcp`, `/mcp/`, `/data/*`, `/in`, `/in/*` and `/api/*` (`runWorkerFirst`). Code is `edge/src/worker.ts`. | edge-map | worker |
| s-core | Rust core in Wasm | `crates/edge` compiled for `wasm32-unknown-unknown`. It reuses the catalog, search, filters, deals and A2UI code from `crates/core`. | edge-map | core |
| s-kv | KV prices.json | The published price dataset, key `prices.json`. The Worker caches it for 60 seconds per isolate. | edge-map | kv |
| s-d1 | D1 price_history | One row per day with that day's snapshot. Rows older than 400 days are deleted on refresh. | edge-map | d1 |
| s-cron | Daily cron | Schedule `17 6 * * *` calls the Worker's `scheduled` handler once a day. | edge-map | cron |

## What happens when ChatGPT calls a tool? {#mcp-call}

@sequence id=mcp-flow title="get_train through the GPT connector"
| actor gpt | ChatGPT | external |
| actor worker | Worker | backend |
| actor kv | KV | database |
| actor core | Rust core | backend |
| gpt | worker | POST /mcp tools/call get_train |
| worker | kv | get prices.json (cached 60 s) |
| kv | worker | dataset JSON | return |
| worker | core | op mcp, request, prices, now |
| core | worker | JSON-RPC result with A2UI payload | return |
| worker | gpt | 200 application/json | return |
| gpt | worker | resources/read ui://train-atlas/renderer | emphasis |
| worker | gpt | renderer HTML (text/html;profile=mcp-app) | return |

The server is stateless and answers with plain JSON, so it needs no session store. `GET /mcp` returns 405, which the MCP Streamable HTTP transport allows for servers without a stream. Each result carries the cards three ways: an embedded `application/a2ui+json` resource, `structuredContent`, and a text summary.

When KV has no prices, every tool still answers. Cards then show "Price not available" with availability unknown.

## How are prices refreshed each day? {#refresh}

@workflow id=refresh-flow title="Daily price refresh"
| lane read | Read |
| lane compute | Compute in Wasm |
| lane write | Write |
| trigger | Cron fires | external | read |
| load | Load KV and D1 | backend | read |
| validate | Validate records | backend | compute |
| merge | Merge and find deals | backend | compute |
| ok | Anything published? | backend | compute |
| publish | Write KV and D1 | database | write |
| keep | Keep old prices | security | write |
| trigger > load | |
| load > validate | |
| validate > merge | |
| merge > ok | |
| ok > publish | yes | emphasis |
| ok > keep | no | dashed |

@steps id=refresh-steps
| r-load | Load KV and D1 | Read the current `prices.json` and up to 30 days of snapshots. | refresh-flow | load |
| r-validate | Validate records | Check each curated fare against the catalog: known route and class, finite non-negative price, ISO 4217 currency. | refresh-flow | validate |
| r-merge | Merge and find deals | Merge by provider priority, then mark a Deal when the price is at least 15% under the 30-day median of at least 7 days, or is a promotion. | refresh-flow | merge |
| r-publish | Write KV and D1 | Put the new dataset in KV and upsert today's row in D1, both in one run. | refresh-flow | publish |
| r-keep | Keep old prices | If no provider succeeds, nothing is written and the Worker logs `price_refresh_failed`. | refresh-flow | keep |

If `prices.json` is missing, the first request to `/data/prices.json` runs the same refresh at once. That seeded production on 2026-12-07.

## How are train timetables stored? {#timetable}
The India timetable lives in a second D1 database, `train-atlas-timetable`, bound to the Worker as `TIMETABLE`. It holds every stop of 5,208 trains in about 22,700 rows instead of 417,080 stop rows. **The data is a 2016 snapshot (datameet, CC0), not current**, and every page and API response says so.[](source:d1-limits)
| Table | Key | One row holds |
| --- | --- | --- |
| `tt_sources` | `id` | Provider name, URL, licence, snapshot date, import time |
| `tt_stations` | `country, code` | Name, state, zone, latitude, longitude (293 stations have no coordinates) |
| `tt_trains` | `country, number` | Train facts plus `stops`, a JSON array of `{c, a, d, day}` in running order |
| `tt_station_trains` | `country, code` | JSON list of `[number, name, stop index, arrives, departs, day]` for "trains at a station" and "between A and B" |
| `tt_index` | `country, kind, chunk` | About 60 KB text chunks (one line per train or station) for name search without a table scan |
| `tt_alerts` | `id` | Future work: availability alerts. The table exists and nothing writes to it yet |
All tables are `WITHOUT ROWID` and have no secondary indexes, so each row costs one written row.[](source:d1-limits)
| Free D1 limit | Value | This design |
| --- | --- | --- |
| Rows written per day | 100,000[](source:d1-limits) | One full import writes 22,746 rows (8,990 stations, 5,208 trains, 8,539 station lists, 8 index chunks, 1 source). Measured with D1's `rows_written` counter. |
| Rows read per day | 5,000,000[](source:d1-limits) | A train page reads one train row plus one row per stop for station names. A station page reads 2 rows. Search reads 8 rows once per isolate. |
| Database size | 500 MB[](source:d1-limits) | About 66 MB |
| SQL statement size | 100 KB[](source:d1-limits) | The importer keeps every statement under 90 KB |
| Bound parameters | 100 per query[](source:d1-limits) | Station names for a train are fetched with one `json_each` parameter |
| Queries per invocation | 50[](source:d1-limits) | One to three D1 calls per page, a few more when a name is resolved to a code |
Storing one row per stop would write 417,080 rows plus index rows, four times the daily limit. A re-import rewrites the same rows with `INSERT OR REPLACE`, so it is idempotent and costs the same 22,746 writes.
Routes: `/in`, `/in/train/{number}`, `/in/station/{code}`, `/in/between?from=&to=`, `/in/search?q=`, and the JSON API under `/api/v1/countries/in/` (`trains/{number}`, `stations/{code}`, `between`, `search`). Responses carry `Cache-Control: public, max-age=3600` and are also kept in the Cache API, so repeat views skip D1. Measured handler time in Node is 0.1–2.2 ms warm and at most 5.5 ms on a cold isolate, against the 10 ms limit.
The importer is `edge/scripts/timetable/`. A provider module returns normalized stations and trains, so a current source replaces the datameet snapshot without touching the Worker.
@callout level=warning title="Data caveat"
The 2016 snapshot has errors. Train 12951 lists 202 stops, many of them suburban stations, and 250 trains have times that go backwards. The importer keeps these rows and counts them in its report. Replace the provider before presenting the times as current.
@callout level=note title="Future work: availability and notifications"
Planned design: a user asks for an alert, the Worker stores a row in `tt_alerts` (country, train, from, to, date, class, a hash of the email). A Cron Trigger reads the open alerts, checks a seat-availability provider, and sends mail through Cloudflare Email Service. A Queue can fan out the sends if the daily limits get close. A read-only MCP tool over the same queries is also planned and is not built.
## How does this map to the original AWS design? {#aws-map}

| AWS design | Cloudflare (live) |
| --- | --- |
| S3 site bucket + CloudFront | Workers Static Assets {good:Free} |
| CloudFront Function (www, index rewrite) | Redirect rule + `drop-trailing-slash` |
| Response headers policy | `_headers` file and Worker headers |
| MCP Lambda (rmcp) + Function URL | Worker `/mcp` + Rust core in Wasm |
| Refresh Lambda + EventBridge Scheduler | Cron Trigger on the same Worker |
| `data/prices.json` in S3 + invalidation | KV key `prices.json` {good:No invalidation} |
| `history/*.json` in S3 | D1 table `price_history` |
| SNS alert email | Workers Logs entry {caution:No email} |
| Route 53 + ACM | Cloudflare DNS + Universal SSL |

The CDK stack in `infra/` and the Lambda crates stay in the repository as the AWS option (`make deploy-aws`). They are not deployed.

## How much headroom does the free plan leave? {#limits}

| Resource | Free limit | This site |
| --- | --- | --- |
| Static asset requests | Unlimited[](source:assets-billing) | All page and asset traffic |
| Worker requests | 100,000 per day[](source:workers-limits) | `/mcp`, `/data/prices.json`, `/in/*`, `/api/*`; timetable responses are cached at the edge for 1 hour |
| CPU per request | 10 ms[](source:workers-limits) | 0.2–4.3 ms per core call (Node estimate) |
| KV writes | 1,000 per day[](source:kv-limits) | 1 per day |
| KV reads | 100,000 per day[](source:kv-limits) | At most 1 per isolate per minute |
| D1 storage | 5 GB per account[](source:d1-limits) | About 6 KB per day |
| Cron Triggers | 5 per account[](source:workers-limits) | 1 |

The CPU figures were measured by calling the same Wasm file 50 times in Node 24 on a laptop, so treat them as estimates. The slowest call is the first `search_trains`, at 4.3 ms.

@callout level=warning title="Watch the CPU limit"
A free Worker request that exceeds 10 ms of CPU fails. If the catalog grows a lot, check the CPU time in Workers Logs, or move to Workers Paid.

## What else changed on the zone? {#zone-changes}

@facts
| Removed | A `anirab.com` → 50.63.202.52 and CNAME `www` → apex (old parked host, timing out) |
| Added | Worker custom domains for `anirab.com` and `www.anirab.com` |
| Added | Redirect rule: host `www.anirab.com` → `https://anirab.com` + path, query kept, 301 |
| Turned on | Always Use HTTPS |
| Kept | `mail` A record, MX, SPF and Google verification TXT, `cpanel`, `ftp`, `_domainconnect` |
| Backup | `docs/dns-backup-2026-12-07.json` lists every record before the change |

The security policy also allows Cloudflare Web Analytics. Cloudflare injects its free beacon into pages on this zone, and the strict policy blocked it.

## How do I deploy, check and roll back? {#operate}

```bash title="Deploy and smoke-test"
make deploy                      # build-site, Wasm core, cf deploy, smoke
make smoke                       # 15 live checks against https://anirab.com
cd edge && npx cf workers deployments list --name train-atlas
```

- [ ] `cf auth whoami` shows the account before `make deploy`.
- [ ] `make smoke` ends with "all checks passed".
- [ ] `https://anirab.com/data/prices.json` shows a `generated_at` from today after 06:17 UTC.
- [ ] To roll back code, redeploy an earlier version from the Workers dashboard. KV and D1 data are not rolled back.
- [ ] To restore the old DNS, delete the Worker custom domains, then recreate the records in the backup file.
