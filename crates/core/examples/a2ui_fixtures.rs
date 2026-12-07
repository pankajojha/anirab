//! Writes A2UI renderer test fixtures from the real `atlas_core::a2ui`
//! builders, so the renderer tests (`a2ui-renderer/test/`) use the exact prop
//! names the MCP server emits.
//!
//! Usage (from the workspace root):
//!
//! ```sh
//! cargo run -p core --example a2ui_fixtures -- a2ui-renderer/test/fixtures
//! ```
//!
//! The catalog and prices below are a small fixed sample; `now` is fixed so
//! the output is deterministic.

use std::{fs, path::{Path, PathBuf}};

use atlas_core::a2ui::{
    country_to_a2ui, deals_to_a2ui, projects_to_a2ui, train_detail_to_a2ui, trains_to_a2ui, A2uiPayload,
};
use atlas_core::catalog::{validate_catalog, Catalog};
use atlas_core::deals::select_deals_page;
use atlas_core::filters::train_views;
use atlas_core::schema::{
    AvailabilityStatus, Comfort, ComfortRating, Country, DealReason, DevelopmentProject, HttpsUrl, IsoAlpha2,
    Operator, PartialDate, PriceDataset, PriceRecord, ProjectStatus, PublishedPrice, RawCatalog, Route,
    ServiceClass, Station, Train, TrainType,
};
use chrono::{DateTime, Duration, NaiveDate, TimeZone, Utc};

fn cc(s: &str) -> IsoAlpha2 {
    IsoAlpha2::parse(s).unwrap()
}

fn url(s: &str) -> HttpsUrl {
    HttpsUrl::parse(s).unwrap()
}

fn now() -> DateTime<Utc> {
    Utc.with_ymd_and_hms(2025, 1, 10, 0, 0, 0).unwrap()
}

fn class(id: &str, name: &str) -> ServiceClass {
    ServiceClass { id: id.into(), name: name.into(), description: "Reserved seats".into(), amenities: vec!["Wi-Fi".into(), "Power outlets".into()] }
}


fn train(id: &str, name: &str, countries: &[&str], routes: &[&str], booking: Option<&str>) -> Train {
    Train {
        id: id.into(),
        slug: id.into(),
        name: name.into(),
        operator_id: "op".into(),
        r#type: TrainType::HighSpeed,
        served_countries: countries.iter().map(|c| cc(c)).collect(),
        top_speed_kmh: Some(320),
        introduced_year: Some(2007),
        features: vec!["Wi-Fi".into(), "Dining car".into()],
        service_classes: vec![class("std", "Standard"), class("first", "First")],
        comfort: Some(Comfort { rating: ComfortRating::new(4).unwrap(), source: "Seat61".into(), source_url: None }),
        route_ids: routes.iter().map(|r| r.to_string()).collect(),
        booking_url: booking.map(url),
        primary_currency: "EUR".into(),
        former_project_id: None,
        source_url: url("https://example.com/"),
        last_verified: NaiveDate::from_ymd_opt(2025, 1, 1).unwrap(),
    }
}

