//! WorldMap and CountryMap islands (Req 6.1, 6.2, 6.3, 6.4, 6.5, 12.4).
//!
//! Pages render a mount point ([`WorldMapMount`], [`CountryMapMount`]) with a
//! no-JS fallback. In the browser the island loads `assets/js/map.js`
//! (d3-geo, d3-zoom, topojson-client), which projects the self-hosted
//! world-atlas TopoJSON into SVG path strings. Dioxus renders the SVG:
//! highlighted countries are links (`role="link"`, `tabindex="0"`, accessible
//! name with counts) with hover/focus tooltips, arrow-key focus movement, and
//! Enter to open the Country_Page. d3-zoom adds drag, touch pan, and pinch
//! zoom; `touch-action: none` applies only inside the map (`.map-zoom-area`).
//!
//! All colors come from classes in `tailwind.css`; nothing sets a `style`
//! attribute (CSP `style-src 'self'`).

pub mod interop;
pub mod logic;
pub mod route;
pub mod route_logic;

pub use route::{route_map_island, RouteLegend, RouteMapMount, RouteStationList, ROUTE_MAP_ISLAND};

use std::rc::Rc;

use atlas_core::catalog::build_country_index;
use dioxus::prelude::*;

use crate::catalog_data::catalog;
use crate::islands::use_island_attrs;
use logic::{
    build_country_model, build_world_model, focus_move_for_key, next_focus, station_centroid, target_dom_id,
    tooltip_box, CountryModel, MapTarget, PathRole, WorldModel, ZoomTransform, COUNTRY_SIZE, WORLD_SIZE,
};

/// Island name of the home-page World_Map.
pub const WORLD_MAP_ISLAND: &str = "world-map";
/// Island name of the Country_Page map.
pub const COUNTRY_MAP_ISLAND: &str = "country-map";

/// TopoJSON used by each map. The 50m file is only fetched on Country_Pages.
pub const WORLD_TOPOJSON: &str = "/assets/geo/countries-110m.json";
pub const COUNTRY_TOPOJSON: &str = "/assets/geo/countries-50m.json";

const WORLD_SVG_ID: &str = "world-map-svg";
const WORLD_LAYER_ID: &str = "world-map-layer";
const WORLD_TARGET_PREFIX: &str = "world-map-t";
const COUNTRY_SVG_ID: &str = "country-map-svg";
const COUNTRY_LAYER_ID: &str = "country-map-layer";

// ---------------------------------------------------------------------------
// Pre-rendered mount points
// ---------------------------------------------------------------------------

/// Mount point for the World_Map island. `list_href` points at the text
/// country index on the same page, which is the no-JS alternative.
#[component]
pub fn WorldMapMount(#[props(default = "#countries".to_owned())] list_href: String) -> Element {
    rsx! {
        div { "data-island": WORLD_MAP_ISLAND, "data-list-href": "{list_href}", class: "map-island",
            p { "data-island-fallback": "true", class: "text-sm text-muted-foreground",
                "The interactive world map needs JavaScript. "
                a { href: "{list_href}", class: "underline", "Browse the country list" }
                "."
            }
        }
    }
}

/// Mount point for the Country_Page map. `code` is the catalog alpha-2 code.
#[component]
pub fn CountryMapMount(code: String) -> Element {
    let name = catalog().country(&code).map(|c| c.name.clone()).unwrap_or_else(|| code.clone());
    rsx! {
        div { "data-island": COUNTRY_MAP_ISLAND, "data-country": "{code}", class: "map-island",
            p { "data-island-fallback": "true", class: "text-sm text-muted-foreground",
                "The map of {name} needs JavaScript."
            }
        }
    }
}

/// Island root for [`WORLD_MAP_ISLAND`].
pub fn world_map_island() -> Element {
    rsx! { WorldMap {} }
}

/// Island root for [`COUNTRY_MAP_ISLAND`].
pub fn country_map_island() -> Element {
    rsx! { CountryMap {} }
}

#[derive(Clone, PartialEq)]
enum Load<T> {
    Loading,
    Ready(T),
    Failed,
}

// ---------------------------------------------------------------------------
// World map
// ---------------------------------------------------------------------------

