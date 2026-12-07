//! Example-based edge cases for the shared display formatters.
//!
//! **Validates: Requirements 2.7, 4.6**

use atlas_core::format::{
    format_optional, format_project_date, kmh_to_mph, INDICATIVE_PRICE_NOTE, KM_PER_MILE,
    NOT_AVAILABLE, OPERATOR_WEBSITE, PRICE_MAY_BE_OUTDATED, PRICE_NOT_AVAILABLE, TBA,
};
use atlas_core::schema::PartialDate;
use chrono::NaiveDate;

// ---------------------------------------------------------------------------
// Wording constants
// ---------------------------------------------------------------------------

#[test]
fn wording_constants_match_requirements() {
    assert_eq!(NOT_AVAILABLE, "Not available");
    assert_eq!(TBA, "TBA");
    assert_eq!(PRICE_NOT_AVAILABLE, "Price not available");
    assert_eq!(PRICE_MAY_BE_OUTDATED, "price may be outdated");
    assert_eq!(OPERATOR_WEBSITE, "Operator website");
    assert_eq!(KM_PER_MILE, 1.609344);
}

#[test]
fn indicative_note_says_prices_are_indicative_and_final_fare_is_on_operator_site() {
    let note = INDICATIVE_PRICE_NOTE.to_lowercase();
    assert!(note.contains("indicative"));
    assert!(note.contains("final fare"));
    assert!(note.contains("operator website"));
}

// ---------------------------------------------------------------------------
// format_optional (Req 2.7)
// ---------------------------------------------------------------------------

#[test]
fn optional_none_is_not_available_for_any_type() {
    assert_eq!(format_optional(None::<u32>, |v| v.to_string()), NOT_AVAILABLE);
    assert_eq!(format_optional(None::<String>, |v| v.clone()), NOT_AVAILABLE);
    assert_eq!(format_optional(None::<f64>, |v| format!("{v:.1}")), NOT_AVAILABLE);
    assert_eq!(format_optional(None::<Vec<&str>>, |v| v.join(", ")), NOT_AVAILABLE);
}

#[test]
fn optional_none_never_calls_formatter() {
    let out = format_optional(None::<u8>, |_| panic!("formatter must not run for None"));
    assert_eq!(out, "Not available");
}

#[test]
fn optional_some_uses_formatter() {
    assert_eq!(format_optional(Some(320u32), |v| format!("{v} km/h")), "320 km/h");
    assert_eq!(format_optional(Some(0u32), |v| v.to_string()), "0");
    assert_eq!(format_optional(Some(4.5f64), |v| format!("{v:.1}/5")), "4.5/5");
    assert_eq!(
        format_optional(Some(vec!["Wi-Fi", "Dining car"]), |v| v.join(", ")),
        "Wi-Fi, Dining car"
    );
    assert_eq!(
        format_optional(Some(String::from("JR Central")), |s| s.to_uppercase()),
        "JR CENTRAL"
    );
}

#[test]
fn optional_some_empty_string_is_passed_through_not_replaced() {
    // An explicitly present value is the formatter's output, even if empty.
    assert_eq!(format_optional(Some(String::new()), |s| s.clone()), "");
    assert_eq!(format_optional(Some("x"), |_| String::new()), "");
}

// ---------------------------------------------------------------------------
// format_project_date (Req 4.6)
// ---------------------------------------------------------------------------

fn full(y: i32, m: u32, d: u32) -> PartialDate {
    PartialDate::Full(NaiveDate::from_ymd_opt(y, m, d).unwrap())
}

#[test]
fn project_date_none_is_tba() {
    assert_eq!(format_project_date(None), TBA);
}

#[test]
fn project_date_year_only() {
    assert_eq!(format_project_date(Some(&PartialDate::Year(2030))), "2030");
    assert_eq!(format_project_date(Some(&PartialDate::Year(1964))), "1964");
}

#[test]
fn project_date_year_month_zero_pads_single_digit_months() {
    assert_eq!(format_project_date(Some(&PartialDate::YearMonth(2027, 1))), "2027-01");
    assert_eq!(format_project_date(Some(&PartialDate::YearMonth(2027, 9))), "2027-09");
    assert_eq!(format_project_date(Some(&PartialDate::YearMonth(2027, 10))), "2027-10");
    assert_eq!(format_project_date(Some(&PartialDate::YearMonth(2027, 12))), "2027-12");
}

#[test]
fn project_date_full_zero_pads_month_and_day() {
    assert_eq!(format_project_date(Some(&full(2028, 1, 1))), "2028-01-01");
    assert_eq!(format_project_date(Some(&full(2031, 12, 31))), "2031-12-31");
    assert_eq!(format_project_date(Some(&full(2026, 7, 9))), "2026-07-09");
}

#[test]
fn project_date_leap_day() {
    assert_eq!(format_project_date(Some(&full(2028, 2, 29))), "2028-02-29");
    assert_eq!(format_project_date(Some(&full(2000, 2, 29))), "2000-02-29");
}

#[test]
fn project_date_output_round_trips_through_parse() {
    let dates = [
        PartialDate::Year(2030),
        PartialDate::YearMonth(2030, 3),
        full(2028, 2, 29),
    ];
    for d in dates {
        let s = format_project_date(Some(&d));
        assert_eq!(PartialDate::parse(&s).unwrap(), d, "round trip of {s}");
    }
}

// ---------------------------------------------------------------------------
// kmh_to_mph (Req 2.2)
// ---------------------------------------------------------------------------

#[test]
fn mph_zero_and_one() {
    assert_eq!(kmh_to_mph(0), 0);
    assert_eq!(kmh_to_mph(1), 1); // 0.621 rounds up
}

#[test]
fn mph_rounding_boundaries() {
    assert_eq!(kmh_to_mph(2), 1); // 1.243
    assert_eq!(kmh_to_mph(3), 2); // 1.864
    assert_eq!(kmh_to_mph(4), 2); // 2.485, just below .5
    assert_eq!(kmh_to_mph(5), 3); // 3.107
    assert_eq!(kmh_to_mph(8), 5); // 4.971
    assert_eq!(kmh_to_mph(9), 6); // 5.592
}

#[test]
fn mph_exact_mile_multiples() {
    // 1_609_344 km/h is exactly 1_000_000 mph.
    assert_eq!(kmh_to_mph(1_609_344), 1_000_000);
}

#[test]
fn mph_known_train_speeds() {
    assert_eq!(kmh_to_mph(300), 186);
    assert_eq!(kmh_to_mph(320), 199);
    assert_eq!(kmh_to_mph(603), 375);
}

#[test]
fn mph_very_large_values() {
    assert_eq!(kmh_to_mph(1_000_000), 621_371);
    assert_eq!(kmh_to_mph(u32::MAX), 2_668_768_949);
}
