// Feature: world-train-atlas, Property 12: Filters are sound and complete
//
// For any trains and FilterState, every train returned by `apply_filters`
// satisfies all active filters, and every input train that satisfies all
// active filters is returned. The output keeps input order, so it equals the
// input filtered by an independent reference predicate.
//
// The reference predicate reads the Catalog Train and the dataset directly
// (not the `TrainView` availability field), so the availability rule is
// checked against the raw records: a Train's statuses are those of its
// route/class records, plus Unknown for any unpriced pair, and just Unknown
// when it has no pairs or no dataset is loaded.
//
// **Validates: Requirements 8.2**

mod common;

use std::collections::BTreeSet;

use atlas_core::catalog::Catalog;
use atlas_core::filters::{apply_filters, train_views};
use atlas_core::schema::{AvailabilityStatus, FilterState, PriceDataset, Train};
use common::strategies::*;
use proptest::prelude::*;

/// Availability statuses of `t`, computed straight from the dataset.
fn reference_availability(t: &Train, ds: Option<&PriceDataset>) -> BTreeSet<AvailabilityStatus> {
    let mut out = BTreeSet::new();
    if let Some(ds) = ds {
        for route in &t.route_ids {
            for class in &t.service_classes {
                let rec = ds
                    .records
                    .iter()
                    .find(|p| &p.record.route_id == route && p.record.service_class_id == class.id);
                out.insert(rec.map_or(AvailabilityStatus::Unknown, |p| p.record.availability));
            }
        }
    }
    if out.is_empty() {
        out.insert(AvailabilityStatus::Unknown);
    }
    out
}

/// Reference rule for Requirement 8.2: every active filter must hold.
fn satisfies(t: &Train, ds: Option<&PriceDataset>, f: &FilterState) -> bool {
    let country = f.country.is_empty() || t.served_countries.iter().any(|c| f.country.contains(c));
    let ty = f.r#type.is_empty() || f.r#type.contains(&t.r#type);
    let speed = f.min_speed_kmh.map_or(true, |min| matches!(t.top_speed_kmh, Some(s) if s >= min));
    let avail = f.availability.is_empty() || {
        let set = reference_availability(t, ds);
        f.availability.iter().any(|a| set.contains(a))
    };
    country && ty && speed && avail
}

fn check(catalog: &Catalog, ds: Option<&PriceDataset>, f: &FilterState) -> Result<(), TestCaseError> {
    let views = train_views(catalog, ds, reference_now());
    let out = apply_filters(&views, f);
    let trains = catalog.trains();

    // Soundness: every returned train satisfies all active filters.
    for v in &out {
        let t = trains.iter().find(|t| t.id == v.id).expect("result comes from the catalog");
        prop_assert!(satisfies(t, ds, f), "train {} returned but violates {:?}", v.id, f);
    }

    // Completeness and order: the result is exactly the satisfying inputs, in input order.
    let expected: Vec<&str> = trains.iter().filter(|t| satisfies(t, ds, f)).map(|t| t.id.as_str()).collect();
    let got: Vec<&str> = out.iter().map(|v| v.id.as_str()).collect();
    prop_assert_eq!(got, expected);

    // Returned views are unchanged copies of the input views.
    for v in &out {
        prop_assert!(views.contains(v));
    }
    Ok(())
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(256))]

    #[test]
    fn filters_are_sound_and_complete(
        (catalog, ds) in arb_catalog_and_dataset(),
        f in arb_filter_state(),
    ) {
        check(&catalog, Some(&ds), &f)?;
    }

    #[test]
    fn filters_are_sound_and_complete_without_prices(
        catalog in arb_catalog(),
        f in arb_filter_state(),
    ) {
        check(&catalog, None, &f)?;
    }

    #[test]
    fn empty_filter_state_keeps_everything(
        (catalog, ds) in arb_catalog_and_dataset(),
        q in prop::option::of(arb_query_text()),
    ) {
        let views = train_views(&catalog, Some(&ds), reference_now());
        let f = FilterState { q, ..Default::default() };
        prop_assert_eq!(apply_filters(&views, &f), views);
    }
}
