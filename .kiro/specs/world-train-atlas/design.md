# Design Document: World Train Atlas

## Overview

World Train Atlas is a Rust application with two front doors over one shared core:

1. A **static website** at `anirab.com`, built with **Dioxus** and the **rust-ui** component registry, compiled to WebAssembly and pre-rendered to static HTML with Dioxus static site generation (SSG). It is served through Amazon CloudFront from a private S3 bucket.
2. An **MCP server** at `anirab.com/mcp`, written in Rust with the **`rmcp`** SDK, running on an AWS Lambda Function URL behind the same CloudFront distribution. Its tools return **A2UI** declarative JSON, which an embedded **A2UI renderer** (served statically as a `ui://` MCP App resource) draws as native cards inside the GPT platform / ChatGPT.

Both front doors depend on a shared Rust library, the **Core_Crate**, which holds all domain types and pure logic. Prices are not baked into HTML: a scheduled Lambda (the Refresh_Job) writes `/data/prices.json` every 24 hours; both the browser and the MCP server read that file at runtime.

### Key decisions

| Decision | Choice | Reason |
|---|---|---|
| Language | Rust everywhere except CDK | One core crate shared by the site, the MCP server, and the Refresh_Job. CDK stays TypeScript because that is its best-supported language. |
| Frontend | Dioxus 0.6 (web renderer) + rust-ui registry + Tailwind | rust-ui is a copy-paste component registry for Dioxus/Leptos; Dioxus SSG emits CDN-compatible static HTML with client-side hydration, so it fits the existing private-S3 + CloudFront + OAC setup unchanged. |
| Static generation | Dioxus SSG (`dx build` with an incremental/SSG config), output to `dist/` | Pre-renders one HTML file per country and train; the WASM bundle hydrates interactive islands (maps, search, prices). |
| MCP server | `rmcp` over Streamable HTTP, `lambda_http` adapter, stateless | Official Rust MCP SDK; Streamable HTTP is a single `/mcp` endpoint that works stateless on Lambda, fronted by CloudFront. |
| GPT UI | A2UI payloads (`application/a2ui+json`) + embedded A2UI renderer in a `ui://` resource (`text/html;profile=mcp-app`) | ChatGPT (Apps SDK) renders the `ui://` HTML in a sandboxed iframe; the renderer draws A2UI JSON with our registered catalog. No executable code or HTML crosses the wire, and the same works in any MCP Apps host. |
| LiteLLM | Not used | LiteLLM is a long-running gateway/proxy (container on ECS/Fargate); it cannot be deployed on CloudFront. A GPT connector points directly at our one `/mcp` endpoint, so no gateway is needed. It can be added later as an optional self-hosted fan-out layer. |
| LiteRT.js | Optional, static | Served as static JS/WASM; powers on-device natural-language search over the catalog with no server call. Behind a feature flag; the deterministic `search` from the Core_Crate remains the default and the fallback. |
| Maps | `d3-geo` + `d3-zoom` via a thin JS interop island, rendering SVG from self-hosted Natural Earth TopoJSON | No tile server, no API keys, no third-party origin in the CSP. Dioxus mounts the SVG and wires events; geometry is computed in Rust (`geo.rs`). |
| Catalog format | JSON files validated with `serde` + a Rust validator; JSON Schema emitted with `schemars` | One source of truth for runtime validation, Rust types, and the published schema. |
| Price delivery | `/data/prices.json` fetched at runtime by both the browser and the MCP server | Refresh_Job rewrites one object and invalidates one path. |
| Price_History store | Private S3 data bucket, one snapshot per day (`history/YYYY-MM-DD.json`) | 30-day median needs at most 30 reads. Lifecycle rule enforces retention. |
| Infrastructure | AWS CDK (TypeScript), single stack in `us-east-1` | CloudFront needs ACM certs in `us-east-1`. One region avoids cross-stack references. |

## Architecture

```mermaid
flowchart LR
  subgraph Repo[Git repository]
    CORE[core crate]
    SITE[site crate - Dioxus + rust-ui]
    MCP[mcp crate - rmcp]
    A2[a2ui-renderer bundle]
    REF[refresh crate - Lambda]
    CAT[data/catalog/*.json]
    CUR[data/curated-prices.json]
    INFRA[infra - CDK TS]
  end

  subgraph AWS[AWS us-east-1]
    R53[Route 53 anirab.com]
    ACM[ACM certificate]
    CF[CloudFront distribution]
    CFF[CloudFront Function<br/>www redirect + index rewrite]
    SB[(S3 site bucket<br/>private, OAC)]
    DB[(S3 data bucket<br/>price history)]
    MLAMBDA[MCP Lambda<br/>Function URL]
    EB[EventBridge Scheduler 24h]
    RL[Refresh Lambda]
    SM[Secrets Manager]
    SNS[SNS alerts]
  end

  Visitor((Browser)) --> CF
  GPT((GPT platform)) -->|/mcp| CF
  CF -->|default| SB
  CF -->|/mcp*| MLAMBDA
  CF --> CFF
  MLAMBDA -->|read| SB
  EB --> RL --> SB
  RL --> DB
  RL --> SM
  RL --> SNS
  RL -->|invalidate /data/prices.json| CF
  SITE -->|dx build SSG| SB
  A2 -->|ui:// bundle| MLAMBDA
  CORE --> SITE
  CORE --> MCP
  CORE --> REF
  CAT --> SITE
  CAT --> MCP
  CUR --> REF
```

