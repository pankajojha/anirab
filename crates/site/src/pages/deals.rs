//! Deals: the `/deals` page and the home-page Deals strip (Req 10.5–10.7).
//!
//! Both mount the same DealsList island. The island loads `/data/prices.json`
//! through the shared price loader and lists
//! `atlas_core::deals::select_deals_page` (fresh Deals only, highest savings
//! first, promotion-only Deals after). The home-page strip sets `data-limit`
//! to show only the top few. All selection and naming is in
//! [`deals_list_view`], which is plain Rust and unit tested.
use atlas_core::catalog::Catalog;
use atlas_core::deals::select_deals_page;
use atlas_core::schema::PublishedPrice;
use chrono::{DateTime, Utc};
use dioxus::prelude::*;

use crate::catalog_data::catalog;
use crate::components::{Card, CardContent};
use crate::islands::use_island_attrs;
use crate::prices::{now, price_cell_view, use_prices, PriceCellContent, PriceCellView, PriceState};
use crate::routes::train_path;

/// Island name of the Deals list.
pub const DEALS_LIST_ISLAND: &str = "deals-list";
/// Number of Deals shown in the home-page strip.
pub const HOME_DEALS_LIMIT: usize = 3;
/// Shown when `prices.json` cannot be read.
pub const PRICES_UNAVAILABLE: &str = "Prices are temporarily unavailable";
/// Shown when the dataset loaded but holds no current Deals.
pub const NO_DEALS: &str = "No deals right now";
/// Shown while `prices.json` is being fetched.
pub const LOADING_DEALS: &str = "Loading deals…";
/// No-JavaScript fallback text.
pub const DEALS_NEED_JS: &str = "Current deals load with JavaScript.";
/// Label of the strip's link to `/deals`.
pub const SEE_ALL_DEALS: &str = "See all deals";

/// One Deal row.
#[derive(Debug, Clone, PartialEq)]
pub struct DealRowView {
    /// `route|class`, unique per row.
    pub key: String,
    pub train_name: String,
    /// `/train/{slug}`, when the train resolves.
    pub train_href: Option<String>,
    pub origin: String,
    pub destination: String,
    pub class_name: String,
    /// Price, Deal badge text, availability, and retrieval time.
    pub price: PriceCellView,
}

/// What the DealsList shows.
#[derive(Debug, Clone, PartialEq)]
pub enum DealsListView {
    Loading,
    /// "Prices are temporarily unavailable".
    Unavailable,
    /// "No deals right now".
    Empty,
    Rows(Vec<DealRowView>),
}

/// Resolves a published Deal into display names via the Catalog
/// (route → train → service class, stations for origin and destination).
pub fn deal_row_view(p: &PublishedPrice, catalog: &Catalog, now: DateTime<Utc>) -> DealRowView {
    let r = &p.record;
    let route = catalog.route(&r.route_id);
    let train = route.and_then(|rt| catalog.train(&rt.train_id));
    let station_name = |id: Option<&String>| {
        id.map(|id| catalog.station(id).map(|s| s.name.clone()).unwrap_or_else(|| id.clone()))
            .unwrap_or_default()
    };
    let class_name = train
        .and_then(|t| t.service_classes.iter().find(|c| c.id == r.service_class_id))
        .map(|c| c.name.clone())
        .unwrap_or_else(|| r.service_class_id.clone());
    DealRowView {
        key: format!("{}|{}", r.route_id, r.service_class_id),
        train_name: train.map(|t| t.name.clone()).unwrap_or_else(|| r.route_id.clone()),
        train_href: train.map(|t| train_path(&t.slug)),
        origin: station_name(route.and_then(|rt| rt.station_ids.first())),
        destination: station_name(route.and_then(|rt| rt.station_ids.last())),
        class_name,
        price: price_cell_view(Some(p), now),
    }
}

/// The DealsList view for a price state: fresh Deals in `/deals` order,
/// truncated to `limit` when given.
pub fn deals_list_view(
    state: &PriceState,
    catalog: &Catalog,
    now: DateTime<Utc>,
    limit: Option<usize>,
) -> DealsListView {
    let ds = match state {
        PriceState::Loading => return DealsListView::Loading,
        PriceState::Unavailable => return DealsListView::Unavailable,
        PriceState::Ready(ds) => ds,
    };
    let mut deals = select_deals_page(ds, now);
    if let Some(n) = limit {
        deals.truncate(n);
    }
    if deals.is_empty() {
        return DealsListView::Empty;
    }
    DealsListView::Rows(deals.iter().map(|p| deal_row_view(p, catalog, now)).collect())
}

/// Parses `data-limit`; absent or invalid means no limit.
pub fn parse_limit(attr: Option<&str>) -> Option<usize> {
    attr.and_then(|s| s.trim().parse().ok()).filter(|n| *n > 0)
}

