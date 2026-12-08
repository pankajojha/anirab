//! Component tests rendered with Dioxus SSR through the crate's public API
//! (task 8.14; Req 3.1, 3.3, 3.4, 3.5, 5.5, 7.4, 8.5, 10.5, 12.6).
//!
//! Run with `cargo test -p site --features ssr`.
//!
//! RouteMap note: the route lines and station markers (with their
//! `route-emphasized` / `route-muted` classes) only render inside the WASM
//! RouteMap island after d3-geo has projected the geometry, so they cannot be
//! rendered on the host. The legend component ([`RouteLegend`]) is rendered
//! here with a pre-set [`LegendState`], and the SVG class lists are checked
//! through the same view-model functions the island calls
//! ([`LegendState::emphasis`], [`route_element_class`]).
#![cfg(feature = "ssr")]

use std::rc::Rc;

use atlas_core::a2ui::project_status_label;
use atlas_core::format::{INDICATIVE_PRICE_NOTE, OPERATOR_WEBSITE, PRICE_MAY_BE_OUTDATED, PRICE_NOT_AVAILABLE};
use atlas_core::schema::{
    AvailabilityStatus, DealReason, FilterState, HttpsUrl, PriceDataset, PriceRecord, ProjectStatus, PublishedPrice,
};
use atlas_core::PRICE_DATASET_SCHEMA_VERSION;
use chrono::{DateTime, Duration, TimeZone, Utc};
use dioxus::prelude::*;

use site::catalog_data::catalog;
use site::links::{BookingLink, OFFICIAL_BOOKING, OPENS_IN_NEW_TAB};
use site::map::route_logic::{build_route_entries, route_element_class, Emphasis, LegendState};
use site::map::RouteLegend;
use site::pages::deals::{deals_list_view, DealsListContent, DealsListView};
use site::pages::in_development::{sorted_project_views, ProjectList};
use site::pages::trains::{
    clear_all, train_explorer_island, url_for_state, with_min_speed, with_query, InitialFilterState, CLEAR_ALL_FILTERS,
    NO_TRAINS_MATCH,
};
use site::prices::{
    availability_icon, availability_label, price_cell_view, price_cell_view_for, PriceCellContent, PriceCellView,
    PriceState, DEAL,
};

// ---------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------

fn t0() -> DateTime<Utc> {
    Utc.with_ymd_and_hms(2025, 1, 9, 6, 0, 0).unwrap()
}

fn published(route: &str, class: &str, min: f64, max: Option<f64>, status: AvailabilityStatus) -> PublishedPrice {
    PublishedPrice {
        record: PriceRecord {
            route_id: route.into(),
            service_class_id: class.into(),
            currency: "EUR".into(),
            min,
            max,
            availability: status,
            promotion: false,
            provider_id: "curated".into(),
            retrieved_at: t0(),
        },
        is_deal: false,
        deal_reason: None,
        savings_pct: None,
        median_min_30d: None,
    }
}

fn price_drop(mut p: PublishedPrice, pct: f64) -> PublishedPrice {
    p.is_deal = true;
    p.deal_reason = Some(DealReason::PriceDrop);
    p.savings_pct = Some(pct);
    p.median_min_30d = Some(p.record.min / (1.0 - pct / 100.0));
    p
}

fn promotion(mut p: PublishedPrice) -> PublishedPrice {
    p.record.promotion = true;
    p.is_deal = true;
    p.deal_reason = Some(DealReason::Promotion);
    p
}

fn ready(records: Vec<PublishedPrice>) -> PriceState {
    PriceState::Ready(Rc::new(PriceDataset {
        schema_version: PRICE_DATASET_SCHEMA_VERSION,
        generated_at: t0(),
        deal_threshold_pct: 15.0,
        records,
    }))
}

fn cell(view: PriceCellView) -> String {
    dioxus::ssr::render_element(rsx! { PriceCellContent { view } })
}

fn url(s: &str) -> HttpsUrl {
    HttpsUrl::parse(s).unwrap()
}

/// A catalog route and one of its train's service classes.
fn route_and_class() -> (String, String) {
    let c = catalog();
    let route = &c.routes()[0];
    let train = c.train(&route.train_id).expect("route's train");
    (route.id.clone(), train.service_classes[0].id.clone())
}

fn render_explorer(state: FilterState) -> String {
    let mut dom = VirtualDom::new(train_explorer_island).with_root_context(InitialFilterState(state));
    dom.rebuild_in_place();
    dioxus::ssr::render(&dom)
}

// ---------------------------------------------------------------------------
// PriceCellContent (Req 3.1, 3.3, 3.4, 3.5, 10.5, 12.6)
// ---------------------------------------------------------------------------

