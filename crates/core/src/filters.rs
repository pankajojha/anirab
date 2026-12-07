//! Train list views and structured filters (Req 8.2).
//!
//! [`TrainView`] is the flattened, price-aware view of a Train used by list
//! pages, Train cards, the A2UI mappers, and the MCP server. Build it with
//! [`train_views`], narrow it with [`apply_filters`], and order it with
//! [`crate::sort::sort_trains`].

use std::collections::BTreeSet;

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

use crate::catalog::Catalog;
use crate::prices::{is_stale, lowest_price_for_train, price_for};
use crate::schema::{
    AvailabilityStatus, FilterState, IsoAlpha2, Money, PriceDataset, PublishedPrice, Train, TrainType,
};

/// Flattened view of one Train for lists and cards.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TrainView {
    pub id: String,
    pub slug: String,
    pub name: String,
    pub operator_id: String,
    pub operator_name: String,
    /// Operator home page, always `https` (Req 5.4, 5.5).
    pub operator_homepage_url: String,
    /// Official booking page when the Catalog has one (Req 5.1).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub booking_url: Option<String>,
    #[serde(rename = "type")]
    pub r#type: TrainType,
    pub served_countries: Vec<IsoAlpha2>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub top_speed_kmh: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub introduced_year: Option<i32>,
    pub primary_currency: String,
    /// Lowest current minimum price, from
    /// [`lowest_price_for_train`] (Req 3.6). `None` when no price exists.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lowest_price: Option<Money>,
    /// True when the record that supplies `lowest_price` is a Stale_Price.
    pub lowest_price_stale: bool,
    /// Distinct Availability_Status values shown for this Train, sorted.
    /// Never empty; see [`train_views`] for the exact rule.
    pub availability: Vec<AvailabilityStatus>,
    /// True when at least one of the Train's records is a fresh (not stale) Deal.
    pub has_deal: bool,
    /// Highest `savings_pct` among the Train's fresh Deals, if any has one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub best_savings_pct: Option<f64>,
}

/// Builds one [`TrainView`] per Catalog Train, in Catalog order.
///
/// A Train's records are the dataset records for each pair of one of its
/// `route_ids` and one of its `service_classes`.
///
/// `availability` is the sorted set of statuses of those records, plus
/// `Unknown` when any route/class pair has no record (the UI shows such a
/// pair as "Price not available", status unknown, Req 3.5). A Train with no
/// route/class pairs, or any Train when `ds` is `None`, gets `[Unknown]`.
///
/// When `ds` is `None` (for example `prices.json` could not be read), every
/// price field is empty and `has_deal` is false (Req 3.5, 14.8). Deal fields
/// ignore Stale_Prices, matching the `/deals` page (Req 10.7).
pub fn train_views(catalog: &Catalog, ds: Option<&PriceDataset>, now: DateTime<Utc>) -> Vec<TrainView> {
    catalog.trains().iter().map(|t| train_view(catalog, t, ds, now)).collect()
}

fn train_view(catalog: &Catalog, t: &Train, ds: Option<&PriceDataset>, now: DateTime<Utc>) -> TrainView {
    let operator = catalog.operator(&t.operator_id);
    let mut view = TrainView {
        id: t.id.clone(),
        slug: t.slug.clone(),
        name: t.name.clone(),
        operator_id: t.operator_id.clone(),
        operator_name: operator.map(|o| o.name.clone()).unwrap_or_default(),
        operator_homepage_url: operator.map(|o| o.homepage_url.as_str().to_owned()).unwrap_or_default(),
        booking_url: t.booking_url.as_ref().map(|u| u.as_str().to_owned()),
        r#type: t.r#type,
        served_countries: t.served_countries.clone(),
        top_speed_kmh: t.top_speed_kmh,
        introduced_year: t.introduced_year,
        primary_currency: t.primary_currency.clone(),
        lowest_price: None,
        lowest_price_stale: false,
        availability: vec![AvailabilityStatus::Unknown],
        has_deal: false,
        best_savings_pct: None,
    };
    let Some(ds) = ds else { return view };

    let mut statuses = BTreeSet::new();
    let mut records: Vec<&PublishedPrice> = Vec::new();
    for route in &t.route_ids {
        for class in &t.service_classes {
            match price_for(ds, route, &class.id) {
                Some(p) => {
                    statuses.insert(p.record.availability);
                    records.push(p);
                }
                None => {
                    statuses.insert(AvailabilityStatus::Unknown);
                }
            }
        }
    }
    if !statuses.is_empty() {
        view.availability = statuses.into_iter().collect();
    }

    view.lowest_price = lowest_price_for_train(t, ds);
    if let Some(lp) = &view.lowest_price {
        view.lowest_price_stale = records
            .iter()
            .find(|p| p.record.currency == lp.currency && p.record.min == lp.amount)
            .is_some_and(|p| is_stale(p, now));
    }

    let fresh_deals: Vec<&&PublishedPrice> = records.iter().filter(|p| p.is_deal && !is_stale(p, now)).collect();
    view.has_deal = !fresh_deals.is_empty();
    view.best_savings_pct = fresh_deals.iter().filter_map(|p| p.savings_pct).max_by(f64::total_cmp);
    view
}

