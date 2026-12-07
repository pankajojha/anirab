//! A2UI contract and mappers (Req 15.1, 15.2, 15.4, 15.6).
//!
//! The contract types ([`A2uiComponent`], [`A2uiNode`], [`A2uiPayload`],
//! [`A2UI_MEDIA_TYPE`]) live in [`crate::schema`] so they appear in the
//! published JSON Schema; they are re-exported here.
//!
//! Every payload built by this module:
//!
//! - references only [`A2uiComponent`] variants (the A2UI_Catalog);
//! - carries data only: props are JSON objects of plain strings, numbers,
//!   booleans, and arrays. Catalog strings pass through [`plain_text`], which
//!   drops `<`, `>`, and control characters, so no prop can hold an HTML tag.
//!   URLs are emitted only when they parse as `https` ([`HttpsUrl`]);
//! - conveys Availability_Status, staleness, and Deals as text labels in
//!   addition to machine-readable values (Req 15.6).
//!
//! # Payload shapes
//!
//! The A2UI_Catalog has no generic container, so list payloads use a `Text`
//! root (`props.variant = "heading"`) whose children are the result nodes,
//! followed by a `Text` node holding [`INDICATIVE_PRICE_NOTE`].
//!
//! | Mapper | Root | Children |
//! |---|---|---|
//! | [`trains_to_a2ui`] | `Text` heading | `TrainCard`*, `Text` note |
//! | [`country_to_a2ui`] | `CountrySummary` | `TrainCard`*, `ProjectCard`*, `Text` note |
//! | [`train_detail_to_a2ui`] | `TrainCard` | `PriceCell`* (one per route × class), `RouteList`, `Text` note |
//! | [`deals_to_a2ui`] | `Text` heading | `PriceCell`* (each with a `DealBadge` child), `Text` note |
//! | [`projects_to_a2ui`] | `Text` heading | `ProjectCard`* |
//!
//! A `TrainCard` always has a `PriceCell` child (lowest price, or
//! "Price not available") and a `DealBadge` child when it has a fresh Deal.
//!
//! # Common props
//!
//! - `TrainCard.props.price_note`: [`INDICATIVE_PRICE_NOTE`] (Req 3.3).
//! - `TrainCard.props.operator_link`: `{ "url", "label" }`, the booking URL
//!   labeled "Official booking page", else the Operator home page labeled
//!   "Operator website" (Req 5.1, 5.5). `null` only if neither URL is a
//!   valid `https` URL, which cannot happen for a validated Catalog.
//! - `action`: `{ "tool": "get_train", "arguments": { "slug": … } }`, a
//!   data-only descriptor the renderer sends through MCP Apps `tools/call`
//!   (Req 15.4). Present on `TrainCard` and on deal `PriceCell` rows.
//!
//! # Missing prices
//!
//! Every mapper that shows prices takes `ds: Option<&PriceDataset>`. `None`
//! (the MCP no-price fallback, Req 14.8) yields "Price not available" and
//! Availability_Status unknown everywhere, even if the input views carry
//! prices.

use chrono::{DateTime, Utc};
use serde_json::{json, Map, Value};

use crate::catalog::{group_by_country, Catalog};
use crate::filters::{train_views, TrainView};
use crate::format::{
    format_optional, format_project_date, kmh_to_mph, INDICATIVE_PRICE_NOTE, NOT_AVAILABLE, OPERATOR_WEBSITE,
    PRICE_MAY_BE_OUTDATED, PRICE_NOT_AVAILABLE,
};
use crate::prices::{is_stale, price_for};
use crate::schema::{
    AvailabilityStatus, DevelopmentProject, HttpsUrl, IsoAlpha2, PriceDataset, ProjectStatus, PublishedPrice,
    Route, Train, TrainType,
};

pub use crate::schema::{A2uiComponent, A2uiNode, A2uiPayload, A2UI_MEDIA_TYPE};

/// MCP tool the train card action calls (Req 15.4).
pub const TRAIN_ACTION_TOOL: &str = "get_train";

/// Label of a Train's official booking link (Req 5.1).
pub const OFFICIAL_BOOKING_PAGE: &str = "Official booking page";

/// Label of a Development_Project's official page link (Req 5.2).
pub const OFFICIAL_PROJECT_PAGE: &str = "Official project page";

/// A reference an MCP tool argument named that is not in the Catalog (Req 14.9).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum A2uiError {
    UnknownCountry(String),
    UnknownTrain(String),
}

impl std::fmt::Display for A2uiError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            A2uiError::UnknownCountry(c) => write!(f, "unknown country code `{c}`"),
            A2uiError::UnknownTrain(s) => write!(f, "unknown train slug `{s}`"),
        }
    }
}

impl std::error::Error for A2uiError {}

// ---------------------------------------------------------------------------
// Text helpers
// ---------------------------------------------------------------------------

/// Catalog text as plain text: removes `<`, `>`, and control characters, so
/// a prop can never contain an HTML tag (Req 15.2). It also defuses
/// executable fragments that survive tag stripping: the `:` of a
/// `javascript:` / `vbscript:` / `data:text/html` scheme and the `=` of an
/// inline event handler (`onload=`, `onerror =`, …) are dropped.
pub fn plain_text(s: &str) -> String {
    let mut out: String = s.chars().filter(|c| *c != '<' && *c != '>' && !c.is_control()).collect();
    // Each pass removes at least one byte, so this terminates; looping
    // catches fragments re-formed by a removal (`javascript::`).
    while let Some(i) = executable_fragment_byte(&out) {
        out.remove(i);
    }
    out
}

