//! MCP integration tests through rmcp's own client (task 11.4).
//!
//! Each test serves the real [`mcp::router`] with axum on a Unix socket and
//! connects rmcp's Streamable HTTP client to it, so the full protocol path is
//! exercised: initialize handshake, `tools/list`, `tools/call`,
//! `resources/list`, and `resources/read` (Req 14.1–14.6, 14.8–14.10, 15.1,
//! 15.2). Price scenarios inject a dataset with [`TrainAtlas::set_prices`].
#![cfg(unix)]

use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

use atlas_core::a2ui::{payload_is_data_only, walk, A2UI_MEDIA_TYPE};
use atlas_core::format::{INDICATIVE_PRICE_NOTE, PRICE_NOT_AVAILABLE};
use atlas_core::schema::{
    A2uiComponent, A2uiPayload, AvailabilityStatus, DealReason, PriceDataset, PriceRecord, PublishedPrice,
};
use atlas_core::PRICE_DATASET_SCHEMA_VERSION;
use chrono::{Duration, Utc};
use mcp::resources::{RENDERER_MIME_TYPE, RENDERER_URI, UI_EXTENSION_ID};
use mcp::state::TrainAtlas;
use mcp::tools::{SERVER_NAME, TOOL_NAMES};
use mcp::{router, HostPolicy, MCP_PATH};
use rmcp::model::{CallToolRequestParams, CallToolResult, ReadResourceRequestParams};
use rmcp::service::RunningService;
use rmcp::transport::StreamableHttpClientTransport;
use rmcp::{RoleClient, ServiceExt};
use serde_json::{json, Value};
use tokio::net::UnixListener;
use tokio::task::JoinHandle;

// ---------------------------------------------------------------------------
// Harness
// ---------------------------------------------------------------------------

struct Harness {
    client: RunningService<RoleClient, ()>,
    state: Arc<TrainAtlas>,
    server: JoinHandle<()>,
    socket: PathBuf,
}

impl Drop for Harness {
    fn drop(&mut self) {
        self.server.abort();
        let _ = std::fs::remove_file(&self.socket);
    }
}

fn socket_path() -> PathBuf {
    static N: AtomicUsize = AtomicUsize::new(0);
    let n = N.fetch_add(1, Ordering::Relaxed);
    std::env::temp_dir().join(format!("atlas-mcp-{}-{n}.sock", std::process::id()))
}

/// Serves `router()` (loopback host policy, as in local mode) and connects
/// rmcp's client, which performs the initialize handshake.
async fn connect(state: TrainAtlas) -> Harness {
    let state = Arc::new(state);
    let socket = socket_path();
    let _ = std::fs::remove_file(&socket);
    let listener = UnixListener::bind(&socket).expect("bind unix socket");
    let app = router(state.clone(), &HostPolicy::Loopback);
    let server = tokio::spawn(async move {
        axum::serve(listener, app).await.expect("serve");
    });
    let uri = format!("http://localhost{MCP_PATH}");
    let transport = StreamableHttpClientTransport::from_unix_socket(socket.to_str().unwrap(), uri);
    let client = ().serve(transport).await.expect("initialize handshake");
    Harness { client, state, server, socket }
}

async fn call(h: &Harness, name: &'static str, args: Value) -> CallToolResult {
    let mut params = CallToolRequestParams::new(name);
    if let Value::Object(map) = args {
        params = params.with_arguments(map);
    }
    h.client.call_tool(params).await.unwrap_or_else(|e| panic!("{name}: {e}"))
}

/// Checks a successful renderable result (Req 15.1, 15.2) and returns its
/// payload: an embedded `application/a2ui+json` resource that parses as an
/// `A2uiPayload`, holds only data, uses only catalog components, and equals
/// `structuredContent`.
fn a2ui_payload(result: &CallToolResult) -> A2uiPayload {
    let v = serde_json::to_value(result).unwrap();
    assert_eq!(v["isError"], false, "{v}");
    let content = v["content"].as_array().unwrap();
    assert!(content.iter().any(|c| c["type"] == "text"), "text summary present");
    let res = content.iter().find(|c| c["type"] == "resource").expect("embedded resource");
    assert_eq!(res["resource"]["mimeType"], A2UI_MEDIA_TYPE);
    assert_eq!(A2UI_MEDIA_TYPE, "application/a2ui+json");
    let text = res["resource"]["text"].as_str().expect("resource text");
    let embedded: Value = serde_json::from_str(text).unwrap();
    let payload: A2uiPayload = serde_json::from_value(embedded.clone()).expect("A2uiPayload");
    assert!(payload_is_data_only(&payload), "payload carries data only");
    assert!(walk(&payload).iter().all(|n| A2uiComponent::ALL.contains(&n.component)));
    assert_eq!(Some(&embedded), result.structured_content.as_ref(), "structuredContent equals payload");
    assert_eq!(serde_json::to_value(&payload).unwrap(), embedded, "payload round-trips");
    payload
}

fn error_text(result: &CallToolResult) -> String {
    let v = serde_json::to_value(result).unwrap();
    assert_eq!(v["isError"], true, "{v}");
    v["content"][0]["text"].as_str().unwrap().to_owned()
}

