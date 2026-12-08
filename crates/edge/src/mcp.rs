//! Stateless MCP server (JSON-RPC 2.0 over Streamable HTTP, JSON responses)
//! for the Cloudflare Worker at `/mcp`.
//!
//! This is the edge port of `crates/mcp` (rmcp on Lambda). rmcp needs tokio
//! and does not run on Workers, so the protocol surface used by the GPT
//! connector is implemented directly: `initialize`, `ping`, notifications,
//! `tools/list`, `tools/call`, `resources/list`, `resources/templates/list`,
//! and `resources/read`. Tool logic and result shapes match `crates/mcp`
//! (Req 14.2–14.10, 15.1): every renderable result carries the A2UI payload
//! as an embedded `application/a2ui+json` resource and as
//! `structuredContent`, plus a plain-text summary.

use std::collections::HashSet;

use atlas_core::a2ui::{
    availability_label, country_to_a2ui, deals_to_a2ui, projects_to_a2ui, train_detail_to_a2ui, train_type_label,
    trains_to_a2ui, A2uiComponent, A2uiError, A2uiNode, A2uiPayload, A2UI_MEDIA_TYPE,
};
use atlas_core::catalog::Catalog;
use atlas_core::deals::select_deals_page;
use atlas_core::filters::{apply_filters, train_views, TrainView};
use atlas_core::schema::{
    AvailabilityStatus, DevelopmentProject, FilterState, IsoAlpha2, PriceDataset, SortDir, SortKey, TrainType,
};
use atlas_core::search::{search, search_entries, SearchEntryKind};
use atlas_core::sort::{sort_projects_by_completion, sort_trains};
use atlas_core::PRICE_DATASET_SCHEMA_VERSION;
use chrono::{DateTime, Utc};
use serde::Deserialize;
use serde_json::{json, Value};

use crate::catalog_data::embedded_catalog;

pub const SERVER_NAME: &str = "train-atlas";
pub const PROTOCOL_VERSIONS: [&str; 4] = ["2025-11-25", "2025-06-18", "2025-03-26", "2024-11-05"];
pub const DEFAULT_PROTOCOL_VERSION: &str = "2025-06-18";
pub const TOOL_NAMES: [&str; 5] = ["search_trains", "get_country", "get_train", "list_deals", "list_in_development"];

pub const RENDERER_URI: &str = "ui://train-atlas/renderer";
pub const RENDERER_MIME_TYPE: &str = "text/html;profile=mcp-app";
pub const UI_EXTENSION_ID: &str = "io.modelcontextprotocol/ui";
pub const A2UI_RESULT_URI: &str = "a2ui://train-atlas/result";
pub const RENDERER_HTML: &str =
    include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../a2ui-renderer/dist/index.html"));

const INSTRUCTIONS: &str = "World Train Atlas: passenger trains by country with type, top speed, \
features, service classes, indicative prices, deals, and trains in development. Prices are \
indicative; the final fare is set on the operator website.";

const WIDGET_DESCRIPTION: &str = "Interactive cards for World Train Atlas results: trains with type, top \
speed, indicative lowest price, deal and availability badges, operator links, countries, routes, and \
trains in development. Prices are indicative; the final fare is set on the operator website.";

const SUMMARY_ITEMS: usize = 10;

// JSON-RPC error codes.
const PARSE_ERROR: i64 = -32700;
const INVALID_REQUEST: i64 = -32600;
const METHOD_NOT_FOUND: i64 = -32601;
const INVALID_PARAMS: i64 = -32602;
const RESOURCE_NOT_FOUND: i64 = -32002;

/// Parses a published `prices.json`; anything unusable means "no prices".
pub fn parse_prices(text: &str) -> Option<PriceDataset> {
    serde_json::from_str::<PriceDataset>(text).ok().filter(|d| d.schema_version == PRICE_DATASET_SCHEMA_VERSION)
}

