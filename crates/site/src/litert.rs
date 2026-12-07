//! Optional LiteRT.js on-device re-ranking for `/trains` (task 8.13, Req 8.1).
//!
//! The Core_Crate's deterministic `search` always decides which entries
//! match. This module only supplies a [`SearchRanker`] that may reorder those
//! matches by semantic similarity computed in the browser with LiteRT.js.
//!
//! Gates, all required:
//! 1. Build time: the `litert` cargo feature. Without it the WASM client
//!    contains no LiteRT URLs or bridge code, and `make build-site` copies
//!    no LiteRT files into `dist/`.
//! 2. Page opt-in: `?ranker=litert` in the URL, or `data-ranker="litert"` on
//!    the TrainExplorer mount (the prerender emits it when built with
//!    `--features ssr,litert`).
//! 3. A non-empty query: the runtime (~11 MB WASM) and model are fetched on
//!    the first ranking request, never on page load and never on the home page.
//!
//! Ranking is asynchronous while `SearchRanker::rerank` is synchronous, so
//! [`CachedRanker`] returns `None` (deterministic order) until the backend
//! answers, caches the answer per query and match list, and calls
//! `on_update` so the island re-renders with the new order. Failures,
//! timeouts, and answers that are not a permutation of the matches all keep
//! the deterministic order.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use atlas_core::search::{normalize_text, SearchEntry};

use crate::pages::trains::SearchRanker;

/// True when the WASM client was built with the `litert` feature.
pub const LITERT_COMPILED: bool = cfg!(feature = "litert");
/// URL query parameter and island attribute value that opt in.
pub const RANKER_PARAM: &str = "ranker";
pub const RANKER_LITERT: &str = "litert";
/// Island mount attributes read by [`LiteRtConfig::from_attrs`].
pub const RANKER_ATTR: &str = "data-ranker";
pub const RANKER_MODEL_ATTR: &str = "data-ranker-model";
pub const RANKER_VOCAB_ATTR: &str = "data-ranker-vocab";
pub const RANKER_WASM_ATTR: &str = "data-ranker-wasm";
/// Per-query ranking timeout passed to the JS module.
pub const RANK_TIMEOUT_MS: u32 = 3_000;
/// Consecutive failures after which the ranker stops asking (for example,
/// the runtime or model failed to load).
pub const MAX_CONSECUTIVE_FAILURES: u32 = 2;
/// Cached rankings kept before the cache is cleared.
pub const MAX_CACHED_QUERIES: usize = 128;

/// Asset locations (served from this origin, CSP `connect-src 'self'`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LiteRtConfig {
    pub script_url: String,
    pub wasm_base: String,
    pub model_url: String,
    pub vocab_url: String,
}

impl Default for LiteRtConfig {
    fn default() -> Self {
        Self {
            script_url: "/assets/litert/ranker.js".to_owned(),
            wasm_base: "/assets/litert/wasm/".to_owned(),
            model_url: "/assets/litert/model/model.tflite".to_owned(),
            vocab_url: "/assets/litert/model/vocab.txt".to_owned(),
        }
    }
}

/// Same-origin absolute path: starts with one `/`, no scheme or `//`.
fn same_origin_path(v: &str) -> bool {
    v.starts_with('/') && !v.starts_with("//") && !v.contains('\\')
}

impl LiteRtConfig {
    /// Defaults, with model/vocab/wasm paths overridable by island
    /// attributes. Only same-origin paths are accepted.
    pub fn from_attrs(get: impl Fn(&str) -> Option<String>) -> Self {
        let mut c = Self::default();
        let set = |attr: &str, field: &mut String| {
            if let Some(v) = get(attr).filter(|v| same_origin_path(v)) {
                *field = v;
            }
        };
        set(RANKER_MODEL_ATTR, &mut c.model_url);
        set(RANKER_VOCAB_ATTR, &mut c.vocab_url);
        set(RANKER_WASM_ATTR, &mut c.wasm_base);
        c
    }

