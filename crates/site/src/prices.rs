//! Price loader and PriceCell island (Req 3.1–3.5, 10.5, 12.6).
//!
//! Prices are not baked into HTML. Each page fetches `/data/prices.json` at
//! most once: every island on the page awaits the same shared future
//! ([`load_prices`]). If the fetch fails, returns a non-2xx status, or the
//! body does not parse as a [`PriceDataset`], the page is in the
//! [`PriceState::Unavailable`] state and every cell shows "Price not
//! available" with Availability_Status unknown.
//!
//! Pages place cells with [`PriceCellIsland`] (one Route and Service_Class)
//! or [`LowestPriceIsland`] (a Train's lowest current minimum price). Both
//! pre-render meaningful fallback content, so the page reads correctly
//! without JavaScript; the WASM client replaces it with live data.
//!
//! All formatting lives in plain functions ([`price_cell_view`],
//! [`format_amount`], ...) so it is testable without WASM.

use std::cell::RefCell;
use std::rc::Rc;

use atlas_core::format::{INDICATIVE_PRICE_NOTE, PRICE_MAY_BE_OUTDATED, PRICE_NOT_AVAILABLE};
use atlas_core::prices::{is_stale, lowest_price_for_train, price_for};
use atlas_core::schema::{AvailabilityStatus, Money, PriceDataset, PublishedPrice};
use atlas_core::PRICE_DATASET_SCHEMA_VERSION;
use chrono::{DateTime, Utc};
use dioxus::prelude::*;
use futures_util::future::{FutureExt, LocalBoxFuture, Shared};

use crate::catalog_data::catalog;
use crate::components::badge::{Badge, BadgeVariant};
use crate::islands::use_island_attrs;

/// Path of the published price dataset on the site origin.
pub const PRICES_PATH: &str = "/data/prices.json";
/// Island name of a single Route and Service_Class price.
pub const PRICE_CELL_ISLAND: &str = "price-cell";
/// Island name of a Train's lowest current price.
pub const LOWEST_PRICE_ISLAND: &str = "lowest-price";
/// Shown while `prices.json` is being fetched.
pub const LOADING_PRICE: &str = "Loading price…";
/// Prefix of a Train's lowest price ("From €45.00").
pub const FROM_PREFIX: &str = "From";
/// Prefix of the retrieval timestamp.
pub const RETRIEVED_PREFIX: &str = "Retrieved";
/// Text of the Deal badge (Req 10.5).
pub const DEAL: &str = "Deal";

// ---------------------------------------------------------------------------
// Loader
// ---------------------------------------------------------------------------

/// Price data available to a page.
#[derive(Debug, Clone, PartialEq)]
pub enum PriceState {
    /// `prices.json` has not arrived yet.
    Loading,
    /// The dataset could not be read; every price is "Price not available".
    Unavailable,
    /// The parsed dataset.
    Ready(Rc<PriceDataset>),
}

/// Parses the body of `prices.json`. `None` on invalid JSON or an
/// unsupported `schema_version`.
pub fn parse_price_dataset(body: &str) -> Option<PriceDataset> {
    let ds: PriceDataset = serde_json::from_str(body).ok()?;
    (ds.schema_version == PRICE_DATASET_SCHEMA_VERSION).then_some(ds)
}

type SharedLoad = Shared<LocalBoxFuture<'static, Option<Rc<PriceDataset>>>>;

thread_local! {
    static SHARED_LOAD: RefCell<Option<SharedLoad>> = const { RefCell::new(None) };
}

/// The page's price dataset. The first call starts the fetch; later calls
/// (from any island on the page) await the same request.
pub async fn load_prices() -> Option<Rc<PriceDataset>> {
    let fut = SHARED_LOAD.with(|slot| {
        slot.borrow_mut()
            .get_or_insert_with(|| fetch_prices().boxed_local().shared())
            .clone()
    });
    fut.await
}

#[cfg(target_arch = "wasm32")]
async fn fetch_prices() -> Option<Rc<PriceDataset>> {
    use wasm_bindgen::JsCast;
    use wasm_bindgen_futures::JsFuture;

    let window = web_sys::window()?;
    let resp: web_sys::Response = JsFuture::from(window.fetch_with_str(PRICES_PATH))
        .await
        .ok()?
        .dyn_into()
        .ok()?;
    if !resp.ok() {
        return None;
    }
    let body = JsFuture::from(resp.text().ok()?).await.ok()?.as_string()?;
    parse_price_dataset(&body).map(Rc::new)
}