### Repository layout

```
/
├─ Cargo.toml                    # workspace: core, site, mcp, refresh
├─ data/
│  ├─ catalog/{countries,operators,stations,trains,routes,development-projects}.json
│  └─ curated-prices.json
├─ schema/                       # generated JSON Schema (schemars), published at /schema/*.json
├─ crates/
│  ├─ core/                      # shared types + pure logic (all property tests)
│  │  └─ src/{schema,catalog,prices,deals,merge,search,filters,sort,geo,format,urls,a2ui}.rs
│  ├─ site/                      # Dioxus app (rust-ui components)
│  │  ├─ src/{main,routes,components,islands}.rs
│  │  ├─ assets/                 # Tailwind output, flags, geo TopoJSON, litert (optional)
│  │  └─ Dioxus.toml
│  ├─ mcp/                       # rmcp server (lambda_http)
│  │  └─ src/{main,tools,a2ui_map,resources,state}.rs
│  └─ refresh/                   # Refresh Lambda
│     └─ src/{main,orchestrator,providers,storage,invalidate,alert}.rs
├─ a2ui-renderer/                # static HTML bundle for ui:// resource
├─ infra/                        # CDK app (TypeScript)
└─ e2e/                          # Playwright + axe + Lighthouse
```

### MCP request path

```mermaid
sequenceDiagram
  participant GPT as GPT platform
  participant CF as CloudFront /mcp*
  participant L as MCP Lambda (rmcp)
  participant SB as S3 site bucket

  GPT->>CF: POST /mcp (Streamable HTTP, JSON-RPC)
  CF->>L: forward (no cache, Authorization/Accept/Mcp-Session-Id)
  L->>SB: GET data/prices.json + catalog (bundled)
  L->>L: Core_Crate: search / filter / deals
  L-->>GPT: tool result + application/a2ui+json payload
  GPT->>CF: resources/read ui://train-atlas/renderer
  CF->>L: forward
  L-->>GPT: text/html;profile=mcp-app bundle
  GPT->>GPT: renderer draws A2UI in sandboxed iframe
```

## Components and Interfaces

### crates/core

Pure, side-effect-free Rust shared by the site, the MCP server, and the Refresh_Job. All property tests target this crate (`proptest`).

```rust
// catalog.rs
pub fn build_country_index(catalog: &Catalog) -> Vec<CountryIndexEntry>; // Req 1.1, 1.2, 6.1
pub fn group_by_country<'a>(catalog: &'a Catalog, code: IsoAlpha2)
    -> (Vec<&'a Train>, Vec<&'a DevelopmentProject>);                    // Req 1.4, 1.5
pub fn slugify(name: &str) -> String;                                   // Req 2.1
pub fn validate_catalog(raw: &RawCatalog) -> Result<Catalog, Vec<CatalogError>>; // Req 11.2, 11.3

// format.rs
pub fn kmh_to_mph(kmh: u32) -> u32;                                     // Req 2.2
pub fn format_optional<T>(v: Option<T>, f: impl Fn(&T) -> String) -> String; // "Not available" Req 2.7
pub fn format_project_date(d: Option<&PartialDate>) -> String;         // "TBA" Req 4.6

// prices.rs
pub const STALE_AFTER: Duration = Duration::hours(48);
pub fn is_stale(r: &PublishedPrice, now: DateTime<Utc>) -> bool;        // Req 3.4
pub fn price_for<'a>(ds: &'a PriceDataset, route: &str, class: &str) -> Option<&'a PublishedPrice>; // Req 3.5
pub fn lowest_price_for_train(t: &Train, ds: &PriceDataset) -> Option<Money>; // Req 3.6
pub fn validate_price_record(r: &RawPriceRecord, idx: &CatalogIndex)
    -> Result<PriceRecord, RejectReason>;                              // Req 9.4

// merge.rs
pub fn merge_by_priority(results: &[ProviderResult], previous: Option<&PriceDataset>) -> MergedRecords; // Req 9.5, 9.8

// deals.rs
pub fn median(values: &[f64]) -> f64;
pub fn detect_deal(r: &PriceRecord, history: &[f64], threshold_pct: f64) -> DealResult; // Req 10.1–10.4
pub fn select_deals_page(ds: &PriceDataset, now: DateTime<Utc>) -> Vec<PublishedPrice>; // Req 10.6, 10.7

// search.rs / filters.rs / sort.rs / urls.rs
pub fn normalize_text(s: &str) -> String;                              // NFD, strip marks, lowercase
pub fn search(entries: &[SearchEntry], query: &str) -> Vec<SearchEntry>; // Req 8.1
pub fn apply_filters(trains: &[TrainView], f: &FilterState) -> Vec<TrainView>; // Req 8.2
pub fn sort_trains(trains: &mut [TrainView], key: SortKey, dir: SortDir);     // Req 8.3
pub fn filter_state_to_query(f: &FilterState) -> String;               // Req 8.4
pub fn query_to_filter_state(q: &str) -> FilterState;
pub fn sort_projects_by_completion(p: &mut [DevelopmentProject]);      // TBA last, Req 4.5

// geo.rs
pub fn route_to_geojson(route: &Route, idx: &StationIndex) -> FeatureCollection; // Req 7.1, 7.2, 7.5
pub fn assign_route_colors(ids: &[String]) -> BTreeMap<String, String>;          // Req 7.3
pub fn iso_numeric_to_alpha2(n: &str) -> Option<IsoAlpha2>;

// a2ui.rs  (shared so site and MCP agree on the component contract)
pub enum A2uiComponent { TrainCard, CountrySummary, DealBadge, RouteList, ProjectCard, PriceCell, Text }
pub fn trains_to_a2ui(trains: &[TrainView], ds: &PriceDataset, now: DateTime<Utc>) -> A2uiPayload; // Req 15.1
pub fn country_to_a2ui(code: IsoAlpha2, catalog: &Catalog, ds: &PriceDataset, now: DateTime<Utc>) -> A2uiPayload;
pub fn deals_to_a2ui(deals: &[PublishedPrice]) -> A2uiPayload;
```