#[component]
pub fn DealsListContent(view: DealsListView) -> Element {
    match view {
        DealsListView::Loading => rsx! {
            p { class: "text-muted-foreground", "aria-busy": "true", "{LOADING_DEALS}" }
        },
        DealsListView::Unavailable => rsx! {
            p { class: "text-muted-foreground", role: "status", "{PRICES_UNAVAILABLE}" }
        },
        DealsListView::Empty => rsx! {
            p { class: "text-muted-foreground", role: "status", "{NO_DEALS}" }
        },
        DealsListView::Rows(rows) => rsx! {
            ol { class: "grid grid-cols-1 gap-4 md:grid-cols-2 xl:grid-cols-3",
                for row in rows {
                    li { key: "{row.key}",
                        Card { class: "h-full",
                            CardContent {
                                h3 { class: "text-lg font-semibold leading-tight",
                                    if let Some(href) = &row.train_href {
                                        a { href: "{href}", class: "underline", "{row.train_name}" }
                                    } else {
                                        "{row.train_name}"
                                    }
                                }
                                p { class: "mb-1 text-sm",
                                    "{row.origin} "
                                    span { "aria-hidden": "true", "→" }
                                    span { class: "sr-only", "to" }
                                    " {row.destination}"
                                }
                                p { class: "mb-2 text-sm text-muted-foreground", "{row.class_name}" }
                                PriceCellContent { view: row.price.clone() }
                            }
                        }
                    }
                }
            }
        },
    }
}

/// Mount point of the DealsList. `limit` sets `data-limit` (compact strip).
/// Pre-renders a no-JavaScript message with a link to `/deals`.
#[component]
pub fn DealsListMount(#[props(optional)] limit: Option<usize>) -> Element {
    let limit_attr = limit.map(|n| n.to_string());
    rsx! {
        div {
            "data-island": DEALS_LIST_ISLAND,
            "data-limit": limit_attr,
            // The compact strip fills in after the price JSON loads: reserve its rows.
            class: if limit.is_some() { "deals-slot" } else { "" },
            p { "data-island-fallback": "", class: "text-muted-foreground",
                "{DEALS_NEED_JS} "
                a { href: "/deals", class: "underline", "View the deals page" }
            }
        }
    }
}

/// Island root for `data-island="deals-list"` (optional `data-limit`).
pub fn deals_list_island() -> Element {
    let attrs = use_island_attrs();
    let limit = parse_limit(attrs.get("data-limit"));
    let state = use_prices();
    let view = deals_list_view(&state, catalog(), now(), limit);
    rsx! { DealsListContent { view } }
}

#[component]
pub fn DealsPage() -> Element {
    rsx! {
        h1 { class: "mb-2 text-2xl font-bold md:text-3xl", "Train deals" }
        p { class: "mb-6 text-muted-foreground",
            "Current fares at least 15% below their 30-day median, plus operator promotions. Highest savings first."
        }
        DealsListMount {}
    }
}

