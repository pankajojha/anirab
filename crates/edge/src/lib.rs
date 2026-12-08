//! Cloudflare edge core for World Train Atlas.
//!
//! The Worker (`edge/src/worker.ts`) imports this crate compiled for
//! `wasm32-unknown-unknown` as a plain WebAssembly module. There is no
//! wasm-bindgen: the module exports `alloc`, `dealloc`, and `call`, and every
//! call is one JSON document in and one JSON document out.
//!
//! - `{"op":"mcp", "request": <JSON-RPC message or batch>, "prices": <prices.json text|null>, "now": <RFC 3339>}`
//!   returns `{"response": <JSON-RPC response|batch|null>}` (`null` for notifications).
//! - `{"op":"refresh", "previous": <prices.json text|null>, "history": [<HistorySnapshot>],
//!   "today": <HistorySnapshot|null>, "now": <RFC 3339>, "deal_threshold_pct": <number|null>}`
//!   returns `{"dataset": <PriceDataset|null>, "snapshot": <HistorySnapshot|null>, "report": {...}}`.
//!
//! Time always comes from the Worker (`now`), because `Utc::now()` is not
//! available on `wasm32-unknown-unknown` without wasm-bindgen.

pub mod catalog_data;
pub mod mcp;
pub mod refresh;

use chrono::{DateTime, Utc};
use serde::Deserialize;
use serde_json::{json, Value};

#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
enum Call {
    Mcp {
        request: Value,
        #[serde(default)]
        prices: Option<String>,
        now: DateTime<Utc>,
    },
    Refresh(refresh::RefreshInput),
}

/// Handles one JSON call and returns the JSON reply. Never panics on bad input.
pub fn dispatch(input: &str) -> String {
    let call: Call = match serde_json::from_str(input) {
        Ok(c) => c,
        Err(e) => return json!({ "error": format!("invalid call: {e}") }).to_string(),
    };
    let out = match call {
        Call::Mcp { request, prices, now } => {
            let ds = prices.as_deref().and_then(mcp::parse_prices);
            json!({ "response": mcp::handle(&request, ds.as_ref(), now) })
        }
        Call::Refresh(input) => serde_json::to_value(refresh::run(input)).unwrap_or_else(|e| json!({ "error": e.to_string() })),
    };
    out.to_string()
}

// ---------------------------------------------------------------------------
// Wasm ABI
// ---------------------------------------------------------------------------

/// Allocates `len` bytes for the host to write a call into.
#[no_mangle]
pub extern "C" fn alloc(len: usize) -> *mut u8 {
    let mut buf = Vec::<u8>::with_capacity(len.max(1));
    let ptr = buf.as_mut_ptr();
    std::mem::forget(buf);
    ptr
}

/// Frees a buffer from `alloc` (capacity `cap`) or a reply from `call`
/// (`cap` = 4 + reply length).
///
/// # Safety
/// `ptr` and `cap` must come from `alloc` or `call` and be freed once.
#[no_mangle]
pub unsafe extern "C" fn dealloc(ptr: *mut u8, cap: usize) {
    drop(Vec::from_raw_parts(ptr, 0, cap.max(1)));
}

/// Runs the call at `ptr..ptr+len` (UTF-8 JSON). Returns a pointer to a
/// reply laid out as a little-endian `u32` length followed by UTF-8 JSON.
/// The input buffer stays owned by the host.
///
/// # Safety
/// `ptr..ptr+len` must be a readable buffer written by the host.
#[no_mangle]
pub unsafe extern "C" fn call(ptr: *const u8, len: usize) -> *mut u8 {
    let bytes = std::slice::from_raw_parts(ptr, len);
    let reply = match std::str::from_utf8(bytes) {
        Ok(s) => dispatch(s),
        Err(_) => json!({ "error": "call is not UTF-8" }).to_string(),
    };
    let mut out = Vec::with_capacity(reply.len() + 4);
    out.extend_from_slice(&(reply.len() as u32).to_le_bytes());
    out.extend_from_slice(reply.as_bytes());
    let mut out = out.into_boxed_slice();
    let p = out.as_mut_ptr();
    std::mem::forget(out);
    p
}
