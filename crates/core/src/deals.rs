//! Deal detection and the `/deals` page selection (Req 10.1–10.4, 10.6, 10.7).
//!
//! Rule (design.md, "Deal detection"):
//!
//! ```text
//! history = minimum prices for key over the 30 days before this run
//! if record.promotion:            -> Deal, reason Promotion
//! else if history.len() < 7:      -> not a Deal
//! else:
//!   m = median(history)
//!   if min <= m * (1 - t/100):    -> Deal, reason PriceDrop, savings_pct = round1((m - min)/m*100)
//!   else:                         -> not a Deal
//! ```
//!
//! A record that is both a promotion and at least the threshold below the
//! median is reported as `PriceDrop` with a savings percentage.

use std::cmp::Ordering;

use chrono::{DateTime, Utc};

use crate::prices::is_stale;
use crate::schema::{DealReason, PriceDataset, PriceRecord, PublishedPrice};

/// Default Deal_Threshold, in percent.
pub const DEFAULT_DEAL_THRESHOLD_PCT: f64 = 15.0;

/// Minimum number of history values needed for a price-comparison Deal (Req 10.3).
pub const MIN_HISTORY_LEN: usize = 7;

/// Outcome of [`detect_deal`] for one record.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DealResult {
    pub is_deal: bool,
    pub reason: Option<DealReason>,
    /// Set only for `PriceDrop` Deals (Req 10.4).
    pub savings_pct: Option<f64>,
    /// 30-day median of history minimums, when the history had enough values.
    pub median_min_30d: Option<f64>,
}

impl DealResult {
    const NONE: DealResult = DealResult {
        is_deal: false,
        reason: None,
        savings_pct: None,
        median_min_30d: None,
    };

    /// Combine this result with a record to produce its published form.
    pub fn publish(self, record: PriceRecord) -> PublishedPrice {
        PublishedPrice {
            record,
            is_deal: self.is_deal,
            deal_reason: self.reason,
            savings_pct: self.savings_pct,
            median_min_30d: self.median_min_30d,
        }
    }
}

/// Median of `values`. Even-length inputs average the two middle values.
/// Returns `NaN` for an empty slice.
pub fn median(values: &[f64]) -> f64 {
    if values.is_empty() {
        return f64::NAN;
    }
    let mut v = values.to_vec();
    v.sort_by(f64::total_cmp);
    let mid = v.len() / 2;
    if v.len() % 2 == 1 {
        v[mid]
    } else {
        (v[mid - 1] + v[mid]) / 2.0
    }
}

fn round1(x: f64) -> f64 {
    (x * 10.0).round() / 10.0
}

/// Decide whether `r` is a Deal given the 30-day `history` of minimum prices
/// for the same key (excluding this run) and a threshold in percent.
///
/// A non-positive median never yields a `PriceDrop` (no meaningful savings
/// percentage exists); promotions still apply.
pub fn detect_deal(r: &PriceRecord, history: &[f64], threshold_pct: f64) -> DealResult {
    let promotion = DealResult {
        is_deal: r.promotion,
        reason: r.promotion.then_some(DealReason::Promotion),
        ..DealResult::NONE
    };
    if history.len() < MIN_HISTORY_LEN {
        return promotion;
    }
    let m = median(history);
    if m.is_nan() || m <= 0.0 {
        return promotion;
    }
    let with_median = DealResult {
        median_min_30d: Some(m),
        ..promotion
    };
    if r.min <= m * (1.0 - threshold_pct / 100.0) {
        DealResult {
            is_deal: true,
            reason: Some(DealReason::PriceDrop),
            savings_pct: Some(round1((m - r.min) / m * 100.0)),
            median_min_30d: Some(m),
        }
    } else {
        with_median
    }
}

/// Records for the `/deals` page: every fresh Deal, ordered by `savings_pct`
/// descending, then promotion-only deals (no savings) by `min` ascending.
/// Ties break on `min`, then record key, then provider id.
pub fn select_deals_page(ds: &PriceDataset, now: DateTime<Utc>) -> Vec<PublishedPrice> {
    let mut out: Vec<PublishedPrice> = ds
        .records
        .iter()
        .filter(|p| p.is_deal && !is_stale(p, now))
        .cloned()
        .collect();
    out.sort_by(compare_deals);
    out
}