/// Byte index of a `:` or `=` that makes `s` carry a script URL scheme or an
/// inline event handler, if any.
fn executable_fragment_byte(s: &str) -> Option<usize> {
    // ASCII lowercasing keeps byte offsets unchanged.
    let lower = s.to_ascii_lowercase();
    let bytes = lower.as_bytes();
    for scheme in ["javascript:", "vbscript:", "data:text/html"] {
        if let Some(i) = lower.find(scheme) {
            return Some(i + scheme.find(':').unwrap_or(0));
        }
    }
    for (i, _) in lower.match_indices("on") {
        if i > 0 && bytes[i - 1].is_ascii_alphanumeric() {
            continue;
        }
        let rest = &lower[i + 2..];
        let letters = rest.bytes().take_while(u8::is_ascii_alphabetic).count();
        if letters == 0 {
            continue;
        }
        let after = &rest[letters..];
        let ws = after.len() - after.trim_start().len();
        if after[ws..].starts_with('=') {
            return Some(i + 2 + letters + ws);
        }
    }
    None
}

/// `s` when it is a valid `https` URL, else `None` (Req 5.4).
fn https(s: &str) -> Option<String> {
    HttpsUrl::parse(s).ok().map(|u| u.as_str().to_owned())
}

/// Human label for an Availability_Status (Req 12.6, 15.6).
pub fn availability_label(a: AvailabilityStatus) -> &'static str {
    match a {
        AvailabilityStatus::Available => "Available",
        AvailabilityStatus::Limited => "Limited availability",
        AvailabilityStatus::SoldOut => "Sold out",
        AvailabilityStatus::Unknown => "Availability unknown",
    }
}

/// Human label for a Train_Type.
pub fn train_type_label(t: TrainType) -> &'static str {
    match t {
        TrainType::HighSpeed => "High-speed",
        TrainType::Intercity => "Intercity",
        TrainType::Regional => "Regional",
        TrainType::Sleeper => "Sleeper / overnight",
        TrainType::Luxury => "Luxury / tourist",
        TrainType::Maglev => "Maglev",
        TrainType::Commuter => "Commuter",
        TrainType::Heritage => "Heritage",
    }
}

fn status_wire(s: ProjectStatus) -> &'static str {
    match s {
        ProjectStatus::Announced => "announced",
        ProjectStatus::UnderConstruction => "under_construction",
        ProjectStatus::Testing => "testing",
        ProjectStatus::Delayed => "delayed",
    }
}

/// Human label for a Development_Project status (Req 4.2).
pub fn project_status_label(s: ProjectStatus) -> &'static str {
    match s {
        ProjectStatus::Announced => "Announced",
        ProjectStatus::UnderConstruction => "Under construction",
        ProjectStatus::Testing => "Testing",
        ProjectStatus::Delayed => "Delayed",
    }
}

fn amount(v: f64) -> String {
    format!("{v:.2}")
}

/// `"EUR 40.00"` or `"EUR 40.00–90.00"`.
fn price_text(currency: &str, min: f64, max: Option<f64>) -> String {
    let cur = plain_text(currency);
    match max {
        Some(m) if m != min => format!("{cur} {}–{}", amount(min), amount(m)),
        _ => format!("{cur} {}", amount(min)),
    }
}

fn speed_text(kmh: Option<u32>) -> String {
    format_optional(kmh, |k| format!("{k} km/h ({} mph)", kmh_to_mph(*k)))
}

fn duration_text(min: Option<u32>) -> String {
    format_optional(min, |m| match (m / 60, m % 60) {
        (0, r) => format!("{r} min"),
        (h, 0) => format!("{h} h"),
        (h, r) => format!("{h} h {r} min"),
    })
}

fn deal_text(savings_pct: Option<f64>) -> String {
    match savings_pct {
        Some(p) => format!("Deal −{p:.0}%"),
        None => "Deal".to_owned(),
    }
}

fn node(component: A2uiComponent, props: Value, children: Vec<A2uiNode>) -> A2uiNode {
    A2uiNode { component, props, children }
}

fn note_node() -> A2uiNode {
    node(A2uiComponent::Text, json!({ "variant": "note", "text": INDICATIVE_PRICE_NOTE }), vec![])
}

fn heading(text: String, children: Vec<A2uiNode>) -> A2uiNode {
    node(A2uiComponent::Text, json!({ "variant": "heading", "text": text }), children)
}

fn train_action(slug: &str) -> Value {
    json!({ "tool": TRAIN_ACTION_TOOL, "arguments": { "slug": plain_text(slug) } })
}

fn operator_link(booking_url: Option<&str>, homepage_url: &str) -> Value {
    if let Some(url) = booking_url.and_then(https) {
        return json!({ "url": url, "label": OFFICIAL_BOOKING_PAGE });
    }
    match https(homepage_url) {
        Some(url) => json!({ "url": url, "label": OPERATOR_WEBSITE }),
        None => Value::Null,
    }
}

fn deal_badge(savings_pct: Option<f64>) -> A2uiNode {
    let mut props = Map::new();
    props.insert("label".into(), json!("Deal"));
    props.insert("text".into(), json!(deal_text(savings_pct)));
    if let Some(p) = savings_pct {
        props.insert("savings_pct".into(), json!(p));
    }
    node(A2uiComponent::DealBadge, Value::Object(props), vec![])
}