/// Prices are only fetched in the browser; pre-rendering has no dataset.
#[cfg(not(target_arch = "wasm32"))]
async fn fetch_prices() -> Option<Rc<PriceDataset>> {
    None
}

/// Current time. In the browser, `Date.now()` (std's clock is unavailable
/// on `wasm32-unknown-unknown`).
pub fn now() -> DateTime<Utc> {
    #[cfg(target_arch = "wasm32")]
    {
        DateTime::from_timestamp_millis(js_sys::Date::now() as i64).unwrap_or_default()
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        Utc::now()
    }
}

/// Hook returning the page's [`PriceState`].
pub fn use_prices() -> PriceState {
    let resource = use_resource(load_prices);
    let state = match &*resource.read() {
        None => PriceState::Loading,
        Some(None) => PriceState::Unavailable,
        Some(Some(ds)) => PriceState::Ready(ds.clone()),
    };
    state
}

// ---------------------------------------------------------------------------
// Formatting / view model (pure)
// ---------------------------------------------------------------------------

/// Number of minor-unit digits shown for an ISO 4217 currency.
pub fn currency_decimals(currency: &str) -> usize {
    match currency {
        "BIF" | "CLP" | "DJF" | "GNF" | "ISK" | "JPY" | "KMF" | "KRW" | "PYG" | "RWF" | "UGX"
        | "VND" | "VUV" | "XAF" | "XOF" | "XPF" | "TWD" | "HUF" => 0,
        "BHD" | "IQD" | "JOD" | "KWD" | "LYD" | "OMR" | "TND" => 3,
        _ => 2,
    }
}

/// Unambiguous symbol prefix for common currencies; `None` means the code
/// is used as the prefix ("CHF 45.00").
fn currency_symbol(currency: &str) -> Option<&'static str> {
    Some(match currency {
        "EUR" => "€",
        "GBP" => "£",
        "USD" => "US$",
        "JPY" => "¥",
        "CNY" => "CN¥",
        "INR" => "₹",
        "KRW" => "₩",
        "AUD" => "A$",
        "CAD" => "CA$",
        _ => return None,
    })
}

/// Groups the integer digits of a non-negative decimal string with commas.
fn group_thousands(int_part: &str) -> String {
    let len = int_part.len();
    let mut out = String::with_capacity(len + len / 3);
    for (i, c) in int_part.chars().enumerate() {
        if i > 0 && (len - i) % 3 == 0 {
            out.push(',');
        }
        out.push(c);
    }
    out
}

/// Formats an amount in its own currency, with no conversion:
/// `format_amount(1234.5, "EUR") == "€1,234.50"`,
/// `format_amount(14520.0, "JPY") == "¥14,520"`,
/// `format_amount(89.0, "CHF") == "CHF 89.00"`.
pub fn format_amount(amount: f64, currency: &str) -> String {
    let decimals = currency_decimals(currency);
    let fixed = format!("{:.*}", decimals, amount.abs());
    let (int_part, frac) = match fixed.split_once('.') {
        Some((i, f)) => (i, Some(f)),
        None => (fixed.as_str(), None),
    };
    let mut number = group_thousands(int_part);
    if let Some(f) = frac {
        number.push('.');
        number.push_str(f);
    }
    let sign = if amount < 0.0 && fixed.chars().any(|c| c != '0' && c != '.') { "-" } else { "" };
    match currency_symbol(currency) {
        Some(sym) => format!("{sign}{sym}{number}"),
        None => format!("{sign}{currency} {number}"),
    }
}

/// "min" or "min – max" (en dash) when `max` is present and differs.
pub fn format_price_range(min: f64, max: Option<f64>, currency: &str) -> String {
    let lo = format_amount(min, currency);
    match max {
        Some(max) => {
            let hi = format_amount(max, currency);
            if hi == lo { lo } else { format!("{lo} – {hi}") }
        }
        None => lo,
    }
}

/// Text label for an Availability_Status (Req 12.6: never color alone).
pub fn availability_label(s: AvailabilityStatus) -> &'static str {
    match s {
        AvailabilityStatus::Available => "Available",
        AvailabilityStatus::Limited => "Limited availability",
        AvailabilityStatus::SoldOut => "Sold out",
        AvailabilityStatus::Unknown => "Availability unknown",
    }
}