fn compare_deals(a: &PublishedPrice, b: &PublishedPrice) -> Ordering {
    let by_savings = match (a.savings_pct, b.savings_pct) {
        (Some(x), Some(y)) => y.total_cmp(&x),
        (Some(_), None) => Ordering::Less,
        (None, Some(_)) => Ordering::Greater,
        (None, None) => Ordering::Equal,
    };
    by_savings
        .then_with(|| a.record.min.total_cmp(&b.record.min))
        .then_with(|| a.record.route_id.cmp(&b.record.route_id))
        .then_with(|| a.record.service_class_id.cmp(&b.record.service_class_id))
        .then_with(|| a.record.provider_id.cmp(&b.record.provider_id))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::schema::AvailabilityStatus;
    use chrono::{Duration, TimeZone};

    fn rec(route: &str, min: f64, promotion: bool, retrieved_at: DateTime<Utc>) -> PriceRecord {
        PriceRecord {
            route_id: route.into(),
            service_class_id: "std".into(),
            currency: "EUR".into(),
            min,
            max: None,
            availability: AvailabilityStatus::Available,
            promotion,
            provider_id: "curated".into(),
            retrieved_at,
        }
    }

    fn t0() -> DateTime<Utc> {
        Utc.with_ymd_and_hms(2025, 1, 10, 0, 0, 0).unwrap()
    }

    const HIST: [f64; 7] = [100.0; 7];

    #[test]
    fn median_odd_even_empty() {
        assert_eq!(median(&[3.0, 1.0, 2.0]), 2.0);
        assert_eq!(median(&[4.0, 1.0, 3.0, 2.0]), 2.5);
        assert!(median(&[]).is_nan());
    }

    #[test]
    fn promotion_is_deal_even_without_history() {
        let d = detect_deal(&rec("r", 100.0, true, t0()), &[], 15.0);
        assert!(d.is_deal);
        assert_eq!(d.reason, Some(DealReason::Promotion));
        assert_eq!(d.savings_pct, None);
    }

    #[test]
    fn short_history_never_price_drop() {
        let d = detect_deal(&rec("r", 10.0, false, t0()), &HIST[..6], 15.0);
        assert_eq!(d, DealResult::NONE);
    }

    #[test]
    fn threshold_boundary_is_inclusive() {
        let d = detect_deal(&rec("r", 85.0, false, t0()), &HIST, 15.0);
        assert!(d.is_deal);
        assert_eq!(d.reason, Some(DealReason::PriceDrop));
        assert_eq!(d.savings_pct, Some(15.0));
        assert_eq!(d.median_min_30d, Some(100.0));

        let d = detect_deal(&rec("r", 85.1, false, t0()), &HIST, 15.0);
        assert!(!d.is_deal);
        assert_eq!(d.median_min_30d, Some(100.0));
    }

    #[test]
    fn promotion_below_threshold_reports_price_drop() {
        let d = detect_deal(&rec("r", 66.66, true, t0()), &HIST, 15.0);
        assert_eq!(d.reason, Some(DealReason::PriceDrop));
        assert_eq!(d.savings_pct, Some(33.3));
    }

    #[test]
    fn deals_page_filters_and_orders() {
        let now = t0();
        let fresh = now - Duration::hours(48);
        let stale = now - Duration::hours(48) - Duration::seconds(1);
        let mk = |route: &str, min: f64, deal: bool, savings: Option<f64>, at| PublishedPrice {
            record: rec(route, min, savings.is_none(), at),
            is_deal: deal,
            deal_reason: deal.then_some(if savings.is_some() {
                DealReason::PriceDrop
            } else {
                DealReason::Promotion
            }),
            savings_pct: savings,
            median_min_30d: None,
        };
        let ds = PriceDataset {
            schema_version: 1,
            generated_at: now,
            deal_threshold_pct: DEFAULT_DEAL_THRESHOLD_PCT,
            records: vec![
                mk("promo-b", 50.0, true, None, fresh),
                mk("low", 80.0, true, Some(20.0), fresh),
                mk("not-deal", 10.0, false, None, fresh),
                mk("stale", 10.0, true, Some(90.0), stale),
                mk("promo-a", 30.0, true, None, fresh),
                mk("high", 40.0, true, Some(40.0), fresh),
            ],
        };
        let ids: Vec<_> = select_deals_page(&ds, now)
            .into_iter()
            .map(|p| p.record.route_id)
            .collect();
        assert_eq!(ids, ["high", "low", "promo-a", "promo-b"]);
    }
}
