//! In-process tests of the stateless Streamable HTTP service (Req 14.1, 14.8).

use std::sync::Arc;

use async_trait::async_trait;
use atlas_core::schema::PriceDataset;
use axum::body::Body;
use axum::http::{Method, Request, StatusCode};
use http_body_util::BodyExt;
use mcp::state::{parse_price_dataset, FilePriceSource, PriceSource, TrainAtlas};
use mcp::{router, HostPolicy};
use serde_json::{json, Value};
use tower::ServiceExt;

fn initialize_body() -> String {
    json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": "initialize",
        "params": {
            "protocolVersion": "2025-06-18",
            "capabilities": {},
            "clientInfo": {"name": "test", "version": "0.0.1"}
        }
    })
    .to_string()
}

fn post(uri: &str, host: &str, body: String) -> Request<Body> {
    Request::builder()
        .method(Method::POST)
        .uri(uri)
        .header("host", host)
        .header("content-type", "application/json")
        .header("accept", "application/json, text/event-stream")
        .body(Body::from(body))
        .unwrap()
}

async fn json_body(resp: axum::response::Response) -> Value {
    let bytes = resp.into_body().collect().await.unwrap().to_bytes();
    serde_json::from_slice(&bytes).unwrap_or_else(|e| panic!("not JSON ({e}): {}", String::from_utf8_lossy(&bytes)))
}

#[tokio::test]
async fn initialize_succeeds_statelessly() {
    let app = router(Arc::new(TrainAtlas::embedded()), &HostPolicy::Any);
    for path in ["/mcp", "/mcp/"] {
        let resp = app.clone().oneshot(post(path, "anirab.com", initialize_body())).await.unwrap();
        assert_eq!(resp.status(), StatusCode::OK, "path {path}");
        assert!(resp.headers().get("mcp-session-id").is_none(), "stateless: no session id");
        let ct = resp.headers()["content-type"].to_str().unwrap().to_owned();
        assert!(ct.starts_with("application/json"), "content-type {ct}");
        let body = json_body(resp).await;
        assert_eq!(body["id"], 1);
        assert_eq!(body["result"]["serverInfo"]["name"], mcp::tools::SERVER_NAME);
        assert!(body["result"]["capabilities"]["tools"].is_object());
    }
}

#[tokio::test]
async fn loopback_policy_rejects_foreign_host() {
    let app = router(Arc::new(TrainAtlas::embedded()), &HostPolicy::Loopback);
    let ok = app.clone().oneshot(post("/mcp", "localhost:8787", initialize_body())).await.unwrap();
    assert_eq!(ok.status(), StatusCode::OK);
    let rejected = app.oneshot(post("/mcp", "evil.example", initialize_body())).await.unwrap();
    assert!(rejected.status().is_client_error(), "status {}", rejected.status());
}

#[tokio::test]
async fn other_paths_are_not_found() {
    let app = router(Arc::new(TrainAtlas::embedded()), &HostPolicy::Any);
    let resp = app.oneshot(post("/other", "anirab.com", initialize_body())).await.unwrap();
    assert_eq!(resp.status(), StatusCode::NOT_FOUND);
}

struct FakeSource(Option<PriceDataset>);

#[async_trait]
impl PriceSource for FakeSource {
    async fn fetch(&self) -> anyhow::Result<PriceDataset> {
        self.0.clone().ok_or_else(|| anyhow::anyhow!("unavailable"))
    }
    fn describe(&self) -> String {
        "fake".into()
    }
}

fn sample_dataset() -> PriceDataset {
    parse_price_dataset(
        br#"{"schema_version":1,"generated_at":"2025-01-01T00:00:00Z","deal_threshold_pct":15.0,"records":[]}"#,
    )
    .unwrap()
}

#[tokio::test]
async fn price_load_failure_keeps_no_prices() {
    let state = TrainAtlas::embedded();
    assert!(!state.load_prices(&FakeSource(None)).await);
    assert!(state.prices().is_none());
    assert!(!state.load_prices(&FilePriceSource::new("/nonexistent/prices.json")).await);
    assert!(state.prices().is_none());
    assert!(!state.catalog().trains().is_empty(), "catalog still served");
}

#[tokio::test]
async fn price_load_success_stores_dataset() {
    let state = TrainAtlas::embedded();
    assert!(state.load_prices(&FakeSource(Some(sample_dataset()))).await);
    assert_eq!(state.prices().as_ref().as_ref(), Some(&sample_dataset()));
}

#[test]
fn rejects_unknown_schema_version() {
    let err = parse_price_dataset(
        br#"{"schema_version":2,"generated_at":"2025-01-01T00:00:00Z","deal_threshold_pct":15.0,"records":[]}"#,
    )
    .unwrap_err();
    assert!(err.to_string().contains("schema_version"));
}