/// Featured Deals strip on the home page.
#[component]
pub fn DealsStrip() -> Element {
    rsx! {
        section { "aria-labelledby": "deals-heading", class: "mb-8",
            div { class: "mb-3 flex flex-wrap items-baseline justify-between gap-2",
                h2 { id: "deals-heading", class: "text-xl font-semibold", "Deals" }
                a { href: "/deals", class: "inline-block py-1 text-sm underline", "{SEE_ALL_DEALS}" }
            }
            DealsListMount { limit: HOME_DEALS_LIMIT }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use atlas_core::schema::{AvailabilityStatus, DealReason, PriceDataset, PriceRecord};
    use atlas_core::PRICE_DATASET_SCHEMA_VERSION;
    use chrono::{Duration, TimeZone};
    use std::rc::Rc;

    fn t0() -> DateTime<Utc> {
        Utc.with_ymd_and_hms(2025, 1, 9, 6, 0, 0).unwrap()
    }

    /// A record on a real catalog route/class.
    fn deal(class_idx: usize, savings: Option<f64>, min: f64, age_h: i64) -> PublishedPrice {
        let train = &catalog().trains()[0];
        let class = &train.service_classes[class_idx % train.service_classes.len()];
        PublishedPrice {
            record: PriceRecord {
                route_id: train.route_ids[0].clone(),
                service_class_id: class.id.clone(),
                currency: train.primary_currency.clone(),
                min,
                max: None,
                availability: AvailabilityStatus::Available,
                promotion: savings.is_none(),
                provider_id: format!("p{min}"),
                retrieved_at: t0() - Duration::hours(age_h),
            },
            is_deal: true,
            deal_reason: Some(if savings.is_some() { DealReason::PriceDrop } else { DealReason::Promotion }),
            savings_pct: savings,
            median_min_30d: None,
        }
    }

    fn ready(records: Vec<PublishedPrice>) -> PriceState {
        PriceState::Ready(Rc::new(PriceDataset {
            schema_version: PRICE_DATASET_SCHEMA_VERSION,
            generated_at: t0(),
            deal_threshold_pct: 15.0,
            records,
        }))
    }

    fn rows(v: DealsListView) -> Vec<DealRowView> {
        match v {
            DealsListView::Rows(r) => r,
            other => panic!("expected rows, got {other:?}"),
        }
    }

    #[test]
    fn orders_by_savings_then_promotions_and_omits_stale_and_non_deals() {
        let mut not_deal = deal(0, None, 5.0, 0);
        not_deal.is_deal = false;
        let state = ready(vec![
            deal(0, None, 30.0, 0),
            deal(0, Some(20.0), 40.0, 0),
            deal(0, Some(50.0), 10.0, 72), // stale
            deal(0, Some(35.0), 50.0, 1),
            not_deal,
        ]);
        let r = rows(deals_list_view(&state, catalog(), t0(), None));
        let labels: Vec<_> = r.iter().map(|r| r.price.deal.clone().unwrap()).collect();
        assert_eq!(labels, ["Deal \u{2212}35%", "Deal \u{2212}20%", "Deal"]);
        assert!(r.iter().all(|r| !r.price.stale));
    }

    #[test]
    fn limit_keeps_top_deals() {
        let state = ready(vec![deal(0, Some(16.0), 1.0, 0), deal(0, Some(40.0), 2.0, 0), deal(0, Some(25.0), 3.0, 0)]);
        let r = rows(deals_list_view(&state, catalog(), t0(), Some(2)));
        assert_eq!(r.len(), 2);
        assert_eq!(r[0].price.deal.as_deref(), Some("Deal \u{2212}40%"));
        assert_eq!(r[1].price.deal.as_deref(), Some("Deal \u{2212}25%"));
        assert_eq!(parse_limit(Some("3")), Some(3));
        assert_eq!(parse_limit(Some("x")), None);
        assert_eq!(parse_limit(Some("0")), None);
        assert_eq!(parse_limit(None), None);
    }

    #[test]
    fn unavailable_empty_and_loading_states() {
        assert_eq!(deals_list_view(&PriceState::Unavailable, catalog(), t0(), None), DealsListView::Unavailable);
        assert_eq!(deals_list_view(&PriceState::Loading, catalog(), t0(), None), DealsListView::Loading);
        assert_eq!(deals_list_view(&ready(vec![]), catalog(), t0(), None), DealsListView::Empty);
        // Only stale deals: nothing current.
        assert_eq!(deals_list_view(&ready(vec![deal(0, Some(30.0), 1.0, 49)]), catalog(), t0(), None), DealsListView::Empty);
    }

    #[test]
    fn row_resolves_train_route_and_class_names() {
        let c = catalog();
        let train = &c.trains()[0];
        let route = c.route(&train.route_ids[0]).unwrap();
        let r = deal_row_view(&deal(0, Some(20.0), 10.0, 0), c, t0());
        assert_eq!(r.train_name, train.name);
        assert_eq!(r.train_href, Some(train_path(&train.slug)));
        assert_eq!(r.origin, c.station(&route.station_ids[0]).unwrap().name);
        assert_eq!(r.destination, c.station(route.station_ids.last().unwrap()).unwrap().name);
        assert_eq!(r.class_name, train.service_classes[0].name);
        assert!(r.price.retrieved.is_some());
    }

    #[cfg(feature = "ssr")]
    mod render {
        use super::*;
        use crate::prices::PRICES_PATH;

        #[test]
        fn mount_has_island_attrs_and_no_js_fallback() {
            let out = dioxus::ssr::render_element(rsx! { DealsPage {} });
            assert!(out.contains("data-island=\"deals-list\""), "{out}");
            assert!(!out.contains("data-limit"), "{out}");
            assert!(out.contains("data-island-fallback"), "{out}");
            assert!(out.contains(DEALS_NEED_JS), "{out}");
            let out = dioxus::ssr::render_element(rsx! { DealsStrip {} });
            assert!(out.contains("data-limit=\"3\""), "{out}");
            assert!(out.contains("href=\"/deals\""), "{out}");
            assert_eq!(PRICES_PATH, "/data/prices.json");
        }

        #[test]
        fn renders_messages_and_rows() {
            let html = |view| dioxus::ssr::render_element(rsx! { DealsListContent { view } });
            assert!(html(DealsListView::Unavailable).contains(PRICES_UNAVAILABLE));
            assert!(html(DealsListView::Empty).contains(NO_DEALS));
            let r = rows(deals_list_view(&ready(vec![deal(0, Some(20.0), 10.0, 0)]), catalog(), t0(), None));
            let out = html(DealsListView::Rows(r.clone()));
            assert!(out.contains(&r[0].train_name), "{out}");
            assert!(out.contains(r[0].train_href.as_deref().unwrap()), "{out}");
            assert!(out.contains("Deal \u{2212}20%"), "{out}");
            assert!(out.contains("datetime="), "{out}");
        }
    }
}