/// Decorative icon for an Availability_Status; rendered `aria-hidden`.
pub fn availability_icon(s: AvailabilityStatus) -> &'static str {
    match s {
        AvailabilityStatus::Available => "✓",
        AvailabilityStatus::Limited => "!",
        AvailabilityStatus::SoldOut => "✕",
        AvailabilityStatus::Unknown => "?",
    }
}

fn availability_variant(s: AvailabilityStatus) -> BadgeVariant {
    match s {
        AvailabilityStatus::Available => BadgeVariant::Success,
        AvailabilityStatus::Limited => BadgeVariant::Warning,
        AvailabilityStatus::SoldOut => BadgeVariant::Destructive,
        AvailabilityStatus::Unknown => BadgeVariant::Muted,
    }
}

/// Savings percentage with at most one decimal and no trailing ".0".
fn format_pct(pct: f64) -> String {
    let s = format!("{:.1}", pct);
    s.strip_suffix(".0").map(str::to_owned).unwrap_or(s)
}

/// Deal badge text: "Deal −NN%" (U+2212 minus) for a price-drop Deal,
/// "Deal" for a promotion-only Deal, `None` when not a Deal (Req 10.5).
pub fn deal_label(p: &PublishedPrice) -> Option<String> {
    if !p.is_deal {
        return None;
    }
    Some(match p.savings_pct {
        Some(pct) => format!("{DEAL} \u{2212}{}%", format_pct(pct)),
        None => DEAL.to_owned(),
    })
}

/// Accessible description of a Deal badge.
pub fn deal_description(p: &PublishedPrice) -> Option<String> {
    if !p.is_deal {
        return None;
    }
    Some(match p.savings_pct {
        Some(pct) => format!("Deal: {}% below the 30-day median price", format_pct(pct)),
        None => "Deal: promotional fare".to_owned(),
    })
}

/// Retrieval time in UTC: `("2025-01-09T06:00:00Z", "9 Jan 2025, 06:00 UTC")`.
pub fn format_retrieved(at: DateTime<Utc>) -> (String, String) {
    (
        at.to_rfc3339_opts(chrono::SecondsFormat::Secs, true),
        at.format("%-d %b %Y, %H:%M UTC").to_string(),
    )
}

/// What a PriceCell shows.
#[derive(Debug, Clone, PartialEq)]
pub struct PriceCellView {
    /// Price text ("€45.00 – €120.00", "Price not available", "Loading price…").
    pub price: String,
    /// ISO 4217 code, when a price is shown.
    pub currency: Option<String>,
    pub availability: AvailabilityStatus,
    /// `(machine-readable, display)` retrieval timestamp.
    pub retrieved: Option<(String, String)>,
    /// Show "price may be outdated" (Req 3.4).
    pub stale: bool,
    /// Deal badge text (Req 10.5).
    pub deal: Option<String>,
    pub deal_description: Option<String>,
    /// True while waiting for `prices.json`.
    pub loading: bool,
}

impl PriceCellView {
    /// "Price not available", Availability_Status unknown (Req 3.5).
    pub fn not_available() -> Self {
        Self {
            price: PRICE_NOT_AVAILABLE.to_owned(),
            currency: None,
            availability: AvailabilityStatus::Unknown,
            retrieved: None,
            stale: false,
            deal: None,
            deal_description: None,
            loading: false,
        }
    }

    pub fn loading() -> Self {
        Self { price: LOADING_PRICE.to_owned(), loading: true, ..Self::not_available() }
    }
}

/// View of one published record, or "Price not available" when `None`.
pub fn price_cell_view(price: Option<&PublishedPrice>, now: DateTime<Utc>) -> PriceCellView {
    let Some(p) = price else {
        return PriceCellView::not_available();
    };
    let r = &p.record;
    PriceCellView {
        price: format_price_range(r.min, r.max, &r.currency),
        currency: Some(r.currency.clone()),
        availability: r.availability,
        retrieved: Some(format_retrieved(r.retrieved_at)),
        stale: is_stale(p, now),
        deal: deal_label(p),
        deal_description: deal_description(p),
        loading: false,
    }
}

