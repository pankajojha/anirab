//! Property 22: Catalog schema validation.
//!
//! A generated valid catalog passes both stages of catalog loading: serde
//! parsing of the JSON (`RawCatalog`) and `validate_catalog`. Any single
//! schema-violating mutation (wrong type, out-of-range coordinate, comfort
//! outside 1..=5, missing required field) makes loading fail at one of the
//! two stages.

mod common;
use common::strategies::*;

use atlas_core::catalog::validate_catalog;
use atlas_core::schema::RawCatalog;
use proptest::prelude::*;
use proptest::sample::Index;
use serde_json::{json, Value};

/// Required (non-defaulted) fields per collection, as in `schema.rs`.
const REQUIRED: &[(&str, &[&str])] = &[
    ("countries", &["code", "name", "iso_numeric", "flag"]),
    ("operators", &["id", "name", "homepage_url", "countries"]),
    ("stations", &["id", "name", "country", "lat", "lon"]),
    (
        "trains",
        &["id", "slug", "name", "operator_id", "type", "served_countries", "primary_currency", "source_url", "last_verified"],
    ),
    ("routes", &["id", "train_id", "station_ids"]),
    (
        "development_projects",
        &["id", "slug", "name", "country", "sponsor", "planned_type", "endpoints", "status", "source_url", "last_verified"],
    ),
];

const COLLECTIONS: &[&str] = &["countries", "operators", "stations", "trains", "routes", "development_projects"];

/// (collection, field, value of the wrong JSON type for that field).
fn wrong_types() -> Vec<(&'static str, &'static str, Value)> {
    vec![
        ("countries", "code", json!(42)),
        ("countries", "name", json!(true)),
        ("countries", "iso_numeric", json!(392)),
        ("countries", "flag", json!(["x"])),
        ("operators", "id", json!(7)),
        ("operators", "homepage_url", json!(false)),
        ("operators", "countries", json!("JP")),
        ("stations", "name", json!(1.5)),
        ("stations", "country", json!(["JP"])),
        ("stations", "lat", json!("35.0")),
        ("stations", "lon", json!(null)),
        ("trains", "name", json!(1)),
        ("trains", "type", json!(3)),
        ("trains", "served_countries", json!("JP")),
        ("trains", "top_speed_kmh", json!("fast")),
        ("trains", "top_speed_kmh", json!(-10)),
        ("trains", "features", json!("Wi-Fi")),
        ("trains", "route_ids", json!({"a": 1})),
        ("trains", "last_verified", json!(20240101)),
        ("trains", "primary_currency", json!(978)),
        ("routes", "station_ids", json!("st-0")),
        ("routes", "train_id", json!(0)),
        ("routes", "typical_duration_min", json!("2h")),
        ("development_projects", "endpoints", json!("A-B")),
        ("development_projects", "status", json!(1)),
        ("development_projects", "planned_completion", json!(2030)),
        ("development_projects", "sponsor", json!({})),
    ]
}

#[derive(Debug, Clone)]
enum Mutation {
    /// Replace a field with a value of the wrong JSON type.
    WrongType { pick: Index, entry: Index },
    /// Set a station coordinate outside its WGS84 range.
    Coordinate { entry: Index, lat: bool, value: f64 },
    /// Set (or insert) a train's comfort rating outside 1..=5.
    Comfort { entry: Index, rating: i64 },
    /// Remove a required field from an entry (or a whole collection key).
    MissingField { collection: Index, entry: Index, field: Index, top_level: bool },
}

fn arb_out_of_range(limit: f64) -> impl Strategy<Value = f64> {
    prop_oneof![
        (limit + 0.001..limit * 100.0),
        (-limit * 100.0..-limit - 0.001),
    ]
}

fn arb_mutation() -> impl Strategy<Value = Mutation> {
    prop_oneof![
        (any::<Index>(), any::<Index>()).prop_map(|(pick, entry)| Mutation::WrongType { pick, entry }),
        (any::<Index>(), any::<bool>())
            .prop_flat_map(|(entry, lat)| {
                let limit = if lat { 90.0 } else { 180.0 };
                arb_out_of_range(limit).prop_map(move |value| Mutation::Coordinate { entry, lat, value })
            }),
        (any::<Index>(), prop_oneof![Just(0i64), 6i64..=1000, -50i64..0])
            .prop_map(|(entry, rating)| Mutation::Comfort { entry, rating }),
        (any::<Index>(), any::<Index>(), any::<Index>(), prop::bool::weighted(0.1)).prop_map(
            |(collection, entry, field, top_level)| Mutation::MissingField { collection, entry, field, top_level }
        ),
    ]
}

fn entries<'a>(v: &'a mut Value, collection: &str) -> &'a mut Vec<Value> {
    v[collection].as_array_mut().expect("collection is an array")
}