/// `PriceCell` for "Price not available", status unknown (Req 3.5).
fn missing_price_cell(extra: Map<String, Value>) -> A2uiNode {
    let mut props = extra;
    props.insert("text".into(), json!(PRICE_NOT_AVAILABLE));
    props.insert("availability".into(), json!(AvailabilityStatus::Unknown.as_str()));
    props.insert("availability_label".into(), json!(availability_label(AvailabilityStatus::Unknown)));
    props.insert("stale".into(), json!(false));
    props.insert("note".into(), json!(INDICATIVE_PRICE_NOTE));
    node(A2uiComponent::PriceCell, Value::Object(props), vec![])
}

/// `PriceCell` for one published record, with a `DealBadge` child when it is
/// a Deal (Req 3.1–3.4, 10.5).
fn record_price_cell(p: &PublishedPrice, now: DateTime<Utc>, extra: Map<String, Value>) -> A2uiNode {
    let r = &p.record;
    let stale = is_stale(p, now);
    let mut props = extra;
    props.insert("text".into(), json!(price_text(&r.currency, r.min, r.max)));
    props.insert("currency".into(), json!(plain_text(&r.currency)));
    props.insert("min".into(), json!(r.min));
    if let Some(m) = r.max {
        props.insert("max".into(), json!(m));
    }
    props.insert("availability".into(), json!(r.availability.as_str()));
    props.insert("availability_label".into(), json!(availability_label(r.availability)));
    props.insert("retrieved_at".into(), json!(r.retrieved_at.to_rfc3339()));
    props.insert("stale".into(), json!(stale));
    if stale {
        props.insert("stale_label".into(), json!(PRICE_MAY_BE_OUTDATED));
    }
    props.insert("is_deal".into(), json!(p.is_deal));
    if let Some(s) = p.savings_pct.filter(|_| p.is_deal) {
        props.insert("savings_pct".into(), json!(s));
    }
    props.insert("note".into(), json!(INDICATIVE_PRICE_NOTE));
    let children = if p.is_deal { vec![deal_badge(p.savings_pct)] } else { vec![] };
    node(A2uiComponent::PriceCell, Value::Object(props), children)
}

// ---------------------------------------------------------------------------
// Train cards
// ---------------------------------------------------------------------------