`SearchEntry` covers both Trains and Development_Projects (name, operator, country names, station names). `sort_trains` with key `Price` places priced-less trains last regardless of direction. `A2uiPayload` serializes to `application/a2ui+json` and references only `A2uiComponent` variants (Req 15.1, 15.2).

### crates/site (Dioxus + rust-ui)

Routes map to pre-rendered static pages; interactive parts are hydrated islands.

| Route | Content | Requirements |
|---|---|---|
| `/` | WorldMap island, country index grid, featured Deals strip | 1.1–1.3, 6.1–6.3, 6.5 |
| `/trains` | TrainExplorer island: search, filters, sort, cards | 8.1–8.5, 3.6 |
| `/country/{code}` | CountryMap, Train cards, Development_Projects section, RouteMap + legend + station lists | 1.4–1.6, 6.4, 7.1–7.6 |
| `/train/{slug}` | Specs, features, Service_Classes, comfort, Routes, PriceTable island, BookingLink, RouteMap | 2.x, 3.x, 5.1, 5.3–5.5, 7.x |
| `/in-development` | Projects sorted by completion; status, dates, original vs revised, project link | 4.x, 5.2 |
| `/deals` | DealsList island reading `prices.json` | 10.5–10.7 |
| 404 | Not-found page emitted as `404.html` | 13.11 |

Components (rust-ui registry copied into `components/`, styled with Tailwind):

- **ExternalLink**: the only component that renders external anchors; always `target="_blank" rel="noopener noreferrer"`, `https` only. A build-output test scans `dist/**/*.html` to confirm no other external anchors exist (Req 5.3, 5.4).
- **BookingLink**: booking URL, else Operator home page labeled "Operator website" (Req 5.1, 5.5).
- **PriceCell**: min–max, currency, Availability_Status as text + icon, retrieval time, "price may be outdated" when stale, "Deal −NN%" badge, indicative-price note (Req 3.1–3.5, 10.5, 12.6).
- **WorldMap / CountryMap**: SVG via a `d3-geo` interop island; highlighted countries carry `tabindex="0"` / `role="link"`, roving arrow-key focus, Enter to navigate, tooltip on hover and focus; small countries get a capital marker (Req 6.x). `d3-zoom` provides touch pan and pinch.
- **RouteMap**: renders `route_to_geojson` output, station markers and labels, a legend toggling emphasis, and a visible `<ol>` station list (Req 7.x).
- **TrainExplorer**: holds `FilterState`, syncs it to the URL query (`history.replaceState`) via `filter_state_to_query`, restores with `query_to_filter_state` (Req 8.4). Default search uses the Core_Crate `search`; LiteRT.js on-device ranking is an optional enhancement behind a flag, with the deterministic search as fallback.

Price loading: islands fetch `/data/prices.json` once per page. On failure or 404, every price shows "Price not available" and status unknown (Req 3.5).

Responsive layout: Tailwind grid, breakpoints at 768 px and 1200 px; below 768 px, single-column cards and a collapsed menu button (Req 12.2). Maps use `width: 100%` with a fixed aspect ratio and `touch-action: none` only inside the zoom area (Req 12.1, 12.4). Performance: islands hydrate lazily; 50m TopoJSON loads only on Country_Pages; hashed WASM/asset caching for a year; system fonts (Req 12.5).

### crates/mcp (rmcp on Lambda)

```rust
pub struct TrainAtlas {
    catalog: Catalog,                 // bundled at build time, validated
    prices: ArcSwap<Option<PriceDataset>>, // refreshed per cold start from S3
}

// Tools (rmcp #[tool] methods), all returning CallToolResult with an A2uiPayload
#[tool] fn search_trains(&self, args: SearchArgs) -> Result<ToolOut>;        // Req 14.2, 15.1
#[tool] fn get_country(&self, args: CountryArgs) -> Result<ToolOut>;         // Req 14.3
#[tool] fn get_train(&self, args: TrainArgs) -> Result<ToolOut>;             // Req 14.4
#[tool] fn list_deals(&self) -> Result<ToolOut>;                             // Req 14.5
#[tool] fn list_in_development(&self) -> Result<ToolOut>;                    // Req 14.6
```