fn cells(p: &A2uiPayload, c: A2uiComponent) -> Vec<&Value> {
    walk(p).into_iter().filter(|n| n.component == c).map(|n| &n.props).collect()
}

fn published(route: &str, class: &str, min: f64, savings: Option<f64>, age: Duration) -> PublishedPrice {
    PublishedPrice {
        record: PriceRecord {
            route_id: route.into(),
            service_class_id: class.into(),
            currency: "JPY".into(),
            min,
            max: None,
            availability: AvailabilityStatus::Available,
            promotion: savings.is_none(),
            provider_id: "curated".into(),
            retrieved_at: Utc::now() - age,
        },
        is_deal: true,
        deal_reason: Some(if savings.is_some() { DealReason::PriceDrop } else { DealReason::Promotion }),
        savings_pct: savings,
        median_min_30d: savings.map(|s| min / (1.0 - s / 100.0)),
    }
}

/// Small dataset: three fresh Deals (30%, 20%, promotion) and one stale
/// Deal (40%, three days old) that the deals list must omit.
fn seeded_prices() -> PriceDataset {
    let fresh = Duration::hours(1);
    PriceDataset {
        schema_version: PRICE_DATASET_SCHEMA_VERSION,
        generated_at: Utc::now(),
        deal_threshold_pct: 15.0,
        records: vec![
            published("n700s-tokaido", "green", 16000.0, Some(20.0), fresh),
            published("e5-hayabusa-tohoku", "ordinary", 15000.0, None, fresh),
            published("n700s-tokaido", "ordinary", 10000.0, Some(30.0), fresh),
            published("e5-hayabusa-tohoku", "green", 20000.0, Some(40.0), Duration::hours(72)),
        ],
    }
}

// ---------------------------------------------------------------------------
// Handshake, tools, resources
// ---------------------------------------------------------------------------

#[tokio::test]
async fn initialize_reports_server_info_and_ui_extension() {
    let h = connect(TrainAtlas::embedded()).await;
    let info = serde_json::to_value(h.client.peer_info().expect("server info").as_ref()).unwrap();
    assert_eq!(info["serverInfo"]["name"], SERVER_NAME);
    assert!(info["capabilities"]["tools"].is_object(), "{info}");
    assert!(info["capabilities"]["resources"].is_object());
    assert_eq!(info["capabilities"]["extensions"][UI_EXTENSION_ID]["mimeTypes"], json!([RENDERER_MIME_TYPE]));
}

#[tokio::test]
async fn list_tools_returns_the_five_tools_with_renderer() {
    let h = connect(TrainAtlas::embedded()).await;
    let tools = h.client.list_all_tools().await.unwrap();
    let mut names: Vec<String> = tools.iter().map(|t| t.name.to_string()).collect();
    names.sort();
    let mut expected: Vec<String> = TOOL_NAMES.iter().map(|s| s.to_string()).collect();
    expected.sort();
    assert_eq!(names, expected);
    for t in &tools {
        let v = serde_json::to_value(t).unwrap();
        assert_eq!(v["_meta"]["ui"]["resourceUri"], RENDERER_URI, "{}", t.name);
    }
}

#[tokio::test]
async fn renderer_resource_is_listed_and_readable() {
    let h = connect(TrainAtlas::embedded()).await;
    let resources = h.client.list_all_resources().await.unwrap();
    let listed = resources.iter().find(|r| r.uri == RENDERER_URI).expect("renderer listed");
    assert_eq!(listed.mime_type.as_deref(), Some(RENDERER_MIME_TYPE));
    assert_eq!(RENDERER_MIME_TYPE, "text/html;profile=mcp-app");

    let read = h.client.read_resource(ReadResourceRequestParams::new(RENDERER_URI)).await.unwrap();
    let v = serde_json::to_value(&read).unwrap();
    assert_eq!(v["contents"][0]["uri"], RENDERER_URI);
    assert_eq!(v["contents"][0]["mimeType"], RENDERER_MIME_TYPE);
    assert!(v["contents"][0]["text"].as_str().unwrap().contains("<a2ui-surface"));

    let unknown = h.client.read_resource(ReadResourceRequestParams::new("ui://train-atlas/nope")).await;
    assert!(unknown.unwrap_err().to_string().contains("ui://train-atlas/nope"));
}

// ---------------------------------------------------------------------------
// Each tool returns an A2UI payload
// ---------------------------------------------------------------------------

#[tokio::test]
async fn search_trains_with_query_and_filters() {
    let h = connect(TrainAtlas::embedded()).await;
    let args = json!({"q": "n700", "country": ["jp"], "type": ["high_speed"], "min_speed_kmh": 250, "sort": "speed"});
    let p = a2ui_payload(&call(&h, "search_trains", args).await);
    let cards = cells(&p, A2uiComponent::TrainCard);
    assert!(cards.iter().any(|c| c["slug"] == "n700s"), "n700s found");
    for c in &cards {
        assert!(c["countries"].as_array().unwrap().contains(&json!("JP")));
        assert_eq!(c["type"], "high_speed");
        assert!(c["top_speed_kmh"].as_u64().unwrap() >= 250);
    }

    let none = a2ui_payload(&call(&h, "search_trains", json!({"q": "zzzz-no-such-train"})).await);
    assert!(cells(&none, A2uiComponent::TrainCard).is_empty());
}