fn train_card_props(t: &TrainView, priced: bool) -> Map<String, Value> {
    let availability: Vec<AvailabilityStatus> =
        if priced { t.availability.clone() } else { vec![AvailabilityStatus::Unknown] };
    let labels: Vec<&str> = availability.iter().map(|a| availability_label(*a)).collect();
    let mut props = Map::new();
    props.insert("id".into(), json!(plain_text(&t.id)));
    props.insert("slug".into(), json!(plain_text(&t.slug)));
    props.insert("name".into(), json!(plain_text(&t.name)));
    props.insert("operator".into(), json!(plain_text(&t.operator_name)));
    props.insert("type".into(), json!(t.r#type.as_str()));
    props.insert("type_label".into(), json!(train_type_label(t.r#type)));
    props.insert("countries".into(), json!(t.served_countries.iter().map(IsoAlpha2::as_str).collect::<Vec<_>>()));
    props.insert("top_speed".into(), json!(speed_text(t.top_speed_kmh)));
    if let Some(k) = t.top_speed_kmh {
        props.insert("top_speed_kmh".into(), json!(k));
        props.insert("top_speed_mph".into(), json!(kmh_to_mph(k)));
    }
    props.insert("introduced".into(), json!(format_optional(t.introduced_year, |y| y.to_string())));
    props.insert("availability".into(), json!(availability.iter().map(|a| a.as_str()).collect::<Vec<_>>()));
    props.insert("availability_label".into(), json!(labels.join(", ")));
    props.insert("has_deal".into(), json!(priced && t.has_deal));
    props.insert("operator_link".into(), operator_link(t.booking_url.as_deref(), &t.operator_homepage_url));
    props.insert("price_note".into(), json!(INDICATIVE_PRICE_NOTE));
    props.insert("action".into(), train_action(&t.slug));
    props
}

/// The lowest-price `PriceCell` shown on a Train card (Req 3.6).
fn lowest_price_cell(t: &TrainView, priced: bool) -> A2uiNode {
    let mut extra = Map::new();
    extra.insert("label".into(), json!("From"));
    match (&t.lowest_price, priced) {
        (Some(lp), true) => {
            let mut props = extra;
            props.insert("text".into(), json!(format!("From {}", price_text(&lp.currency, lp.amount, None))));
            props.insert("currency".into(), json!(plain_text(&lp.currency)));
            props.insert("min".into(), json!(lp.amount));
            let status = if t.availability.contains(&AvailabilityStatus::Available) {
                AvailabilityStatus::Available
            } else {
                t.availability.first().copied().unwrap_or_default()
            };
            props.insert("availability".into(), json!(status.as_str()));
            props.insert("availability_label".into(), json!(availability_label(status)));
            props.insert("stale".into(), json!(t.lowest_price_stale));
            if t.lowest_price_stale {
                props.insert("stale_label".into(), json!(PRICE_MAY_BE_OUTDATED));
            }
            props.insert("note".into(), json!(INDICATIVE_PRICE_NOTE));
            node(A2uiComponent::PriceCell, Value::Object(props), vec![])
        }
        _ => missing_price_cell(extra),
    }
}

fn train_card(t: &TrainView, priced: bool) -> A2uiNode {
    let mut children = vec![lowest_price_cell(t, priced)];
    if priced && t.has_deal {
        children.push(deal_badge(t.best_savings_pct));
    }
    node(A2uiComponent::TrainCard, Value::Object(train_card_props(t, priced)), children)
}

/// One `TrainCard` per view, in input order, under a `Text` heading, plus the
/// indicative-price note (Req 15.1, 15.3).
///
/// Prices come from the views (built with [`train_views`]); `ds` only says
/// whether prices are available at all. With `ds = None` every card shows
/// "Price not available" and Availability_Status unknown (Req 14.8). `now`
/// is accepted for signature symmetry with the other mappers; staleness is
/// already resolved in [`TrainView::lowest_price_stale`].
pub fn trains_to_a2ui(trains: &[TrainView], ds: Option<&PriceDataset>, _now: DateTime<Utc>) -> A2uiPayload {
    let priced = ds.is_some();
    let mut children: Vec<A2uiNode> = trains.iter().map(|t| train_card(t, priced)).collect();
    children.push(note_node());
    let title = match trains.len() {
        0 => "No trains match".to_owned(),
        1 => "1 train".to_owned(),
        n => format!("{n} trains"),
    };
    A2uiPayload { root: heading(title, children) }
}

// ---------------------------------------------------------------------------
// Projects
// ---------------------------------------------------------------------------

fn project_card(p: &DevelopmentProject, catalog: &Catalog) -> A2uiNode {
    let mut props = Map::new();
    props.insert("id".into(), json!(plain_text(&p.id)));
    props.insert("slug".into(), json!(plain_text(&p.slug)));
    props.insert("name".into(), json!(plain_text(&p.name)));
    props.insert("country".into(), json!(p.country.as_str()));
    props.insert(
        "country_name".into(),
        json!(catalog.country(p.country.as_str()).map(|c| plain_text(&c.name)).unwrap_or_else(|| p.country.to_string())),
    );
    props.insert("sponsor".into(), json!(plain_text(&p.sponsor)));
    props.insert("planned_type".into(), json!(p.planned_type.as_str()));
    props.insert("planned_type_label".into(), json!(train_type_label(p.planned_type)));
    props.insert("planned_top_speed".into(), json!(speed_text(p.planned_top_speed_kmh)));
    props.insert("endpoints".into(), json!([plain_text(&p.endpoints[0]), plain_text(&p.endpoints[1])]));
    props.insert("status".into(), json!(status_wire(p.status)));
    props.insert("status_label".into(), json!(project_status_label(p.status)));
    props.insert("construction_start".into(), json!(format_project_date(p.construction_start.as_ref())));
    props.insert("planned_completion".into(), json!(format_project_date(p.planned_completion.as_ref())));
    if p.original_planned_completion.is_some() {
        props.insert(
            "original_planned_completion".into(),
            json!(format_project_date(p.original_planned_completion.as_ref())),
        );
    }
    if let Some(url) = p.project_url.as_ref().and_then(|u| https(u.as_str())) {
        props.insert("project_link".into(), json!({ "url": url, "label": OFFICIAL_PROJECT_PAGE }));
    }
    node(A2uiComponent::ProjectCard, Value::Object(props), vec![])
}

/// One `ProjectCard` per Development_Project, in input order, under a `Text`
/// heading. Callers sort first (for `list_in_development`, with
/// [`crate::sort::sort_projects_by_completion`], Req 14.6). Unknown dates
/// show "TBA" (Req 4.6).
pub fn projects_to_a2ui(projects: &[DevelopmentProject], catalog: &Catalog) -> A2uiPayload {
    let title = match projects.len() {
        1 => "1 train in development".to_owned(),
        n => format!("{n} trains in development"),
    };
    A2uiPayload { root: heading(title, projects.iter().map(|p| project_card(p, catalog)).collect()) }
}

// ---------------------------------------------------------------------------
// Country
// ---------------------------------------------------------------------------

/// A `CountrySummary` over the country's `TrainCard`s and `ProjectCard`s, in
/// Catalog order, plus the indicative-price note (Req 14.3).
///
/// Trains and projects come from [`group_by_country`]. Fails with
/// [`A2uiError::UnknownCountry`] when `code` is not a Catalog country.
pub fn country_to_a2ui(
    code: &IsoAlpha2,
    catalog: &Catalog,
    ds: Option<&PriceDataset>,
    now: DateTime<Utc>,
) -> Result<A2uiPayload, A2uiError> {
    let country = catalog.country(code.as_str()).ok_or_else(|| A2uiError::UnknownCountry(code.to_string()))?;
    let (trains, projects) = group_by_country(catalog, code);
    let views: Vec<TrainView> =
        train_views(catalog, ds, now).into_iter().filter(|v| trains.iter().any(|t| t.id == v.id)).collect();
    let priced = ds.is_some();
    let mut children: Vec<A2uiNode> = views.iter().map(|t| train_card(t, priced)).collect();
    children.extend(projects.iter().map(|p| project_card(p, catalog)));
    children.push(note_node());
    let props = json!({
        "code": country.code.as_str(),
        "name": plain_text(&country.name),
        "flag": plain_text(&country.flag),
        "train_count": trains.len(),
        "project_count": projects.len(),
    });
    Ok(A2uiPayload { root: node(A2uiComponent::CountrySummary, props, children) })
}

// ---------------------------------------------------------------------------
// Train detail
// ---------------------------------------------------------------------------

fn station_name(catalog: &Catalog, id: &str) -> String {
    catalog.station(id).map(|s| plain_text(&s.name)).unwrap_or_else(|| plain_text(id))
}

fn route_label(catalog: &Catalog, r: &Route) -> String {
    match (r.station_ids.first(), r.station_ids.last()) {
        (Some(a), Some(b)) => format!("{} → {}", station_name(catalog, a), station_name(catalog, b)),
        _ => plain_text(&r.id),
    }
}

fn route_list(t: &Train, catalog: &Catalog) -> A2uiNode {
    let routes: Vec<Value> = t
        .route_ids
        .iter()
        .filter_map(|id| catalog.route(id))
        .map(|r| {
            let stations: Vec<String> = r.station_ids.iter().map(|s| station_name(catalog, s)).collect();
            json!({
                "id": plain_text(&r.id),
                "label": route_label(catalog, r),
                "origin": stations.first().cloned().unwrap_or_default(),
                "destination": stations.last().cloned().unwrap_or_default(),
                "duration": duration_text(r.typical_duration_min),
                "stations": stations,
            })
        })
        .collect();
    node(A2uiComponent::RouteList, json!({ "routes": routes }), vec![])
}

/// Full detail of one Train (Req 14.4): a `TrainCard` root with extra props
/// (`features`, `service_classes`, `comfort`), one `PriceCell` per Route ×
/// Service_Class (with a `DealBadge` child when it is a Deal, and
/// "price may be outdated" when stale), a `RouteList`, and the note.
///
/// Fails with [`A2uiError::UnknownTrain`] when `slug` is not a Catalog Train.
pub fn train_detail_to_a2ui(
    slug: &str,
    catalog: &Catalog,
    ds: Option<&PriceDataset>,
    now: DateTime<Utc>,
) -> Result<A2uiPayload, A2uiError> {
    let t = catalog.train_by_slug(slug).ok_or_else(|| A2uiError::UnknownTrain(slug.to_owned()))?;
    let view = train_views(catalog, ds, now)
        .into_iter()
        .find(|v| v.id == t.id)
        .ok_or_else(|| A2uiError::UnknownTrain(slug.to_owned()))?;

    let mut props = train_card_props(&view, ds.is_some());
    props.insert("features".into(), json!(t.features.iter().map(|f| plain_text(f)).collect::<Vec<_>>()));
    props.insert(
        "service_classes".into(),
        json!(t
            .service_classes
            .iter()
            .map(|c| json!({
                "id": plain_text(&c.id),
                "name": plain_text(&c.name),
                "description": plain_text(&c.description),
                "amenities": c.amenities.iter().map(|a| plain_text(a)).collect::<Vec<_>>(),
            }))
            .collect::<Vec<_>>()),
    );
    props.insert(
        "comfort".into(),
        match &t.comfort {
            Some(c) => json!({
                "rating": c.rating.get(),
                "text": format!("{}/5", c.rating.get()),
                "source": plain_text(&c.source),
            }),
            None => json!({ "text": NOT_AVAILABLE }),
        },
    );

    let mut children = Vec::new();
    for route_id in &t.route_ids {
        let label = catalog.route(route_id).map(|r| route_label(catalog, r)).unwrap_or_else(|| plain_text(route_id));
        for class in &t.service_classes {
            let mut extra = Map::new();
            extra.insert("route_id".into(), json!(plain_text(route_id)));
            extra.insert("route".into(), json!(label));
            extra.insert("service_class_id".into(), json!(plain_text(&class.id)));
            extra.insert("service_class".into(), json!(plain_text(&class.name)));
            children.push(match ds.and_then(|d| price_for(d, route_id, &class.id)) {
                Some(p) => record_price_cell(p, now, extra),
                None => missing_price_cell(extra),
            });
        }
    }
    children.push(route_list(t, catalog));
    children.push(note_node());
    Ok(A2uiPayload { root: node(A2uiComponent::TrainCard, Value::Object(props), children) })
}

// ---------------------------------------------------------------------------
// Deals
// ---------------------------------------------------------------------------

/// One `PriceCell` row per Deal, in input order, each with a `DealBadge`
/// child, under a `Text` heading, plus the note (Req 14.5).
///
/// Callers pass [`crate::deals::select_deals_page`] output, which already
/// drops Stale_Prices and sorts by savings. `catalog` is optional: with it,
/// rows carry train name, route label, service class name, and a `get_train`
/// action; without it, rows carry only the raw ids. `now` decides the
/// staleness label.
pub fn deals_to_a2ui(deals: &[PublishedPrice], catalog: Option<&Catalog>, now: DateTime<Utc>) -> A2uiPayload {
    let mut children: Vec<A2uiNode> = deals
        .iter()
        .map(|p| {
            let r = &p.record;
            let mut extra = Map::new();
            extra.insert("route_id".into(), json!(plain_text(&r.route_id)));
            extra.insert("service_class_id".into(), json!(plain_text(&r.service_class_id)));
            let route = catalog.and_then(|c| c.route(&r.route_id).map(|route| (c, route)));
            if let Some((c, route)) = route {
                extra.insert("route".into(), json!(route_label(c, route)));
                if let Some(t) = c.train(&route.train_id) {
                    extra.insert("train".into(), json!(plain_text(&t.name)));
                    extra.insert("slug".into(), json!(plain_text(&t.slug)));
                    if let Some(class) = t.service_classes.iter().find(|s| s.id == r.service_class_id) {
                        extra.insert("service_class".into(), json!(plain_text(&class.name)));
                    }
                    extra.insert("action".into(), train_action(&t.slug));
                }
            }
            let mut cell = record_price_cell(p, now, extra);
            if !p.is_deal {
                // Rows here are Deals by contract; still label them as such.
                cell.children.push(deal_badge(p.savings_pct));
            }
            cell
        })
        .collect();
    children.push(note_node());
    let title = match deals.len() {
        0 => "No current deals".to_owned(),
        1 => "1 deal".to_owned(),
        n => format!("{n} deals"),
    };
    A2uiPayload { root: heading(title, children) }
}

// ---------------------------------------------------------------------------
// Data-only check
// ---------------------------------------------------------------------------

/// True when the string looks like markup or executable content: an HTML
/// tag, a `javascript:`/`data:`/`vbscript:` URL, or an inline event handler.
pub fn looks_executable(s: &str) -> bool {
    let lower = s.to_ascii_lowercase();
    let has_tag = lower.char_indices().any(|(i, c)| {
        c == '<' && lower[i + 1..].chars().next().is_some_and(|n| n.is_ascii_alphabetic() || n == '/' || n == '!')
    });
    has_tag
        || ["javascript:", "vbscript:", "data:text/html"].iter().any(|p| lower.contains(p))
        || lower.contains("onerror=")
        || lower.contains("onload=")
}

fn value_is_data_only(v: &Value) -> bool {
    match v {
        Value::String(s) => !looks_executable(s),
        Value::Array(a) => a.iter().all(value_is_data_only),
        Value::Object(o) => o.iter().all(|(k, v)| !looks_executable(k) && value_is_data_only(v)),
        Value::Null | Value::Bool(_) | Value::Number(_) => true,
    }
}

fn node_is_data_only(n: &A2uiNode) -> bool {
    value_is_data_only(&n.props) && n.children.iter().all(node_is_data_only)
}

/// True when no string anywhere in the payload looks like markup or code
/// (Req 15.2). Components are always catalog variants by type.
pub fn payload_is_data_only(p: &A2uiPayload) -> bool {
    node_is_data_only(&p.root)
}

/// Every node in the payload, depth-first, root first.
pub fn walk(p: &A2uiPayload) -> Vec<&A2uiNode> {
    fn go<'a>(n: &'a A2uiNode, out: &mut Vec<&'a A2uiNode>) {
        out.push(n);
        for c in &n.children {
            go(c, out);
        }
    }
    let mut out = Vec::new();
    go(&p.root, &mut out);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalog::validate_catalog;
    use crate::deals::select_deals_page;
    use crate::schema::{
        Comfort, ComfortRating, Country, DealReason, Operator, PartialDate, PriceRecord, RawCatalog, ServiceClass,
        Station,
    };
    use chrono::{Duration, NaiveDate, TimeZone};

    fn cc(s: &str) -> IsoAlpha2 {
        IsoAlpha2::parse(s).unwrap()
    }

    fn url(s: &str) -> HttpsUrl {
        HttpsUrl::parse(s).unwrap()
    }

    fn now() -> DateTime<Utc> {
        Utc.with_ymd_and_hms(2025, 1, 10, 0, 0, 0).unwrap()
    }

    fn class(id: &str) -> ServiceClass {
        ServiceClass { id: id.into(), name: format!("{id} class"), description: "Seats".into(), amenities: vec!["Wi-Fi".into()] }
    }

    fn train(id: &str, name: &str, countries: &[&str], routes: &[&str], booking: Option<&str>) -> Train {
        Train {
            id: id.into(),
            slug: id.into(),
            name: name.into(),
            operator_id: "op".into(),
            r#type: TrainType::HighSpeed,
            served_countries: countries.iter().map(|c| cc(c)).collect(),
            top_speed_kmh: Some(320),
            introduced_year: None,
            features: vec!["Wi-Fi".into()],
            service_classes: vec![class("std"), class("first")],
            comfort: Some(Comfort { rating: ComfortRating::new(4).unwrap(), source: "Survey".into(), source_url: None }),
            route_ids: routes.iter().map(|r| r.to_string()).collect(),
            booking_url: booking.map(url),
            primary_currency: "EUR".into(),
            former_project_id: None,
            source_url: url("https://example.com/"),
            last_verified: NaiveDate::from_ymd_opt(2025, 1, 1).unwrap(),
        }
    }

    fn catalog() -> Catalog {
        let station = |id: &str, name: &str, c: &str| Station { id: id.into(), name: name.into(), country: cc(c), lat: 48.0, lon: 2.0 };
        let raw = RawCatalog {
            countries: vec![
                Country { code: cc("FR"), name: "France".into(), iso_numeric: "250".into(), flag: "🇫🇷".into() },
                Country { code: cc("DE"), name: "Germany".into(), iso_numeric: "276".into(), flag: "🇩🇪".into() },
            ],
            operators: vec![Operator {
                id: "op".into(),
                name: "Rail Co".into(),
                homepage_url: url("https://rail.example/"),
                countries: vec![cc("FR"), cc("DE")],
            }],
            stations: vec![station("par", "Paris", "FR"), station("ber", "Berlin", "DE")],
            trains: vec![
                train("tgv", "TGV <script>alert(1)</script>", &["FR"], &["r1"], Some("https://rail.example/book")),
                train("ice", "ICE", &["DE", "FR"], &["r2"], None),
            ],
            routes: vec![
                Route { id: "r1".into(), train_id: "tgv".into(), station_ids: vec!["par".into(), "ber".into()], typical_duration_min: Some(135) },
                Route { id: "r2".into(), train_id: "ice".into(), station_ids: vec!["ber".into(), "par".into()], typical_duration_min: None },
            ],
            development_projects: vec![DevelopmentProject {
                id: "hs".into(),
                slug: "hs".into(),
                name: "New Line".into(),
                country: cc("FR"),
                sponsor: "Ministry".into(),
                planned_type: TrainType::HighSpeed,
                planned_top_speed_kmh: None,
                endpoints: ["Paris".into(), "Lyon".into()],
                station_ids: None,
                status: ProjectStatus::UnderConstruction,
                construction_start: Some(PartialDate::Year(2020)),
                planned_completion: None,
                original_planned_completion: Some(PartialDate::YearMonth(2028, 6)),
                project_url: Some(url("https://project.example/")),
                in_service_train_id: None,
                source_url: url("https://example.com/"),
                last_verified: NaiveDate::from_ymd_opt(2025, 1, 1).unwrap(),
            }],
        };
        validate_catalog(&raw).expect("valid test catalog")
    }

    fn price(route: &str, class: &str, min: f64, age_h: i64, deal: Option<f64>) -> PublishedPrice {
        PublishedPrice {
            record: PriceRecord {
                route_id: route.into(),
                service_class_id: class.into(),
                currency: "EUR".into(),
                min,
                max: Some(min + 50.0),
                availability: AvailabilityStatus::Limited,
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
        PriceDataset {
            schema_version: 1,
            generated_at: now(),
            deal_threshold_pct: 15.0,
            records: vec![
                price("r1", "std", 40.0, 1, Some(20.0)),
                price("r1", "first", 90.0, 72, None),
                price("r2", "std", 30.0, 1, Some(35.0)),
            ],
        }
    }

    fn assert_contract(p: &A2uiPayload) {
        assert!(payload_is_data_only(p), "payload is not data-only: {}", serde_json::to_string(p).unwrap());
        let json = serde_json::to_value(p).unwrap();
        // Round-trips through the contract type, so only catalog components appear.
        let back: A2uiPayload = serde_json::from_value(json).unwrap();
        assert_eq!(&back, p);
        for n in walk(p) {
            assert!(n.props.is_object(), "props must be an object");
            assert!(A2uiComponent::ALL.contains(&n.component));
            if n.component == A2uiComponent::TrainCard {
                assert_eq!(n.props["price_note"], INDICATIVE_PRICE_NOTE);
                let link = &n.props["operator_link"];
                assert!(link["url"].as_str().unwrap().starts_with("https://"));
                assert_eq!(n.props["action"]["tool"], TRAIN_ACTION_TOOL);
                assert!(n.children.iter().any(|c| c.component == A2uiComponent::PriceCell));
            }
            if n.component == A2uiComponent::PriceCell {
                assert!(n.props["availability_label"].is_string());
            }
        }
    }

    #[test]
    fn plain_text_strips_markup() {
        assert_eq!(plain_text("TGV <b>x</b>\n"), "TGV bx/b");
        assert!(!looks_executable(&plain_text("<script>alert(1)</script>")));
        assert!(looks_executable("<img src=x>"));
        assert!(looks_executable("javascript:alert(1)"));
        assert!(!looks_executable("Paris → Berlin, 2 < 3"));
        assert_eq!(plain_text("<svg onload=alert(1)>"), "svg onloadalert(1)");
        assert_eq!(plain_text("JavaScript::x"), "JavaScriptx");
        assert_eq!(plain_text("London=Paris, Sion: 3"), "London=Paris, Sion: 3");
    }

    #[test]
    fn train_list_cards_with_prices() {
        let c = catalog();
        let ds = dataset();
        let views = train_views(&c, Some(&ds), now());
        let p = trains_to_a2ui(&views, Some(&ds), now());
        assert_contract(&p);
        assert_eq!(p.root.component, A2uiComponent::Text);
        assert_eq!(p.root.props["text"], "2 trains");
        let tgv = &p.root.children[0];
        assert_eq!(tgv.component, A2uiComponent::TrainCard);
        assert_eq!(tgv.props["name"], "TGV scriptalert(1)/script");
        assert_eq!(tgv.props["operator_link"], json!({ "url": "https://rail.example/book", "label": OFFICIAL_BOOKING_PAGE }));
        assert_eq!(tgv.props["action"], json!({ "tool": "get_train", "arguments": { "slug": "tgv" } }));
        assert_eq!(tgv.props["top_speed"], "320 km/h (199 mph)");
        assert_eq!(tgv.props["introduced"], NOT_AVAILABLE);
        assert_eq!(tgv.children[0].props["text"], "From EUR 40.00");
        assert_eq!(tgv.children[1].component, A2uiComponent::DealBadge);
        assert_eq!(tgv.children[1].props["text"], "Deal −20%");
        let ice = &p.root.children[1];
        assert_eq!(ice.props["operator_link"], json!({ "url": "https://rail.example/", "label": OPERATOR_WEBSITE }));
        let last = p.root.children.last().unwrap();
        assert_eq!(last.props["text"], INDICATIVE_PRICE_NOTE);
    }

    #[test]
    fn train_list_without_prices_is_unknown() {
        let c = catalog();
        let ds = dataset();
        // Views carry prices, but ds = None forces the no-price fallback.
        let views = train_views(&c, Some(&ds), now());
        let p = trains_to_a2ui(&views, None, now());
        assert_contract(&p);
        for card in p.root.children.iter().filter(|n| n.component == A2uiComponent::TrainCard) {
            assert_eq!(card.props["availability"], json!(["unknown"]));
            assert_eq!(card.props["has_deal"], false);
            assert_eq!(card.children.len(), 1);
            assert_eq!(card.children[0].props["text"], PRICE_NOT_AVAILABLE);
            assert_eq!(card.children[0].props["availability"], "unknown");
        }
        let empty = trains_to_a2ui(&[], None, now());
        assert_contract(&empty);
        assert_eq!(empty.root.props["text"], "No trains match");
    }

    #[test]
    fn country_payload() {
        let c = catalog();
        let ds = dataset();
        let p = country_to_a2ui(&cc("FR"), &c, Some(&ds), now()).unwrap();
        assert_contract(&p);
        assert_eq!(p.root.component, A2uiComponent::CountrySummary);
        assert_eq!(p.root.props["name"], "France");
        assert_eq!(p.root.props["train_count"], 2);
        assert_eq!(p.root.props["project_count"], 1);
        let kinds: Vec<A2uiComponent> = p.root.children.iter().map(|n| n.component).collect();
        use A2uiComponent::*;
        assert_eq!(kinds, [TrainCard, TrainCard, ProjectCard, Text]);
        let proj = &p.root.children[2];
        assert_eq!(proj.props["planned_completion"], "TBA");
        assert_eq!(proj.props["original_planned_completion"], "2028-06");
        assert_eq!(proj.props["status_label"], "Under construction");
        assert_eq!(proj.props["planned_top_speed"], NOT_AVAILABLE);
        assert_eq!(proj.props["project_link"]["url"], "https://project.example/");

        let de = country_to_a2ui(&cc("DE"), &c, None, now()).unwrap();
        assert_contract(&de);
        assert_eq!(de.root.props["train_count"], 1);

        assert_eq!(country_to_a2ui(&cc("JP"), &c, None, now()), Err(A2uiError::UnknownCountry("JP".into())));
    }

    #[test]
    fn train_detail_payload() {
        let c = catalog();
        let ds = dataset();
        let p = train_detail_to_a2ui("tgv", &c, Some(&ds), now()).unwrap();
        assert_contract(&p);
        assert_eq!(p.root.component, A2uiComponent::TrainCard);
        assert_eq!(p.root.props["comfort"]["text"], "4/5");
        assert_eq!(p.root.props["service_classes"][0]["name"], "std class");
        let cells: Vec<&A2uiNode> = p.root.children.iter().filter(|n| n.component == A2uiComponent::PriceCell).collect();
        assert_eq!(cells.len(), 2);
        assert_eq!(cells[0].props["text"], "EUR 40.00–90.00");
        assert_eq!(cells[0].props["route"], "Paris → Berlin");
        assert_eq!(cells[0].props["availability_label"], "Limited availability");
        assert_eq!(cells[0].children[0].component, A2uiComponent::DealBadge);
        assert_eq!(cells[1].props["stale"], true);
        assert_eq!(cells[1].props["stale_label"], PRICE_MAY_BE_OUTDATED);
        let routes = p.root.children.iter().find(|n| n.component == A2uiComponent::RouteList).unwrap();
        assert_eq!(routes.props["routes"][0]["stations"], json!(["Paris", "Berlin"]));
        assert_eq!(routes.props["routes"][0]["duration"], "2 h 15 min");

        let ice = train_detail_to_a2ui("ice", &c, Some(&ds), now()).unwrap();
        assert_contract(&ice);
        let missing = ice.root.children.iter().find(|n| n.props["service_class_id"] == "first").unwrap();
        assert_eq!(missing.props["text"], PRICE_NOT_AVAILABLE);
        assert_eq!(missing.props["availability"], "unknown");

        let none = train_detail_to_a2ui("tgv", &c, None, now()).unwrap();
        assert_contract(&none);
        assert!(none
            .root
            .children
            .iter()
            .filter(|n| n.component == A2uiComponent::PriceCell)
            .all(|n| n.props["text"] == PRICE_NOT_AVAILABLE));

        assert_eq!(train_detail_to_a2ui("nope", &c, None, now()), Err(A2uiError::UnknownTrain("nope".into())));
    }

    #[test]
    fn deals_payload() {
        let c = catalog();
        let deals = select_deals_page(&dataset(), now());
        let p = deals_to_a2ui(&deals, Some(&c), now());
        assert_contract(&p);
        assert_eq!(p.root.props["text"], "2 deals");
        let first = &p.root.children[0];
        assert_eq!(first.component, A2uiComponent::PriceCell);
        assert_eq!(first.props["savings_pct"], json!(35.0));
        assert_eq!(first.props["train"], "ICE");
        assert_eq!(first.props["service_class"], "std class");
        assert_eq!(first.props["action"]["arguments"]["slug"], "ice");
        assert_eq!(first.children[0].props["text"], "Deal −35%");

        let bare = deals_to_a2ui(&deals, None, now());
        assert_contract(&bare);
        assert!(bare.root.children[0].props.get("train").is_none());
        assert_eq!(bare.root.children[0].props["route_id"], "r2");

        let empty = deals_to_a2ui(&[], None, now());
        assert_eq!(empty.root.props["text"], "No current deals");
    }

    #[test]
    fn projects_payload() {
        let c = catalog();
        let p = projects_to_a2ui(c.development_projects(), &c);
        assert_contract(&p);
        assert_eq!(p.root.props["text"], "1 train in development");
        assert_eq!(p.root.children[0].component, A2uiComponent::ProjectCard);
        assert_eq!(p.root.children[0].props["country_name"], "France");
        assert_eq!(p.root.children[0].props["construction_start"], "2020");
    }

    #[test]
    fn data_only_check_finds_nested_markup() {
        let mut p = trains_to_a2ui(&[], None, now());
        assert!(payload_is_data_only(&p));
        p.root.children[0].props = json!({ "a": [{ "b": "<iframe src=x>" }] });
        assert!(!payload_is_data_only(&p));
        p.root.children[0].props = json!({ "url": "javascript:alert(1)" });
        assert!(!payload_is_data_only(&p));
    }

    #[test]
    fn media_type_is_reexported() {
        assert_eq!(A2UI_MEDIA_TYPE, "application/a2ui+json");
    }
}