- **Transport**: `rmcp` Streamable HTTP wrapped by `lambda_http`. Stateless: each request carries its own JSON-RPC message; no server-side session store, so it scales on Lambda. The handler accepts `POST /mcp` and `GET /mcp` (Req 14.1).
- **Data source**: the Catalog is validated and embedded at build time. The price dataset is read from the site bucket `data/prices.json` on cold start and cached in `ArcSwap`. If the read fails, tools return catalog data with no prices and Availability_Status unknown (Req 14.7, 14.8).
- **Logic reuse**: every tool calls the same Core_Crate functions as the site (`search`, `apply_filters`, `sort_trains`, `select_deals_page`, `sort_projects_by_completion`), then maps results with `*_to_a2ui` (Req 14.7, 15.1).
- **Errors**: unknown country code or train slug returns an MCP tool error naming the missing reference (Req 14.9).
- **Resources**: registers `ui://train-atlas/renderer` returning the A2UI renderer bundle with media type `text/html;profile=mcp-app`; each renderable tool references it via `_meta["openai/outputTemplate"]` / MCP Apps resource link (Req 14.10). Also serves `application/a2ui+json` tool payloads.

Lambda settings: `provided.al2023` custom runtime (Rust), arm64, 256 MB, 15 s timeout.

### a2ui-renderer (static bundle)

A self-contained HTML + JS bundle that mounts an `<a2ui-surface>`, feeds incoming `application/a2ui+json` messages to the A2UI MessageProcessor, and forwards user actions back through the MCP Apps `tools/call` channel (Req 15.3, 15.4). It registers the A2UI_Catalog components (TrainCard, CountrySummary, DealBadge, RouteList, ProjectCard, PriceCell, Text), each conveying Deal and Availability_Status with text as well as color (Req 15.6). Unknown components are skipped and the rest render (Req 15.5). The bundle is built once, committed under `a2ui-renderer/dist/`, and embedded in the MCP Lambda as the `ui://` resource body; it is static and contains no secrets.

### crates/refresh (Lambda)

```rust
pub struct ProviderContext { pub catalog: CatalogIndex, pub deadline: Instant, pub get_secret: SecretFn }
pub trait PriceProvider {
    fn id(&self) -> &str;
    fn priority(&self) -> i32;                 // higher wins on conflicts
    async fn fetch_prices(&self, ctx: &ProviderContext) -> anyhow::Result<Vec<RawPriceRecord>>;
}
pub struct ProviderConfig { pub id: String, pub enabled: bool, pub priority: i32 }
```

- **Registry**: `providers/mod.rs` exposes a typed list of providers; `ProviderConfig` comes from the `PROVIDERS` env var (JSON). Only registered and enabled providers run; unregistered ids are logged and skipped (Req 9.2, 9.3).
- **CuratedProvider**: priority 0, reads `curated-prices.json` embedded at build time, `retrieved_at` set to run time (Req 9.10).
- **Orchestrator**: runs enabled providers concurrently with a 60 s per-provider timeout (`tokio::time::timeout` + `join_all`), validates, calls `merge_by_priority`, loads the 30-day history, runs `detect_deal`, and returns the dataset plus a run report. Storage, clock, and alert are injected for testing with fakes.
- **Storage**: S3 read/write of `data/prices.json` (`Cache-Control: public, max-age=300, s-maxage=86400`) and `history/YYYY-MM-DD.json`.
- **Invalidate**: `CreateInvalidation` for `/data/prices.json`, 3 retries with backoff (Req 9.7).
- **Alert**: SNS publish on partial or total failure (Req 9.8, 9.9).
- **Logging**: structured JSON; a redaction helper strips any value read via `get_secret` (Req 13.9).

Lambda settings: `provided.al2023`, arm64, 512 MB, 5-minute timeout, reserved concurrency 1 so runs never overlap.

### infra (CDK, TypeScript)

`SiteStack` (env `us-east-1`):

- `HostedZone.fromLookup({ domainName: "anirab.com" })`; ACM `Certificate` for `anirab.com` + SAN `www.anirab.com`, DNS validation (Req 13.3).
- Site bucket: `BlockPublicAccess.BLOCK_ALL`, SSE-S3, `enforceSSL`; served only via `S3BucketOrigin.withOriginAccessControl`; policy grants `s3:GetObject` + `s3:ListBucket` so missing keys 404 not 403 (Req 13.1, 13.11).
- Data bucket: private, versioned, lifecycle expiring `history/` after 400 days (≥90-day retention).
- **MCP Lambda**: `RustFunction` (cargo-lambda) with a **Function URL** (`AWS_IAM` disabled, `NONE` auth — CloudFront is the front door). Granted `s3:GetObject` on `siteBucket/data/prices.json` (Req 13.12).
- `Distribution` with domains `anirab.com` and `www.anirab.com`, `REDIRECT_TO_HTTPS`, HTTP/2 + HTTP/3, compression, `defaultRootObject: "index.html"`, 404 → `/404.html` status 404 (Req 13.2, 13.6, 13.11):
  - **Default behavior** → site bucket (S3 origin, caching enabled).
  - **`/mcp*` behavior** → MCP Lambda Function URL origin, `CachePolicy.CACHING_DISABLED`, an `OriginRequestPolicy` forwarding `Authorization`, `Content-Type`, `Accept`, `Mcp-Session-Id` and all query strings, allowed methods `GET`/`HEAD`/`OPTIONS`/`POST`/`PUT`/`PATCH`/`DELETE` (Req 13.13, 14.1).
