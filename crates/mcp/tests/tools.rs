//! Quick JSON-RPC tests of the MCP tools over the in-process HTTP service
//! (Req 14.2–14.6, 14.9, 15.1). Fuller coverage lives in task 11.4.

use std::sync::Arc;

use axum::body::Body;
use axum::http::{Method, Request, StatusCode};
use http_body_util::BodyExt;
use mcp::state::TrainAtlas;
use mcp::{router, HostPolicy};
use serde_json::{json, Value};
use tower::ServiceExt;

async fn rpc(method: &str, params: Value) -> Value {
    let app = router(Arc::new(TrainAtlas::embedded()), &HostPolicy::Any);
    let body = json!({"jsonrpc": "2.0", "id": 7, "method": method, "params": params}).to_string();
    let req = Request::builder()
        .method(Method::POST)
        .uri("/mcp")
        .header("host", "anirab.com")
        .header("content-type", "application/json")
        .header("accept", "application/json, text/event-stream")
        .header("mcp-protocol-version", "2025-06-18")
        .body(Body::from(body))
        .unwrap();
    let resp = app.oneshot(req).await.unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    let bytes = resp.into_body().collect().await.unwrap().to_bytes();
    serde_json::from_slice(&bytes).unwrap_or_else(|e| panic!("not JSON ({e}): {}", String::from_utf8_lossy(&bytes)))
}

async fn call(name: &str, args: Value) -> Value {
    let v = rpc("tools/call", json!({"name": name, "arguments": args})).await;
    assert!(v.get("error").is_none(), "unexpected protocol error: {v}");
    v["result"].clone()
}

fn assert_a2ui(result: &Value) {
    assert_eq!(result["isError"], false, "{result}");
    let content = result["content"].as_array().unwrap();
    assert!(content.iter().any(|c| c["type"] == "text"), "has a text summary");
    let res = content.iter().find(|c| c["type"] == "resource").expect("embedded resource");
    assert_eq!(res["resource"]["mimeType"], "application/a2ui+json");
    let embedded: Value = serde_json::from_str(res["resource"]["text"].as_str().unwrap()).unwrap();
    assert_eq!(embedded, result["structuredContent"]);
    assert!(result["structuredContent"]["root"]["component"].is_string());
}

#[tokio::test]
async fn lists_five_read_only_tools() {
    let v = rpc("tools/list", json!({})).await;
    let tools = v["result"]["tools"].as_array().unwrap();
    let mut names: Vec<&str> = tools.iter().map(|t| t["name"].as_str().unwrap()).collect();
    names.sort();
    let mut expected = mcp::tools::TOOL_NAMES.to_vec();
    expected.sort();
    assert_eq!(names, expected);
    for t in tools {
        assert_eq!(t["annotations"]["readOnlyHint"], true, "{}", t["name"]);
        assert_eq!(t["annotations"]["idempotentHint"], true);
        assert_eq!(t["annotations"]["openWorldHint"], false);
        assert_eq!(t["inputSchema"]["type"], "object");
    }
    let search = tools.iter().find(|t| t["name"] == "search_trains").unwrap();
    assert!(search["inputSchema"]["properties"]["type"].is_object());
}

#[tokio::test]
async fn unknown_slug_is_a_tool_error_naming_it() {
    let r = call("get_train", json!({"slug": "no-such-train"})).await;
    assert_eq!(r["isError"], true);
    assert!(r["content"][0]["text"].as_str().unwrap().contains("`no-such-train`"));
}

#[tokio::test]
async fn unknown_country_is_a_tool_error_naming_it() {
    let r = call("get_country", json!({"code": "XX"})).await;
    assert_eq!(r["isError"], true);
    assert_eq!(r["content"][0]["text"], "Unknown country code `XX`");
}

/// rmcp 3.12 reports argument deserialization failures as a tool execution
/// error (`isError: true`) so the model can correct its call.
#[tokio::test]
async fn invalid_args_are_rejected() {
    let r = call("get_train", json!({"slug": 5})).await;
    assert_eq!(r["isError"], true, "{r}");
    assert!(r["content"][0]["text"].as_str().unwrap().contains("deserialize"));
}

#[tokio::test]
async fn empty_slug_is_invalid_params() {
    let v = rpc("tools/call", json!({"name": "get_train", "arguments": {"slug": " "}})).await;
    assert_eq!(v["error"]["code"], -32602, "{v}");
}

