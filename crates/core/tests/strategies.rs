//! Smoke properties for the shared proptest strategies in
//! `tests/common/strategies.rs`.
//!
//! Other integration tests reuse the strategies with:
//!
//! ```ignore
//! mod common;
//! use common::strategies::*;
//! ```

mod common;

use std::collections::BTreeSet;

use atlas_core::catalog::validate_catalog;
use atlas_core::schema::PartialDate;
use common::strategies::*;
use proptest::prelude::*;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(256))]

    // Feature: world-train-atlas, generated catalogs are valid (Req 11.2)
    /// **Validates: Requirements 11.2**
    #[test]
    fn generated_catalogs_pass_validate_catalog(raw in arb_raw_catalog()) {
        if let Err(errs) = validate_catalog(&raw) {
            let msgs: Vec<String> = errs.iter().map(ToString::to_string).collect();
            prop_assert!(false, "generated catalog rejected: {msgs:#?}");
        }
        // The JSON form passes serde's field checks and still validates.
        // (Floats may differ in the last bit after a round trip, so compare
        // by validity, not equality.)
        let json = serde_json::to_string(&raw).unwrap();
        let back: atlas_core::schema::RawCatalog = serde_json::from_str(&json).unwrap();
        prop_assert!(validate_catalog(&back).is_ok());
        prop_assert_eq!(back.trains, raw.trains);
    }

    #[test]
    fn datasets_are_keyed_to_the_catalog((catalog, ds) in arb_catalog_and_dataset()) {
        let idx = catalog.index();
        let mut seen = BTreeSet::new();
        for p in &ds.records {
            let r = &p.record;
            prop_assert!(idx.route_has_service_class(&r.route_id, &r.service_class_id));
            prop_assert!(seen.insert(r.key()), "duplicate key {}", r.key());
            prop_assert!(r.min > 0.0 && r.max.map_or(true, |m| m >= r.min));
            prop_assert!(CURRENCIES.contains(&r.currency.as_str()));
        }
    }

    #[test]
    fn histories_have_distinct_dates_and_positive_prices(
        (catalog, history) in arb_priced_catalog().prop_flat_map(|c| { let h = arb_history(&c); (Just(c), h) })
    ) {
        let dates: BTreeSet<_> = history.iter().map(|s| s.date).collect();
        prop_assert_eq!(dates.len(), history.len());
        for s in &history {
            for r in &s.records {
                prop_assert!(catalog.index().route_has_service_class(&r.route_id, &r.service_class_id));
                prop_assert!(r.min > 0.0);
            }
        }
    }
}

#[test]
fn generated_catalogs_cover_links_and_revised_dates() {
    use proptest::strategy::ValueTree;
    use proptest::test_runner::TestRunner;

    let mut runner = TestRunner::deterministic();
    let strat = arb_raw_catalog();
    let (mut two_way, mut one_way, mut revised) = (false, false, false);
    for _ in 0..500 {
        let raw = strat.new_tree(&mut runner).unwrap().current();
        for p in &raw.development_projects {
            two_way |= p.in_service_train_id.is_some();
            revised |= matches!(
                (p.planned_completion, p.original_planned_completion),
                (Some(_), Some(PartialDate::Year(_) | PartialDate::YearMonth(..) | PartialDate::Full(_)))
            );
        }
        for t in &raw.trains {
            if let Some(pid) = &t.former_project_id {
                let p = raw.development_projects.iter().find(|p| &p.id == pid).unwrap();
                one_way |= p.in_service_train_id.is_none();
            }
        }
    }
    assert!(two_way && one_way && revised, "two_way={two_way} one_way={one_way} revised={revised}");
}