#[test]
fn price_cell_shows_range_currency_retrieval_time_and_indicative_note() {
    let p = published("r1", "std", 45.0, Some(120.0), AvailabilityStatus::Available);
    let html = cell(price_cell_view(Some(&p), t0() + Duration::hours(2)));
    assert!(html.contains("€45.00 – €120.00"), "{html}");
    assert!(html.contains(">EUR<"), "currency code: {html}");
    assert!(html.contains(r#"<time datetime="2025-01-09T06:00:00Z">9 Jan 2025, 06:00 UTC</time>"#), "{html}");
    assert!(html.contains(INDICATIVE_PRICE_NOTE), "{html}");
    assert!(!html.contains(PRICE_MAY_BE_OUTDATED), "fresh price: {html}");
    assert!(!html.contains(DEAL), "not a deal: {html}");
    assert!(!html.contains("style="), "{html}");
}

#[test]
fn price_cell_availability_is_text_with_decorative_icon_for_every_status() {
    for status in AvailabilityStatus::ALL {
        let p = published("r1", "std", 10.0, None, status);
        let html = cell(price_cell_view(Some(&p), t0()));
        assert!(html.contains(&format!("<span>{}</span>", availability_label(status))), "{status:?}: {html}");
        assert!(
            html.contains(&format!(r#"<span aria-hidden="true">{}</span>"#, availability_icon(status))),
            "{status:?}: {html}"
        );
    }
}

#[test]
fn price_cell_marks_stale_prices_only_after_48_hours() {
    let p = published("r1", "std", 45.0, None, AvailabilityStatus::Limited);
    let fresh = cell(price_cell_view(Some(&p), t0() + Duration::hours(48)));
    assert!(!fresh.contains(PRICE_MAY_BE_OUTDATED), "{fresh}");
    let stale = cell(price_cell_view(Some(&p), t0() + Duration::hours(49)));
    assert!(stale.contains(PRICE_MAY_BE_OUTDATED), "{stale}");
    // The stale label still sits next to the price and its note.
    assert!(stale.contains("€45.00") && stale.contains(INDICATIVE_PRICE_NOTE), "{stale}");
}

#[test]
fn price_cell_without_record_or_dataset_is_not_available_and_unknown() {
    let (route, class) = route_and_class();
    let other = published("other-route", "std", 1.0, None, AvailabilityStatus::Available);
    for state in [PriceState::Unavailable, ready(vec![]), ready(vec![other])] {
        let html = cell(price_cell_view_for(&state, &route, &class, t0()));
        assert!(html.contains(PRICE_NOT_AVAILABLE), "{state:?}: {html}");
        assert!(html.contains("Availability unknown"), "{state:?}: {html}");
        assert!(html.contains(INDICATIVE_PRICE_NOTE), "{state:?}: {html}");
        assert!(!html.contains("<time"), "{state:?}: {html}");
    }
}

#[test]
fn price_cell_deal_badges_are_text() {
    let base = published("r1", "std", 40.0, None, AvailabilityStatus::Available);
    let drop = cell(price_cell_view(Some(&price_drop(base.clone(), 20.0)), t0()));
    assert!(drop.contains("Deal \u{2212}20%"), "{drop}");
    assert!(drop.contains("20% below the 30-day median"), "accessible description: {drop}");

    let promo = cell(price_cell_view(Some(&promotion(base)), t0()));
    assert!(promo.contains(&format!(r#"<span aria-hidden="true">{DEAL}</span>"#)), "{promo}");
    assert!(promo.contains("promotional fare"), "{promo}");
    assert!(!promo.contains('%'), "no savings for promotion-only deal: {promo}");
}

// ---------------------------------------------------------------------------
// DealsListContent reuses PriceCellContent (Req 10.5, 12.6)
// ---------------------------------------------------------------------------

#[test]
fn deals_list_rows_carry_deal_badge_availability_text_and_note() {
    let (route, class) = route_and_class();
    let state = ready(vec![price_drop(published(&route, &class, 30.0, None, AvailabilityStatus::Limited), 25.0)]);
    let view = deals_list_view(&state, catalog(), t0() + Duration::hours(1), None);
    assert!(matches!(&view, DealsListView::Rows(rows) if rows.len() == 1), "{view:?}");
    let html = dioxus::ssr::render_element(rsx! { DealsListContent { view } });
    let train = catalog().train(&catalog().route(&route).unwrap().train_id).unwrap();
    assert!(html.contains(&format!("href=\"/train/{}\"", train.slug)), "{html}");
    assert!(html.contains("Deal \u{2212}25%"), "{html}");
    assert!(html.contains(availability_label(AvailabilityStatus::Limited)), "{html}");
    assert!(html.contains(INDICATIVE_PRICE_NOTE), "{html}");
}

// ---------------------------------------------------------------------------
// BookingLink (Req 5.1, 5.3, 5.5)
// ---------------------------------------------------------------------------

#[test]
fn booking_link_prefers_booking_url_and_falls_back_to_operator_website() {
    let operator = catalog().operators()[0].clone();
    let home = operator.homepage_url.clone();
    let cases = [
        (Some(url("https://booking.example/tickets")), "https://booking.example/tickets", OFFICIAL_BOOKING),
        (None, home.as_str(), OPERATOR_WEBSITE),
    ];
    for (booking_url, href, label) in cases {
        let homepage = home.clone();
        let html = dioxus::ssr::render_element(rsx! { BookingLink { booking_url, operator_homepage: homepage } });
        assert!(html.contains(&format!("href=\"{href}\"")), "{html}");
        assert!(html.contains(label), "{html}");
        assert!(html.contains(r#"target="_blank""#), "{html}");
        assert!(html.contains(r#"rel="noopener noreferrer""#), "{html}");
        assert!(html.contains(OPENS_IN_NEW_TAB), "{html}");
    }
}

// ---------------------------------------------------------------------------
// RouteMap legend emphasis (Req 7.4)
// ---------------------------------------------------------------------------

fn legend_route_ids() -> Vec<String> {
    catalog().routes().iter().take(3).map(|r| r.id.clone()).collect()
}

#[component]
fn LegendHarness(selected: Option<String>) -> Element {
    let entries = build_route_entries(catalog(), &legend_route_ids());
    let legend = use_signal(move || LegendState { selected });
    rsx! { RouteLegend { entries, multiple: true, legend } }
}

fn render_legend(selected: Option<String>) -> String {
    let mut dom = VirtualDom::new_with_props(LegendHarness, LegendHarnessProps { selected });
    dom.rebuild_in_place();
    dioxus::ssr::render(&dom)
}

#[test]
fn legend_renders_pressed_state_for_selected_route_only() {
    let ids = legend_route_ids();
    assert!(ids.len() >= 2, "catalog needs at least two routes");

    let none = render_legend(None);
    assert_eq!(none.matches(r#"aria-pressed="false""#).count(), ids.len(), "{none}");
    assert!(!none.contains(r#"aria-pressed="true""#), "{none}");

    let one = render_legend(Some(ids[1].clone()));
    assert_eq!(one.matches(r#"aria-pressed="true""#).count(), 1, "{one}");
    assert_eq!(one.matches(r#"aria-pressed="false""#).count(), ids.len() - 1, "{one}");
    // The pressed button is the one for the selected route (legend order = entry order).
    let pressed_pos = one.find(r#"aria-pressed="true""#).unwrap();
    let buttons: Vec<usize> = one.match_indices("<button").map(|(i, _)| i).collect();
    assert!(buttons[1] < pressed_pos && buttons.get(2).is_none_or(|&b| pressed_pos < b), "{one}");
    assert!(!one.contains("style="), "{one}");
}

#[test]
fn legend_select_toggle_clear_drives_route_classes() {
    let entries = build_route_entries(catalog(), &legend_route_ids());
    let (a, b) = (&entries[0], &entries[1]);
    let classes = |s: &LegendState| -> Vec<String> {
        entries.iter().map(|e| route_element_class("route-line", &e.color_class, s.emphasis(&e.id))).collect()
    };
    let mut s = LegendState::default();
    assert!(classes(&s).iter().all(|c| !c.contains("route-emphasized") && !c.contains("route-muted")));

    s.toggle(&a.id); // select
    let c = classes(&s);
    assert!(c[0].ends_with("route-emphasized") && c[0].contains(&a.color_class), "{c:?}");
    assert!(c[1..].iter().all(|c| c.ends_with("route-muted")), "{c:?}");
    assert_eq!(*s.draw_order(&entries).last().unwrap(), 0, "selected drawn on top");

    s.toggle(&b.id); // switch
    assert_eq!((s.emphasis(&a.id), s.emphasis(&b.id)), (Emphasis::Muted, Emphasis::Emphasized));
    assert_eq!(render_legend(s.selected.clone()).matches(r#"aria-pressed="true""#).count(), 1);

    s.toggle(&b.id); // clear
    assert_eq!(s, LegendState::default());
    assert!(classes(&s).iter().all(|c| c == &format!("route-line {}", c.split(' ').nth(1).unwrap())));
}

// ---------------------------------------------------------------------------
// TrainExplorer empty state (Req 8.5)
// ---------------------------------------------------------------------------

#[test]
fn explorer_empty_state_has_message_and_clear_button_and_clear_restores_all() {
    // Speed filter no train reaches, plus a query: nothing matches.
    let narrowed = with_min_speed(&with_query(&FilterState::default(), "shinkansen"), "9999");
    assert_ne!(url_for_state("/trains", &narrowed), "/trains");
    let empty = render_explorer(narrowed);
    assert!(empty.contains(NO_TRAINS_MATCH), "{empty}");
    let after_msg = &empty[empty.find(NO_TRAINS_MATCH).unwrap()..];
    let btn = after_msg.find("<button").expect("clear control after the message");
    assert!(after_msg[btn..].contains(CLEAR_ALL_FILTERS), "{after_msg}");
    for t in catalog().trains() {
        assert!(!empty.contains(&format!("href=\"/train/{}\"", t.slug)), "{}", t.slug);
    }

    // "Clear all filters" sets the state to `clear_all()`.
    let cleared = clear_all();
    assert_eq!(url_for_state("/trains", &cleared), "/trains", "empty query string");
    let all = render_explorer(cleared);
    assert!(!all.contains(NO_TRAINS_MATCH), "{all}");
    for t in catalog().trains() {
        assert!(all.contains(&format!("href=\"/train/{}\"", t.slug)), "{}", t.slug);
    }
}

#[test]
fn explorer_availability_filter_options_are_text() {
    let html = render_explorer(clear_all());
    for status in AvailabilityStatus::ALL {
        assert!(html.contains(availability_label(status)), "{status:?}");
    }
}

// ---------------------------------------------------------------------------
// Project status badges are text (Req 4.2, 12.6)
// ---------------------------------------------------------------------------

#[test]
fn project_status_badges_contain_text_for_every_status() {
    let base = sorted_project_views(catalog());
    assert!(!base.is_empty(), "catalog has development projects");
    let statuses = [ProjectStatus::Announced, ProjectStatus::UnderConstruction, ProjectStatus::Testing, ProjectStatus::Delayed];
    let projects: Vec<_> = statuses
        .iter()
        .enumerate()
        .map(|(i, s)| {
            let mut v = base[0].clone();
            v.id = format!("{}-{i}", v.id);
            v.status = *s;
            v
        })
        .collect();
    let html = dioxus::ssr::render_element(rsx! { ProjectList { projects } });
    for s in statuses {
        assert!(html.contains(&format!("Status: {}", project_status_label(s))), "{s:?}: {html}");
    }
}

// ---------------------------------------------------------------------------
// Brand, theme switcher, nav, India lookup
// ---------------------------------------------------------------------------

#[test]
fn layout_has_logo_theme_switcher_and_india_nav() {
    use site::layout::{Layout, Section, THEMES};
    let html = dioxus::ssr::render_element(rsx! { Layout { current: Section::Home, "body" } });
    assert!(html.contains("aria-label=\"i love train, home\""), "{html}");
    assert!(!html.contains("World Train Atlas"));
    assert!(html.contains("href=\"/in\"") && html.contains("India timetable"));
    assert_eq!(THEMES[0].0, "purple", "purple is the default");
    for (value, label) in THEMES {
        // Rendered in the header bar and in the mobile menu.
        assert_eq!(html.matches(&format!("value=\"{value}\"")).count(), 2, "{value}");
        assert!(html.contains(label), "{label}");
    }
    assert_eq!(html.matches("name=\"theme-bar\"").count(), THEMES.len());
    assert_eq!(html.matches("name=\"theme-menu\"").count(), THEMES.len());
    assert!(html.contains("<legend") && html.contains("js-only"));
    assert!(!html.contains("style=") && !html.contains("<script"));
}

#[test]
fn home_and_trains_pages_offer_the_india_number_lookup() {
    use site::pages::{HomePage, TrainsPage};
    for html in [
        dioxus::ssr::render_element(rsx! { HomePage {} }),
        dioxus::ssr::render_element(rsx! { TrainsPage {} }),
    ] {
        assert!(html.contains("action=\"/in/train\"") && html.contains("name=\"number\""));
        assert!(html.contains("Find an Indian train by number"));
    }
}

#[test]
fn train_cards_use_decorative_lazy_art_matching_the_type() {
    use atlas_core::schema::TrainType;
    use site::art::{train_art, BULLET, STEAM};
    assert_eq!(train_art(TrainType::HighSpeed), BULLET);
    assert_eq!(train_art(TrainType::Heritage), STEAM);
    let html = dioxus::ssr::render_element(rsx! { site::pages::TrainsPage {} });
    assert!(html.contains("class=\"train-art -mt-4\"") && html.contains("alt=\"\"") && html.contains("loading=\"lazy\""));
    // Trains with a photo show its thumbnail instead of the illustration.
    assert!(html.contains("class=\"train-photo -mt-4\"") && html.contains("-thumb.jpg"), "photo thumbnails on cards");
}
