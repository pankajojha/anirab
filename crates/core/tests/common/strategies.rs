//! proptest strategies for referentially valid catalogs, price records,
//! price datasets, price histories, and filter states.
//!
//! # Reuse pattern
//!
//! This file lives in `tests/common/`, which Cargo does not build as a test
//! target. An integration test file in `tests/` pulls it in with:
//!
//! ```ignore
//! mod common;
//! use common::strategies::*;
//! ```
//!
//! `tests/strategies.rs` does exactly that and holds the smoke property that
//! every generated catalog passes `validate_catalog`.
//!
//! # How catalogs are built
//!
//! Strategies generate a *plan* made of `proptest::sample::Index` values and
//! plain field values, then [`build_catalog`] turns the plan into a
//! [`RawCatalog`]. Indexes are resolved against the collections built so far,
//! so every reference points at an entry that exists. Ids are positional
//! (`op-0`, `st-3`, `train-1`, `rt-1-0`, `proj-2`), which makes them unique,
//! and slugs are `{ascii-base}-{n}`, which makes them unique and URL-safe.
//! Train / Development_Project links are set on both sides (two-way), or only
//! as `Train.former_project_id` with the project's `in_service_train_id`
//! left empty (one-way), which `validate_catalog` also accepts.
//!
//! Prices are always strictly positive so medians of histories are positive.
//! Currencies come from [`CURRENCIES`], a set of real ISO 4217 codes.

use std::collections::BTreeSet;

use atlas_core::catalog::{validate_catalog, Catalog};
use atlas_core::schema::{
    AvailabilityStatus, Comfort, ComfortRating, Country, DealReason, DevelopmentProject,
    FilterState, HistorySnapshot, HttpsUrl, IsoAlpha2, Operator, PartialDate, PriceDataset,
    PriceRecord, ProjectStatus, PublishedPrice, RawCatalog, RawPriceRecord, Route, ServiceClass,
    SortDir, SortKey, Station, Train, TrainType,
};
use atlas_core::PRICE_DATASET_SCHEMA_VERSION;
use chrono::{DateTime, Duration, NaiveDate, TimeZone, Utc};
use proptest::prelude::*;
use proptest::sample::{select, subsequence, Index};

// ---------------------------------------------------------------------------
// Fixed pools
// ---------------------------------------------------------------------------

/// Real countries: (alpha-2, name, ISO numeric, flag).
pub const COUNTRIES: &[(&str, &str, &str, &str)] = &[
    ("JP", "Japan", "392", "🇯🇵"),
    ("FR", "France", "250", "🇫🇷"),
    ("DE", "Germany", "276", "🇩🇪"),
    ("IT", "Italy", "380", "🇮🇹"),
    ("ES", "Spain", "724", "🇪🇸"),
    ("GB", "United Kingdom", "826", "🇬🇧"),
    ("CH", "Switzerland", "756", "🇨🇭"),
    ("IN", "India", "356", "🇮🇳"),
    ("CN", "China", "156", "🇨🇳"),
    ("KR", "South Korea", "410", "🇰🇷"),
    ("US", "United States", "840", "🇺🇸"),
    ("AT", "Austria", "040", "🇦🇹"),
];

/// Real ISO 4217 codes.
pub const CURRENCIES: &[&str] = &["EUR", "JPY", "USD", "GBP", "CHF", "INR", "KRW", "CNY"];

/// Train names (some with diacritics) and the ASCII base used for slugs.
pub const TRAIN_NAMES: &[(&str, &str)] = &[
    ("Shinkansen N700S", "shinkansen-n700s"),
    ("Eurostar", "eurostar"),
    ("Frecciarossa 1000", "frecciarossa-1000"),
    ("TGV Inoui", "tgv-inoui"),
    ("Glacier Express", "glacier-express"),
    ("Vande Bharat Express", "vande-bharat-express"),
    ("KTX-Sancheon", "ktx-sancheon"),
    ("Fuxing Hao", "fuxing-hao"),
    ("Railjet", "railjet"),
    ("AVE Série 103", "ave-serie-103"),
    ("Nightjet Österreich", "nightjet-osterreich"),
    ("Acela", "acela"),
];

