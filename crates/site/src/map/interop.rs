//! Bridge to the self-hosted d3 module `assets/js/map.js`.
//!
//! The module is injected on demand with `<script type="module" src>` (CSP
//! `script-src 'self'`) and exposes `globalThis.TrainAtlasMap`. Calls go
//! through `js_sys::Reflect`, so no wasm-bindgen JS snippets are needed.
//! On the host (SSR, tests) every function is a no-op or an error.

use super::logic::{Projection, ZoomTransform};
use super::route_logic::RouteProjection;

/// URL of the bundled interop module (built by `npm run map`).
pub const MAP_SCRIPT_URL: &str = "/assets/js/map.js";

#[cfg(target_arch = "wasm32")]
mod imp {
    use super::{Projection, RouteProjection, ZoomTransform, MAP_SCRIPT_URL};
    use js_sys::{Function, Promise, Reflect};
    use wasm_bindgen::prelude::*;
    use wasm_bindgen::JsCast;
    use wasm_bindgen_futures::JsFuture;

    const SCRIPT_ID: &str = "train-atlas-map-js";
    const GLOBAL: &str = "TrainAtlasMap";

    fn js_err(e: JsValue) -> String {
        e.as_string()
            .or_else(|| e.dyn_ref::<js_sys::Error>().map(|e| String::from(e.message())))
            .unwrap_or_else(|| format!("{e:?}"))
    }

    fn document() -> Result<web_sys::Document, String> {
        web_sys::window().and_then(|w| w.document()).ok_or_else(|| "no document".to_owned())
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

    fn element(id: &str) -> Option<web_sys::Element> {
        document().ok()?.get_element_by_id(id)
    }

    /// Loads `map.js` once per page and returns `globalThis.TrainAtlasMap`.
    async fn ensure_loaded() -> Result<JsValue, String> {
        if let Some(api) = api() {
            return Ok(api);
        }
        let doc = document()?;
        let script = match doc.get_element_by_id(SCRIPT_ID) {
            Some(s) => s,
            None => {
                let s = doc.create_element("script").map_err(js_err)?;
                s.set_attribute("type", "module").map_err(js_err)?;
                s.set_attribute("src", MAP_SCRIPT_URL).map_err(js_err)?;
                s.set_id(SCRIPT_ID);
                let head = doc.query_selector("head").ok().flatten().ok_or("no <head>")?;
                // Listeners are attached below, before the event loop can
                // run the script.
                head.append_child(&s).map_err(js_err)?;
                s
            }
        };
        let loaded = Promise::new(&mut |resolve, reject| {
            let _ = script.add_event_listener_with_callback("load", &resolve);
            let _ = script.add_event_listener_with_callback("error", &reject);
        });
        if api().is_none() {
            JsFuture::from(loaded).await.map_err(|_| format!("failed to load {MAP_SCRIPT_URL}"))?;
        }
        api().ok_or_else(|| format!("{MAP_SCRIPT_URL} did not define {GLOBAL}"))
    }

    pub async fn project(opts_json: String) -> Result<Projection, String> {
        let api = ensure_loaded().await?;
        let promise = method(&api, "geometry")?
            .call1(&api, &opts_json.into())
            .map_err(js_err)?
            .dyn_into::<Promise>()
            .map_err(|_| "geometry() did not return a promise".to_owned())?;
        let json = JsFuture::from(promise).await.map_err(js_err)?;
        let json = json.as_string().ok_or("geometry() did not return a string")?;
        serde_json::from_str(&json).map_err(|e| format!("map geometry: {e}"))
    }

    /// Projects RouteMap geometry with `TrainAtlasMap.routeGeometry`.
    pub async fn project_routes(opts_json: String) -> Result<RouteProjection, String> {
        let api = ensure_loaded().await?;
        let promise = method(&api, "routeGeometry")?
            .call1(&api, &opts_json.into())
            .map_err(js_err)?
            .dyn_into::<Promise>()
            .map_err(|_| "routeGeometry() did not return a promise".to_owned())?;
        let json = JsFuture::from(promise).await.map_err(js_err)?;
        let json = json.as_string().ok_or("routeGeometry() did not return a string")?;
        serde_json::from_str(&json).map_err(|e| format!("route geometry: {e}"))
    }

    pub fn attach_zoom(svg_id: &str, layer_id: &str, size: (f64, f64), mut on_change: impl FnMut(ZoomTransform) + 'static) {
        let (Some(api), Some(svg), Some(layer)) = (api(), element(svg_id), element(layer_id)) else { return };
        let Ok(f) = method(&api, "attachZoom") else { return };
        let cb = Closure::<dyn FnMut(f64, f64, f64)>::new(move |k, x, y| on_change(ZoomTransform { k, x, y }));
        let args = js_sys::Array::of5(&svg, &layer, cb.as_ref(), &size.0.into(), &size.1.into());
        if f.apply(&api, &args).is_ok() {
            // d3-zoom keeps the callback for the page lifetime.
            cb.forget();
        }
    }

    pub fn zoom_by(svg_id: &str, factor: f64) {
        if let (Some(api), Some(svg)) = (api(), element(svg_id)) {
            if let Ok(f) = method(&api, "zoomBy") {
                let _ = f.call2(&api, &svg, &factor.into());
            }
        }
    }

    pub fn reset_zoom(svg_id: &str) {
        if let (Some(api), Some(svg)) = (api(), element(svg_id)) {
            if let Ok(f) = method(&api, "resetZoom") {
                let _ = f.call1(&api, &svg);
            }
        }
    }

    pub fn unit_scale(svg_id: &str, width: f64) -> f64 {
        let (Some(api), Some(svg)) = (api(), element(svg_id)) else { return 1.0 };
        method(&api, "unitScale")
            .ok()
            .and_then(|f| f.call2(&api, &svg, &width.into()).ok())
            .and_then(|v| v.as_f64())
            .unwrap_or(1.0)
    }

    pub fn focus(id: &str) {
        if let Some(el) = element(id).and_then(|e| e.dyn_into::<web_sys::SvgElement>().ok()) {
            let _ = el.focus();
        }
    }

    pub fn navigate(href: &str) {
        if let Some(w) = web_sys::window() {
            let _ = w.location().set_href(href);
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
mod imp {
    use super::{Projection, RouteProjection, ZoomTransform};

    pub async fn project(_opts_json: String) -> Result<Projection, String> {
        Err("maps render in the browser only".to_owned())
    }
    pub async fn project_routes(_opts_json: String) -> Result<RouteProjection, String> {
        Err("maps render in the browser only".to_owned())
    }
    pub fn attach_zoom(_: &str, _: &str, _: (f64, f64), _: impl FnMut(ZoomTransform) + 'static) {}
    pub fn zoom_by(_: &str, _: f64) {}
    pub fn reset_zoom(_: &str) {}
    pub fn unit_scale(_: &str, _: f64) -> f64 {
        1.0
    }
    pub fn focus(_: &str) {}
    pub fn navigate(_: &str) {}
}

pub use imp::*;
