//! Property 23: dangling references are reported by name (Req 11.3).
//!
//! Start from a referentially valid catalog, inject exactly one reference to
//! a non-existent country, operator, route, or station, and check that
//! `validate_catalog` fails with a single error that names the offending
//! entry, its field, and the missing id.

mod common;

use atlas_core::catalog::{validate_catalog, CatalogErrorKind};
use atlas_core::schema::{IsoAlpha2, RawCatalog};
use common::strategies::*;
use proptest::prelude::*;
use proptest::sample::{select, Index};

/// Valid ISO alpha-2 codes that never appear in the strategy country pool.
const UNKNOWN_COUNTRIES: &[&str] = &["ZZ", "QX", "XA", "QM"];

/// Where to inject the dangling reference.
#[derive(Debug, Clone, Copy)]
enum Site {
    OperatorCountry,
    StationCountry,
    TrainServedCountry,
    ProjectCountry,
    TrainOperator,
    TrainRoute,
    RouteStation,
    ProjectStation,
}

const SITES: &[Site] = &[
    Site::OperatorCountry,
    Site::StationCountry,
    Site::TrainServedCountry,
    Site::ProjectCountry,
    Site::TrainOperator,
    Site::TrainRoute,
    Site::RouteStation,
    Site::ProjectStation,
];

/// What the injection should produce.
#[derive(Debug)]
struct Expected {
    collection: &'static str,
    id: String,
    field: String,
    target: &'static str,
    missing: String,
}

/// The element of `items` chosen by `entry`, or `None` when `items` is empty.
fn pick<T>(items: &mut [T], entry: Index) -> Option<&mut T> {
    if items.is_empty() {
        return None;
    }
    let i = entry.index(items.len());
    items.get_mut(i)
}

/// Applies one injection if the site exists in `raw`, returning the error it
/// must cause. Ids and countries outside the generated pools are used, so the
/// reference never resolves.
fn inject(raw: &mut RawCatalog, site: Site, entry: Index, pos: Index, suffix: u16, code: &str) -> Option<Expected> {
    let ghost = format!("ghost-{suffix}");
    let country = IsoAlpha2::parse(code).unwrap();
    match site {
        Site::OperatorCountry => {
            let o = pick(&mut raw.operators, entry)?;
            let i = o.countries.len();
            o.countries.push(country);
            Some(Expected { collection: "operators", id: o.id.clone(), field: format!("countries[{i}]"), target: "countries", missing: code.into() })
        }
        Site::StationCountry => {
            let s = pick(&mut raw.stations, entry)?;
            s.country = country;
            Some(Expected { collection: "stations", id: s.id.clone(), field: "country".into(), target: "countries", missing: code.into() })
        }
        Site::TrainServedCountry => {
            let t = pick(&mut raw.trains, entry)?;
            let i = t.served_countries.len();
            t.served_countries.push(country);
            Some(Expected { collection: "trains", id: t.id.clone(), field: format!("served_countries[{i}]"), target: "countries", missing: code.into() })
        }
        Site::ProjectCountry => {
            let p = pick(&mut raw.development_projects, entry)?;
            p.country = country;
            Some(Expected { collection: "development-projects", id: p.id.clone(), field: "country".into(), target: "countries", missing: code.into() })
        }
        Site::TrainOperator => {
            let t = pick(&mut raw.trains, entry)?;
            t.operator_id = ghost.clone();
            Some(Expected { collection: "trains", id: t.id.clone(), field: "operator_id".into(), target: "operators", missing: ghost })
        }
        Site::TrainRoute => {
            // Appending keeps every existing route back-referenced.
            let t = pick(&mut raw.trains, entry)?;
            let i = t.route_ids.len();
            t.route_ids.push(ghost.clone());
            Some(Expected { collection: "trains", id: t.id.clone(), field: format!("route_ids[{i}]"), target: "routes", missing: ghost })
        }
        Site::RouteStation => {
            let r = pick(&mut raw.routes, entry)?;
            let i = pos.index(r.station_ids.len());
            r.station_ids[i] = ghost.clone();
            Some(Expected { collection: "routes", id: r.id.clone(), field: format!("station_ids[{i}]"), target: "stations", missing: ghost })
        }
        Site::ProjectStation => {
            let p = pick(&mut raw.development_projects, entry)?;
            let ids = p.station_ids.get_or_insert_with(Vec::new);
            let i = if ids.is_empty() { ids.push(ghost.clone()); 0 } else {
                let i = pos.index(ids.len());
                ids[i] = ghost.clone();
                i
            };
            Some(Expected { collection: "development-projects", id: p.id.clone(), field: format!("station_ids[{i}]"), target: "stations", missing: ghost })
        }
    }
}

fn arb_mutated_catalog() -> impl Strategy<Value = (RawCatalog, Expected)> {
    (
        arb_raw_catalog_with_trains(1),
        select(SITES),
        any::<Index>(),
        any::<Index>(),
        any::<u16>(),
        select(UNKNOWN_COUNTRIES),
    )
        .prop_filter_map("injection site absent from catalog", |(mut raw, site, entry, pos, suffix, code)| {
            inject(&mut raw, site, entry, pos, suffix, code).map(|exp| (raw, exp))
        })
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(256))]

    // Feature: world-train-atlas, Property 23
    /// **Validates: Requirements 11.3**
    #[test]
    fn dangling_references_are_reported_by_name((raw, exp) in arb_mutated_catalog()) {
        let errs = match validate_catalog(&raw) {
            Ok(_) => return Err(TestCaseError::fail(format!("dangling reference accepted: {exp:?}"))),
            Err(errs) => errs,
        };
        prop_assert_eq!(errs.len(), 1, "expected exactly one error for {:?}, got {:#?}", exp, errs);
        let err = &errs[0];
        prop_assert_eq!(err.collection, exp.collection);
        prop_assert_eq!(&err.id, &exp.id);
        prop_assert_eq!(&err.field, &exp.field);
        prop_assert_eq!(
            &err.kind,
            &CatalogErrorKind::MissingReference { target: exp.target, id: exp.missing.clone() }
        );
        let msg = err.to_string();
        let entry = format!("{}/{}: {} -> ", exp.collection, exp.id, exp.field);
        prop_assert!(msg.starts_with(&entry), "message `{}` does not name entry `{}`", msg, entry);
        let missing = format!("`{}`", exp.missing);
        prop_assert!(msg.contains(&missing), "message `{}` does not name missing id {}", msg, missing);
    }
}
