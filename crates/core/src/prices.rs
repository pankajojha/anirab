//! Price lookup, staleness, lowest-price logic, and price record validation
//! (Req 3.4, 3.5, 3.6, 9.4).

use std::fmt;

use chrono::{DateTime, Duration, Utc};

use crate::catalog::CatalogIndex;
use crate::currency::is_valid_currency;
use crate::schema::{Money, PriceDataset, PriceRecord, PublishedPrice, RawPriceRecord, Train};

/// Why the Refresh_Job dropped a [`RawPriceRecord`] (Req 9.4).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum RejectReason {
    /// `route_id` is not a Route in the Catalog.
    UnknownRoute,
    /// The Route exists but its Train has no Service_Class `service_class_id`.
    UnknownServiceClass,
    /// `min` or `max` is NaN or infinite.
    NonFinitePrice,
    /// `min < 0` or `max < 0`.
    NegativePrice,
    /// `max` is present and below `min`.
    MaxBelowMin,
    /// `currency` is not an ISO 4217 code from the bundled table.
    InvalidCurrency,
}

impl RejectReason {
    /// Every reason, in check order.
    pub const ALL: [RejectReason; 6] = [
        RejectReason::UnknownRoute,
        RejectReason::UnknownServiceClass,
        RejectReason::NonFinitePrice,
        RejectReason::NegativePrice,
        RejectReason::MaxBelowMin,
        RejectReason::InvalidCurrency,
    ];

    /// Stable snake_case label used as the run-report counter key.
    pub fn as_str(self) -> &'static str {
        match self {
            RejectReason::UnknownRoute => "unknown_route",
            RejectReason::UnknownServiceClass => "unknown_service_class",
            RejectReason::NonFinitePrice => "non_finite_price",
            RejectReason::NegativePrice => "negative_price",
            RejectReason::MaxBelowMin => "max_below_min",
            RejectReason::InvalidCurrency => "invalid_currency",
        }
    }
}

impl fmt::Display for RejectReason {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Validates one provider record against the Catalog (Req 9.4).
///
/// Checks run in this order and the first failure is returned:
/// 1. the Route exists ([`RejectReason::UnknownRoute`]);
/// 2. the Route's Train offers the Service_Class ([`RejectReason::UnknownServiceClass`]);
/// 3. `min` and `max` are finite ([`RejectReason::NonFinitePrice`]);
/// 4. `min >= 0` and `max >= 0` ([`RejectReason::NegativePrice`]);
/// 5. `max`, when present, is `>= min` ([`RejectReason::MaxBelowMin`]);
/// 6. `currency` is a bundled ISO 4217 code ([`RejectReason::InvalidCurrency`]).
///
/// A minimum price of exactly `0` is accepted: Req 9.4 rejects only negative
/// prices, and free fares (for example passes or promotional seats) exist.
///
/// On success `provider_id` is attached, `retrieved_at` defaults to `now`
/// when the provider did not set it, and `promotion` defaults to `false`.
pub fn validate_price_record(
    r: &RawPriceRecord,
    idx: &CatalogIndex,
    provider_id: &str,
    now: DateTime<Utc>,
) -> Result<PriceRecord, RejectReason> {
    if !idx.has_route(&r.route_id) {
        return Err(RejectReason::UnknownRoute);
    }
    if !idx.route_has_service_class(&r.route_id, &r.service_class_id) {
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
    Ok(PriceRecord {
        route_id: r.route_id.clone(),
        service_class_id: r.service_class_id.clone(),
        currency: r.currency.clone(),
        min: r.min,
        max: r.max,
        availability: r.availability,
        promotion: r.promotion.unwrap_or(false),
        provider_id: provider_id.to_owned(),
        retrieved_at: r.retrieved_at.unwrap_or(now),
    })
}

/// Age after which a Price_Record is a Stale_Price. A record exactly this
/// old is still fresh; it is stale only when strictly older (Req 3.4).
pub const STALE_AFTER: Duration = Duration::hours(48);

/// True iff `now - retrieved_at > STALE_AFTER` (Req 3.4).
pub fn is_stale(r: &PublishedPrice, now: DateTime<Utc>) -> bool {
    now - r.record.retrieved_at > STALE_AFTER
}

/// The published record for one Route and Service_Class, if any. `None` means
/// the UI shows "Price not available" with Availability_Status unknown (Req 3.5).
pub fn price_for<'a>(ds: &'a PriceDataset, route: &str, class: &str) -> Option<&'a PublishedPrice> {
    ds.records
        .iter()
        .find(|p| p.record.route_id == route && p.record.service_class_id == class)
}

