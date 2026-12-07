// Feature: world-train-atlas, Property 20: Savings percentage is consistent
//
// For any `PriceDrop` Deal, `savings_pct` equals `(median - min)/median*100`
// rounded to one decimal and is >= threshold - 0.05. The median used is the
// one recorded in `median_min_30d`, and the percentage lies in [0, 100].
// Deals that are promotion-only carry no `savings_pct`.
//
// **Validates: Requirements 10.4**
mod common;
use atlas_core::deals::detect_deal;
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

/// A record, a positive history of 7..=30 values, a threshold 1..=90, and a
/// price placed relative to the history's median so that both price drops
/// (factor below 1 - t/100) and non-deals occur often.
fn arb_case() -> impl Strategy<Value = (PriceRecord, Vec<f64>, f64)> {
    arb_priced_catalog()
        .prop_flat_map(|catalog| {
            (
                arb_price_record(&catalog),
                prop::collection::vec(arb_price(), 7..=30),
                1u32..=90,
                0u32..=1_200,
            )
        })
        .prop_map(|(mut rec, history, t, factor_milli)| {
            let m = oracle_median(&history);
            let factor = f64::from(factor_milli) / 1_000.0;
            rec.min = (m * factor * 100.0).round() / 100.0;
            rec.max = rec.max.map(|x| x.max(rec.min));
            (rec, history, f64::from(t))
        })
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(256))]

    #[test]
    fn savings_pct_is_consistent((rec, history, t) in arb_case()) {
        let d = detect_deal(&rec, &history, t);
        match d.reason {
            Some(DealReason::PriceDrop) => {
                prop_assert!(d.is_deal);
                let m = d.median_min_30d.expect("PriceDrop records its median");
                prop_assert_eq!(m, oracle_median(&history));
                let s = d.savings_pct.expect("PriceDrop carries savings_pct");
                let expected = ((m - rec.min) / m * 100.0 * 10.0).round() / 10.0;
                prop_assert!((s - expected).abs() < 1e-9, "savings {} != expected {}", s, expected);
                prop_assert!(s >= t - 0.05, "savings {} below threshold {}", s, t);
                prop_assert!((0.0..=100.0).contains(&s), "savings {} outside [0, 100]", s);
            }
            Some(DealReason::Promotion) => {
                prop_assert!(rec.promotion);
                prop_assert_eq!(d.savings_pct, None);
            }
            None => {
                prop_assert!(!d.is_deal);
                prop_assert_eq!(d.savings_pct, None);
            }
        }
    }
}