/// Handles one JSON-RPC message or a batch. Returns `Value::Null` when no
/// response is due (notifications only).
pub fn handle(message: &Value, ds: Option<&PriceDataset>, now: DateTime<Utc>) -> Value {
    match message {
        Value::Array(items) if items.is_empty() => error_response(Value::Null, INVALID_REQUEST, "empty batch"),
        Value::Array(items) => {
            let out: Vec<Value> = items.iter().map(|m| handle_one(m, ds, now)).filter(|v| !v.is_null()).collect();
            if out.is_empty() {
                Value::Null
            } else {
                Value::Array(out)
            }
        }
        other => handle_one(other, ds, now),
    }
}

fn handle_one(msg: &Value, ds: Option<&PriceDataset>, now: DateTime<Utc>) -> Value {
    let Some(obj) = msg.as_object() else {
        return error_response(Value::Null, INVALID_REQUEST, "message must be an object");
    };
    let id = obj.get("id").cloned();
    let Some(method) = obj.get("method").and_then(Value::as_str) else {
        // A response or malformed message from the client: nothing to answer
        // unless it carried an id.
        return match id {
            Some(id) => error_response(id, INVALID_REQUEST, "missing method"),
            None => Value::Null,
        };
    };
    let Some(id) = id else {
        // Notification (`notifications/initialized`, `notifications/cancelled`, …).
        return Value::Null;
    };
    let params = obj.get("params").cloned().unwrap_or(Value::Null);
    let result = match method {
        "initialize" => Ok(initialize(&params)),
        "ping" => Ok(json!({})),
        "tools/list" => Ok(json!({ "tools": tools_list() })),
        "tools/call" => tools_call(&params, ds, now),
        "resources/list" => Ok(json!({ "resources": [renderer_resource()] })),
        "resources/templates/list" => Ok(json!({ "resourceTemplates": [] })),
        "resources/read" => resources_read(&params),
        "prompts/list" => Ok(json!({ "prompts": [] })),
        other => Err((METHOD_NOT_FOUND, format!("Method not found: {other}"), None)),
    };
    match result {
        Ok(r) => json!({ "jsonrpc": "2.0", "id": id, "result": r }),
        Err((code, message, data)) => {
            let mut e = json!({ "code": code, "message": message });
            if let Some(d) = data {
                e["data"] = d;
            }
            json!({ "jsonrpc": "2.0", "id": id, "error": e })
        }
    }
}

pub fn parse_error_response() -> Value {
    error_response(Value::Null, PARSE_ERROR, "Parse error")
}

fn error_response(id: Value, code: i64, message: &str) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "error": { "code": code, "message": message } })
}

type RpcResult = Result<Value, (i64, String, Option<Value>)>;

fn initialize(params: &Value) -> Value {
    let requested = params.get("protocolVersion").and_then(Value::as_str).unwrap_or(DEFAULT_PROTOCOL_VERSION);
    let version = if PROTOCOL_VERSIONS.contains(&requested) { requested } else { DEFAULT_PROTOCOL_VERSION };
    json!({
        "protocolVersion": version,
        "capabilities": {
            "tools": { "listChanged": false },
            "resources": { "listChanged": false, "subscribe": false },
            "extensions": { UI_EXTENSION_ID: { "mimeTypes": [RENDERER_MIME_TYPE] } },
        },
        "serverInfo": { "name": SERVER_NAME, "title": "World Train Atlas", "version": env!("CARGO_PKG_VERSION") },
        "instructions": INSTRUCTIONS,
    })
}

// ---------------------------------------------------------------------------
// Resources
// ---------------------------------------------------------------------------

fn renderer_meta() -> Value {
    json!({
        "ui": { "csp": { "connectDomains": [], "resourceDomains": [] }, "prefersBorder": true },
        "openai/widgetCSP": { "connect_domains": [], "resource_domains": [] },
        "openai/widgetPrefersBorder": true,
        "openai/widgetDescription": WIDGET_DESCRIPTION,
    })
}

fn renderer_resource() -> Value {
    json!({
        "uri": RENDERER_URI,
        "name": "train-atlas-renderer",
        "title": "World Train Atlas cards",
        "description": "A2UI renderer that draws World Train Atlas tool results as native cards.",
        "mimeType": RENDERER_MIME_TYPE,
        "size": RENDERER_HTML.len(),
        "_meta": renderer_meta(),
    })
}

