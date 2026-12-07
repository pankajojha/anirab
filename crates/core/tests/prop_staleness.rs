// Feature: world-train-atlas, Property 5: Staleness boundary
//
// For any price and current time, `is_stale` is true iff
// `now - retrieved_at > 48h`. Exactly 48 hours old is still fresh.
//
// **Validates: Requirements 3.4**

mod common;

use atlas_core::prices::{is_stale, STALE_AFTER};
use atlas_core::schema::PublishedPrice;
use chrono::{DateTime, Duration, Utc};
use common::strategies::*;
use proptest::prelude::*;

/// A published price drawn from a referentially valid priced catalog.
fn arb_published_price() -> impl Strategy<Value = PublishedPrice> {
    arb_priced_catalog()
        .prop_flat_map(|c| arb_price_record(&c))
        .prop_flat_map(arb_published_price_from)
}

/// Age of a price relative to `now`, in milliseconds. Mixes ages near the
/// 48-hour boundary (ms and s granularity), arbitrary ages, and future
/// timestamps (negative age).
fn arb_age_ms() -> impl Strategy<Value = i64> {
    let boundary = STALE_AFTER.num_milliseconds();
    prop_oneof![
        3 => (-2_000i64..=2_000).prop_map(move |d| boundary + d),
        3 => (-3_600i64..=3_600).prop_map(move |s| boundary + s * 1_000),
        2 => 0i64..=10 * 24 * 3_600_000,
        2 => -10 * 24 * 3_600_000i64..0,
        1 => Just(boundary),
        1 => Just(boundary + 1),
        1 => Just(boundary - 1),
    ]
}

/// A "current time" spread over a few years around the reference time.
fn arb_now() -> impl Strategy<Value = DateTime<Utc>> {
    (-3 * 365 * 24 * 3_600i64..=3 * 365 * 24 * 3_600)
        .prop_map(|s| reference_now() + Duration::seconds(s))
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(256))]

    // Feature: world-train-atlas, Property 5
    #[test]
    fn stale_iff_older_than_48h(
        mut price in arb_published_price(),
        now in arb_now(),
        age_ms in arb_age_ms(),
    ) {
        let age = Duration::milliseconds(age_ms);
        price.record.retrieved_at = now - age;
        let expected = age > STALE_AFTER;
        prop_assert_eq!(is_stale(&price, now), expected,
            "age_ms={} retrieved_at={} now={}", age_ms, price.record.retrieved_at, now);
    }

    // Feature: world-train-atlas, Property 5
    #[test]
    fn generated_timestamps_match_rule(price in arb_published_price()) {
        // Unmodified generator output (0..=96h old relative to reference_now).
        let now = reference_now();
        let expected = now - price.record.retrieved_at > Duration::hours(48);
        prop_assert_eq!(is_stale(&price, now), expected);
    }
}

#[test]
fn stale_after_is_48_hours() {
    assert_eq!(STALE_AFTER, Duration::hours(48));
}