/// True iff `t` satisfies every structured filter in `f`.
///
/// - `country`: any selected code is in `served_countries`.
/// - `type`: the Train_Type is one of the selected types.
/// - `min_speed_kmh`: `top_speed_kmh >= min`; Trains with unknown speed are
///   excluded whenever a minimum is set.
/// - `availability`: any selected status is in `t.availability` (so a Train
///   with no price records matches `unknown`).
///
/// An empty list or `None` means no restriction. `q` is ignored here; text
/// search is [`crate::search::search`].
pub fn matches_filters(t: &TrainView, f: &FilterState) -> bool {
    let country_ok = f.country.is_empty() || f.country.iter().any(|c| t.served_countries.contains(c));
    let type_ok = f.r#type.is_empty() || f.r#type.contains(&t.r#type);
    let speed_ok = match f.min_speed_kmh {
        None => true,
        Some(min) => t.top_speed_kmh.is_some_and(|s| s >= min),
    };
    let availability_ok = f.availability.is_empty() || f.availability.iter().any(|a| t.availability.contains(a));
    country_ok && type_ok && speed_ok && availability_ok
}

/// The trains that satisfy every structured filter in `f`, in input order
/// (Req 8.2). See [`matches_filters`] for the rules; `q`, `sort`, and `dir`
/// are not applied here.
pub fn apply_filters(trains: &[TrainView], f: &FilterState) -> Vec<TrainView> {
    trains.iter().filter(|t| matches_filters(t, f)).cloned().collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalog::validate_catalog;
    use crate::schema::{
        Country, DealReason, HttpsUrl, Operator, PriceRecord, RawCatalog, Route, ServiceClass, Station,
    };
    use chrono::{Duration, NaiveDate, TimeZone};

    fn cc(s: &str) -> IsoAlpha2 {
        IsoAlpha2::parse(s).unwrap()
    }

    fn now() -> DateTime<Utc> {
        Utc.with_ymd_and_hms(2025, 1, 10, 0, 0, 0).unwrap()
    }

    fn class(id: &str) -> ServiceClass {
        ServiceClass { id: id.into(), name: id.into(), description: id.into(), amenities: vec![] }
    }

    fn train(id: &str, ty: TrainType, countries: &[&str], speed: Option<u32>, routes: &[&str]) -> Train {
        Train {
            id: id.into(),
            slug: id.into(),
            name: id.into(),
            operator_id: "op".into(),
            r#type: ty,
            served_countries: countries.iter().map(|c| cc(c)).collect(),
            top_speed_kmh: speed,
            introduced_year: None,
            features: vec![],
            service_classes: vec![class("std"), class("first")],
            comfort: None,
            route_ids: routes.iter().map(|r| r.to_string()).collect(),
            booking_url: None,
            primary_currency: "EUR".into(),
            former_project_id: None,
            source_url: HttpsUrl::parse("https://example.com/").unwrap(),
            last_verified: NaiveDate::from_ymd_opt(2025, 1, 1).unwrap(),
        }
    }

    fn catalog() -> Catalog {
        let station = |id: &str, c: &str| Station { id: id.into(), name: id.into(), country: cc(c), lat: 48.0, lon: 2.0 };
        let route = |id: &str, t: &str| Route {
            id: id.into(),
            train_id: t.into(),
            station_ids: vec!["a".into(), "b".into()],
            typical_duration_min: None,
        };
        let raw = RawCatalog {
            countries: vec![
                Country { code: cc("FR"), name: "France".into(), iso_numeric: "250".into(), flag: "fr".into() },
                Country { code: cc("DE"), name: "Germany".into(), iso_numeric: "276".into(), flag: "de".into() },
            ],
            operators: vec![Operator {
                id: "op".into(),
                name: "Rail Co".into(),
                homepage_url: HttpsUrl::parse("https://rail.example/").unwrap(),
                countries: vec![cc("FR"), cc("DE")],
            }],
            stations: vec![station("a", "FR"), station("b", "DE")],
            trains: vec![
                train("tgv", TrainType::HighSpeed, &["FR"], Some(320), &["r1"]),
                train("ice", TrainType::HighSpeed, &["DE", "FR"], Some(300), &["r2"]),
                train("ter", TrainType::Regional, &["FR"], None, &[]),
            ],
            routes: vec![route("r1", "tgv"), route("r2", "ice")],
            development_projects: vec![],
        };
        validate_catalog(&raw).expect("valid test catalog")
    }

    fn price(route: &str, class: &str, min: f64, a: AvailabilityStatus, age_h: i64, deal: Option<f64>) -> PublishedPrice {
        PublishedPrice {
            record: PriceRecord {
                route_id: route.into(),
                service_class_id: class.into(),
                currency: "EUR".into(),
                min,
                max: None,
                availability: a,
                promotion: false,
                provider_id: "curated".into(),
                retrieved_at: now() - Duration::hours(age_h),
            },
            is_deal: deal.is_some(),
            deal_reason: deal.map(|_| DealReason::PriceDrop),
            savings_pct: deal,
            median_min_30d: None,
        }
    }

    fn dataset() -> PriceDataset {
        use AvailabilityStatus::*;
        PriceDataset {
            schema_version: 1,
            generated_at: now(),
            deal_threshold_pct: 15.0,
            records: vec![
                price("r1", "std", 40.0, Available, 1, Some(20.0)),
                price("r1", "first", 90.0, Limited, 1, None),
                // ice: only one class priced, stale deal
                price("r2", "std", 30.0, SoldOut, 72, Some(50.0)),
            ],
        }
    }

    fn ids(v: &[TrainView]) -> Vec<&str> {
        v.iter().map(|t| t.id.as_str()).collect()
    }

    fn sample_views() -> Vec<TrainView> {
        train_views(&catalog(), Some(&dataset()), now())
    }

    #[test]
    fn views_without_prices_are_unknown() {
        let v = train_views(&catalog(), None, now());
        assert_eq!(ids(&v), ["tgv", "ice", "ter"]);
        for t in &v {
            assert_eq!(t.availability, [AvailabilityStatus::Unknown]);
            assert!(t.lowest_price.is_none() && !t.has_deal && t.best_savings_pct.is_none());
        }
        assert_eq!(v[0].operator_name, "Rail Co");
        assert_eq!(v[0].operator_homepage_url, "https://rail.example/");
    }

    #[test]
    fn views_with_prices() {
        use AvailabilityStatus::*;
        let v = sample_views();
        let tgv = &v[0];
        assert_eq!(tgv.availability, [Available, Limited]);
        assert_eq!(tgv.lowest_price, Some(Money { amount: 40.0, currency: "EUR".into() }));
        assert!(!tgv.lowest_price_stale);
        assert!(tgv.has_deal);
        assert_eq!(tgv.best_savings_pct, Some(20.0));

        let ice = &v[1];
        // "first" on r2 has no record, so Unknown is included.
        assert_eq!(ice.availability, [SoldOut, Unknown]);
        assert!(ice.lowest_price_stale);
        // The only deal is stale, so it does not count.
        assert!(!ice.has_deal);
        assert_eq!(ice.best_savings_pct, None);

        let ter = &v[2];
        assert_eq!(ter.availability, [Unknown]);
        assert!(ter.lowest_price.is_none());
    }

    #[test]
    fn empty_filter_returns_all_in_order() {
        let v = sample_views();
        assert_eq!(apply_filters(&v, &FilterState::default()), v);
    }

    #[test]
    fn filter_by_country_any_of() {
        let v = sample_views();
        let f = FilterState { country: vec![cc("DE")], ..Default::default() };
        assert_eq!(ids(&apply_filters(&v, &f)), ["ice"]);
        let f = FilterState { country: vec![cc("DE"), cc("FR")], ..Default::default() };
        assert_eq!(ids(&apply_filters(&v, &f)), ["tgv", "ice", "ter"]);
    }

    #[test]
    fn filter_by_type() {
        let v = sample_views();
        let f = FilterState { r#type: vec![TrainType::Regional], ..Default::default() };
        assert_eq!(ids(&apply_filters(&v, &f)), ["ter"]);
        let f = FilterState { r#type: vec![TrainType::Maglev], ..Default::default() };
        assert!(apply_filters(&v, &f).is_empty());
    }

    #[test]
    fn min_speed_is_inclusive_and_excludes_unknown_speed() {
        let v = sample_views();
        let f = FilterState { min_speed_kmh: Some(300), ..Default::default() };
        assert_eq!(ids(&apply_filters(&v, &f)), ["tgv", "ice"]);
        let f = FilterState { min_speed_kmh: Some(0), ..Default::default() };
        assert_eq!(ids(&apply_filters(&v, &f)), ["tgv", "ice"]);
    }

    #[test]
    fn filter_by_availability() {
        use AvailabilityStatus::*;
        let v = sample_views();
        let f = FilterState { availability: vec![Unknown], ..Default::default() };
        assert_eq!(ids(&apply_filters(&v, &f)), ["ice", "ter"]);
        let f = FilterState { availability: vec![Limited, SoldOut], ..Default::default() };
        assert_eq!(ids(&apply_filters(&v, &f)), ["tgv", "ice"]);
    }

    #[test]
    fn filters_combine_and_ignore_q() {
        let v = sample_views();
        let f = FilterState {
            q: Some("nothing matches this".into()),
            country: vec![cc("FR")],
            r#type: vec![TrainType::HighSpeed],
            min_speed_kmh: Some(310),
            ..Default::default()
        };
        assert_eq!(ids(&apply_filters(&v, &f)), ["tgv"]);
    }
}