/// Station names, some with diacritics.
pub const STATION_NAMES: &[&str] = &[
    "Tōkyō", "Nagoya", "Shin-Ōsaka", "Paris Gare du Nord", "London St Pancras", "Zürich HB",
    "München Hbf", "Milano Centrale", "Roma Termini", "Madrid Atocha", "Sevilla Santa Justa",
    "New Delhi", "Varanasi", "Beijing South", "Shanghai Hongqiao", "Seoul", "Busan",
    "Wien Hbf", "Zermatt", "St. Moritz", "Boston South", "Penn Station",
];

pub const PROJECT_NAMES: &[(&str, &str)] = &[
    ("Chūō Shinkansen", "chuo-shinkansen"),
    ("HS2", "hs2"),
    ("Mumbai–Ahmedabad HSR", "mumbai-ahmedabad-hsr"),
    ("Brightline West", "brightline-west"),
    ("Lyon–Turin", "lyon-turin"),
    ("Rail Baltica", "rail-baltica"),
];

pub const FEATURES: &[&str] = &[
    "Wi-Fi", "Power outlets", "Dining car", "Sleeper berths", "Accessibility support",
    "Luggage racks", "Quiet car",
];

/// Service classes: (id, name).
pub const SERVICE_CLASSES: &[(&str, &str)] = &[
    ("standard", "Standard"),
    ("first", "First"),
    ("business", "Business"),
    ("sleeper", "Sleeper berth"),
];

pub const PROVIDER_IDS: &[&str] = &["curated", "partner-a", "partner-b"];

/// Fixed "current time" that generated timestamps are relative to.
pub fn reference_now() -> DateTime<Utc> {
    Utc.with_ymd_and_hms(2025, 6, 1, 12, 0, 0).unwrap()
}

fn cc(s: &str) -> IsoAlpha2 {
    IsoAlpha2::parse(s).expect("pool codes are valid")
}

fn https(path: &str) -> HttpsUrl {
    HttpsUrl::parse(&format!("https://example.com/{path}")).expect("valid https url")
}

// ---------------------------------------------------------------------------
// Leaf strategies
// ---------------------------------------------------------------------------

pub fn arb_train_type() -> impl Strategy<Value = TrainType> {
    select(TrainType::ALL.to_vec())
}

pub fn arb_availability() -> impl Strategy<Value = AvailabilityStatus> {
    select(AvailabilityStatus::ALL.to_vec())
}

pub fn arb_project_status() -> impl Strategy<Value = ProjectStatus> {
    prop_oneof![
        Just(ProjectStatus::Announced),
        Just(ProjectStatus::UnderConstruction),
        Just(ProjectStatus::Testing),
        Just(ProjectStatus::Delayed),
    ]
}

pub fn arb_sort_key() -> impl Strategy<Value = SortKey> {
    prop_oneof![Just(SortKey::Name), Just(SortKey::Speed), Just(SortKey::Price)]
}

pub fn arb_sort_dir() -> impl Strategy<Value = SortDir> {
    prop_oneof![Just(SortDir::Asc), Just(SortDir::Desc)]
}

pub fn arb_currency() -> impl Strategy<Value = String> {
    select(CURRENCIES).prop_map(str::to_owned)
}

pub fn arb_naive_date() -> impl Strategy<Value = NaiveDate> {
    (0i64..2500).prop_map(|d| NaiveDate::from_ymd_opt(2020, 1, 1).unwrap() + Duration::days(d))
}

pub fn arb_partial_date() -> impl Strategy<Value = PartialDate> {
    prop_oneof![
        (2000i32..=2045).prop_map(PartialDate::Year),
        (2000i32..=2045, 1u8..=12).prop_map(|(y, m)| PartialDate::YearMonth(y, m)),
        (2000i32..=2045, 1u32..=12, 1u32..=28)
            .prop_map(|(y, m, d)| PartialDate::Full(NaiveDate::from_ymd_opt(y, m, d).unwrap())),
    ]
}