- `ResponseHeadersPolicy`: HSTS (`max-age=63072000; includeSubDomains; preload`), CSP `default-src 'self'; img-src 'self' data:; style-src 'self'; script-src 'self' 'wasm-unsafe-eval'; connect-src 'self'; frame-ancestors 'none'; base-uri 'self'`, `X-Content-Type-Options: nosniff`, `Referrer-Policy: strict-origin-when-cross-origin`, `X-Frame-Options: DENY` (Req 13.7). `'wasm-unsafe-eval'` is required for the Dioxus WASM bundle.
- CloudFront Function (`edge-function.js`, viewer request): `www.` → 301 `https://anirab.com{uri}{?query}`; rewrite directory and extension-less paths to `index.html`; the function skips rewriting for `/mcp*` (Req 13.5). Redirect logic lives in an exported `handleRequest` the unit tests import.
- Route 53 `ARecord` + `AaaaRecord` aliases for apex and `www` (Req 13.4).
- `BucketDeployment` from `crates/site/dist` with `prune: true`, `exclude: ["data/prices.json"]`, `distributionPaths: ["/*"]`; `/assets/*` and `*.wasm` immutable 1-year cache, HTML short cache (Req 13.10).
- Refresh Lambda (`RustFunction`), EventBridge Scheduler `rate(24 hours)` (Req 9.1, 13.8); IAM scoped to `s3:GetObject`/`PutObject` on `siteBucket/data/prices.json`, `s3:GetObject`/`PutObject`/`ListBucket` on `dataBucket/history/*`, `cloudfront:CreateInvalidation` on the distribution, `secretsmanager:GetSecretValue` on `train-atlas/providers/*`, `sns:Publish` on the topic (Req 13.8, 13.9).
- SNS topic with email subscription from context `alertEmail`; `triggers.Trigger` invoking the Refresh Lambda once after the first `BucketDeployment` so `prices.json` exists.

## Data Models

Defined with `serde` + `schemars` in `crates/core/src/schema.rs`; JSON Schema emitted to `schema/`.

```rust
pub type IsoAlpha2 = String;      // ^[A-Z]{2}$, must exist in countries.json
pub struct HttpsUrl(String);      // parses as URL with scheme "https"
pub enum PartialDate { Year(i32), YearMonth(i32,u8), Full(NaiveDate) } // "YYYY" | "YYYY-MM" | "YYYY-MM-DD"

pub struct Country { pub code: IsoAlpha2, pub name: String, pub iso_numeric: String, pub flag: String }
pub struct Operator { pub id: String, pub name: String, pub homepage_url: HttpsUrl, pub countries: Vec<IsoAlpha2> }
pub struct Station { pub id: String, pub name: String, pub country: IsoAlpha2, pub lat: f64 /*-90..90*/, pub lon: f64 /*-180..180*/ }

pub enum TrainType { HighSpeed, Intercity, Regional, Sleeper, Luxury, Maglev, Commuter, Heritage }
pub struct ServiceClass { pub id: String, pub name: String, pub description: String, pub amenities: Vec<String> }

pub struct Train {
    pub id: String, pub slug: String, pub name: String, pub operator_id: String, pub r#type: TrainType,
    pub served_countries: Vec<IsoAlpha2>,
    pub top_speed_kmh: Option<u32>, pub introduced_year: Option<i32>,
    pub features: Vec<String>,
    pub service_classes: Vec<ServiceClass>,
    pub comfort: Option<Comfort>,         // rating 1..=5, source, source_url?
    pub route_ids: Vec<String>,
    pub booking_url: Option<HttpsUrl>,
    pub primary_currency: String,          // ISO 4217
    pub former_project_id: Option<String>, // Req 4.7
    pub source_url: HttpsUrl, pub last_verified: NaiveDate,
}

pub struct Route { pub id: String, pub train_id: String, pub station_ids: Vec<String> /*>=2 ordered*/, pub typical_duration_min: Option<u32> }

pub enum ProjectStatus { Announced, UnderConstruction, Testing, Delayed }
pub struct DevelopmentProject {
    pub id: String, pub slug: String, pub name: String, pub country: IsoAlpha2, pub sponsor: String,
    pub planned_type: TrainType, pub planned_top_speed_kmh: Option<u32>,
    pub endpoints: [String; 2], pub station_ids: Option<Vec<String>>,
    pub status: ProjectStatus,
    pub construction_start: Option<PartialDate>,
    pub planned_completion: Option<PartialDate>,
    pub original_planned_completion: Option<PartialDate>, // Req 4.4
    pub project_url: Option<HttpsUrl>,
    pub in_service_train_id: Option<String>,              // Req 4.7
    pub source_url: HttpsUrl, pub last_verified: NaiveDate,
}

pub enum AvailabilityStatus { Available, Limited, SoldOut, Unknown }
pub struct RawPriceRecord { pub route_id: String, pub service_class_id: String, pub currency: String,
    pub min: f64, pub max: Option<f64>, pub availability: AvailabilityStatus,
    pub promotion: Option<bool>, pub retrieved_at: Option<DateTime<Utc>> }
pub struct PriceRecord { /* validated: provider_id, retrieved_at set, promotion defaulted */ }
pub struct PublishedPrice { /* PriceRecord + is_deal, deal_reason, savings_pct?, median_min_30d? */ }
pub struct PriceDataset { pub schema_version: u8 /*=1*/, pub generated_at: DateTime<Utc>,
    pub deal_threshold_pct: f64 /*15*/, pub records: Vec<PublishedPrice> /* one per route|class */ }
pub struct HistorySnapshot { pub date: NaiveDate, pub records: Vec<PriceRecord> }

pub struct FilterState { pub q: Option<String>, pub country: Vec<IsoAlpha2>, pub r#type: Vec<TrainType>,
    pub min_speed_kmh: Option<u32>, pub availability: Vec<AvailabilityStatus>,
    pub sort: Option<SortKey>, pub dir: Option<SortDir> }

// A2UI contract
pub struct A2uiPayload { pub root: A2uiNode }               // application/a2ui+json
pub struct A2uiNode { pub component: A2uiComponent, pub props: serde_json::Value, pub children: Vec<A2uiNode> }
```