    /// JSON for `TrainAtlasLiteRt.configure`.
    pub fn to_js_json(&self) -> String {
        serde_json::json!({
            "wasmBase": self.wasm_base,
            "modelUrl": self.model_url,
            "vocabUrl": self.vocab_url,
        })
        .to_string()
    }
}

/// True if `?ranker=litert` is in `search` or the island attribute opts in.
pub fn ranker_requested(search: &str, attr: Option<&str>) -> bool {
    let from_url = search
        .trim_start_matches('?')
        .split('&')
        .filter_map(|kv| kv.split_once('='))
        .any(|(k, v)| k == RANKER_PARAM && v.eq_ignore_ascii_case(RANKER_LITERT));
    from_url || attr.is_some_and(|a| a.eq_ignore_ascii_case(RANKER_LITERT))
}

/// Whether the LiteRT ranker should be installed for this page.
pub fn litert_enabled(compiled: bool, search: &str, attr: Option<&str>) -> bool {
    compiled && ranker_requested(search, attr)
}

/// Appends `ranker=litert` to a URL built by `url_for_state` so the opt-in
/// survives `history.replaceState`.
pub fn keep_ranker_param(url: &str, active: bool) -> String {
    // `LITERT_COMPILED` lets the optimizer drop this path (and the string
    // "litert") from builds without the feature.
    if !active || !LITERT_COMPILED {
        return url.to_owned();
    }
    let sep = if url.contains('?') { '&' } else { '?' };
    format!("{url}{sep}{RANKER_PARAM}={RANKER_LITERT}")
}

/// Text embedded for a candidate: name, operator, countries, stations.
pub fn candidate_text(e: &SearchEntry) -> String {
    let mut parts = vec![e.name.clone(), e.operator.clone()];
    parts.extend(e.country_names.iter().cloned());
    parts.extend(e.station_names.iter().cloned());
    parts.retain(|p| !p.is_empty());
    parts.join(". ")
}

/// Reorders `matches` by `order` (indices into `matches`, best first).
/// Returns `None` unless `order` is a permutation of `0..matches.len()`.
pub fn apply_order(matches: &[SearchEntry], order: &[usize]) -> Option<Vec<SearchEntry>> {
    if order.len() != matches.len() {
        return None;
    }
    let mut seen = vec![false; matches.len()];
    for &i in order {
        if i >= matches.len() || std::mem::replace(&mut seen[i], true) {
            return None;
        }
    }
    Some(order.iter().map(|&i| matches[i].clone()).collect())
}

/// Callback receiving a backend answer: an order or an error.
pub type RankDone = Box<dyn FnOnce(Result<Vec<usize>, String>)>;

/// Asynchronous ranking backend (LiteRT.js in the browser; fakes in tests).
/// `done` may be called later, immediately, or never (treated as pending).
pub trait RankBackend {
    fn request(&self, query: String, texts: Vec<String>, done: RankDone);
}

#[derive(Debug, Clone, PartialEq)]
enum Slot {
    Pending,
    Ready(Vec<usize>),
    Failed,
}

#[derive(Default)]
struct CacheState {
    slots: HashMap<String, Slot>,
    consecutive_failures: u32,
}

impl CacheState {
    fn disabled(&self) -> bool {
        self.consecutive_failures >= MAX_CONSECUTIVE_FAILURES
    }
}

/// Synchronous [`SearchRanker`] over an asynchronous [`RankBackend`].
pub struct CachedRanker<B: RankBackend> {
    backend: B,
    state: Rc<RefCell<CacheState>>,
    on_update: Rc<dyn Fn()>,
}

impl<B: RankBackend> CachedRanker<B> {
    pub fn new(backend: B, on_update: impl Fn() + 'static) -> Self {
        Self { backend, state: Rc::default(), on_update: Rc::new(on_update) }
    }