/// View of the PriceCell for `route|class` in the given state.
pub fn price_cell_view_for(state: &PriceState, route: &str, class: &str, now: DateTime<Utc>) -> PriceCellView {
    match state {
        PriceState::Loading => PriceCellView::loading(),
        PriceState::Unavailable => PriceCellView::not_available(),
        PriceState::Ready(ds) => price_cell_view(price_for(ds, route, class), now),
    }
}

/// Text of a Train's lowest current price: "From ¥14,520" (Req 3.6), or
/// "Price not available" / "Loading price…".
pub fn lowest_price_text(state: &PriceState, train_id: &str) -> String {
    match state {
        PriceState::Loading => LOADING_PRICE.to_owned(),
        PriceState::Unavailable => PRICE_NOT_AVAILABLE.to_owned(),
        PriceState::Ready(ds) => catalog()
            .train(train_id)
            .and_then(|t| lowest_price_for_train(t, ds))
            .map(|m| format_lowest(&m))
            .unwrap_or_else(|| PRICE_NOT_AVAILABLE.to_owned()),
    }
}

/// "From ¥14,520".
pub fn format_lowest(m: &Money) -> String {
    format!("{FROM_PREFIX} {}", format_amount(m.amount, &m.currency))
}

// ---------------------------------------------------------------------------
// Components
// ---------------------------------------------------------------------------

/// Renders a [`PriceCellView`]. Used for both the pre-rendered fallback and
/// the live island, so the markup is identical.
#[component]
pub fn PriceCellContent(view: PriceCellView) -> Element {
    let status = view.availability;
    rsx! {
        div { class: "flex flex-col gap-1 text-sm",
            "aria-busy": if view.loading { "true" } else { "false" },
            div { class: "flex flex-wrap items-center gap-2",
                span { class: "font-semibold text-base", "{view.price}" }
                if let Some(code) = &view.currency {
                    span { class: "text-muted-foreground", "{code}" }
                }
                if let Some(label) = &view.deal {
                    Badge { variant: BadgeVariant::Info,
                        span { "aria-hidden": "true", "{label}" }
                        span { class: "sr-only", {view.deal_description.clone().unwrap_or_default()} }
                    }
                }
            }
            if !view.loading {
                div { class: "flex flex-wrap items-center gap-2",
                    Badge { variant: availability_variant(status),
                        span { "aria-hidden": "true", {availability_icon(status)} }
                        span { {availability_label(status)} }
                    }
                    if view.stale {
                        Badge { variant: BadgeVariant::Warning,
                            span { "aria-hidden": "true", "⚠" }
                            span { "{PRICE_MAY_BE_OUTDATED}" }
                        }
                    }
                }
            }
            if let Some((iso, display)) = &view.retrieved {
                p { class: "text-xs text-muted-foreground",
                    "{RETRIEVED_PREFIX} "
                    time { datetime: "{iso}", "{display}" }
                }
            }
            p { class: "text-xs text-muted-foreground", "{INDICATIVE_PRICE_NOTE}" }
        }
    }
}

/// Mount point of a PriceCell for one Route and Service_Class.
///
/// Pre-renders "Price not available" / "Availability unknown" (meaningful
/// without JavaScript); the WASM client replaces it with live data.
#[component]
pub fn PriceCellIsland(#[props(into)] route_id: String, #[props(into)] service_class_id: String) -> Element {
    rsx! {
        div {
            "data-island": PRICE_CELL_ISLAND,
            "data-route": "{route_id}",
            "data-class": "{service_class_id}",
            div { "data-island-fallback": "",
                PriceCellContent { view: PriceCellView::not_available() }
            }
        }
    }
}

/// Mount point of a Train's lowest current price.
#[component]
pub fn LowestPriceIsland(#[props(into)] train_id: String) -> Element {
    rsx! {
        span {
            "data-island": LOWEST_PRICE_ISLAND,
            "data-train": "{train_id}",
            span { "data-island-fallback": "", class: "font-semibold", "{PRICE_NOT_AVAILABLE}" }
        }
    }
}

/// Island root for `data-island="price-cell"` (`data-route`, `data-class`).
pub fn price_cell_island() -> Element {
    let attrs = use_island_attrs();
    let route = attrs.get("data-route").unwrap_or_default().to_owned();
    let class = attrs.get("data-class").unwrap_or_default().to_owned();
    let state = use_prices();
    let view = price_cell_view_for(&state, &route, &class, now());
    rsx! { PriceCellContent { view } }
}