#[component]
fn WorldMap() -> Element {
    let attrs = use_island_attrs();
    let list_href = attrs.get("data-list-href").unwrap_or("#countries").to_owned();
    let mut state = use_signal(|| Load::<Rc<WorldModel>>::Loading);
    use_future(move || async move {
        let cat = catalog();
        let index = build_country_index(cat);
        let points: Vec<Option<[f64; 2]>> = index.iter().map(|e| station_centroid(cat, e.code.as_str())).collect();
        let opts = serde_json::json!({
            "url": WORLD_TOPOJSON,
            "width": WORLD_SIZE.0,
            "height": WORLD_SIZE.1,
            "mode": "world",
            "points": points,
        });
        match interop::project(opts.to_string()).await {
            Ok(p) => state.set(Load::Ready(Rc::new(build_world_model(&p, &index)))),
            Err(_) => state.set(Load::Failed),
        }
    });

    let current = state.read().clone();
    match current {
        Load::Loading => rsx! { p { class: "text-sm text-muted-foreground", "role": "status", "Loading map…" } },
        Load::Failed => rsx! {
            p { class: "text-sm text-muted-foreground", "role": "status",
                "The map could not be loaded. "
                a { href: "{list_href}", class: "underline", "Browse the country list" }
                "."
            }
        },
        Load::Ready(model) => rsx! { WorldSvg { model } },
    }
}

#[component]
fn WorldSvg(model: Rc<WorldModel>) -> Element {
    let zoom = use_signal(ZoomTransform::default);
    let hovered = use_signal(|| None::<usize>);
    let focused = use_signal(|| None::<usize>);
    let (w, h) = WORLD_SIZE;
    let count = model.targets.len();
    let mut shapes: Vec<Option<String>> = vec![None; count];
    for p in &model.paths {
        if let PathRole::Target(t) = p.role {
            shapes[t] = Some(p.d.clone());
        }
    }
    let targets = Rc::new(model.targets.clone());
    rsx! {
        div { class: "map-frame",
            svg {
                id: WORLD_SVG_ID,
                class: "map-svg map-zoom-area",
                view_box: "0 0 {w} {h}",
                "role": "group",
                "aria-label": "World map. Highlighted countries have trains or trains in development. Use Tab or the arrow keys to move between them, and Enter to open one.",
                onmounted: move |_| {
                    let mut zoom = zoom;
                    interop::attach_zoom(WORLD_SVG_ID, WORLD_LAYER_ID, WORLD_SIZE, move |t| zoom.set(t));
                },
                rect { class: "map-ocean", x: "0", y: "0", width: "{w}", height: "{h}" }
                g { id: WORLD_LAYER_ID,
                    for (i, p) in model.paths.iter().enumerate() {
                        match p.role {
                            PathRole::Land => rsx! { path { key: "{i}", class: "map-land", d: "{p.d}" } },
                            PathRole::HighlightOnly(_) => rsx! {
                                path { key: "{i}", class: "map-land map-highlight", d: "{p.d}", "aria-hidden": "true" }
                            },
                            // Drawn below, in focus order.
                            PathRole::Target(_) => rsx! {},
                        }
                    }
                    for (t, target) in model.targets.iter().enumerate() {
                        Target {
                            key: "{target.code}",
                            target: target.clone(),
                            index: t,
                            count,
                            d: shapes[t].clone(),
                            zoom,
                            hovered,
                            focused,
                        }
                    }
                }
                Tooltip { targets, zoom, hovered, focused }
            }
            ZoomControls { svg_id: WORLD_SVG_ID }
        }
    }
}