    /// True once the backend has failed [`MAX_CONSECUTIVE_FAILURES`] times
    /// in a row; no further requests are made.
    pub fn is_disabled(&self) -> bool {
        self.state.borrow().disabled()
    }

    fn cache_key(query: &str, matches: &[SearchEntry]) -> String {
        let mut k = normalize_text(query.trim());
        for e in matches {
            k.push('\u{1f}');
            k.push_str(&e.id);
        }
        k
    }
}

impl<B: RankBackend> SearchRanker for CachedRanker<B> {
    fn rerank(&self, query: &str, matches: &[SearchEntry]) -> Option<Vec<SearchEntry>> {
        if matches.len() < 2 || query.trim().is_empty() {
            return None;
        }
        let key = Self::cache_key(query, matches);
        {
            let mut st = self.state.borrow_mut();
            match st.slots.get(&key) {
                Some(Slot::Ready(order)) => return apply_order(matches, order),
                Some(Slot::Pending | Slot::Failed) => return None,
                None if st.disabled() => return None,
                None => {}
            }
            if st.slots.len() >= MAX_CACHED_QUERIES {
                st.slots.retain(|_, s| *s == Slot::Pending);
            }
            st.slots.insert(key.clone(), Slot::Pending);
        }
        let state = Rc::clone(&self.state);
        let on_update = Rc::clone(&self.on_update);
        let n = matches.len();
        let done: RankDone = Box::new(move |result| {
            let ready = {
                let mut st = state.borrow_mut();
                match result {
                    Ok(order) if order.len() == n => {
                        st.consecutive_failures = 0;
                        st.slots.insert(key, Slot::Ready(order));
                        true
                    }
                    _ => {
                        st.consecutive_failures += 1;
                        st.slots.insert(key, Slot::Failed);
                        false
                    }
                }
            };
            if ready {
                on_update();
            }
        });
        let texts = matches.iter().map(candidate_text).collect();
        self.backend.request(query.trim().to_owned(), texts, done);
        // A backend that answered synchronously is already cached.
        match self.state.borrow().slots.get(&Self::cache_key(query, matches)) {
            Some(Slot::Ready(order)) => apply_order(matches, order),
            _ => None,
        }
    }
}

// ---------------------------------------------------------------------------
// Browser backend (WASM + `litert` feature only)
// ---------------------------------------------------------------------------

#[cfg(all(target_arch = "wasm32", feature = "litert"))]
mod js {
    use super::{LiteRtConfig, RankBackend, RankDone, RANK_TIMEOUT_MS};
    use js_sys::{Array, Function, Promise, Reflect};
    use wasm_bindgen::prelude::*;
    use wasm_bindgen::JsCast;
    use wasm_bindgen_futures::JsFuture;

    const SCRIPT_ID: &str = "train-atlas-litert-js";
    const GLOBAL: &str = "TrainAtlasLiteRt";

    fn js_err(e: JsValue) -> String {
        e.as_string()
            .or_else(|| e.dyn_ref::<js_sys::Error>().map(|e| String::from(e.message())))
            .unwrap_or_else(|| format!("{e:?}"))
    }

    fn api() -> Option<JsValue> {
        Reflect::get(&js_sys::global(), &GLOBAL.into()).ok().filter(|v| v.is_object())
    }

    fn method(api: &JsValue, name: &str) -> Result<Function, String> {
        Reflect::get(api, &name.into())
            .map_err(js_err)?
            .dyn_into::<Function>()
            .map_err(|_| format!("{GLOBAL}.{name} is not a function"))
    }

