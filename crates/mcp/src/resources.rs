//! The `ui://train-atlas/renderer` resource (`text/html;profile=mcp-app`)
//! serving the A2UI renderer bundle (Req 14.10).
//!
//! Two host families read this metadata, so both are emitted:
//!
//! - **MCP Apps** (SEP-1865, extension `io.modelcontextprotocol/ui`): tools
//!   carry `_meta.ui.resourceUri` (and `_meta.ui.visibility`); the resource
//!   carries `_meta.ui.csp` and `_meta.ui.prefersBorder`. The deprecated flat
//!   `ui/resourceUri` tool key is kept for older hosts.
//! - **OpenAI Apps SDK** (ChatGPT): tools carry `openai/outputTemplate`,
//!   `openai/widgetAccessible`, and `openai/toolInvocation/*` status strings;
//!   the resource carries `openai/widgetCSP`, `openai/widgetPrefersBorder`,
//!   and `openai/widgetDescription`.
//!
//! The renderer makes no network requests (payloads arrive from the host,
//! actions go back through `tools/call`, links open through the host), so
//! every CSP domain list is empty.

use rmcp::model::{ExtensionCapabilities, MetaObject, ReadResourceResult, Resource, ResourceContents};
use serde_json::{json, Map, Value};

/// URI of the renderer resource referenced by every renderable tool.
pub const RENDERER_URI: &str = "ui://train-atlas/renderer";
/// MCP Apps HTML resource media type.
pub const RENDERER_MIME_TYPE: &str = "text/html;profile=mcp-app";
/// Programmatic resource name.
pub const RENDERER_NAME: &str = "train-atlas-renderer";
/// MCP Apps extension identifier (SEP-1724 extension capabilities).
pub const UI_EXTENSION_ID: &str = "io.modelcontextprotocol/ui";

/// The renderer bundle, built by `a2ui-renderer` (`npm run build`). `build.rs`
/// fails the build with a clear message when it is missing.
pub const RENDERER_HTML: &str = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../a2ui-renderer/dist/index.html"));

const WIDGET_DESCRIPTION: &str = "Interactive cards for World Train Atlas results: trains with type, top \
speed, indicative lowest price, deal and availability badges, operator links, countries, routes, and \
trains in development. Prices are indicative; the final fare is set on the operator website.";

fn object(v: Value) -> MetaObject {
    match v {
        Value::Object(m) => MetaObject(m),
        _ => unreachable!("meta literals are objects"),
    }
}

/// Tool `_meta` linking a renderable tool to the renderer, with the status
/// strings ChatGPT shows while the tool runs (`invoking`) and after (`invoked`).
pub fn tool_meta(invoking: &str, invoked: &str) -> MetaObject {
    object(json!({
        "ui": {
            "resourceUri": RENDERER_URI,
            // The model sees the tool, and the renderer may call it from a card action (Req 15.4).
            "visibility": ["model", "app"],
        },
        "ui/resourceUri": RENDERER_URI,
        "openai/outputTemplate": RENDERER_URI,
        "openai/widgetAccessible": true,
        "openai/toolInvocation/invoking": invoking,
        "openai/toolInvocation/invoked": invoked,
    }))
}

/// Resource `_meta`: sandbox CSP (no network origins), border preference,
/// and the widget description for ChatGPT.
pub fn renderer_resource_meta() -> MetaObject {
    object(json!({
        "ui": {
            "csp": { "connectDomains": [], "resourceDomains": [] },
            "prefersBorder": true,
        },
        "openai/widgetCSP": { "connect_domains": [], "resource_domains": [] },
        "openai/widgetPrefersBorder": true,
        "openai/widgetDescription": WIDGET_DESCRIPTION,
    }))
}

/// The `resources/list` entry for the renderer.
pub fn renderer_resource() -> Resource {
    Resource::new(RENDERER_URI, RENDERER_NAME)
        .with_title("World Train Atlas cards")
        .with_description("A2UI renderer that draws World Train Atlas tool results as native cards.")
        .with_mime_type(RENDERER_MIME_TYPE)
        .with_size(RENDERER_HTML.len() as u64)
        .with_meta(renderer_resource_meta())
}

/// Every resource this server lists.
pub fn list() -> Vec<Resource> {
    vec![renderer_resource()]
}

/// The `resources/read` result for `uri`, or `None` for an unknown URI.
pub fn read(uri: &str) -> Option<ReadResourceResult> {
    (uri == RENDERER_URI).then(|| {
        let contents = ResourceContents::text(RENDERER_HTML, RENDERER_URI)
            .with_mime_type(RENDERER_MIME_TYPE)
            .with_meta(renderer_resource_meta());
        ReadResourceResult::new(vec![contents])
    })
}

/// Server `capabilities.extensions` declaring MCP Apps UI support.
pub fn ui_extension_capability() -> ExtensionCapabilities {
    let mut settings = Map::new();
    settings.insert("mimeTypes".into(), json!([RENDERER_MIME_TYPE]));
    let mut ext = ExtensionCapabilities::new();
    ext.insert(UI_EXTENSION_ID.to_owned(), settings);
    ext
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bundle_is_the_a2ui_renderer() {
        assert!(RENDERER_HTML.contains("<a2ui-surface"));
    }

    #[test]
    fn read_known_and_unknown() {
        let r = serde_json::to_value(read(RENDERER_URI).unwrap()).unwrap();
        assert_eq!(r["contents"][0]["uri"], RENDERER_URI);
        assert_eq!(r["contents"][0]["mimeType"], RENDERER_MIME_TYPE);
        assert_eq!(r["contents"][0]["_meta"]["ui"]["prefersBorder"], true);
        assert!(read("ui://train-atlas/other").is_none());
    }

    #[test]
    fn tool_meta_has_both_families() {
        let m = serde_json::to_value(tool_meta("a", "b")).unwrap();
        assert_eq!(m["ui"]["resourceUri"], RENDERER_URI);
        assert_eq!(m["openai/outputTemplate"], RENDERER_URI);
        assert_eq!(m["openai/toolInvocation/invoking"], "a");
        assert_eq!(m["openai/toolInvocation/invoked"], "b");
    }
}