/// Applies `m` to the JSON form of a valid catalog. Returns a description of
/// what was changed. Catalogs come from `arb_raw_catalog_with_trains(1)`, so
/// countries, operators, stations, and trains are never empty; mutations on
/// possibly-empty collections fall back to `trains`.
fn apply(v: &mut Value, m: &Mutation) -> String {
    match m {
        Mutation::WrongType { pick, entry } => {
            let options = wrong_types();
            let (mut coll, mut field, mut bad) = options[pick.index(options.len())].clone();
            if entries(v, coll).is_empty() {
                (coll, field, bad) = ("trains", "name", json!(1));
            }
            let list = entries(v, coll);
            let i = entry.index(list.len());
            list[i][field] = bad.clone();
            format!("{coll}[{i}].{field} = {bad}")
        }
        Mutation::Coordinate { entry, lat, value } => {
            let list = entries(v, "stations");
            let i = entry.index(list.len());
            let field = if *lat { "lat" } else { "lon" };
            list[i][field] = json!(value);
            format!("stations[{i}].{field} = {value}")
        }
        Mutation::Comfort { entry, rating } => {
            let list = entries(v, "trains");
            let i = entry.index(list.len());
            list[i]["comfort"] = json!({ "rating": rating, "source": "Editorial" });
            format!("trains[{i}].comfort.rating = {rating}")
        }
        Mutation::MissingField { collection, entry, field, top_level } => {
            if *top_level {
                let coll = COLLECTIONS[collection.index(COLLECTIONS.len())];
                v.as_object_mut().unwrap().remove(coll);
                return format!("removed top-level `{coll}`");
            }
            let (mut coll, mut fields) = REQUIRED[collection.index(REQUIRED.len())];
            if entries(v, coll).is_empty() {
                (coll, fields) = REQUIRED[3];
            }
            let f = fields[field.index(fields.len())];
            let list = entries(v, coll);
            let i = entry.index(list.len());
            let removed = list[i].as_object_mut().unwrap().remove(f);
            assert!(removed.is_some(), "required field {coll}[{i}].{f} was not serialized");
            format!("removed {coll}[{i}].{f}")
        }
    }
}

/// Full catalog loading: JSON parse, then `validate_catalog`.
fn load(v: Value) -> Result<(), String> {
    let raw: RawCatalog = serde_json::from_value(v).map_err(|e| format!("parse: {e}"))?;
    validate_catalog(&raw).map(|_| ()).map_err(|e| format!("validate: {e:?}"))
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(256))]

    // Feature: world-train-atlas, Property 22
    // **Validates: Requirements 11.2**
    #[test]
    fn valid_catalog_passes_parse_and_validation(raw in arb_raw_catalog()) {
        prop_assert!(validate_catalog(&raw).is_ok(), "in-memory validation failed: {:?}", validate_catalog(&raw).err());
        let v = serde_json::to_value(&raw).unwrap();
        let reparsed: RawCatalog = serde_json::from_value(v.clone()).map_err(|e| TestCaseError::fail(e.to_string()))?;
        prop_assert_eq!(&reparsed, &raw);
        prop_assert!(load(v).is_ok());
    }

    // Feature: world-train-atlas, Property 22
    // **Validates: Requirements 11.2**
    #[test]
    fn single_schema_violation_is_rejected(raw in arb_raw_catalog_with_trains(1), m in arb_mutation()) {
        let mut v = serde_json::to_value(&raw).unwrap();
        let what = apply(&mut v, &m);
        prop_assert!(load(v).is_err(), "mutation was accepted: {}", what);
    }

    // Feature: world-train-atlas, Property 22
    // Out-of-range coordinates built in memory (bypassing serde) are caught
    // by validate_catalog itself.
    // **Validates: Requirements 11.2**
    #[test]
    fn out_of_range_coordinate_rejected_by_validate_catalog(
        mut raw in arb_raw_catalog(),
        entry in any::<Index>(),
        lat in any::<bool>(),
        value in prop_oneof![arb_out_of_range(180.0), Just(f64::NAN), Just(f64::INFINITY)],
    ) {
        let i = entry.index(raw.stations.len());
        let id = raw.stations[i].id.clone();
        let field = if lat { "lat" } else { "lon" };
        // Latitudes in 90..=180 are out of range for lat only; use a value
        // outside both ranges for either field.
        let value = if value.is_finite() && value.abs() <= 180.0 { value.signum() * 180.5 } else { value };
        if lat { raw.stations[i].lat = value } else { raw.stations[i].lon = value }
        let errs = validate_catalog(&raw).expect_err("out-of-range coordinate accepted");
        prop_assert!(
            errs.iter().any(|e| e.collection == "stations" && e.id == id && e.field == field),
            "no error for stations/{}.{}: {:?}", id, field, errs
        );
    }
}