fn resources_read(params: &Value) -> RpcResult {
    let uri = params.get("uri").and_then(Value::as_str).unwrap_or_default();
    if uri == RENDERER_URI {
        Ok(json!({ "contents": [{
            "uri": RENDERER_URI,
            "mimeType": RENDERER_MIME_TYPE,
            "text": RENDERER_HTML,
            "_meta": renderer_meta(),
        }] }))
    } else {
        Err((RESOURCE_NOT_FOUND, format!("Unknown resource `{uri}`"), Some(json!({ "uri": uri }))))
    }
}

// ---------------------------------------------------------------------------
// Tool definitions
// ---------------------------------------------------------------------------

fn tool_meta(invoking: &str, invoked: &str) -> Value {
    json!({
        "ui": { "resourceUri": RENDERER_URI, "visibility": ["model", "app"] },
        "ui/resourceUri": RENDERER_URI,
        "openai/outputTemplate": RENDERER_URI,
        "openai/widgetAccessible": true,
        "openai/toolInvocation/invoking": invoking,
        "openai/toolInvocation/invoked": invoked,
    })
}

fn annotations(title: &str) -> Value {
    json!({ "title": title, "readOnlyHint": true, "destructiveHint": false, "idempotentHint": true, "openWorldHint": false })
}

const TRAIN_TYPES: [&str; 8] =
    ["high_speed", "intercity", "regional", "sleeper", "luxury", "maglev", "commuter", "heritage"];
const AVAILABILITY: [&str; 4] = ["available", "limited", "sold_out", "unknown"];

pub fn tools_list() -> Vec<Value> {
    vec![
        json!({
            "name": "search_trains",
            "title": "Search trains",
            "description": "Search operating trains and trains in development by free text (name, operator, \
country, station), country codes, train type, minimum top speed, and availability. Returns train cards \
with indicative lowest prices and deal badges.",
            "inputSchema": {
                "type": "object",
                "additionalProperties": false,
                "properties": {
                    "q": { "type": "string", "description": "Free text matched against train or project name, operator, country, and station names, ignoring case and accents. Omit to list all." },
                    "country": { "type": "array", "items": { "type": "string" }, "description": "ISO 3166-1 alpha-2 country codes, e.g. [\"JP\", \"FR\"]. Matches any." },
                    "type": { "type": "array", "items": { "type": "string", "enum": TRAIN_TYPES }, "description": "Train types. Matches any." },
                    "min_speed_kmh": { "type": "integer", "minimum": 0, "description": "Minimum top speed in km/h." },
                    "availability": { "type": "array", "items": { "type": "string", "enum": AVAILABILITY }, "description": "Availability statuses. Matches any. Excludes trains in development." },
                    "sort": { "type": "string", "enum": ["name", "speed", "price"], "description": "Sort key for operating trains. Default: catalog order." },
                    "dir": { "type": "string", "enum": ["asc", "desc"], "description": "Sort direction. Default: asc for name and price, desc for speed." }
                }
            },
            "annotations": annotations("Search trains"),
            "_meta": tool_meta("Searching trains…", "Trains found"),
        }),
        json!({
            "name": "get_country",
            "title": "Get country",
            "description": "Get all operating trains and trains in development for one country by ISO 3166-1 \
alpha-2 code (e.g. JP, FR, IN).",
            "inputSchema": {
                "type": "object", "additionalProperties": false, "required": ["code"],
                "properties": { "code": { "type": "string", "description": "ISO 3166-1 alpha-2 country code, e.g. \"JP\" (case-insensitive)." } }
            },
            "annotations": annotations("Get country"),
            "_meta": tool_meta("Loading country…", "Country loaded"),
        }),
        json!({
            "name": "get_train",
            "title": "Get train",
            "description": "Get full details of one train by slug: operator, type, top speed, features, service \
classes, routes with stations, current indicative prices and availability, and the official booking link.",
            "inputSchema": {
                "type": "object", "additionalProperties": false, "required": ["slug"],
                "properties": { "slug": { "type": "string", "description": "Train slug, e.g. \"n700s\", as returned by search_trains." } }
            },
            "annotations": annotations("Get train"),
            "_meta": tool_meta("Loading train details…", "Train details loaded"),
        }),
        json!({
            "name": "list_deals",
            "title": "List deals",
            "description": "List current fare deals (fresh prices well below the 30-day median, or operator \
promotions), highest savings first.",
            "inputSchema": { "type": "object", "additionalProperties": false, "properties": {} },
            "annotations": annotations("List deals"),
            "_meta": tool_meta("Finding deals…", "Deals found"),
        }),
        json!({
            "name": "list_in_development",
            "title": "List trains in development",
            "description": "List trains and rail lines in development (announced, under construction, testing, \
delayed) with construction start and planned completion dates, earliest completion first.",
            "inputSchema": { "type": "object", "additionalProperties": false, "properties": {} },
            "annotations": annotations("List trains in development"),
            "_meta": tool_meta("Loading trains in development…", "Trains in development loaded"),
        }),
    ]
}