    /// Injects `ranker.js` once and configures it.
    async fn ensure_loaded(cfg: &LiteRtConfig) -> Result<JsValue, String> {
        if let Some(api) = api() {
            return Ok(api);
        }
        let doc = web_sys::window().and_then(|w| w.document()).ok_or("no document")?;
        let script = match doc.get_element_by_id(SCRIPT_ID) {
            Some(s) => s,
            None => {
                let s = doc.create_element("script").map_err(js_err)?;
                s.set_attribute("type", "module").map_err(js_err)?;
                s.set_attribute("src", &cfg.script_url).map_err(js_err)?;
                s.set_id(SCRIPT_ID);
                let head = doc.query_selector("head").ok().flatten().ok_or("no <head>")?;
                head.append_child(&s).map_err(js_err)?;
                s
            }
        };
        let loaded = Promise::new(&mut |resolve, reject| {
            let _ = script.add_event_listener_with_callback("load", &resolve);
            let _ = script.add_event_listener_with_callback("error", &reject);
        });
        if api().is_none() {
            JsFuture::from(loaded).await.map_err(|_| format!("failed to load {}", cfg.script_url))?;
        }
        let api = api().ok_or_else(|| format!("{} did not define {GLOBAL}", cfg.script_url))?;
        method(&api, "configure")?.call1(&api, &cfg.to_js_json().into()).map_err(js_err)?;
        Ok(api)
    }

    async fn rank(cfg: LiteRtConfig, query: String, texts: Vec<String>) -> Result<Vec<usize>, String> {
        let api = ensure_loaded(&cfg).await?;
        let arr: Array = texts.iter().map(|t| JsValue::from_str(t)).collect();
        let promise = method(&api, "rank")?
            .call3(&api, &query.into(), &arr, &RANK_TIMEOUT_MS.into())
            .map_err(js_err)?
            .dyn_into::<Promise>()
            .map_err(|_| "rank() did not return a promise".to_owned())?;
        let v = JsFuture::from(promise).await.map_err(js_err)?;
        if v.is_null() || v.is_undefined() {
            return Err("ranker returned no order".to_owned());
        }
        let arr = v.dyn_into::<Array>().map_err(|_| "rank() did not return an array".to_owned())?;
        arr.iter()
            .map(|x| x.as_f64().filter(|f| *f >= 0.0 && f.fract() == 0.0).map(|f| f as usize))
            .collect::<Option<Vec<_>>>()
            .ok_or_else(|| "rank() returned a non-index".to_owned())
    }

    /// [`RankBackend`] calling `globalThis.TrainAtlasLiteRt.rank`.
    pub struct LiteRtBackend(pub LiteRtConfig);

    impl RankBackend for LiteRtBackend {
        fn request(&self, query: String, texts: Vec<String>, done: RankDone) {
            let cfg = self.0.clone();
            wasm_bindgen_futures::spawn_local(async move { done(rank(cfg, query, texts).await) });
        }
    }
}

/// Installs the LiteRT ranker for the TrainExplorer when every gate is open
/// and returns whether it did. `attr` reads island mount attributes;
/// `on_update` is called when a new order is ready.
#[cfg(all(target_arch = "wasm32", feature = "litert"))]
pub fn install(attr: impl Fn(&str) -> Option<String>, on_update: impl Fn() + 'static) -> bool {
    let search = web_sys::window().and_then(|w| w.location().search().ok()).unwrap_or_default();
    if !litert_enabled(LITERT_COMPILED, &search, attr(RANKER_ATTR).as_deref()) {
        return false;
    }
    let ranker = CachedRanker::new(js::LiteRtBackend(LiteRtConfig::from_attrs(attr)), on_update);
    crate::pages::trains::set_search_ranker(Some(Rc::new(ranker)));
    true
}

