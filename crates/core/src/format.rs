//! Display formatters shared by the site and the MCP server.

use crate::schema::PartialDate;

/// Label shown for a missing Train attribute (Req 2.7).
pub const NOT_AVAILABLE: &str = "Not available";

/// Label shown for an unknown Development_Project date (Req 4.6).
pub const TBA: &str = "TBA";

/// Label shown when no Price_Record exists for a Route and Service_Class (Req 3.5).
pub const PRICE_NOT_AVAILABLE: &str = "Price not available";

/// Label shown next to a Stale_Price (Req 3.4).
pub const PRICE_MAY_BE_OUTDATED: &str = "price may be outdated";

/// Note shown with every displayed price (Req 3.3).
pub const INDICATIVE_PRICE_NOTE: &str =
    "Prices are indicative. The final fare is set on the operator website.";

/// Label of the Operator home page link used when a Train has no booking URL (Req 5.5).
pub const OPERATOR_WEBSITE: &str = "Operator website";

/// Kilometres in one statute mile.
pub const KM_PER_MILE: f64 = 1.609344;

/// Converts km/h to mph, rounded to the nearest whole number (Req 2.2).
///
/// The result is within 0.5 of `kmh / 1.609344` and is monotonic
/// non-decreasing in `kmh`.
pub fn kmh_to_mph(kmh: u32) -> u32 {
    (f64::from(kmh) / KM_PER_MILE).round() as u32
}

/// Formats `v` with `f`, or returns "Not available" when `v` is `None` (Req 2.7).
pub fn format_optional<T>(v: Option<T>, f: impl Fn(&T) -> String) -> String {
    match v {
        Some(ref x) => f(x),
        None => NOT_AVAILABLE.to_owned(),
    }
}

/// Formats a project date as `YYYY`, `YYYY-MM`, or `YYYY-MM-DD` matching its
/// precision, or "TBA" when the date is unknown (Req 4.6).
pub fn format_project_date(d: Option<&PartialDate>) -> String {
    match d {
        Some(d) => d.to_string(),
        None => TBA.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::NaiveDate;

    #[test]
    fn converts_common_speeds() {
        assert_eq!(kmh_to_mph(0), 0);
        assert_eq!(kmh_to_mph(1), 1);
        assert_eq!(kmh_to_mph(100), 62);
        assert_eq!(kmh_to_mph(300), 186);
        assert_eq!(kmh_to_mph(320), 199);
        assert_eq!(kmh_to_mph(603), 375);
    }

    #[test]
    fn mph_is_close_and_monotonic() {
        let mut prev = 0;
        for kmh in 1..=1000u32 {
            let mph = kmh_to_mph(kmh);
            assert!((f64::from(mph) - f64::from(kmh) / KM_PER_MILE).abs() <= 0.5);
            assert!(mph >= prev);
            prev = mph;
        }
    }

    #[test]
    fn optional_formats_value_or_not_available() {
        assert_eq!(format_optional(Some(2019), |y| y.to_string()), "2019");
        assert_eq!(format_optional(None::<i32>, |y| y.to_string()), "Not available");
        assert_eq!(format_optional(Some("x"), |s| format!("<{s}>")), "<x>");
    }

    #[test]
    fn project_date_formats_by_precision_or_tba() {
        assert_eq!(format_project_date(None), "TBA");
        assert_eq!(format_project_date(Some(&PartialDate::Year(2030))), "2030");
        assert_eq!(format_project_date(Some(&PartialDate::YearMonth(2030, 3))), "2030-03");
        let full = PartialDate::Full(NaiveDate::from_ymd_opt(2031, 12, 5).unwrap());
        assert_eq!(format_project_date(Some(&full)), "2031-12-05");
    }
}