fn catalog() -> Catalog {
    let station = |id: &str, name: &str, c: &str, lat: f64, lon: f64| Station { id: id.into(), name: name.into(), country: cc(c), lat, lon };
    let raw = RawCatalog {
        countries: vec![
            Country { code: cc("FR"), name: "France".into(), iso_numeric: "250".into(), flag: "🇫🇷".into() },
            Country { code: cc("DE"), name: "Germany".into(), iso_numeric: "276".into(), flag: "🇩🇪".into() },
        ],
        operators: vec![Operator {
            id: "op".into(),
            name: "Rail Co".into(),
            homepage_url: url("https://rail.example/"),
            countries: vec![cc("FR"), cc("DE")],
        }],
        stations: vec![
            station("par", "Paris Est", "FR", 48.8768, 2.3592),
            station("str", "Strasbourg", "FR", 48.5850, 7.7350),
            station("fra", "Frankfurt (Main) Hbf", "DE", 50.1071, 8.6638),
        ],
        trains: vec![
            train("tgv", "TGV inOui", &["FR", "DE"], &["r1"], Some("https://rail.example/book")),
            train("ice", "ICE 3", &["DE", "FR"], &["r2"], None),
        ],
        routes: vec![
            Route { id: "r1".into(), train_id: "tgv".into(), station_ids: vec!["par".into(), "str".into(), "fra".into()], typical_duration_min: Some(235) },
            Route { id: "r2".into(), train_id: "ice".into(), station_ids: vec!["fra".into(), "par".into()], typical_duration_min: None },
        ],
        development_projects: vec![DevelopmentProject {
            id: "lgv-so".into(),
            slug: "lgv-so".into(),
            name: "LGV Sud-Ouest".into(),
            country: cc("FR"),
            sponsor: "SNCF Réseau".into(),
            planned_type: TrainType::HighSpeed,
            planned_top_speed_kmh: Some(320),
            endpoints: ["Bordeaux".into(), "Toulouse".into()],
            station_ids: None,
            status: ProjectStatus::UnderConstruction,
            construction_start: Some(PartialDate::Year(2024)),
            planned_completion: Some(PartialDate::Year(2032)),
            original_planned_completion: Some(PartialDate::YearMonth(2030, 6)),
            project_url: Some(url("https://project.example/")),
            in_service_train_id: None,
            source_url: url("https://example.com/"),
            last_verified: NaiveDate::from_ymd_opt(2025, 1, 1).unwrap(),
        }],
    };
    validate_catalog(&raw).expect("valid fixture catalog")
}

fn price(route: &str, class: &str, min: f64, age_h: i64, availability: AvailabilityStatus, deal: Option<f64>) -> PublishedPrice {
    PublishedPrice {
        record: PriceRecord {
            route_id: route.into(),
            service_class_id: class.into(),
            currency: "EUR".into(),
            min,
            max: Some(min + 50.0),
            availability,
            promotion: false,
            provider_id: "curated".into(),
            retrieved_at: now() - Duration::hours(age_h),
        },
        is_deal: deal.is_some(),
        deal_reason: deal.map(|_| DealReason::PriceDrop),
        savings_pct: deal,
        median_min_30d: None,
    }
}

fn dataset() -> PriceDataset {
    PriceDataset {
        schema_version: 1,
        generated_at: now(),
        deal_threshold_pct: 15.0,
        records: vec![
            price("r1", "std", 39.0, 1, AvailabilityStatus::Available, Some(22.0)),
            price("r1", "first", 89.0, 72, AvailabilityStatus::Limited, None),
            price("r2", "std", 29.0, 2, AvailabilityStatus::SoldOut, Some(31.0)),
        ],
    }
}

fn write(dir: &Path, name: &str, p: &A2uiPayload) {
    let path = dir.join(name);
    let mut s = serde_json::to_string_pretty(p).unwrap();
    s.push('\n');
    fs::write(&path, s).unwrap();
    println!("wrote {}", path.display());
}

fn main() {
    let dir: PathBuf = std::env::args().nth(1).unwrap_or_else(|| "a2ui-renderer/test/fixtures".into()).into();
    fs::create_dir_all(&dir).unwrap();
    let cat = catalog();
    let ds = dataset();
    let n = now();

    write(&dir, "trains.json", &trains_to_a2ui(&train_views(&cat, Some(&ds), n), Some(&ds), n));
    write(&dir, "trains-no-prices.json", &trains_to_a2ui(&train_views(&cat, None, n), None, n));
    write(&dir, "country-fr.json", &country_to_a2ui(&cc("FR"), &cat, Some(&ds), n).unwrap());
    write(&dir, "train-tgv.json", &train_detail_to_a2ui("tgv", &cat, Some(&ds), n).unwrap());
    write(&dir, "deals.json", &deals_to_a2ui(&select_deals_page(&ds, n), Some(&cat), n));
    write(&dir, "projects.json", &projects_to_a2ui(cat.development_projects(), &cat));
}