#[component]
fn Target(
    target: MapTarget,
    index: usize,
    count: usize,
    d: Option<String>,
    zoom: Signal<ZoomTransform>,
    hovered: Signal<Option<usize>>,
    focused: Signal<Option<usize>>,
) -> Element {
    let id = target_dom_id(WORLD_TARGET_PREFIX, index);
    let href = target.href.clone();
    let click_href = target.href.clone();
    let onkeydown = move |e: KeyboardEvent| {
        let key = e.key().to_string();
        if key == "Enter" {
            e.prevent_default();
            interop::navigate(&href);
        } else if let Some(mv) = focus_move_for_key(&key) {
            e.prevent_default();
            if let Some(next) = next_focus(count, index, mv) {
                interop::focus(&target_dom_id(WORLD_TARGET_PREFIX, next));
            }
        }
    };
    let onclick = move |_| interop::navigate(&click_href);
    let onfocus = move |_| focused.set(Some(index));
    let onblur = move |_| {
        if *focused.peek() == Some(index) {
            focused.set(None);
        }
    };
    let onmouseenter = move |_| hovered.set(Some(index));
    let onmouseleave = move |_| {
        if *hovered.peek() == Some(index) {
            hovered.set(None);
        }
    };
    match d {
        Some(d) => rsx! {
            path {
                id: "{id}",
                class: "map-target map-highlight",
                d: "{d}",
                "tabindex": "0",
                "role": "link",
                "aria-label": "{target.label}",
                "data-country": "{target.code}",
                onkeydown,
                onclick,
                onfocus,
                onblur,
                onmouseenter,
                onmouseleave,
            }
        },
        None => {
            let r = zoom.read().marker_radius();
            rsx! {
                circle {
                    id: "{id}",
                    class: "map-target map-marker",
                    cx: "{target.x}",
                    cy: "{target.y}",
                    r: "{r}",
                    "tabindex": "0",
                    "role": "link",
                    "aria-label": "{target.label}",
                    "data-country": "{target.code}",
                    onkeydown,
                    onclick,
                    onfocus,
                    onblur,
                    onmouseenter,
                    onmouseleave,
                }
            }
        }
    }
}

/// Tooltip with the country name and counts, shown on hover or keyboard
/// focus (Req 6.2). Hidden from assistive technology because the same text is
/// the focused element's accessible name.
#[component]
fn Tooltip(
    targets: Rc<Vec<MapTarget>>,
    zoom: Signal<ZoomTransform>,
    hovered: Signal<Option<usize>>,
    focused: Signal<Option<usize>>,
) -> Element {
    let active = hovered().or(focused());
    let Some(t) = active.and_then(|i| targets.get(i)) else {
        return rsx! {};
    };
    let anchor = zoom.read().apply((t.x, t.y));
    let scale = interop::unit_scale(WORLD_SVG_ID, WORLD_SIZE.0);
    let b = tooltip_box(anchor, t.label.chars().count(), WORLD_SIZE, scale);
    rsx! {
        g { class: "map-tooltip", "aria-hidden": "true",
            rect {
                class: "map-tooltip-box",
                x: "{b.x}",
                y: "{b.y}",
                width: "{b.width}",
                height: "{b.height}",
                rx: "{b.font_size * 0.3}",
            }
            text {
                class: "map-tooltip-text",
                x: "{b.text_x}",
                y: "{b.text_y}",
                "font-size": "{b.font_size}",
                "{t.label}"
            }
        }
    }
}