#[tokio::test]
async fn get_country_returns_country_summary() {
    let h = connect(TrainAtlas::embedded()).await;
    let p = a2ui_payload(&call(&h, "get_country", json!({"code": "JP"})).await);
    assert_eq!(p.root.component, A2uiComponent::CountrySummary);
    assert!(cells(&p, A2uiComponent::TrainCard).iter().any(|c| c["slug"] == "n700s"));
}

#[tokio::test]
async fn get_train_returns_detail_with_operator_link() {
    let h = connect(TrainAtlas::embedded()).await;
    let p = a2ui_payload(&call(&h, "get_train", json!({"slug": "n700s"})).await);
    assert_eq!(p.root.component, A2uiComponent::TrainCard);
    assert_eq!(p.root.props["slug"], "n700s");
    assert!(p.root.props["operator_link"]["url"].as_str().unwrap().starts_with("https://"));
    assert_eq!(p.root.props["price_note"], INDICATIVE_PRICE_NOTE);
    assert!(!cells(&p, A2uiComponent::RouteList).is_empty());
}

#[tokio::test]
async fn list_tools_without_arguments_return_payloads() {
    let h = connect(TrainAtlas::embedded()).await;
    a2ui_payload(&call(&h, "list_deals", json!({})).await);
    let dev = a2ui_payload(&call(&h, "list_in_development", json!({})).await);
    assert!(!cells(&dev, A2uiComponent::ProjectCard).is_empty());
}

// ---------------------------------------------------------------------------
// Prices: fallback and seeded dataset (Req 14.4, 14.5, 14.8)
// ---------------------------------------------------------------------------

#[tokio::test]
async fn without_prices_tools_fall_back_to_catalog() {
    let h = connect(TrainAtlas::embedded()).await;
    assert!(h.state.prices().is_none());

    let train = a2ui_payload(&call(&h, "get_train", json!({"slug": "n700s"})).await);
    let prices = cells(&train, A2uiComponent::PriceCell);
    assert!(!prices.is_empty());
    for c in &prices {
        assert_eq!(c["text"], PRICE_NOT_AVAILABLE);
        assert_eq!(c["availability"], "unknown");
    }
    assert_eq!(train.root.props["availability"], json!(["unknown"]));

    let deals = a2ui_payload(&call(&h, "list_deals", json!({})).await);
    assert!(cells(&deals, A2uiComponent::PriceCell).is_empty(), "no deals without prices");
}

#[tokio::test]
async fn with_prices_deals_are_ordered_and_train_shows_prices() {
    let h = connect(TrainAtlas::embedded()).await;
    h.state.set_prices(Some(seeded_prices()));

    let deals = a2ui_payload(&call(&h, "list_deals", json!({})).await);
    let rows = cells(&deals, A2uiComponent::PriceCell);
    let keys: Vec<(String, String)> = rows
        .iter()
        .map(|r| (r["route_id"].as_str().unwrap().to_owned(), r["service_class_id"].as_str().unwrap().to_owned()))
        .collect();
    assert_eq!(
        keys,
        [
            ("n700s-tokaido".to_owned(), "ordinary".to_owned()),
            ("n700s-tokaido".to_owned(), "green".to_owned()),
            ("e5-hayabusa-tohoku".to_owned(), "ordinary".to_owned()),
        ],
        "highest savings first, promotion last, stale omitted"
    );
    assert_eq!(rows[0]["savings_pct"], 30.0);
    assert_eq!(rows[0]["slug"], "n700s");
    assert_eq!(cells(&deals, A2uiComponent::DealBadge).len(), 3);

    let train = a2ui_payload(&call(&h, "get_train", json!({"slug": "n700s"})).await);
    let prices = cells(&train, A2uiComponent::PriceCell);
    let ordinary = prices.iter().find(|c| c["service_class_id"] == "ordinary").unwrap();
    assert_eq!(ordinary["text"], "JPY 10000.00");
    assert_eq!(ordinary["availability"], "available");
    assert_eq!(ordinary["is_deal"], true);
    assert_eq!(train.root.props["has_deal"], true);
}

// ---------------------------------------------------------------------------
// Unknown references (Req 14.9)
// ---------------------------------------------------------------------------

#[tokio::test]
async fn unknown_references_are_tool_errors_naming_them() {
    let h = connect(TrainAtlas::embedded()).await;
    assert_eq!(error_text(&call(&h, "get_country", json!({"code": "XX"})).await), "Unknown country code `XX`");
    assert!(error_text(&call(&h, "get_train", json!({"slug": "no-such-train"})).await).contains("`no-such-train`"));
    assert!(error_text(&call(&h, "search_trains", json!({"country": ["ZZ"]})).await).contains("`ZZ`"));
}