Record key: `format!("{route_id}|{service_class_id}")`.

`validate_catalog` reference checks: every `operator_id`, `route_ids[*]`, `station_ids[*]`, `served_countries[*]`, `country`, `former_project_id`, `in_service_train_id` resolves; `Route.train_id` back-references a Train that lists it; ids and slugs unique per collection.

`lowest_price_for_train` compares only records in the Train's `primary_currency`; if none, the lowest of the first currency in sorted order. No currency conversion anywhere.

### Deal detection

```
history = minimum prices for key over the 30 days before this run (excludes this run)
if record.promotion:                          -> Deal, reason Promotion
else if history.len() < 7:                     -> not a Deal
else:
  m = median(history)
  if record.min <= m * (1 - threshold/100):    -> Deal, reason PriceDrop,
                                                  savings_pct = round1((m - min)/m*100)
  else:                                        -> not a Deal
```

A record that is both a promotion and at least the threshold below the median is reported as `PriceDrop` with a savings percentage. `select_deals_page` returns `is_deal && !is_stale`, sorted by `savings_pct` descending, promotion-only deals (no `savings_pct`) after, by `min` ascending.

### A2UI mapping

`trains_to_a2ui` builds one `TrainCard` node per train (name, operator, type, top speed, lowest price via `PriceCell`, `DealBadge` when applicable, an `ExternalLink`-equivalent operator action), plus the indicative-price `Text` note. `country_to_a2ui` wraps a `CountrySummary` over train and project cards. `deals_to_a2ui` builds `DealBadge` + `PriceCell` rows. Every payload references only `A2uiComponent` variants and carries data only (Req 15.1, 15.2).

## Error Handling

| Situation | Behavior | Requirement |
|---|---|---|
| Catalog fails schema or reference check | Build fails; message per error `collection/id: field -> missing reference` | 11.2, 11.3 |
| Train attribute missing | "Not available" | 2.7 |
| Project date missing | "TBA"; sorts last | 4.5, 4.6 |
| No booking URL | Operator home page as "Operator website" | 5.5 |
| `prices.json` unreadable (site) | All prices "Price not available", status unknown; deals show "Prices are temporarily unavailable" | 3.5 |
| `prices.json` unreadable (MCP) | Tools return catalog data, no prices, status unknown; call still succeeds | 14.8 |
| Price older than 48 h | "price may be outdated"; excluded from `/deals` and from `list_deals` | 3.4, 10.7 |
| Provider fails / times out | Logged; previous records retained; partial-failure alert | 9.8 |
| All providers fail | Dataset and history untouched; no invalidation; all-failed alert | 9.9 |
| Invalid price record | Dropped; counted per reason in run report | 9.4 |
| Unregistered provider id | Logged and skipped | 9.3 |
| Unknown country/slug to an MCP tool | MCP tool error naming the missing reference | 14.9 |
| A2UI payload references unknown component | Renderer skips it, renders the rest | 15.5 |
| Invalidation call fails | 3 retries with backoff, then alert; data still correct after `max-age` | 9.7 |
| Unknown path | CloudFront returns `/404.html` status 404 | 13.11 |
| Secret in an error/log | Redacted | 13.9 |

## Testing Strategy

| Layer | Tool | Scope |
|---|---|---|
| Property tests | `proptest`, ≥256 cases each (≥100 required) | Pure logic in `crates/core` + the CloudFront Function handler (Properties 1–25) |
| Unit / example tests | Rust `#[test]` | Formatters, CuratedProvider, provider registry, A2UI mapping edge cases, MCP tool errors |
| Orchestrator integration | Rust tests with fake providers, in-memory storage, fake clock, mocked AWS | Publish, history append, invalidation, alerts (Req 9.6, 9.7, 9.9) |
| MCP integration | `rmcp` in-process client calling the server; assert tool results and `application/a2ui+json` payloads, `ui://` resource media type | Req 14.x, 15.1, 15.2 |
| Component tests | Dioxus component render tests | PriceCell badges/labels, BookingLink fallback, legend emphasis, empty state |
| A2UI renderer tests | Vitest + jsdom on the renderer bundle | Catalog components render, unknown component skipped, text-plus-color (Req 15.3, 15.5, 15.6) |
| Build-output tests | Rust test scanning `crates/site/dist` | External anchor attributes, page per country/train, stable URLs (Req 1.6, 2.1, 5.3) |
| End-to-end | Playwright (Chromium, WebKit, mobile) + `@axe-core/playwright` | Navigation, map keyboard/touch, filters + URL sync, viewports 320/768/1280/2560, WCAG 2.2 AA (Req 6, 8, 12) |
| MCP conformance | MCP Inspector / connector smoke against a deployed `/mcp` | Streamable HTTP handshake, tool list, A2UI render in an MCP Apps host (Req 14.1, 14.10) |
| Performance | Lighthouse CI, home page, mobile preset, perf ≥ 0.85 | Req 12.5 |
| Infrastructure | CDK `Template.fromStack` assertions | Bucket privacy/OAC, aliases, cert region, records, viewer protocol, headers, error responses, `/mcp*` behavior + origin, schedule, IAM | Req 13, 9.1 |
| Post-deploy smoke | `curl` against `anirab.com` | HTTPS/`www` redirect, security headers, 404 status, `prices.json` reachable, `POST /mcp` returns a JSON-RPC result |