/// Island root for `data-island="lowest-price"` (`data-train`).
pub fn lowest_price_island() -> Element {
    let attrs = use_island_attrs();
    let train = attrs.get("data-train").unwrap_or_default().to_owned();
    let state = use_prices();
    let text = lowest_price_text(&state, &train);
    rsx! {
        span { class: "font-semibold", "aria-busy": if state == PriceState::Loading { "true" } else { "false" }, "{text}" }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use atlas_core::schema::{DealReason, PriceRecord};
    use chrono::{Duration, TimeZone};

    fn t0() -> DateTime<Utc> {
        Utc.with_ymd_and_hms(2025, 1, 9, 6, 0, 0).unwrap()
    }

    fn price(currency: &str, min: f64, max: Option<f64>) -> PublishedPrice {
        PublishedPrice {
            record: PriceRecord {
                route_id: "r1".into(),
                service_class_id: "std".into(),
                currency: currency.into(),
                min,
                max,
                availability: AvailabilityStatus::Limited,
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

    fn dataset(records: Vec<PublishedPrice>) -> PriceDataset {
        PriceDataset { schema_version: PRICE_DATASET_SCHEMA_VERSION, generated_at: t0(), deal_threshold_pct: 15.0, records }
    }

    #[test]
    fn formats_amounts_per_currency() {
        assert_eq!(format_amount(1234.5, "EUR"), "€1,234.50");
        assert_eq!(format_amount(14520.0, "JPY"), "¥14,520");
        assert_eq!(format_amount(89.0, "CHF"), "CHF 89.00");
        assert_eq!(format_amount(1234567.0, "INR"), "₹1,234,567.00");
        assert_eq!(format_amount(0.0, "GBP"), "£0.00");
        assert_eq!(format_amount(1.2345, "KWD"), "KWD 1.234");
        assert_eq!(format_amount(999.999, "USD"), "US$1,000.00");
    }

    #[test]
    fn formats_ranges() {
        assert_eq!(format_price_range(45.0, Some(120.0), "EUR"), "€45.00 – €120.00");
        assert_eq!(format_price_range(45.0, None, "EUR"), "€45.00");
        assert_eq!(format_price_range(45.0, Some(45.0), "EUR"), "€45.00");
    }

    #[test]
    fn missing_record_is_not_available_and_unknown() {
        let v = price_cell_view(None, t0());
        assert_eq!(v.price, PRICE_NOT_AVAILABLE);
        assert_eq!(v.availability, AvailabilityStatus::Unknown);
        assert!(v.currency.is_none() && v.retrieved.is_none() && v.deal.is_none() && !v.stale);
    }

    #[test]
    fn unavailable_dataset_shows_not_available_for_every_cell() {
        let v = price_cell_view_for(&PriceState::Unavailable, "r1", "std", t0());
        assert_eq!(v, PriceCellView::not_available());
        assert_eq!(lowest_price_text(&PriceState::Unavailable, "any"), PRICE_NOT_AVAILABLE);
    }

    #[test]
    fn record_view_shows_range_currency_status_and_time() {
        let ds = PriceState::Ready(Rc::new(dataset(vec![price("EUR", 45.0, Some(120.0))])));
        let v = price_cell_view_for(&ds, "r1", "std", t0() + Duration::hours(1));
        assert_eq!(v.price, "€45.00 – €120.00");
        assert_eq!(v.currency.as_deref(), Some("EUR"));
        assert_eq!(v.availability, AvailabilityStatus::Limited);
        assert_eq!(
            v.retrieved,
            Some(("2025-01-09T06:00:00Z".to_owned(), "9 Jan 2025, 06:00 UTC".to_owned()))
        );
        assert!(!v.stale);
        assert!(v.deal.is_none());
        // Other keys are not available.
        assert_eq!(price_cell_view_for(&ds, "r1", "first", t0()).price, PRICE_NOT_AVAILABLE);
    }

    #[test]
    fn stale_after_48_hours() {
        let p = price("EUR", 45.0, None);
        assert!(!price_cell_view(Some(&p), t0() + Duration::hours(48)).stale);
        assert!(price_cell_view(Some(&p), t0() + Duration::hours(48) + Duration::seconds(1)).stale);
    }

    #[test]
    fn deal_labels() {
        let mut p = price("EUR", 45.0, None);
        assert_eq!(deal_label(&p), None);
        p.is_deal = true;
        p.deal_reason = Some(DealReason::PriceDrop);
        p.savings_pct = Some(23.0);
        assert_eq!(deal_label(&p).as_deref(), Some("Deal \u{2212}23%"));
        p.savings_pct = Some(17.5);
        assert_eq!(deal_label(&p).as_deref(), Some("Deal \u{2212}17.5%"));
        p.deal_reason = Some(DealReason::Promotion);
        p.savings_pct = None;
        assert_eq!(deal_label(&p).as_deref(), Some("Deal"));
    }

    #[test]
    fn availability_has_text_and_icon() {
        for s in AvailabilityStatus::ALL {
            assert!(!availability_label(s).is_empty());
            assert!(!availability_icon(s).is_empty());
        }
        assert_eq!(availability_label(AvailabilityStatus::SoldOut), "Sold out");
    }

    #[test]
    fn parses_dataset_and_rejects_bad_input() {
        let body = serde_json::to_string(&dataset(vec![price("JPY", 14520.0, None)])).unwrap();
        assert_eq!(parse_price_dataset(&body).unwrap().records.len(), 1);
        assert!(parse_price_dataset("not json").is_none());
        assert!(parse_price_dataset("<html>404</html>").is_none());
        let mut ds = dataset(vec![]);
        ds.schema_version = 99;
        assert!(parse_price_dataset(&serde_json::to_string(&ds).unwrap()).is_none());
    }

    #[test]
    fn lowest_price_uses_catalog_train() {
        let train = &catalog().trains()[0];
        let route = train.route_ids[0].clone();
        let class = train.service_classes[0].id.clone();
        let mut p = price(&train.primary_currency, 100.0, None);
        p.record.route_id = route;
        p.record.service_class_id = class;
        let state = PriceState::Ready(Rc::new(dataset(vec![p])));
        assert_eq!(
            lowest_price_text(&state, &train.id),
            format!("{FROM_PREFIX} {}", format_amount(100.0, &train.primary_currency))
        );
        assert_eq!(lowest_price_text(&state, "no-such-train"), PRICE_NOT_AVAILABLE);
        assert_eq!(lowest_price_text(&PriceState::Loading, &train.id), LOADING_PRICE);
    }

    #[cfg(feature = "ssr")]
    mod render {
        use super::*;

        fn html(view: PriceCellView) -> String {
            dioxus::ssr::render_element(rsx! { PriceCellContent { view } })
        }

        #[test]
        fn fallback_markup_is_meaningful_without_js() {
            let out = dioxus::ssr::render_element(rsx! { PriceCellIsland { route_id: "r1", service_class_id: "std" } });
            assert!(out.contains("data-island=\"price-cell\""), "{out}");
            assert!(out.contains("data-route=\"r1\""), "{out}");
            assert!(out.contains("data-class=\"std\""), "{out}");
            assert!(out.contains(PRICE_NOT_AVAILABLE), "{out}");
            assert!(out.contains("Availability unknown"), "{out}");
            assert!(out.contains(INDICATIVE_PRICE_NOTE), "{out}");
            let out = dioxus::ssr::render_element(rsx! { LowestPriceIsland { train_id: "t1" } });
            assert!(out.contains("data-island=\"lowest-price\"") && out.contains("data-train=\"t1\""), "{out}");
            assert!(out.contains(PRICE_NOT_AVAILABLE), "{out}");
        }

        #[test]
        fn live_view_shows_badges_and_stale_label() {
            let mut p = price("EUR", 45.0, Some(60.0));
            p.is_deal = true;
            p.savings_pct = Some(20.0);
            let out = html(price_cell_view(Some(&p), t0() + Duration::hours(72)));
            assert!(out.contains("€45.00 – €60.00"), "{out}");
            assert!(out.contains("Deal \u{2212}20%"), "{out}");
            assert!(out.contains(PRICE_MAY_BE_OUTDATED), "{out}");
            assert!(out.contains("Limited availability"), "{out}");
            assert!(out.contains("aria-hidden=\"true\""), "{out}");
            assert!(out.contains("datetime=\"2025-01-09T06:00:00Z\""), "{out}");
            assert!(out.contains(INDICATIVE_PRICE_NOTE), "{out}");
        }
    }
}
