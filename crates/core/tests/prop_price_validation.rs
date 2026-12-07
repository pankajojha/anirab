// Feature: world-train-atlas, Property 16: Price record validation
//
// For any generated raw record and catalog index, `validate_price_record`
// accepts iff route and class exist, `min >= 0`, `max` absent or `>= min`,
// and `currency` is a valid ISO 4217 code. Zero `min` is valid; NaN and
// infinite prices are rejected. On acceptance `provider_id` is attached,
// `retrieved_at` defaults to `now`, and `promotion` defaults to `false`.
//
// **Validates: Requirements 9.4**

mod common;

use atlas_core::catalog::Catalog;
use atlas_core::currency::is_valid_currency;
use atlas_core::prices::{validate_price_record, RejectReason};
use atlas_core::schema::RawPriceRecord;
use common::strategies::*;
use proptest::prelude::*;

/// Reference rule computed from the Catalog itself (not the index), in the
/// documented check order.
fn oracle(c: &Catalog, r: &RawPriceRecord) -> Result<(), RejectReason> {
    let Some(route) = c.route(&r.route_id) else {
        return Err(RejectReason::UnknownRoute);
    };
    let has_class = c
        .train(&route.train_id)
        .is_some_and(|t| t.service_classes.iter().any(|s| s.id == r.service_class_id));
    if !has_class {
        return Err(RejectReason::UnknownServiceClass);
    }
    if !r.min.is_finite() || r.max.is_some_and(|m| !m.is_finite()) {
        return Err(RejectReason::NonFinitePrice);
    }
    if r.min < 0.0 || r.max.is_some_and(|m| m < 0.0) {
        return Err(RejectReason::NegativePrice);
    }
    if r.max.is_some_and(|m| m < r.min) {
        return Err(RejectReason::MaxBelowMin);
    }
    if !is_valid_currency(&r.currency) {
        return Err(RejectReason::InvalidCurrency);
    }
    Ok(())
}

/// Raw records that may be valid or invalid, occasionally with NaN or
/// infinite prices substituted in.
fn arb_case() -> impl Strategy<Value = (Catalog, RawPriceRecord)> {
    arb_priced_catalog().prop_flat_map(|c| {
        let rec = prop_oneof![
            2 => arb_valid_raw_price_record(&c),
            3 => arb_any_raw_price_record(&c),
        ];
        let non_finite = prop_oneof![
            8 => Just(None),
            1 => Just(Some((true, f64::NAN))),
            1 => Just(Some((false, f64::INFINITY))),
            1 => Just(Some((true, f64::NEG_INFINITY))),
        ];
        (Just(c), rec, non_finite).prop_map(|(c, mut r, nf)| {
            match nf {
                Some((true, v)) => r.min = v,
                Some((false, v)) => r.max = Some(v),
                None => {}
            }
            (c, r)
        })
    })
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(256))]

    // Feature: world-train-atlas, Property 16
    #[test]
    fn validation_matches_reference_rule(
        (catalog, raw) in arb_case(),
        provider in "[a-z]{1,12}",
    ) {
        let now = reference_now();
        let got = validate_price_record(&raw, catalog.index(), &provider, now);
        match oracle(&catalog, &raw) {
            Err(want) => prop_assert_eq!(got, Err(want), "raw={:?}", raw),
            Ok(()) => {
                let rec = got.map_err(|e| TestCaseError::fail(format!("rejected {e} for {raw:?}")))?;
                prop_assert_eq!(&rec.route_id, &raw.route_id);
                prop_assert_eq!(&rec.service_class_id, &raw.service_class_id);
                prop_assert_eq!(&rec.currency, &raw.currency);
                prop_assert_eq!(rec.min, raw.min);
                prop_assert_eq!(rec.max, raw.max);
                prop_assert_eq!(rec.availability, raw.availability);
                prop_assert_eq!(rec.promotion, raw.promotion.unwrap_or(false));
                prop_assert_eq!(&rec.provider_id, &provider);
                prop_assert_eq!(rec.retrieved_at, raw.retrieved_at.unwrap_or(now));
            }
        }
    }

    // Feature: world-train-atlas, Property 16
    #[test]
    fn valid_generator_is_always_accepted(
        (catalog, raw) in arb_priced_catalog()
            .prop_flat_map(|c| (Just(c.clone()), arb_valid_raw_price_record(&c))),
    ) {
        let got = validate_price_record(&raw, catalog.index(), "curated", reference_now());
        prop_assert!(got.is_ok(), "rejected {:?}: {:?}", raw, got);
    }
}