UI rendering, CDK configuration, and side-effect paths use example, integration, and assertion tests instead of property tests. Each property test is tagged `// Feature: world-train-atlas, Property N`. `proptest` strategies live in `crates/core/tests/strategies.rs` and build referentially valid catalogs, datasets, histories, and filter states.

## Correctness Properties

### Property 1: Country index matches catalog

*For any* valid Catalog, the set of countries from `build_country_index` equals the set referenced by at least one Train's `served_countries` or Development_Project's `country`, and each entry's train and project counts equal the number of matching entries.

**Validates: Requirements 1.1, 1.2**

### Property 2: Country grouping is exact

*For any* valid Catalog and country code, `group_by_country` returns exactly the Trains whose `served_countries` contain the code and exactly the Development_Projects whose `country` equals it, with no cross-contamination.

**Validates: Requirements 1.4, 1.5**

### Property 3: Slugs are URL-safe and unique

*For any* list of distinct train names, `slugify` yields strings matching `^[a-z0-9]+(-[a-z0-9]+)*$`, and `validate_catalog` rejects any Catalog where two Trains share a slug.

**Validates: Requirements 2.1**

### Property 4: Speed conversion

*For any* speed 1..=1000 km/h, `kmh_to_mph` is within 0.5 of `kmh / 1.609344` and is monotonic non-decreasing.

**Validates: Requirements 2.2**

### Property 5: Staleness boundary

*For any* price and current time, `is_stale` is true iff `now - retrieved_at > 48h`.

**Validates: Requirements 3.4**

### Property 6: Lowest price is a true minimum

*For any* Train and dataset with at least one record for its routes in its `primary_currency`, `lowest_price_for_train` equals the `min` of one such record and is ≤ every such record's `min`.

**Validates: Requirements 3.6**

### Property 7: Development projects sorted by completion

*For any* list of projects, `sort_projects_by_completion` returns a permutation where dated projects are non-decreasing and undated ones come after.

**Validates: Requirements 4.5**

### Property 8: Only HTTPS external URLs validate

*For any* generated URL string, the `HttpsUrl` parser accepts it iff it parses as a URL whose scheme is `https`.

**Validates: Requirements 5.4**

### Property 9: Route geometry preserves every station in order

*For any* valid Route and station index, `route_to_geojson` yields one LineString whose coordinates equal the stations' coordinates in route order, and one Point per station carrying its name, including stations outside the page's country.

**Validates: Requirements 7.1, 7.2, 7.5**

### Property 10: Route colors are distinct

*For any* list of up to 12 distinct route ids, `assign_route_colors` assigns every id a color, no two share a color, and the assignment is deterministic.

**Validates: Requirements 7.3**

### Property 11: Search is complete and insensitive to case and diacritics

*For any* entries and query, every entry whose name, operator, country, or station name contains the normalized query is returned, no other is, and changing case or adding diacritics to the query leaves the result unchanged.

**Validates: Requirements 8.1**

### Property 12: Filters are sound and complete

*For any* trains and FilterState, every returned train satisfies all active filters and every satisfying input train is returned.

**Validates: Requirements 8.2**

### Property 13: Sorting orders a permutation

*For any* trains, key, and direction, `sort_trains` returns a permutation ordered by the key in that direction, with missing-value trains last.

**Validates: Requirements 8.3**

### Property 14: Filter state round-trips through the URL

*For any* valid FilterState, `query_to_filter_state(filter_state_to_query(s))` equals `s` after normalization (empty vecs dropped, vec values sorted).

**Validates: Requirements 8.4**

### Property 15: Every enabled provider is called once

*For any* set of registered providers and enabled/disabled config, a run calls `fetch_prices` exactly once per enabled registered provider and never on a disabled or unregistered one.

**Validates: Requirements 9.2**

### Property 16: Price record validation

*For any* generated raw record and catalog index, `validate_price_record` accepts iff route and class exist, `min >= 0`, `max` absent or `>= min`, and `currency` is a valid ISO 4217 code.

**Validates: Requirements 9.4**

### Property 17: Priority merge

*For any* set of successful provider results, `merge_by_priority` returns exactly one record per key in the union, from the highest-priority provider that returned the key.

**Validates: Requirements 9.5**

### Property 18: Failed providers keep previous records

*For any* previous dataset and split into succeeded/failed, every previous record attributed to a failed provider whose key no successful provider returned is present unchanged in the merge.

**Validates: Requirements 9.8**

### Property 19: Deal detection matches the reference rule

*For any* record, history, and threshold 1..=90, `detect_deal` marks a Deal iff the record is a promotion, or the history has ≥7 values and `min <= median(history) * (1 - threshold/100)`.

**Validates: Requirements 10.1, 10.2, 10.3**

### Property 20: Savings percentage is consistent