/// No-op without the `litert` feature or off the browser.
#[cfg(not(all(target_arch = "wasm32", feature = "litert")))]
pub fn install(_attr: impl Fn(&str) -> Option<String>, _on_update: impl Fn() + 'static) -> bool {
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalog_data::catalog;
    use crate::pages::trains::{catalog_search_entries, ranked_search};
    use atlas_core::search::search;
    use std::cell::Cell;

    type Reply = Rc<dyn Fn(&[String]) -> Option<Result<Vec<usize>, String>>>;

    /// Answers synchronously with `reply`, or keeps the request pending
    /// (like a timeout that has not fired) when `reply` returns `None`.
    #[derive(Clone)]
    struct Fake {
        calls: Rc<Cell<u32>>,
        pending: Rc<RefCell<Vec<RankDone>>>,
        reply: Reply,
    }

    impl Fake {
        fn new(reply: impl Fn(&[String]) -> Option<Result<Vec<usize>, String>> + 'static) -> Self {
            Self { calls: Rc::default(), pending: Rc::default(), reply: Rc::new(reply) }
        }
    }

    impl RankBackend for Fake {
        fn request(&self, _q: String, texts: Vec<String>, done: RankDone) {
            self.calls.set(self.calls.get() + 1);
            match (self.reply)(&texts) {
                Some(r) => done(r),
                None => self.pending.borrow_mut().push(done),
            }
        }
    }

    fn matches() -> (Vec<SearchEntry>, Vec<SearchEntry>, &'static str) {
        let e = catalog_search_entries(catalog());
        let q = "a";
        let m = search(&e, q);
        assert!(m.len() > 2);
        (e, m, q)
    }

    fn reversed(n: usize) -> Vec<usize> {
        (0..n).rev().collect()
    }

    #[test]
    fn valid_order_is_applied_and_cached() {
        let (e, m, q) = matches();
        let fake = Fake::new(|t| Some(Ok(reversed(t.len()))));
        let updates = Rc::new(Cell::new(0));
        let u = Rc::clone(&updates);
        let r = CachedRanker::new(fake.clone(), move || u.set(u.get() + 1));
        let want: Vec<_> = m.iter().rev().cloned().collect();
        assert_eq!(ranked_search(&e, q, Some(&r)), want);
        assert_eq!(ranked_search(&e, q, Some(&r)), want);
        assert_eq!(fake.calls.get(), 1, "second call served from cache");
        assert_eq!(updates.get(), 1);
    }

    #[test]
    fn errors_keep_deterministic_order_and_disable_after_repeated_failures() {
        let (e, m, _) = matches();
        let fake = Fake::new(|_| Some(Err("model failed to load".into())));
        let r = CachedRanker::new(fake.clone(), || {});
        assert_eq!(ranked_search(&e, "a", Some(&r)), m);
        assert_eq!(ranked_search(&e, "a", Some(&r)), m, "failure is cached");
        assert_eq!(fake.calls.get(), 1);
        let m2 = search(&e, "e");
        assert_eq!(ranked_search(&e, "e", Some(&r)), m2);
        assert!(r.is_disabled());
        let m3 = search(&e, "o");
        assert_eq!(ranked_search(&e, "o", Some(&r)), m3);
        assert_eq!(fake.calls.get(), MAX_CONSECUTIVE_FAILURES, "no requests once disabled");
    }

    #[test]
    fn pending_or_timed_out_requests_keep_deterministic_order() {
        let (e, m, q) = matches();
        let fake = Fake::new(|_| None);
        let updates = Rc::new(Cell::new(0));
        let u = Rc::clone(&updates);
        let r = CachedRanker::new(fake.clone(), move || u.set(u.get() + 1));
        assert_eq!(ranked_search(&e, q, Some(&r)), m, "pending");
        assert_eq!(ranked_search(&e, q, Some(&r)), m, "still pending, no duplicate request");
        assert_eq!(fake.calls.get(), 1);
        // The JS module reports a timeout as an error.
        let done = fake.pending.borrow_mut().pop().unwrap();
        done(Err("timed out after 3000 ms".into()));
        assert_eq!(ranked_search(&e, q, Some(&r)), m, "timed out");
        assert_eq!(updates.get(), 0);
    }

    #[test]
    fn late_answer_triggers_update_and_is_used() {
        let (e, m, q) = matches();
        let fake = Fake::new(|_| None);
        let updates = Rc::new(Cell::new(0));
        let u = Rc::clone(&updates);
        let r = CachedRanker::new(fake.clone(), move || u.set(u.get() + 1));
        assert_eq!(ranked_search(&e, q, Some(&r)), m);
        let done = fake.pending.borrow_mut().pop().unwrap();
        done(Ok(reversed(m.len())));
        assert_eq!(updates.get(), 1);
        assert_eq!(ranked_search(&e, q, Some(&r)), m.iter().rev().cloned().collect::<Vec<_>>());
    }

    #[test]
    fn non_permutation_answers_keep_deterministic_order() {
        let (e, m, q) = matches();
        let n = m.len();
        let bad: Vec<Vec<usize>> = vec![
            (0..n - 1).collect(),                        // drops one
            (0..n).chain([0]).collect(),                 // adds one
            vec![0; n],                                  // duplicates
            (1..=n).collect(),                           // out of range
        ];
        for order in bad {
            let o = order.clone();
            let r = CachedRanker::new(Fake::new(move |_| Some(Ok(o.clone()))), || {});
            assert_eq!(ranked_search(&e, q, Some(&r)), m, "{order:?}");
        }
        assert_eq!(apply_order(&m, &reversed(n)).unwrap(), m.iter().rev().cloned().collect::<Vec<_>>());
    }

    #[test]
    fn empty_query_and_single_match_never_call_the_backend() {
        let (e, _, _) = matches();
        let fake = Fake::new(|t| Some(Ok(reversed(t.len()))));
        let r = CachedRanker::new(fake.clone(), || {});
        assert_eq!(ranked_search(&e, "", Some(&r)), search(&e, ""));
        assert_eq!(ranked_search(&e, "   ", Some(&r)), search(&e, "   "));
        let one = &catalog().trains()[0].name;
        if search(&e, one).len() < 2 {
            ranked_search(&e, one, Some(&r));
        }
        assert_eq!(fake.calls.get(), 0);
    }

    #[test]
    fn flag_parsing_and_url_preservation() {
        assert!(!litert_enabled(false, "?ranker=litert", Some("litert")), "feature off wins");
        assert!(litert_enabled(true, "?q=x&ranker=litert", None));
        assert!(litert_enabled(true, "", Some("litert")));
        assert!(!litert_enabled(true, "?q=litert", None));
        assert!(!litert_enabled(true, "?ranker=other", Some("off")));
        if LITERT_COMPILED {
            assert_eq!(keep_ranker_param("/trains", true), "/trains?ranker=litert");
            assert_eq!(keep_ranker_param("/trains?q=a", true), "/trains?q=a&ranker=litert");
        } else {
            assert_eq!(keep_ranker_param("/trains?q=a", true), "/trains?q=a", "feature off never adds it");
        }
        assert_eq!(keep_ranker_param("/trains?q=a", false), "/trains?q=a");
    }

    #[test]
    fn config_accepts_only_same_origin_paths() {
        let attrs = |k: &str| match k {
            RANKER_MODEL_ATTR => Some("/models/minilm.tflite".to_owned()),
            RANKER_VOCAB_ATTR => Some("https://cdn.example.com/vocab.txt".to_owned()),
            RANKER_WASM_ATTR => Some("//cdn.example.com/wasm/".to_owned()),
            _ => None,
        };
        let c = LiteRtConfig::from_attrs(attrs);
        assert_eq!(c.model_url, "/models/minilm.tflite");
        assert_eq!(c.vocab_url, LiteRtConfig::default().vocab_url);
        assert_eq!(c.wasm_base, LiteRtConfig::default().wasm_base);
        assert!(c.to_js_json().contains("\"modelUrl\":\"/models/minilm.tflite\""));
    }

    #[test]
    fn candidate_text_joins_searchable_fields() {
        let (_, m, _) = matches();
        let t = candidate_text(&m[0]);
        assert!(t.starts_with(&m[0].name));
        assert!(t.contains(&m[0].operator));
    }
}
