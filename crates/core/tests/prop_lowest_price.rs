// Feature: world-train-atlas, Property 6: Lowest price is a true minimum
//
// For any Train and dataset with at least one record for its routes in its
// `primary_currency`, `lowest_price_for_train` equals the `min` of one such
// record and is <= every such record's `min`. When no eligible record is in
// the primary currency, the same holds for the alphabetically first currency
// among eligible records; with no eligible records the result is `None`.
//
// **Validates: Requirements 3.6**

mod common;

use atlas_core::prices::lowest_price_for_train;
use atlas_core::schema::{PriceDataset, PublishedPrice, Train};
use common::strategies::*;
use proptest::prelude::*;

/// Records the function should consider for `t`: route in `t.route_ids` and
/// class among `t.service_classes`.
fn eligible<'a>(t: &Train, ds: &'a PriceDataset) -> Vec<&'a PublishedPrice> {
    ds.records
        .iter()
        .filter(|p| {
            t.route_ids.contains(&p.record.route_id)
                && t.service_classes.iter().any(|c| c.id == p.record.service_class_id)
        })
        .collect()
}

fn check_train(t: &Train, ds: &PriceDataset) -> Result<(), TestCaseError> {
    let records = eligible(t, ds);
    let result = lowest_price_for_train(t, ds);

    if records.is_empty() {
        prop_assert!(result.is_none(), "train {} has no eligible records but got {:?}", t.id, result);
        return Ok(());
    }

    let expected_currency = if records.iter().any(|p| p.record.currency == t.primary_currency) {
        t.primary_currency.clone()
    } else {
        records.iter().map(|p| p.record.currency.clone()).min().unwrap()
    };

    let money = result.ok_or_else(|| TestCaseError::fail(format!("train {} has eligible records but got None", t.id)))?;
    prop_assert_eq!(&money.currency, &expected_currency, "train {}", &t.id);

    let in_currency: Vec<f64> = records
        .iter()
        .filter(|p| p.record.currency == expected_currency)
        .map(|p| p.record.min)
        .collect();

    // Equals the min of one such record (no conversion, no arithmetic).
    prop_assert!(
        in_currency.iter().any(|m| *m == money.amount),
        "train {}: {} is not any record's min {:?}", t.id, money.amount, in_currency
    );
    // And is <= every such record's min.
    for m in &in_currency {
        prop_assert!(money.amount <= *m, "train {}: {} > {}", t.id, money.amount, m);
    }
    Ok(())
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(256))]

    // Feature: world-train-atlas, Property 6
    #[test]
    fn lowest_price_is_true_minimum((catalog, ds) in arb_catalog_and_dataset()) {
        for t in catalog.trains() {
            check_train(t, &ds)?;
        }
    }

    // Feature: world-train-atlas, Property 6
    // Multiple records per route|class key (e.g. several currencies or
    // providers) must still yield the true minimum.
    #[test]
    fn lowest_price_with_duplicate_keys((catalog, ds, extra) in arb_catalog_and_dataset()
        .prop_flat_map(|(c, ds)| {
            let extra = prop::collection::vec(
                arb_price_record(&c).prop_flat_map(arb_published_price_from), 0..=8);
            (Just(c), Just(ds), extra)
        }))
    {
        let mut ds = ds;
        ds.records.extend(extra);
        for t in catalog.trains() {
            check_train(t, &ds)?;
        }
    }
}