// ---------------------------------------------------------------------------
// Tool calls
// ---------------------------------------------------------------------------

#[derive(Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct SearchArgs {
    q: Option<String>,
    country: Vec<String>,
    #[serde(rename = "type")]
    r#type: Vec<TrainType>,
    min_speed_kmh: Option<u32>,
    availability: Vec<AvailabilityStatus>,
    sort: Option<SortKey>,
    dir: Option<SortDir>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct CountryArgs {
    code: String,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct TrainArgs {
    slug: String,
}

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct NoArgs {}

fn args<T: for<'de> Deserialize<'de>>(arguments: &Value) -> Result<T, String> {
    let v = if arguments.is_null() { json!({}) } else { arguments.clone() };
    serde_json::from_value(v).map_err(|e| format!("Invalid arguments: {e}"))
}

fn tools_call(params: &Value, ds: Option<&PriceDataset>, now: DateTime<Utc>) -> RpcResult {
    let name = params.get("name").and_then(Value::as_str).unwrap_or_default();
    let arguments = params.get("arguments").cloned().unwrap_or(Value::Null);
    let catalog = embedded_catalog();
    let outcome = match name {
        "search_trains" => args::<SearchArgs>(&arguments).and_then(|a| search_trains(catalog, a, ds, now)),
        "get_country" => args::<CountryArgs>(&arguments).and_then(|a| get_country(catalog, &a.code, ds, now)),
        "get_train" => {
            let a: TrainArgs = match args(&arguments) {
                Ok(a) => a,
                Err(e) => return Err((INVALID_PARAMS, e, None)),
            };
            if a.slug.trim().is_empty() {
                return Err((INVALID_PARAMS, "slug must be non-empty".into(), None));
            }
            get_train(catalog, &a.slug, ds, now)
        }
        "list_deals" => args::<NoArgs>(&arguments).map(|_| list_deals(catalog, ds, now)),
        "list_in_development" => args::<NoArgs>(&arguments).map(|_| list_in_development(catalog)),
        other => return Err((INVALID_PARAMS, format!("Unknown tool `{other}`"), None)),
    };
    Ok(match outcome {
        Ok(r) => r,
        Err(msg) => tool_error(&msg),
    })
}

/// A successful tool result carrying `payload` three ways.
pub fn a2ui_result(payload: &A2uiPayload, summary: &str) -> Value {
    let value = serde_json::to_value(payload).expect("A2uiPayload serializes");
    json!({
        "content": [
            { "type": "text", "text": summary },
            { "type": "resource", "resource": { "uri": A2UI_RESULT_URI, "mimeType": A2UI_MEDIA_TYPE, "text": value.to_string() } },
        ],
        "structuredContent": value,
        "isError": false,
    })
}

pub fn tool_error(message: &str) -> Value {
    json!({ "content": [{ "type": "text", "text": message }], "isError": true })
}

fn resolve_country(catalog: &Catalog, code: &str) -> Result<IsoAlpha2, String> {
    let upper = code.trim().to_ascii_uppercase();
    IsoAlpha2::parse(&upper)
        .ok()
        .filter(|c| catalog.country(c.as_str()).is_some())
        .ok_or_else(|| format!("Unknown country code `{}`", code.trim()))
}

fn a2ui_error_text(e: &A2uiError) -> String {
    match e {
        A2uiError::UnknownCountry(c) => format!("Unknown country code `{c}`"),
        A2uiError::UnknownTrain(s) => format!("Unknown train slug `{s}`"),
    }
}

fn train_line(t: &TrainView) -> String {
    let speed = t.top_speed_kmh.map(|s| format!(", {s} km/h")).unwrap_or_default();
    let price = t.lowest_price.as_ref().map(|p| format!(", from {} {:.2}", p.currency, p.amount)).unwrap_or_default();
    format!("- {} ({}, {}{speed}{price}) [slug: {}]", t.name, t.operator_name, train_type_label(t.r#type), t.slug)
}

fn project_line(p: &DevelopmentProject) -> String {
    format!("- {} ({}, in development)", p.name, p.country)
}

fn summarize(head: String, lines: Vec<String>, priced: bool) -> String {
    let total = lines.len();
    let mut out = head;
    for l in lines.into_iter().take(SUMMARY_ITEMS) {
        out.push('\n');
        out.push_str(&l);
    }
    if total > SUMMARY_ITEMS {
        out.push_str(&format!("\n…and {} more.", total - SUMMARY_ITEMS));
    }
    out.push_str(if priced {
        "\nPrices are indicative; the final fare is set on the operator website."
    } else {
        "\nPrices are temporarily unavailable."
    });
    out
}

fn count_text(n: usize) -> String {
    match n {
        1 => "1 train".to_owned(),
        n => format!("{n} trains"),
    }
}

fn extend_list(mut payload: A2uiPayload, extra: Vec<A2uiNode>, heading: String) -> A2uiPayload {
    let children = &mut payload.root.children;
    let note_at = children
        .iter()
        .rposition(|n| n.component == A2uiComponent::Text && n.props.get("variant") == Some(&json!("note")));
    let at = note_at.unwrap_or(children.len());
    children.splice(at..at, extra);
    if let Value::Object(props) = &mut payload.root.props {
        props.insert("text".into(), json!(heading));
    }
    payload
}

fn search_trains(catalog: &Catalog, a: SearchArgs, ds: Option<&PriceDataset>, now: DateTime<Utc>) -> Result<Value, String> {
    let mut countries = Vec::with_capacity(a.country.len());
    for c in &a.country {
        countries.push(resolve_country(catalog, c)?);
    }
    let filter = FilterState {
        q: a.q.clone(),
        country: countries,
        r#type: a.r#type.clone(),
        min_speed_kmh: a.min_speed_kmh,
        availability: a.availability.clone(),
        sort: None,
        dir: None,
    };
    let entries = search_entries(
        catalog.countries(),
        catalog.operators(),
        catalog.stations(),
        catalog.trains(),
        catalog.routes(),
        catalog.development_projects(),
    );
    let hits = search(&entries, filter.q.as_deref().unwrap_or(""));
    let ids = |kind: SearchEntryKind| -> HashSet<String> {
        hits.iter().filter(|e| e.kind == kind).map(|e| e.id.clone()).collect()
    };
    let (train_ids, project_ids) = (ids(SearchEntryKind::Train), ids(SearchEntryKind::DevelopmentProject));
    let views: Vec<TrainView> =
        train_views(catalog, ds, now).into_iter().filter(|t| train_ids.contains(&t.id)).collect();
    let mut trains = apply_filters(&views, &filter);
    if let Some(key) = a.sort {
        let dir = a.dir.unwrap_or(match key {
            SortKey::Speed => SortDir::Desc,
            SortKey::Name | SortKey::Price => SortDir::Asc,
        });
        sort_trains(&mut trains, key, dir);
    }
    let mut projects: Vec<DevelopmentProject> = catalog
        .development_projects()
        .iter()
        .filter(|p| project_ids.contains(&p.id))
        .filter(|p| filter.country.is_empty() || filter.country.contains(&p.country))
        .filter(|p| filter.r#type.is_empty() || filter.r#type.contains(&p.planned_type))
        .filter(|p| filter.min_speed_kmh.is_none_or(|m| p.planned_top_speed_kmh.is_some_and(|s| s >= m)))
        .filter(|_| filter.availability.is_empty())
        .cloned()
        .collect();
    sort_projects_by_completion(&mut projects);

    let mut payload = trains_to_a2ui(&trains, ds, now);
    if !projects.is_empty() {
        let cards = projects_to_a2ui(&projects, catalog).root.children;
        let heading = format!("{} · {} in development", count_text(trains.len()), projects.len());
        payload = extend_list(payload, cards, heading);
    }
    let head = if trains.is_empty() && projects.is_empty() {
        "No trains match.".to_owned()
    } else {
        format!("{}, {} in development.", count_text(trains.len()), projects.len())
    };
    let lines = trains.iter().map(train_line).chain(projects.iter().map(project_line)).collect();
    Ok(a2ui_result(&payload, &summarize(head, lines, ds.is_some())))
}

fn get_country(catalog: &Catalog, code: &str, ds: Option<&PriceDataset>, now: DateTime<Utc>) -> Result<Value, String> {
    let code = resolve_country(catalog, code)?;
    let payload = country_to_a2ui(&code, catalog, ds, now).map_err(|e| a2ui_error_text(&e))?;
    let country_name = catalog.country(code.as_str()).map(|c| c.name.clone()).unwrap_or_default();
    let views: Vec<TrainView> =
        train_views(catalog, ds, now).into_iter().filter(|t| t.served_countries.contains(&code)).collect();
    let projects: Vec<&DevelopmentProject> =
        catalog.development_projects().iter().filter(|p| p.country == code).collect();
    let head = format!("{country_name} ({code}): {} trains, {} in development.", views.len(), projects.len());
    let lines = views.iter().map(train_line).chain(projects.iter().map(|p| project_line(p))).collect();
    Ok(a2ui_result(&payload, &summarize(head, lines, ds.is_some())))
}

fn get_train(catalog: &Catalog, slug: &str, ds: Option<&PriceDataset>, now: DateTime<Utc>) -> Result<Value, String> {
    let wanted = slug.trim().to_ascii_lowercase();
    let payload = train_detail_to_a2ui(&wanted, catalog, ds, now)
        .map_err(|_| format!("Unknown train slug `{}`", slug.trim()))?;
    let summary = match train_views(catalog, ds, now).into_iter().find(|t| t.slug == wanted) {
        Some(t) => {
            let avail: Vec<&str> = t.availability.iter().map(|&a| availability_label(a)).collect();
            let deal = if t.has_deal { " Deal available." } else { "" };
            summarize(
                format!("{}\nAvailability: {}.{deal}", train_line(&t).trim_start_matches("- "), avail.join(", ")),
                vec![],
                ds.is_some(),
            )
        }
        None => String::new(),
    };
    Ok(a2ui_result(&payload, &summary))
}

fn list_deals(catalog: &Catalog, ds: Option<&PriceDataset>, now: DateTime<Utc>) -> Value {
    let deals = ds.map(|ds| select_deals_page(ds, now)).unwrap_or_default();
    let payload = deals_to_a2ui(&deals, Some(catalog), now);
    let lines = deals
        .iter()
        .map(|p| {
            let r = &p.record;
            let train = catalog
                .index()
                .train_for_route(&r.route_id)
                .and_then(|id| catalog.train(id))
                .map(|t| t.name.clone())
                .unwrap_or_else(|| r.route_id.clone());
            let savings = p.savings_pct.map(|s| format!(" (−{s:.0}%)")).unwrap_or_else(|| " (promotion)".into());
            format!("- {train}, {}: {} {:.2}{savings}", r.service_class_id, r.currency, r.min)
        })
        .collect();
    a2ui_result(&payload, &summarize(format!("{} current deals.", deals.len()), lines, ds.is_some()))
}

fn list_in_development(catalog: &Catalog) -> Value {
    let mut projects = catalog.development_projects().to_vec();
    sort_projects_by_completion(&mut projects);
    let payload = projects_to_a2ui(&projects, catalog);
    let mut summary = format!("{} trains in development, earliest planned completion first.", projects.len());
    for p in projects.iter().take(SUMMARY_ITEMS) {
        let done = atlas_core::format::format_project_date(p.planned_completion.as_ref());
        summary.push_str(&format!("\n- {} ({}): planned completion {done}", p.name, p.country));
    }
    if projects.len() > SUMMARY_ITEMS {
        summary.push_str(&format!("\n…and {} more.", projects.len() - SUMMARY_ITEMS));
    }
    a2ui_result(&payload, &summary)
}

#[cfg(test)]
mod tests {
    use super::*;
    use atlas_core::a2ui::payload_is_data_only;
    use chrono::TimeZone;

    fn now() -> DateTime<Utc> {
        Utc.with_ymd_and_hms(2026, 12, 7, 6, 0, 0).unwrap()
    }

    fn rpc(method: &str, params: Value) -> Value {
        handle(&json!({ "jsonrpc": "2.0", "id": 1, "method": method, "params": params }), None, now())
    }

    #[test]
    fn initialize_declares_tools_resources_and_ui() {
        let r = rpc("initialize", json!({ "protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": { "name": "t", "version": "1" } }));
        assert_eq!(r["result"]["serverInfo"]["name"], SERVER_NAME);
        assert_eq!(r["result"]["protocolVersion"], "2025-06-18");
        assert_eq!(r["result"]["capabilities"]["extensions"][UI_EXTENSION_ID]["mimeTypes"][0], RENDERER_MIME_TYPE);
    }

    #[test]
    fn notifications_get_no_response() {
        let r = handle(&json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }), None, now());
        assert!(r.is_null());
    }

    #[test]
    fn tools_list_has_five_tools_linked_to_renderer() {
        let r = rpc("tools/list", json!({}));
        let tools = r["result"]["tools"].as_array().unwrap();
        let names: Vec<&str> = tools.iter().map(|t| t["name"].as_str().unwrap()).collect();
        assert_eq!(names, TOOL_NAMES);
        assert!(tools.iter().all(|t| t["_meta"]["openai/outputTemplate"] == RENDERER_URI));
    }

    #[test]
    fn every_tool_returns_a2ui_payload() {
        for (name, args) in [
            ("search_trains", json!({ "q": "shinkansen", "sort": "speed" })),
            ("get_country", json!({ "code": "jp" })),
            ("get_train", json!({ "slug": "n700s" })),
            ("list_deals", json!({})),
            ("list_in_development", json!({})),
        ] {
            let r = rpc("tools/call", json!({ "name": name, "arguments": args }));
            let res = &r["result"];
            assert_eq!(res["isError"], false, "{name}: {r}");
            assert_eq!(res["content"][1]["resource"]["mimeType"], A2UI_MEDIA_TYPE);
            let p: A2uiPayload = serde_json::from_value(res["structuredContent"].clone()).unwrap();
            assert!(payload_is_data_only(&p), "{name}");
        }
    }

    #[test]
    fn unknown_references_are_tool_errors() {
        let r = rpc("tools/call", json!({ "name": "get_country", "arguments": { "code": "zz" } }));
        assert_eq!(r["result"]["isError"], true);
        assert!(r["result"]["content"][0]["text"].as_str().unwrap().contains("`zz`"));
        let r = rpc("tools/call", json!({ "name": "get_train", "arguments": { "slug": "nope" } }));
        assert!(r["result"]["content"][0]["text"].as_str().unwrap().contains("`nope`"));
    }

    #[test]
    fn renderer_resource_reads_and_unknown_errors() {
        let r = rpc("resources/read", json!({ "uri": RENDERER_URI }));
        assert_eq!(r["result"]["contents"][0]["mimeType"], RENDERER_MIME_TYPE);
        assert!(r["result"]["contents"][0]["text"].as_str().unwrap().contains("<a2ui-surface"));
        let r = rpc("resources/read", json!({ "uri": "ui://x" }));
        assert_eq!(r["error"]["code"], RESOURCE_NOT_FOUND);
    }

    #[test]
    fn prices_flow_into_train_detail() {
        let ds = crate::refresh::run(crate::refresh::RefreshInput {
            previous: None,
            history: vec![],
            today: None,
            now: now(),
            deal_threshold_pct: None,
        })
        .dataset
        .unwrap();
        let r = handle(
            &json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": { "name": "get_train", "arguments": { "slug": "n700s" } } }),
            Some(&ds),
            now(),
        );
        let text = r["result"]["content"][0]["text"].as_str().unwrap();
        assert!(text.contains("JPY"), "{text}");
    }
}