/// A strictly positive price.
pub fn arb_price() -> impl Strategy<Value = f64> {
    (1u32..=500_000).prop_map(|c| f64::from(c) / 100.0)
}

/// A timestamp within 96 hours before [`reference_now`], so it falls on
/// both sides of the 48-hour staleness boundary.
pub fn arb_retrieved_at() -> impl Strategy<Value = DateTime<Utc>> {
    (0i64..=96 * 3600).prop_map(|s| reference_now() - Duration::seconds(s))
}

// ---------------------------------------------------------------------------
// Catalog plan
// ---------------------------------------------------------------------------

#[derive(Debug, Clone)]
pub struct StationPlan {
    pub country: Index,
    pub name: Index,
    pub lat: f64,
    pub lon: f64,
}

#[derive(Debug, Clone)]
pub struct TrainPlan {
    pub name: Index,
    pub operator: Index,
    pub r#type: TrainType,
    pub served: Vec<Index>,
    pub top_speed_kmh: Option<u32>,
    pub introduced_year: Option<i32>,
    pub features: Vec<&'static str>,
    pub classes: Vec<(&'static str, &'static str)>,
    pub comfort: Option<(u8, bool)>,
    /// One entry per route; each lists station indexes (2..=6).
    pub routes: Vec<Vec<Index>>,
    pub durations: Vec<Option<u32>>,
    pub booking_url: bool,
    pub currency: Index,
    pub last_verified: NaiveDate,
}

#[derive(Debug, Clone)]
pub enum ProjectLink {
    None,
    /// Both `in_service_train_id` and the train's `former_project_id` set.
    TwoWay(Index),
    /// Only the train's `former_project_id` set.
    OneWay(Index),
}

#[derive(Debug, Clone)]
pub struct ProjectPlan {
    pub name: Index,
    pub country: Index,
    pub planned_type: TrainType,
    pub planned_top_speed_kmh: Option<u32>,
    pub endpoints: (Index, Index),
    pub stations: Option<Vec<Index>>,
    pub status: ProjectStatus,
    pub construction_start: Option<PartialDate>,
    pub planned_completion: Option<PartialDate>,
    pub original_planned_completion: Option<PartialDate>,
    pub project_url: bool,
    pub link: ProjectLink,
    pub last_verified: NaiveDate,
}

#[derive(Debug, Clone)]
pub struct CatalogPlan {
    pub countries: Vec<(&'static str, &'static str, &'static str, &'static str)>,
    /// Per operator, indexes into `countries`.
    pub operators: Vec<Vec<Index>>,
    pub stations: Vec<StationPlan>,
    pub trains: Vec<TrainPlan>,
    pub projects: Vec<ProjectPlan>,
}

fn arb_station_plan() -> impl Strategy<Value = StationPlan> {
    (any::<Index>(), any::<Index>(), -90.0f64..=90.0, -180.0f64..=180.0)
        .prop_map(|(country, name, lat, lon)| StationPlan { country, name, lat, lon })
}

