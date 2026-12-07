// Feature: world-train-atlas, Property 4: Speed conversion
//
// For any speed 1..=1000 km/h, `kmh_to_mph` is within 0.5 of
// `kmh / 1.609344` and is monotonic non-decreasing.
//
// **Validates: Requirements 2.2**

use atlas_core::format::{kmh_to_mph, KM_PER_MILE};
use proptest::prelude::*;

fn exact_mph(kmh: u32) -> f64 {
    f64::from(kmh) / KM_PER_MILE
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(256))]

    // Feature: world-train-atlas, Property 4
    #[test]
    fn realistic_speed_within_half_mph(kmh in 1u32..=1000) {
        let mph = kmh_to_mph(kmh);
        prop_assert!((f64::from(mph) - exact_mph(kmh)).abs() <= 0.5,
            "kmh={kmh} mph={mph} exact={}", exact_mph(kmh));
    }

    // Feature: world-train-atlas, Property 4
    #[test]
    fn realistic_speed_monotonic(a in 1u32..=1000, b in 1u32..=1000) {
        let (lo, hi) = if a <= b { (a, b) } else { (b, a) };
        prop_assert!(kmh_to_mph(lo) <= kmh_to_mph(hi), "lo={lo} hi={hi}");
    }

    // Feature: world-train-atlas, Property 4
    // Full u32 range: no overflow/saturation, stays within 0.5, and monotonic.
    #[test]
    fn full_range_within_half_mph_and_monotonic(a in any::<u32>(), b in any::<u32>()) {
        for kmh in [a, b] {
            let mph = kmh_to_mph(kmh);
            prop_assert!(mph <= kmh, "mph must not exceed kmh: kmh={kmh} mph={mph}");
            prop_assert!((f64::from(mph) - exact_mph(kmh)).abs() <= 0.5,
                "kmh={kmh} mph={mph} exact={}", exact_mph(kmh));
        }
        let (lo, hi) = if a <= b { (a, b) } else { (b, a) };
        prop_assert!(kmh_to_mph(lo) <= kmh_to_mph(hi), "lo={lo} hi={hi}");
    }

    // Feature: world-train-atlas, Property 4
    // Adjacent speeds never decrease (strongest local form of monotonicity).
    #[test]
    fn adjacent_speeds_non_decreasing(kmh in 0u32..u32::MAX) {
        prop_assert!(kmh_to_mph(kmh) <= kmh_to_mph(kmh + 1), "kmh={kmh}");
    }
}

#[test]
fn boundaries() {
    assert_eq!(kmh_to_mph(0), 0);
    assert_eq!(kmh_to_mph(1), 1);
    assert_eq!(kmh_to_mph(1000), 621);
    assert_eq!(kmh_to_mph(u32::MAX), (f64::from(u32::MAX) / KM_PER_MILE).round() as u32);
}