/// Lowest current minimum price across the Train's Routes and Service_Classes
/// (Req 3.6).
///
/// Only records whose `route_id` is in `t.route_ids` and whose
/// `service_class_id` is one of `t.service_classes` are considered. No
/// currency conversion is done:
///
/// - If any such record is in `t.primary_currency`, the result is the lowest
///   `min` among those records.
/// - Otherwise (fallback), the result is the lowest `min` among records in the
///   alphabetically first currency code present among the eligible records.
///
/// Returns `None` when no eligible record exists.
pub fn lowest_price_for_train(t: &Train, ds: &PriceDataset) -> Option<Money> {
    let eligible: Vec<&PublishedPrice> = ds
        .records
        .iter()
        .filter(|p| {
            t.route_ids.iter().any(|r| *r == p.record.route_id)
                && t.service_classes.iter().any(|c| c.id == p.record.service_class_id)
        })
        .collect();

    let currency: &str = if eligible.iter().any(|p| p.record.currency == t.primary_currency) {
        &t.primary_currency
    } else {
        eligible.iter().map(|p| p.record.currency.as_str()).min()?
    };

    eligible
        .iter()
        .filter(|p| p.record.currency == currency)
        .map(|p| p.record.min)
        .min_by(f64::total_cmp)
        .map(|amount| Money {
            amount,
            currency: currency.to_owned(),
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::schema::{AvailabilityStatus, PriceRecord};
    use chrono::TimeZone;

    fn now() -> DateTime<Utc> {
        Utc.with_ymd_and_hms(2025, 1, 10, 0, 0, 0).unwrap()
    }

    fn pp(route: &str, class: &str, currency: &str, min: f64, at: DateTime<Utc>) -> PublishedPrice {
        PublishedPrice {
            record: PriceRecord {
                route_id: route.into(),
                service_class_id: class.into(),
                currency: currency.into(),
                min,
                max: None,
                availability: AvailabilityStatus::Available,
                promotion: false,
                provider_id: "curated".into(),
                retrieved_at: at,
            },
            is_deal: false,
            deal_reason: None,
            savings_pct: None,
            median_min_30d: None,
        }
    }

    fn ds(records: Vec<PublishedPrice>) -> PriceDataset {
        PriceDataset {
            schema_version: crate::PRICE_DATASET_SCHEMA_VERSION,
            generated_at: now(),
            deal_threshold_pct: 15.0,
            records,
        }
    }

    fn train(primary_currency: &str) -> Train {
        serde_json::from_value(serde_json::json!({
            "id": "t1",
            "slug": "t1",
            "name": "T1",
            "operator_id": "op",
            "type": "high_speed",
            "served_countries": ["FR"],
            "service_classes": [
                {"id": "std", "name": "Standard", "description": "d"},
                {"id": "first", "name": "First", "description": "d"}
            ],
            "route_ids": ["r1", "r2"],
            "primary_currency": primary_currency,
            "source_url": "https://example.com",
            "last_verified": "2025-01-01"
        }))
        .unwrap()
    }

    #[test]
    fn stale_boundary_is_strict() {
        let n = now();
        assert!(!is_stale(&pp("r", "c", "EUR", 1.0, n), n));
        assert!(!is_stale(&pp("r", "c", "EUR", 1.0, n - STALE_AFTER), n));
        assert!(is_stale(
            &pp("r", "c", "EUR", 1.0, n - STALE_AFTER - Duration::seconds(1)),
            n
        ));
    }

    #[test]
    fn price_for_finds_exact_key() {
        let d = ds(vec![
            pp("r1", "std", "EUR", 10.0, now()),
            pp("r1", "first", "EUR", 20.0, now()),
        ]);
        assert_eq!(price_for(&d, "r1", "first").unwrap().record.min, 20.0);
        assert!(price_for(&d, "r1", "sleeper").is_none());
        assert!(price_for(&d, "r9", "std").is_none());
    }

    #[test]
    fn lowest_uses_primary_currency_and_ignores_other_trains() {
        let d = ds(vec![
            pp("r1", "std", "EUR", 30.0, now()),
            pp("r2", "first", "EUR", 25.0, now()),
            pp("r1", "std", "GBP", 1.0, now()),     // other currency
            pp("r9", "std", "EUR", 2.0, now()),     // other route
            pp("r1", "sleeper", "EUR", 3.0, now()), // class not on train
        ]);
        assert_eq!(
            lowest_price_for_train(&train("EUR"), &d),
            Some(Money { amount: 25.0, currency: "EUR".into() })
        );
    }

    #[test]
    fn lowest_falls_back_to_first_sorted_currency() {
        let d = ds(vec![
            pp("r1", "std", "USD", 5.0, now()),
            pp("r1", "first", "GBP", 40.0, now()),
            pp("r2", "std", "GBP", 35.0, now()),
        ]);
        assert_eq!(
            lowest_price_for_train(&train("EUR"), &d),
            Some(Money { amount: 35.0, currency: "GBP".into() })
        );
    }

    fn index() -> CatalogIndex {
        let raw: crate::schema::RawCatalog = serde_json::from_value(serde_json::json!({
            "countries": [{"code": "FR", "name": "France", "iso_numeric": "250", "flag": "🇫🇷"}],
            "operators": [{"id": "op", "name": "Op", "homepage_url": "https://example.com", "countries": ["FR"]}],
            "stations": [
                {"id": "a", "name": "A", "country": "FR", "lat": 48.0, "lon": 2.0},
                {"id": "b", "name": "B", "country": "FR", "lat": 45.0, "lon": 4.0}
            ],
            "trains": [serde_json::to_value(train("EUR")).unwrap()],
            "routes": [
                {"id": "r1", "train_id": "t1", "station_ids": ["a", "b"]},
                {"id": "r2", "train_id": "t1", "station_ids": ["b", "a"]}
            ],
            "development_projects": []
        }))
        .unwrap();
        crate::catalog::validate_catalog(&raw).unwrap().index().clone()
    }

    fn raw(route: &str, class: &str, currency: &str, min: f64, max: Option<f64>) -> RawPriceRecord {
        RawPriceRecord {
            route_id: route.into(),
            service_class_id: class.into(),
            currency: currency.into(),
            min,
            max,
            availability: AvailabilityStatus::Limited,
            promotion: None,
            retrieved_at: None,
        }
    }

    fn check(r: &RawPriceRecord) -> Result<PriceRecord, RejectReason> {
        validate_price_record(r, &index(), "curated", now())
    }

    #[test]
    fn accepts_valid_record_and_fills_defaults() {
        let got = check(&raw("r1", "first", "EUR", 49.5, Some(120.0))).unwrap();
        assert_eq!(
            got,
            PriceRecord {
                route_id: "r1".into(),
                service_class_id: "first".into(),
                currency: "EUR".into(),
                min: 49.5,
                max: Some(120.0),
                availability: AvailabilityStatus::Limited,
                promotion: false,
                provider_id: "curated".into(),
                retrieved_at: now(),
            }
        );
    }

    #[test]
    fn keeps_provider_timestamp_and_promotion() {
        let at = now() - Duration::hours(3);
        let mut r = raw("r2", "std", "EUR", 10.0, None);
        r.retrieved_at = Some(at);
        r.promotion = Some(true);
        let got = check(&r).unwrap();
        assert_eq!(got.retrieved_at, at);
        assert!(got.promotion);
    }

    #[test]
    fn zero_min_and_equal_max_are_accepted() {
        assert!(check(&raw("r1", "std", "EUR", 0.0, None)).is_ok());
        assert!(check(&raw("r1", "std", "EUR", 0.0, Some(0.0))).is_ok());
        assert!(check(&raw("r1", "std", "EUR", 25.0, Some(25.0))).is_ok());
    }

    #[test]
    fn rejects_each_reason() {
        use RejectReason::*;
        let cases = [
            (raw("r9", "std", "EUR", 10.0, None), UnknownRoute),
            (raw("r1", "sleeper", "EUR", 10.0, None), UnknownServiceClass),
            (raw("r1", "std", "EUR", f64::NAN, None), NonFinitePrice),
            (raw("r1", "std", "EUR", 10.0, Some(f64::INFINITY)), NonFinitePrice),
            (raw("r1", "std", "EUR", -0.01, None), NegativePrice),
            (raw("r1", "std", "EUR", 10.0, Some(9.99)), MaxBelowMin),
            (raw("r1", "std", "eur", 10.0, None), InvalidCurrency),
            (raw("r1", "std", "XYZ", 10.0, None), InvalidCurrency),
            (raw("r1", "std", "", 10.0, None), InvalidCurrency),
        ];
        for (r, want) in cases {
            assert_eq!(check(&r), Err(want), "{r:?}");
        }
    }

    #[test]
    fn reject_reason_labels_are_stable_and_unique() {
        let labels: Vec<_> = RejectReason::ALL.iter().map(|r| r.to_string()).collect();
        assert_eq!(
            labels,
            [
                "unknown_route",
                "unknown_service_class",
                "non_finite_price",
                "negative_price",
                "max_below_min",
                "invalid_currency"
            ]
        );
    }

    #[test]
    fn lowest_none_without_records() {
        let d = ds(vec![pp("r9", "std", "EUR", 5.0, now())]);
        assert_eq!(lowest_price_for_train(&train("EUR"), &d), None);
    }
}