#[tokio::test]
async fn tools_return_a2ui_payloads() {
    let country = call("get_country", json!({"code": "jp"})).await;
    assert_a2ui(&country);
    assert_eq!(country["structuredContent"]["root"]["component"], "CountrySummary");

    let train = call("get_train", json!({"slug": "n700s"})).await;
    assert_a2ui(&train);
    assert_eq!(train["structuredContent"]["root"]["component"], "TrainCard");

    for name in ["list_deals", "list_in_development"] {
        assert_a2ui(&call(name, json!({})).await);
    }
}

#[tokio::test]
async fn search_includes_trains_and_projects() {
    let all = call("search_trains", json!({})).await;
    assert_a2ui(&all);
    let kids = all["structuredContent"]["root"]["children"].as_array().unwrap();
    assert!(kids.iter().any(|n| n["component"] == "TrainCard"));
    assert!(kids.iter().any(|n| n["component"] == "ProjectCard"));
    assert_eq!(kids.last().unwrap()["props"]["variant"], "note");

    let jp = call("search_trains", json!({"country": ["JP"], "sort": "speed"})).await;
    assert_a2ui(&jp);
    let cards: Vec<&Value> = jp["structuredContent"]["root"]["children"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|n| n["component"] == "TrainCard")
        .collect();
    assert!(!cards.is_empty());
}

// --- ui:// renderer resource (Req 14.10) -----------------------------------

const RENDERER_URI: &str = "ui://train-atlas/renderer";
const RENDERER_MIME: &str = "text/html;profile=mcp-app";

#[tokio::test]
async fn resources_list_has_renderer() {
    let v = rpc("resources/list", json!({})).await;
    let resources = v["result"]["resources"].as_array().unwrap();
    let r = resources.iter().find(|r| r["uri"] == RENDERER_URI).expect("renderer listed");
    assert_eq!(r["mimeType"], RENDERER_MIME);
    assert!(r["_meta"]["ui"]["csp"]["connectDomains"].as_array().unwrap().is_empty());
    assert_eq!(r["_meta"]["openai/widgetPrefersBorder"], true);

    let t = rpc("resources/templates/list", json!({})).await;
    assert!(t["result"]["resourceTemplates"].as_array().unwrap().is_empty());
}

#[tokio::test]
async fn resources_read_returns_renderer_html() {
    let v = rpc("resources/read", json!({"uri": RENDERER_URI})).await;
    let c = &v["result"]["contents"][0];
    assert_eq!(c["uri"], RENDERER_URI);
    assert_eq!(c["mimeType"], RENDERER_MIME);
    assert!(c["text"].as_str().unwrap().contains("<a2ui-surface"));
    assert_eq!(c["_meta"]["ui"]["prefersBorder"], true);
    assert!(c["_meta"]["openai/widgetCSP"]["resource_domains"].as_array().unwrap().is_empty());
}

#[tokio::test]
async fn resources_read_unknown_uri_errors() {
    let v = rpc("resources/read", json!({"uri": "ui://train-atlas/nope"})).await;
    let err = &v["error"];
    assert!(err.is_object(), "expected error: {v}");
    assert_eq!(err["code"], -32002);
    assert!(err["message"].as_str().unwrap().contains("ui://train-atlas/nope"));
}

#[tokio::test]
async fn every_tool_references_renderer() {
    let v = rpc("tools/list", json!({})).await;
    for t in v["result"]["tools"].as_array().unwrap() {
        let meta = &t["_meta"];
        assert_eq!(meta["ui"]["resourceUri"], RENDERER_URI, "{}", t["name"]);
        assert_eq!(meta["openai/outputTemplate"], RENDERER_URI, "{}", t["name"]);
        assert_eq!(meta["openai/widgetAccessible"], true);
        assert!(meta["openai/toolInvocation/invoking"].is_string());
        assert!(meta["openai/toolInvocation/invoked"].is_string());
    }
}

#[tokio::test]
async fn initialize_declares_ui_extension() {
    let v = rpc(
        "initialize",
        json!({"protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": {"name": "t", "version": "0"}}),
    )
    .await;
    let caps = &v["result"]["capabilities"];
    assert!(caps["resources"].is_object());
    assert_eq!(caps["extensions"]["io.modelcontextprotocol/ui"]["mimeTypes"][0], RENDERER_MIME);
}