fn arb_train_plan() -> impl Strategy<Value = TrainPlan> {
    let identity = (
        any::<Index>(),
        any::<Index>(),
        arb_train_type(),
        prop::collection::vec(any::<Index>(), 1..=3),
        prop::option::of(30u32..=600),
        prop::option::of(1960i32..=2025),
    );
    let details = (
        subsequence(FEATURES, 0..=FEATURES.len()),
        subsequence(SERVICE_CLASSES, 1..=SERVICE_CLASSES.len()),
        prop::option::of((1u8..=5, any::<bool>())),
        prop::collection::vec(prop::collection::vec(any::<Index>(), 2..=6), 0..=3),
        prop::collection::vec(prop::option::of(10u32..=1500), 3),
        any::<bool>(),
        any::<Index>(),
        arb_naive_date(),
    );
    (identity, details).prop_map(
        |(
            (name, operator, r#type, served, top_speed_kmh, introduced_year),
            (features, classes, comfort, routes, durations, booking_url, currency, last_verified),
        )| TrainPlan {
            name,
            operator,
            r#type,
            served,
            top_speed_kmh,
            introduced_year,
            features,
            classes,
            comfort,
            routes,
            durations,
            booking_url,
            currency,
            last_verified,
        },
    )
}

fn arb_project_link() -> impl Strategy<Value = ProjectLink> {
    prop_oneof![
        2 => Just(ProjectLink::None),
        1 => any::<Index>().prop_map(ProjectLink::TwoWay),
        1 => any::<Index>().prop_map(ProjectLink::OneWay),
    ]
}

fn arb_project_plan() -> impl Strategy<Value = ProjectPlan> {
    let a = (
        any::<Index>(),
        any::<Index>(),
        arb_train_type(),
        prop::option::of(100u32..=650),
        (any::<Index>(), any::<Index>()),
        prop::option::of(prop::collection::vec(any::<Index>(), 2..=5)),
        arb_project_status(),
    );
    let b = (
        prop::option::of(arb_partial_date()),
        prop::option::of(arb_partial_date()),
        prop::option::of(arb_partial_date()),
        any::<bool>(),
        arb_project_link(),
        arb_naive_date(),
    );
    (a, b).prop_map(
        |(
            (name, country, planned_type, planned_top_speed_kmh, endpoints, stations, status),
            (construction_start, planned_completion, original_planned_completion, project_url, link, last_verified),
        )| ProjectPlan {
            name,
            country,
            planned_type,
            planned_top_speed_kmh,
            endpoints,
            stations,
            status,
            construction_start,
            planned_completion,
            original_planned_completion,
            project_url,
            link,
            last_verified,
        },
    )
}

/// Plan with at least `min_trains` trains.
pub fn arb_catalog_plan(min_trains: usize) -> impl Strategy<Value = CatalogPlan> {
    (
        subsequence(COUNTRIES, 1..=8),
        prop::collection::vec(prop::collection::vec(any::<Index>(), 1..=3), 1..=4),
        prop::collection::vec(arb_station_plan(), 2..=12),
        prop::collection::vec(arb_train_plan(), min_trains..=min_trains.max(6)),
        prop::collection::vec(arb_project_plan(), 0..=4),
    )
        .prop_map(|(countries, operators, stations, trains, projects)| CatalogPlan {
            countries,
            operators,
            stations,
            trains,
            projects,
        })
}

fn dedup_codes(countries: &[Country], picks: &[Index]) -> Vec<IsoAlpha2> {
    let set: BTreeSet<IsoAlpha2> =
        picks.iter().map(|i| countries[i.index(countries.len())].code.clone()).collect();
    set.into_iter().collect()
}

/// Turns a plan into a referentially valid [`RawCatalog`].
pub fn build_catalog(plan: &CatalogPlan) -> RawCatalog {
    let countries: Vec<Country> = plan
        .countries
        .iter()
        .map(|&(code, name, numeric, flag)| Country {
            code: cc(code),
            name: name.into(),
            iso_numeric: numeric.into(),
            flag: flag.into(),
        })
        .collect();

    let operators: Vec<Operator> = plan
        .operators
        .iter()
        .enumerate()
        .map(|(i, picks)| Operator {
            id: format!("op-{i}"),
            name: format!("Operator {i}"),
            homepage_url: https(&format!("operators/op-{i}")),
            countries: dedup_codes(&countries, picks),
        })
        .collect();

    let stations: Vec<Station> = plan
        .stations
        .iter()
        .enumerate()
        .map(|(i, s)| Station {
            id: format!("st-{i}"),
            name: format!("{} {i}", STATION_NAMES[s.name.index(STATION_NAMES.len())]),
            country: countries[s.country.index(countries.len())].code.clone(),
            lat: s.lat,
            lon: s.lon,
        })
        .collect();

    let mut trains = Vec::with_capacity(plan.trains.len());
    let mut routes = Vec::new();
    for (ti, t) in plan.trains.iter().enumerate() {
        let id = format!("train-{ti}");
        let (name, slug_base) = TRAIN_NAMES[t.name.index(TRAIN_NAMES.len())];
        let mut route_ids = Vec::with_capacity(t.routes.len());
        for (ri, picks) in t.routes.iter().enumerate() {
            let rid = format!("rt-{ti}-{ri}");
            routes.push(Route {
                id: rid.clone(),
                train_id: id.clone(),
                station_ids: picks.iter().map(|p| stations[p.index(stations.len())].id.clone()).collect(),
                typical_duration_min: t.durations[ri % t.durations.len()],
            });
            route_ids.push(rid);
        }
        trains.push(Train {
            id: id.clone(),
            slug: format!("{slug_base}-{ti}"),
            name: format!("{name} {ti}"),
            operator_id: operators[t.operator.index(operators.len())].id.clone(),
            r#type: t.r#type,
            served_countries: dedup_codes(&countries, &t.served),
            top_speed_kmh: t.top_speed_kmh,
            introduced_year: t.introduced_year,
            features: t.features.iter().map(|f| f.to_string()).collect(),
            service_classes: t
                .classes
                .iter()
                .map(|&(cid, cname)| ServiceClass {
                    id: cid.into(),
                    name: cname.into(),
                    description: format!("{cname} class"),
                    amenities: vec![],
                })
                .collect(),
            comfort: t.comfort.map(|(rating, with_url)| Comfort {
                rating: ComfortRating::new(rating).unwrap(),
                source: "Editorial".into(),
                source_url: with_url.then(|| https(&format!("reviews/{id}"))),
            }),
            route_ids,
            booking_url: t.booking_url.then(|| https(&format!("book/{id}"))),
            primary_currency: CURRENCIES[t.currency.index(CURRENCIES.len())].into(),
            former_project_id: None,
            source_url: https(&format!("sources/{id}")),
            last_verified: t.last_verified,
        });
    }

    let mut projects = Vec::with_capacity(plan.projects.len());
    for (pi, p) in plan.projects.iter().enumerate() {
        let id = format!("proj-{pi}");
        let (name, slug_base) = PROJECT_NAMES[p.name.index(PROJECT_NAMES.len())];
        let mut in_service_train_id = None;
        // Link only to a train not yet linked to another project.
        let link = match &p.link {
            ProjectLink::TwoWay(i) | ProjectLink::OneWay(i) if !trains.is_empty() => {
                let t = i.index(trains.len());
                trains[t].former_project_id.is_none().then_some((t, matches!(p.link, ProjectLink::TwoWay(_))))
            }
            _ => None,
        };
        if let Some((t, two_way)) = link {
            trains[t].former_project_id = Some(id.clone());
            if two_way {
                in_service_train_id = Some(trains[t].id.clone());
            }
        }
        let station_name = |i: &Index| STATION_NAMES[i.index(STATION_NAMES.len())].to_string();
        projects.push(DevelopmentProject {
            id: id.clone(),
            slug: format!("{slug_base}-{pi}"),
            name: format!("{name} {pi}"),
            country: countries[p.country.index(countries.len())].code.clone(),
            sponsor: format!("Authority {pi}"),
            planned_type: p.planned_type,
            planned_top_speed_kmh: p.planned_top_speed_kmh,
            endpoints: [station_name(&p.endpoints.0), station_name(&p.endpoints.1)],
            station_ids: p
                .stations
                .as_ref()
                .map(|v| v.iter().map(|s| stations[s.index(stations.len())].id.clone()).collect()),
            status: p.status,
            construction_start: p.construction_start,
            planned_completion: p.planned_completion,
            original_planned_completion: p
                .planned_completion
                .and(p.original_planned_completion),
            project_url: p.project_url.then(|| https(&format!("projects/{id}"))),
            in_service_train_id,
            source_url: https(&format!("sources/{id}")),
            last_verified: p.last_verified,
        });
    }

    RawCatalog { countries, operators, stations, trains, routes, development_projects: projects }
}

// ---------------------------------------------------------------------------
// Catalog strategies
// ---------------------------------------------------------------------------

/// A referentially valid raw catalog (0..=6 trains).
pub fn arb_raw_catalog() -> impl Strategy<Value = RawCatalog> {
    arb_catalog_plan(0).prop_map(|p| build_catalog(&p))
}

/// A referentially valid raw catalog with at least `min_trains` trains.
pub fn arb_raw_catalog_with_trains(min_trains: usize) -> impl Strategy<Value = RawCatalog> {
    arb_catalog_plan(min_trains).prop_map(|p| build_catalog(&p))
}

fn validated(raw: RawCatalog) -> Catalog {
    validate_catalog(&raw).unwrap_or_else(|e| panic!("generated catalog is invalid: {e:#?}"))
}

/// A validated [`Catalog`].
pub fn arb_catalog() -> impl Strategy<Value = Catalog> {
    arb_raw_catalog().prop_map(validated)
}

/// A validated catalog with at least one (route, service class) key to price.
pub fn arb_priced_catalog() -> impl Strategy<Value = Catalog> {
    arb_raw_catalog_with_trains(1)
        .prop_filter("needs a priceable route", |raw| raw.trains.iter().any(|t| !t.route_ids.is_empty()))
        .prop_map(validated)
}

/// Every (route id, service class id) pair the catalog can price, in a
/// stable order.
pub fn price_keys(catalog: &Catalog) -> Vec<(String, String)> {
    let mut keys = Vec::new();
    for r in catalog.routes() {
        if let Some(t) = catalog.train(&r.train_id) {
            for c in &t.service_classes {
                keys.push((r.id.clone(), c.id.clone()));
            }
        }
    }
    keys
}

fn primary_currency_of(catalog: &Catalog, route_id: &str) -> String {
    catalog
        .route(route_id)
        .and_then(|r| catalog.train(&r.train_id))
        .map(|t| t.primary_currency.clone())
        .unwrap_or_else(|| "EUR".into())
}

// ---------------------------------------------------------------------------
// Price strategies
// ---------------------------------------------------------------------------

/// Currency: the train's primary currency 3 times in 4, otherwise any pool code.
fn arb_currency_for(primary: String) -> impl Strategy<Value = String> {
    prop_oneof![3 => Just(primary), 1 => arb_currency()]
}

/// `(min, max)` with `0 < min` and `max >= min` when present.
pub fn arb_min_max() -> impl Strategy<Value = (f64, Option<f64>)> {
    (arb_price(), prop::option::of(0u32..=200_000))
        .prop_map(|(min, extra)| (min, extra.map(|e| min + f64::from(e) / 100.0)))
}

/// A validated [`PriceRecord`] for the given key.
pub fn arb_price_record_for(
    catalog: &Catalog,
    route_id: String,
    service_class_id: String,
) -> impl Strategy<Value = PriceRecord> {
    let currency = arb_currency_for(primary_currency_of(catalog, &route_id));
    (
        currency,
        arb_min_max(),
        arb_availability(),
        any::<bool>(),
        select(PROVIDER_IDS),
        arb_retrieved_at(),
    )
        .prop_map(move |(currency, (min, max), availability, promotion, provider, retrieved_at)| PriceRecord {
            route_id: route_id.clone(),
            service_class_id: service_class_id.clone(),
            currency,
            min,
            max,
            availability,
            promotion,
            provider_id: provider.to_owned(),
            retrieved_at,
        })
}

/// A validated [`PriceRecord`] for any key of `catalog` (which must have keys).
pub fn arb_price_record(catalog: &Catalog) -> impl Strategy<Value = PriceRecord> {
    let catalog = catalog.clone();
    select(price_keys(&catalog)).prop_flat_map(move |(r, c)| arb_price_record_for(&catalog, r, c))
}

/// A [`RawPriceRecord`] that `validate_price_record` should accept: known
/// key, positive prices, real ISO 4217 currency.
pub fn arb_valid_raw_price_record(catalog: &Catalog) -> impl Strategy<Value = RawPriceRecord> {
    (arb_price_record(catalog), prop::option::of(any::<bool>()), any::<bool>()).prop_map(
        |(r, promotion, has_time)| RawPriceRecord {
            route_id: r.route_id,
            service_class_id: r.service_class_id,
            currency: r.currency,
            min: r.min,
            max: r.max,
            availability: r.availability,
            promotion,
            retrieved_at: has_time.then_some(r.retrieved_at),
        },
    )
}

/// A [`RawPriceRecord`] that may be valid or invalid: unknown route or
/// class, negative min, max below min, or a malformed / unknown currency.
pub fn arb_any_raw_price_record(catalog: &Catalog) -> impl Strategy<Value = RawPriceRecord> {
    let routes: Vec<String> = catalog.routes().iter().map(|r| r.id.clone()).collect();
    let route = prop_oneof![
        4 => select(routes),
        1 => Just("rt-unknown".to_owned()),
    ];
    let class = prop_oneof![
        4 => select(SERVICE_CLASSES).prop_map(|(id, _)| id.to_owned()),
        1 => Just("no-such-class".to_owned()),
    ];
    let currency = prop_oneof![
        4 => arb_currency(),
        1 => prop_oneof![Just("eur".to_owned()), Just("EU".to_owned()), Just("XYZ".to_owned()), Just("EURO".to_owned()), Just(String::new())],
    ];
    let min = prop_oneof![4 => arb_price(), 1 => Just(0.0), 1 => (1u32..=10_000).prop_map(|c| -f64::from(c) / 100.0)];
    let max_delta = prop::option::of((-10_000i32..=200_000).prop_map(|c| f64::from(c) / 100.0));
    (
        route,
        class,
        currency,
        min,
        max_delta,
        arb_availability(),
        prop::option::of(any::<bool>()),
        prop::option::of(arb_retrieved_at()),
    )
        .prop_map(|(route_id, service_class_id, currency, min, delta, availability, promotion, retrieved_at)| {
            RawPriceRecord {
                route_id,
                service_class_id,
                currency,
                min,
                max: delta.map(|d| min + d),
                availability,
                promotion,
                retrieved_at,
            }
        })
}

/// Deal fields consistent with `record`: no deal, a promotion deal, or a
/// price-drop deal whose median and rounded savings match `min`.
pub fn arb_published_price_from(record: PriceRecord) -> impl Strategy<Value = PublishedPrice> {
    let kind = prop_oneof![
        2 => Just(None),
        1 => Just(Some(DealReason::Promotion)),
        1 => Just(Some(DealReason::PriceDrop)),
    ];
    (kind, 1u32..=900).prop_map(move |(reason, savings_tenths)| {
        let mut record = record.clone();
        match reason {
            None => PublishedPrice { record, is_deal: false, deal_reason: None, savings_pct: None, median_min_30d: None },
            Some(DealReason::Promotion) => {
                record.promotion = true;
                PublishedPrice {
                    record,
                    is_deal: true,
                    deal_reason: Some(DealReason::Promotion),
                    savings_pct: None,
                    median_min_30d: None,
                }
            }
            Some(DealReason::PriceDrop) => {
                let savings = f64::from(savings_tenths) / 10.0;
                let median = record.min / (1.0 - savings / 100.0);
                let savings_pct = ((median - record.min) / median * 1000.0).round() / 10.0;
                PublishedPrice {
                    record,
                    is_deal: true,
                    deal_reason: Some(DealReason::PriceDrop),
                    savings_pct: Some(savings_pct),
                    median_min_30d: Some(median),
                }
            }
        }
    })
}

/// A [`PriceDataset`] for `catalog` with at most one record per key.
pub fn arb_price_dataset(catalog: &Catalog) -> impl Strategy<Value = PriceDataset> {
    let catalog = catalog.clone();
    let keys = price_keys(&catalog);
    let n = keys.len();
    (subsequence(keys, 0..=n), 1u32..=90, arb_retrieved_at()).prop_flat_map(move |(keys, threshold, generated_at)| {
        let records: Vec<_> = keys
            .into_iter()
            .map(|(r, c)| arb_price_record_for(&catalog, r, c).prop_flat_map(arb_published_price_from))
            .collect();
        records.prop_map(move |records| PriceDataset {
            schema_version: PRICE_DATASET_SCHEMA_VERSION,
            generated_at: generated_at.max(reference_now() - Duration::hours(1)),
            deal_threshold_pct: f64::from(threshold),
            records,
        })
    })
}

/// A catalog paired with a dataset keyed to it.
pub fn arb_catalog_and_dataset() -> impl Strategy<Value = (Catalog, PriceDataset)> {
    arb_priced_catalog().prop_flat_map(|c| {
        let ds = arb_price_dataset(&c);
        (Just(c), ds)
    })
}

// ---------------------------------------------------------------------------
// Price history
// ---------------------------------------------------------------------------

/// 30-day history of minimum prices for one key: 0..=30 positive values, so
/// both sides of the 7-value rule are covered and medians are positive.
pub fn arb_history_values() -> impl Strategy<Value = Vec<f64>> {
    prop::collection::vec(arb_price(), 0..=30)
}

/// Daily snapshots on distinct dates within the 30 days before
/// [`reference_now`], newest first. Each holds at most one record per key.
pub fn arb_history(catalog: &Catalog) -> impl Strategy<Value = Vec<HistorySnapshot>> {
    let catalog = catalog.clone();
    let keys = price_keys(&catalog);
    let n = keys.len();
    let today = reference_now().date_naive();
    subsequence((1i64..=30).collect::<Vec<_>>(), 0..=30).prop_flat_map(move |days| {
        let snapshots: Vec<_> = days
            .into_iter()
            .map(|d| {
                let catalog = catalog.clone();
                let date = today - Duration::days(d);
                subsequence(keys.clone(), 0..=n).prop_flat_map(move |ks| {
                    let records: Vec<_> = ks
                        .into_iter()
                        .map(|(r, c)| {
                            arb_price_record_for(&catalog, r, c).prop_map(move |mut rec| {
                                rec.retrieved_at = Utc.from_utc_datetime(&date.and_hms_opt(6, 0, 0).unwrap());
                                rec
                            })
                        })
                        .collect();
                    records.prop_map(move |records| HistorySnapshot { date, records })
                })
            })
            .collect();
        snapshots
    })
}

// ---------------------------------------------------------------------------
// Filter state
// ---------------------------------------------------------------------------

/// Search text: empty, plain words, words with diacritics and spaces, or
/// characters that need URL escaping.
pub fn arb_query_text() -> impl Strategy<Value = String> {
    prop_oneof![
        Just(String::new()),
        select(TRAIN_NAMES).prop_map(|(n, _)| n.to_owned()),
        select(STATION_NAMES).prop_map(str::to_owned),
        "[a-zA-Z0-9 &=+%?#,éüøÖ]{1,12}",
    ]
}

/// Any [`FilterState`]; list fields may hold duplicates and be unsorted.
pub fn arb_filter_state() -> impl Strategy<Value = FilterState> {
    let codes: Vec<IsoAlpha2> = COUNTRIES.iter().map(|c| cc(c.0)).collect();
    (
        prop::option::of(arb_query_text()),
        prop::collection::vec(select(codes), 0..=3),
        prop::collection::vec(arb_train_type(), 0..=3),
        prop::option::of(0u32..=700),
        prop::collection::vec(arb_availability(), 0..=3),
        prop::option::of(arb_sort_key()),
        prop::option::of(arb_sort_dir()),
    )
        .prop_map(|(q, country, r#type, min_speed_kmh, availability, sort, dir)| FilterState {
            q,
            country,
            r#type,
            min_speed_kmh,
            availability,
            sort,
            dir,
        })
}
