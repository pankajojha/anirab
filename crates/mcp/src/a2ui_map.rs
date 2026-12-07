//! Maps Core_Crate `A2uiPayload`s into MCP tool results (Req 15.1).
//!
//! Every successful renderable tool result carries the payload three ways,
//! matching `a2ui-renderer/src/extract.ts`:
//!
//! 1. an embedded `resource` content item with mimeType
//!    `application/a2ui+json` and the payload JSON as `text`;
//! 2. `structuredContent` = the payload (ChatGPT's `window.openai.toolOutput`
//!    carries only `structuredContent`);
//! 3. a short plain-text summary for models and hosts without UI.

use atlas_core::a2ui::{A2uiComponent, A2uiNode, A2uiPayload, A2UI_MEDIA_TYPE};
use rmcp::model::{CallToolResult, ContentBlock, ResourceContents};
use serde_json::{json, Value};

/// URI of the embedded A2UI resource in every tool result.
pub const A2UI_RESULT_URI: &str = "a2ui://train-atlas/result";

/// A successful tool result carrying `payload` and a plain-text `summary`.
pub fn a2ui_result(payload: &A2uiPayload, summary: impl Into<String>) -> CallToolResult {
    let value = serde_json::to_value(payload).expect("A2uiPayload serializes");
    let resource = ResourceContents::text(value.to_string(), A2UI_RESULT_URI).with_mime_type(A2UI_MEDIA_TYPE);
    let mut result =
        CallToolResult::success(vec![ContentBlock::text(summary), ContentBlock::resource(resource)]);
    result.structured_content = Some(value);
    result
}

/// A tool execution error (`isError: true`) whose text names the problem,
/// for example an unknown country code or train slug (Req 14.9).
pub fn tool_error(message: impl Into<String>) -> CallToolResult {
    CallToolResult::error(vec![ContentBlock::text(message)])
}

/// Adds `extra` nodes to a list payload (a `Text` heading root) before its
/// trailing indicative-price note, if it has one, and replaces the heading
/// text. Used to show Development_Projects alongside Trains in search results.
pub fn extend_list(mut payload: A2uiPayload, extra: Vec<A2uiNode>, heading: String) -> A2uiPayload {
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

#[cfg(test)]
mod tests {
    use super::*;

    fn text(variant: &str, t: &str) -> A2uiNode {
        A2uiNode { component: A2uiComponent::Text, props: json!({"variant": variant, "text": t}), children: vec![] }
    }

    #[test]
    fn result_has_resource_structured_content_and_summary() {
        let payload = A2uiPayload { root: text("heading", "x") };
        let r = a2ui_result(&payload, "summary");
        assert_eq!(r.is_error, Some(false));
        let v = serde_json::to_value(&r).unwrap();
        assert_eq!(v["content"][0]["type"], "text");
        assert_eq!(v["content"][1]["type"], "resource");
        assert_eq!(v["content"][1]["resource"]["mimeType"], A2UI_MEDIA_TYPE);
        assert_eq!(v["content"][1]["resource"]["uri"], A2UI_RESULT_URI);
        let embedded: Value = serde_json::from_str(v["content"][1]["resource"]["text"].as_str().unwrap()).unwrap();
        assert_eq!(embedded, v["structuredContent"]);
        assert_eq!(v["structuredContent"]["root"]["component"], "Text");
    }

    #[test]
    fn extend_list_inserts_before_note() {
        let mut root = text("heading", "old");
        root.children = vec![text("body", "a"), text("note", "n")];
        let out = extend_list(A2uiPayload { root }, vec![text("body", "b")], "new".into());
        let texts: Vec<_> = out.root.children.iter().map(|n| n.props["text"].as_str().unwrap()).collect();
        assert_eq!(texts, ["a", "b", "n"]);
        assert_eq!(out.root.props["text"], "new");
    }
}
