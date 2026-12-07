//! Checks the repository's `data/curated-prices.json` against the repository
//! Catalog: every record must pass `validate_price_record`, use its train's
//! primary currency, carry a source note with an https source URL, and keys
//! (route|class) must be unique.
//!
//! **Validates: Requirements 9.10**
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use atlas_core::catalog::{validate_catalog, Catalog};
use atlas_core::prices::validate_price_record;
use atlas_core::schema::{RawCatalog, RawPriceRecord};

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn load_catalog() -> Catalog {
    let dir = repo_root().join("data/catalog");
    let raw = RawCatalog::from_json_files(|name| {
        std::fs::read_to_string(dir.join(name)).map_err(|e| e.to_string())
    })
    .expect("catalog files parse");
    validate_catalog(&raw).unwrap_or_else(|errs| panic!("catalog invalid: {errs:?}"))
}

fn load_curated_text() -> String {
    std::fs::read_to_string(repo_root().join("data/curated-prices.json"))
        .expect("data/curated-prices.json readable")
}

#[test]
fn every_curated_record_validates_against_the_catalog() {
    let catalog = load_catalog();
    let records: Vec<RawPriceRecord> =
        serde_json::from_str(&load_curated_text()).expect("curated prices parse as RawPriceRecord[]");
    assert!(!records.is_empty(), "curated price file has no records");

    let now = chrono::Utc::now();
    let mut keys = BTreeSet::new();
    for r in &records {
        let key = format!("{}|{}", r.route_id, r.service_class_id);
        validate_price_record(r, catalog.index(), "curated", now)
            .unwrap_or_else(|reason| panic!("{key}: rejected with {reason:?}"));
        assert!(keys.insert(key.clone()), "{key}: duplicate record");

        let route = catalog.route(&r.route_id).expect("route exists");
        let train = catalog.train(&route.train_id).expect("train exists");
        assert_eq!(
            r.currency, train.primary_currency,
            "{key}: currency must be the train's primary currency"
        );
    }
}

#[test]
fn every_curated_record_cites_a_source() {
    let values: Vec<serde_json::Value> =
        serde_json::from_str(&load_curated_text()).expect("curated prices are a JSON array");
    for v in &values {
        let key = format!("{}|{}", v["route_id"], v["service_class_id"]);
        let source = v["source"].as_str().unwrap_or_default();
        assert!(!source.trim().is_empty(), "{key}: missing source note");
        let url = v["source_url"].as_str().unwrap_or_default();
        assert!(url.starts_with("https://"), "{key}: source_url must be https");
    }
}
