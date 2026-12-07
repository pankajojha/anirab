// Feature: world-train-atlas, Property 21: Deals page contains exactly fresh deals in order
//
// For any dataset and time, `select_deals_page` returns every fresh Deal, no
// other record, and orders records with `savings_pct` non-increasing before
// those without (promotion-only deals by `min` ascending).
//
// **Validates: Requirements 10.6, 10.7**

mod common;

use std::collections::BTreeSet;

use atlas_core::deals::select_deals_page;
use atlas_core::schema::PublishedPrice;
use chrono::{DateTime, Duration, Utc};
use common::strategies::*;
use proptest::prelude::*;

fn key(p: &PublishedPrice) -> (String, String, String) {
    (
        p.record.route_id.clone(),
        p.record.service_class_id.clone(),
        p.record.provider_id.clone(),
    )
}

/// Independent freshness rule: stale iff strictly older than 48 hours.
fn is_fresh(p: &PublishedPrice, now: DateTime<Utc>) -> bool {
    now - p.record.retrieved_at <= Duration::hours(48)
}

/// "Now" near the reference time so generated records (0..=96h old) land on
/// both sides of the staleness boundary.
fn arb_now() -> impl Strategy<Value = DateTime<Utc>> {
    prop_oneof![
        3 => Just(reference_now()),
        2 => (-48 * 3600i64..=48 * 3600).prop_map(|s| reference_now() + Duration::seconds(s)),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(256))]

    // Feature: world-train-atlas, Property 21
    #[test]
    fn deals_page_is_exactly_fresh_deals_in_order(
        (_catalog, ds) in arb_catalog_and_dataset(),
        now in arb_now(),
    ) {
        let page = select_deals_page(&ds, now);

        // Soundness: every returned record is a fresh Deal from the dataset.
        for p in &page {
            prop_assert!(p.is_deal, "non-deal returned: {:?}", key(p));
            prop_assert!(is_fresh(p, now), "stale record returned: {:?} at {}", key(p), p.record.retrieved_at);
            prop_assert!(ds.records.contains(p), "record not from dataset: {:?}", key(p));
        }

        // Completeness: set equality (and no duplicates) with fresh deals.
        let expected: BTreeSet<_> = ds.records.iter()
            .filter(|p| p.is_deal && is_fresh(p, now))
            .map(key)
            .collect();
        let got: Vec<_> = page.iter().map(key).collect();
        let got_set: BTreeSet<_> = got.iter().cloned().collect();
        prop_assert_eq!(got.len(), got_set.len(), "duplicates in page");
        prop_assert_eq!(&got_set, &expected);

        // Order: savings deals (non-increasing) before promotion-only deals
        // (min ascending); ties broken by min, then route, class, provider.
        for w in page.windows(2) {
            let (a, b) = (&w[0], &w[1]);
            match (a.savings_pct, b.savings_pct) {
                (Some(x), Some(y)) => {
                    prop_assert!(x >= y, "savings not non-increasing: {} then {}", x, y);
                    if x == y {
                        prop_assert!(
                            (a.record.min, key(a)) <= (b.record.min, key(b)),
                            "tie not broken by min/key: {:?} then {:?}", key(a), key(b)
                        );
                    }
                }
                (None, Some(_)) => prop_assert!(false, "promotion-only deal before savings deal"),
                (Some(_), None) => {}
                (None, None) => prop_assert!(
                    (a.record.min, key(a)) <= (b.record.min, key(b)),
                    "promotion-only deals not by min ascending: {} then {}", a.record.min, b.record.min
                ),
            }
        }
    }

    // Feature: world-train-atlas, Property 21
    #[test]
    fn deals_page_independent_of_input_order(
        (_catalog, ds) in arb_catalog_and_dataset(),
        now in arb_now(),
    ) {
        let mut reversed = ds.clone();
        reversed.records.reverse();
        prop_assert_eq!(select_deals_page(&ds, now), select_deals_page(&reversed, now));
    }
}