*For any* `PriceDrop` Deal, `savings_pct` equals `(median - min)/median*100` rounded to one decimal and is ≥ threshold − 0.05.

**Validates: Requirements 10.4**

### Property 21: Deals page contains exactly fresh deals in order

*For any* dataset and time, `select_deals_page` returns every fresh Deal, no other record, and orders records with `savings_pct` non-increasing before those without.

**Validates: Requirements 10.6, 10.7**

### Property 22: Catalog schema validation

*For any* generated valid Catalog, `validate_catalog` succeeds; and for any single schema-violating mutation (wrong type, out-of-range coordinate, comfort outside 1..=5, missing required field), it fails.

**Validates: Requirements 11.2**

### Property 23: Dangling references are reported by name

*For any* valid Catalog and any single injected reference to a non-existent country, operator, route, or station, `validate_catalog` fails with an error naming the entry and the missing id.

**Validates: Requirements 11.3**

### Property 24: www redirect preserves path and query

*For any* request to host `www.anirab.com` with any path and query, `handleRequest` returns a 301 whose `Location` is `https://anirab.com` plus the same path and an equivalent query; and for any request to `anirab.com` it returns a request, not a redirect; and it never rewrites or redirects `/mcp*`.

**Validates: Requirements 13.5**

### Property 25: A2UI payloads reference only catalog components and carry no code

*For any* list of trains, country, or deals input, the payload from `trains_to_a2ui`, `country_to_a2ui`, or `deals_to_a2ui` references only `A2uiComponent` variants, every node's `props` is JSON data (no function or script-bearing field), and every rendered Train node includes the indicative-price note and an operator link.

**Validates: Requirements 15.1, 15.2**

## Requirements Coverage

| Requirement | Covered by |
|---|---|
| 1.1–1.2 | `build_country_index`, Property 1 |
| 1.3, 1.6 | Country pages, e2e + build-output tests |
| 1.4–1.5 | `group_by_country`, Property 2 |
| 2.1 | `slugify`, Property 3, build-output test |
| 2.2 | Train page, `kmh_to_mph`, Property 4 |
| 2.3–2.6 | Train page components, component tests |
| 2.5, 4.2, 11.4, 11.5 | serde/schemars schema, Property 22 |
| 2.7, 4.6 | `format_optional`, `format_project_date`, unit tests |
| 3.1–3.3 | PriceCell, component tests |
| 3.4 | `is_stale`, Property 5 |
| 3.5 | `price_for`, fetch-failure handling, unit tests |
| 3.6 | `lowest_price_for_train`, Property 6 |
| 4.1, 4.3, 4.4 | `/in-development` page, component tests |
| 4.5 | `sort_projects_by_completion`, Property 7 |
| 4.7 | reference checks, Property 23 |
| 5.1, 5.2, 5.5 | BookingLink, ExternalLink, component tests |
| 5.3 | ExternalLink, build-output scan |
| 5.4 | `HttpsUrl`, Property 8 |
| 6.1–6.5 | WorldMap, CountryMap, e2e tests |
| 7.1, 7.2, 7.5 | `route_to_geojson`, Property 9 |
| 7.3 | `assign_route_colors`, Property 10 |
| 7.4, 7.6 | RouteMap legend + station list, component/e2e tests |
| 8.1 | `search`, Property 11 |
| 8.2 | `apply_filters`, Property 12 |
| 8.3 | `sort_trains`, Property 13 |
| 8.4 | URL helpers, Property 14 |
| 8.5 | TrainExplorer empty state, component test |
| 9.1 | Scheduler, CDK assertion |
| 9.2 | Orchestrator, Property 15 |
| 9.3 | Provider registry, unit test |
| 9.4 | `validate_price_record`, Property 16 |
| 9.5 | `merge_by_priority`, Property 17 |
| 9.6, 9.7, 9.9 | Orchestrator integration tests |
| 9.8 | `merge_by_priority`, Property 18 |
| 9.10 | CuratedProvider, unit test |
| 10.1–10.3 | `detect_deal`, Property 19 |
| 10.4 | `detect_deal`, Property 20 |
| 10.5 | PriceCell, component test |
| 10.6–10.7 | `select_deals_page`, Property 21 |
| 11.1 | Repository layout, schema export |
| 11.2 | `validate_catalog` in build, Property 22 |
| 11.3 | `validate_catalog`, Property 23 |
| 12.1–12.4, 12.6 | Tailwind responsive, maps, Playwright + axe |
| 12.5 | Lighthouse CI |
| 13.1–13.4, 13.6–13.11 | SiteStack, CDK assertions, post-deploy smoke |
| 13.5 | CloudFront Function, Property 24 |
| 13.12, 13.13 | MCP Lambda + Function URL origin, `/mcp*` behavior, CDK assertions |
| 14.1 | `rmcp` Streamable HTTP on Lambda, MCP conformance smoke |
| 14.2–14.6 | MCP tools reusing Core_Crate, MCP integration tests |
| 14.7 | Shared Core_Crate logic, MCP integration tests |
| 14.8 | MCP price-fetch fallback, unit test |
| 14.9 | MCP tool error paths, unit test |
| 14.10 | `ui://` resource registration, MCP integration test |
| 15.1–15.2 | `*_to_a2ui`, Property 25 |
| 15.3–15.6 | A2UI renderer bundle, renderer tests |