/// Zoom buttons, for keyboard and mouse users without pinch or Ctrl+wheel.
#[component]
fn ZoomControls(svg_id: &'static str) -> Element {
    const BTN: &str = "inline-flex h-9 min-w-9 items-center shadow-sm justify-center rounded-md border border-input bg-background px-2 text-sm font-medium hover:bg-accent focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-ring";
    rsx! {
        div { class: "map-controls flex gap-2", "role": "group", "aria-label": "Map zoom",
            button { r#type: "button", class: BTN, "aria-label": "Zoom in", onclick: move |_| interop::zoom_by(svg_id, 1.6), "+" }
            button { r#type: "button", class: BTN, "aria-label": "Zoom out", onclick: move |_| interop::zoom_by(svg_id, 1.0 / 1.6), "−" }
            button { r#type: "button", class: BTN, onclick: move |_| interop::reset_zoom(svg_id), "Reset map" }
        }
    }
}

// ---------------------------------------------------------------------------
// Country_Page map
// ---------------------------------------------------------------------------

#[component]
fn CountryMap() -> Element {
    let attrs = use_island_attrs();
    let code = attrs.get("data-country").unwrap_or_default().to_ascii_uppercase();
    let country = catalog().country(&code).cloned();
    let mut state = use_signal(|| Load::<Rc<CountryModel>>::Loading);
    let focus_numeric = country.as_ref().map(|c| c.iso_numeric.clone());
    let task_code = code.clone();
    use_future(move || {
        let focus_numeric = focus_numeric.clone();
        let code = task_code.clone();
        async move {
            let Some(numeric) = focus_numeric else {
                state.set(Load::Failed);
                return;
            };
            let point = station_centroid(catalog(), &code);
            let opts = serde_json::json!({
                "url": COUNTRY_TOPOJSON,
                "width": COUNTRY_SIZE.0,
                "height": COUNTRY_SIZE.1,
                "mode": "country",
                "focus": numeric,
                "points": [point],
            });
            match interop::project(opts.to_string()).await {
                Ok(p) => state.set(Load::Ready(Rc::new(build_country_model(&p, &code)))),
                Err(_) => state.set(Load::Failed),
            }
        }
    });

    let name = country.map(|c| c.name).unwrap_or(code);
    let current = state.read().clone();
    match current {
        Load::Loading => rsx! { p { class: "text-sm text-muted-foreground", "role": "status", "Loading map…" } },
        Load::Failed => rsx! { p { class: "text-sm text-muted-foreground", "role": "status", "The map of {name} could not be loaded." } },
        Load::Ready(model) => rsx! { CountrySvg { model, name } },
    }
}

#[component]
fn CountrySvg(model: Rc<CountryModel>, name: String) -> Element {
    let zoom = use_signal(ZoomTransform::default);
    let (w, h) = COUNTRY_SIZE;
    rsx! {
        div { class: "map-frame",
            svg {
                id: COUNTRY_SVG_ID,
                class: "map-svg map-zoom-area",
                view_box: "0 0 {w} {h}",
                "role": "img",
                "aria-label": "Map of {name}, highlighted, with neighboring countries shown in gray.",
                onmounted: move |_| {
                    let mut zoom = zoom;
                    interop::attach_zoom(COUNTRY_SVG_ID, COUNTRY_LAYER_ID, COUNTRY_SIZE, move |t| zoom.set(t));
                },
                rect { class: "map-ocean", x: "0", y: "0", width: "{w}", height: "{h}" }
                g { id: COUNTRY_LAYER_ID,
                    for (i, (d, selected)) in model.paths.iter().enumerate() {
                        path {
                            key: "{i}",
                            class: if *selected { "map-land map-selected" } else { "map-land map-muted" },
                            d: "{d}",
                        }
                    }
                    if let Some((x, y)) = model.marker {
                        CountryMarker { x, y, zoom }
                    }
                }
            }
            ZoomControls { svg_id: COUNTRY_SVG_ID }
        }
    }
}

#[component]
fn CountryMarker(x: f64, y: f64, zoom: Signal<ZoomTransform>) -> Element {
    let r = zoom.read().marker_radius();
    rsx! { circle { class: "map-marker", cx: "{x}", cy: "{y}", r: "{r}", "aria-hidden": "true" } }
}

#[cfg(all(test, feature = "ssr"))]
mod tests {
    use super::*;
    use crate::islands::island_component;

    fn render(root: fn() -> Element) -> String {
        let mut vdom = VirtualDom::new(root);
        vdom.rebuild_in_place();
        dioxus::ssr::render(&vdom)
    }

    #[test]
    fn mounts_render_island_markers_and_no_js_fallbacks() {
        let world = render(|| rsx! { WorldMapMount {} });
        assert!(world.contains(r#"data-island="world-map""#), "{world}");
        assert!(world.contains("data-island-fallback"), "{world}");
        assert!(world.contains(r##"href="#countries""##), "{world}");

        let country = render(|| rsx! { CountryMapMount { code: "JP".to_owned() } });
        assert!(country.contains(r#"data-island="country-map""#), "{country}");
        assert!(country.contains(r#"data-country="JP""#), "{country}");
        assert!(country.contains("The map of Japan needs JavaScript."), "{country}");

        for html in [world, country] {
            assert!(!html.contains("style="), "{html}");
        }
    }

    #[test]
    fn islands_are_registered_and_show_loading_on_the_host() {
        for name in [WORLD_MAP_ISLAND, COUNTRY_MAP_ISLAND] {
            let root = island_component(name).unwrap_or_else(|| panic!("{name} not registered"));
            assert!(render(root).contains("Loading map"));
        }
    }
}
