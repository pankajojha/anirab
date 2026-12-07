// Feature: world-train-atlas, Property 19: Deal detection matches the reference rule
//
// For any record, history, and threshold 1..=90, `detect_deal` marks a Deal
// iff the record is a promotion, or the history has >= 7 values and
// `min <= median(history) * (1 - threshold/100)`. A record that meets the
// price-drop rule is reported as `PriceDrop` (even if it is also a
// promotion); a promotion that does not is reported as `Promotion`.
//
// **Validates: Requirements 10.1, 10.2, 10.3**
mod common;
use atlas_core::deals::{detect_deal, MIN_HISTORY_LEN};
use atlas_core::schema::{DealReason, PriceRecord};
use common::strategies::*;
use proptest::prelude::*;

/// Independent median: sort a copy, average the middle pair when even.
fn oracle_median(values: &[f64]) -> f64 {
    let mut v = values.to_vec();
    v.sort_by(|a, b| a.partial_cmp(b).unwrap());
    let n = v.len();
    if n % 2 == 1 {
        v[n / 2]
    } else {
        (v[n / 2 - 1] + v[n / 2]) / 2.0
    }
}

/// Reference rule from design.md, "Deal detection".
fn oracle(min: f64, promotion: bool, history: &[f64], t: f64) -> (bool, Option<DealReason>) {
    let price_drop = history.len() >= 7 && min <= oracle_median(history) * (1.0 - t / 100.0);
    if price_drop {
        (true, Some(DealReason::PriceDrop))
    } else if promotion {
        (true, Some(DealReason::Promotion))
    } else {
        (false, None)
    }
}

/// History lengths cluster around the 7-value cutoff; values stay positive.
fn arb_history() -> impl Strategy<Value = Vec<f64>> {
    prop_oneof![
        2 => arb_history_values(),
        3 => prop::collection::vec(arb_price(), 5..=9),
    ]
}

/// Threshold in percent, 1.0..=90.0, mixing whole and fractional values.
fn arb_threshold() -> impl Strategy<Value = f64> {
    prop_oneof![
        (1u32..=90).prop_map(f64::from),
        (10u32..=900).prop_map(|t| f64::from(t) / 10.0),
    ]
}

/// A record, history, and threshold where `min` is often placed exactly at,
/// just below, or just above the price-drop boundary.
fn arb_case() -> impl Strategy<Value = (PriceRecord, Vec<f64>, f64)> {
    let record = arb_priced_catalog().prop_flat_map(|c| arb_price_record(&c));
    (record, arb_history(), arb_threshold(), any::<bool>(), 0u8..5, -100i32..=100, arb_price()).prop_map(
        |(mut r, history, t, promotion, mode, cents, free_min)| {
            r.promotion = promotion;
            let boundary = if history.is_empty() {
                free_min
            } else {
                oracle_median(&history) * (1.0 - t / 100.0)
            };
            r.min = match mode {
                0 => free_min,
                1 => boundary,
                2 => (boundary + f64::from(cents) / 100.0).max(0.0),
                3 => boundary * (1.0 - 1e-12),
                _ => boundary * (1.0 + 1e-12),
            };
            (r, history, t)
        },
    )
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(256))]

    #[test]
    fn deal_detection_matches_reference_rule((r, history, t) in arb_case()) {
        let got = detect_deal(&r, &history, t);
        let (want_deal, want_reason) = oracle(r.min, r.promotion, &history, t);

        prop_assert_eq!(got.is_deal, want_deal, "min={} promo={} hist={:?} t={}", r.min, r.promotion, history, t);
        prop_assert_eq!(got.reason, want_reason);

        // Short history never produces a price comparison (Req 10.3).
        if history.len() < MIN_HISTORY_LEN {
            prop_assert_ne!(got.reason, Some(DealReason::PriceDrop));
            prop_assert_eq!(got.median_min_30d, None);
        } else {
            prop_assert_eq!(got.median_min_30d, Some(oracle_median(&history)));
        }

        // Savings are reported only for price-drop Deals.
        prop_assert_eq!(got.savings_pct.is_some(), got.reason == Some(DealReason::PriceDrop));
    }
}
