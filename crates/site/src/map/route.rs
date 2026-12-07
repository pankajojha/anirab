//! RouteMap island (Req 7.1–7.6, 12.4).
//!
//! Pages place [`RouteMapMount`] with the route ids to show. The mount
//! pre-renders a no-JS note and, optionally, an `<ol>` station list per
//! route ([`RouteStationList`]), which is the accessible text alternative
//! (Req 7.6). In the browser the island turns each route into GeoJSON with
//! `atlas_core::geo::route_to_geojson`, projects it over the 50m world
//! TopoJSON with `TrainAtlasMap.routeGeometry` (d3-geo), fits the view to all
//! stations including those abroad (Req 7.5), and renders the SVG: one line
//! per route colored by class (`route-color-N` from `assign_route_colors`),
//! station markers with labels, and a legend of toggle buttons that
//! emphasize one route (Req 7.3, 7.4). d3-zoom adds drag, touch pan, and
//! pinch zoom (Req 12.4).
//!
//! No `style` attributes anywhere (CSP `style-src 'self'`).

use std::rc::Rc;

use dioxus::prelude::*;

use super::interop;
use super::logic::ZoomTransform;
use super::route_logic::{
    build_route_entries, build_route_model, has_multiple_trains, legend_label, parse_route_ids, route_collections,
    route_element_class, route_geometry_opts, LegendState, RouteEntry, RouteMapModel, LABEL_PX, ROUTE_MAP_SIZE,
    STATION_RADIUS,
};
use super::{Load, ZoomControls, COUNTRY_TOPOJSON};
use crate::catalog_data::catalog;
use crate::islands::use_island_attrs;

/// Island name of the RouteMap.
pub const ROUTE_MAP_ISLAND: &str = "route-map";

const SVG_ID: &str = "route-map-svg";
const LAYER_ID: &str = "route-map-layer";

/// Ordered station list of one route, the text alternative to the map
/// (Req 7.6). Used by the Train page and by [`RouteMapMount`].
#[component]
pub fn RouteStationList(
    origin: String,
    destination: String,
    stations: Vec<String>,
    #[props(default = "mt-1 list-decimal pl-6 text-sm".to_owned())] class: String,
) -> Element {
    rsx! {
        ol { class: "{class}", "aria-label": "Stations from {origin} to {destination}",
            for (i, s) in stations.iter().enumerate() {
                li { key: "{i}", "{s}" }
            }
        }
    }
}

/// Mount point for the RouteMap island. `station_lists` also renders a
/// station list per route below the map; pages that already list stations
/// (the Train page) turn it off.
#[component]
pub fn RouteMapMount(route_ids: Vec<String>, #[props(default = true)] station_lists: bool) -> Element {
    let entries = build_route_entries(catalog(), &route_ids);
    if entries.is_empty() {
        return rsx! {};
    }
    let ids = entries.iter().map(|e| e.id.as_str()).collect::<Vec<_>>().join(" ");
    let multiple = has_multiple_trains(&entries);
    rsx! {
        div { class: "route-map flex flex-col gap-4",
            div { "data-island": ROUTE_MAP_ISLAND, "data-routes": "{ids}", class: "map-island",
                p { "data-island-fallback": "true", class: "text-sm text-muted-foreground",
                    "The route map needs JavaScript. Every route's stations are listed in order on this page."
                }
            }
            if station_lists {
                ul { class: "grid grid-cols-1 gap-4 md:grid-cols-2", "aria-label": "Route station lists",
                    for e in entries.iter() {
                        li { key: "{e.id}", id: "route-{e.id}", class: "rounded-lg border border-border bg-card p-4",
                            h3 { class: "text-base font-semibold", "{legend_label(e, multiple)}" }
                            RouteStationList {
                                origin: e.origin().to_owned(),
                                destination: e.destination().to_owned(),
                                stations: e.station_names(),
                            }
                        }
                    }
                }
            }
        }
    }
}

/// Island root for [`ROUTE_MAP_ISLAND`].
pub fn route_map_island() -> Element {
    rsx! { RouteMap {} }
}

#[component]
fn RouteMap() -> Element {
    let attrs = use_island_attrs();
    let ids = parse_route_ids(attrs.get("data-routes").unwrap_or_default(), catalog());
    let entries = Rc::new(build_route_entries(catalog(), &ids));
    let mut state = use_signal(|| Load::<Rc<RouteMapModel>>::Loading);
    let task_entries = entries.clone();
    use_future(move || {
        let ids = ids.clone();
        let entries = task_entries.clone();
        async move {
            if entries.is_empty() {
                state.set(Load::Failed);
                return;
            }
            let opts = route_geometry_opts(COUNTRY_TOPOJSON, &route_collections(catalog(), &ids));
            match interop::project_routes(opts.to_string()).await {
                Ok(p) => state.set(Load::Ready(Rc::new(build_route_model(&p, &entries)))),
                Err(_) => state.set(Load::Failed),
            }
        }
    });

    let current = state.read().clone();
    match current {
        Load::Loading => rsx! { p { class: "text-sm text-muted-foreground", "role": "status", "Loading route map…" } },
        Load::Failed => rsx! {
            p { class: "text-sm text-muted-foreground", "role": "status",
                "The route map could not be loaded. The stations of each route are listed on this page."
            }
        },
        Load::Ready(model) => rsx! { RouteSvg { model } },
    }
}

#[component]
fn RouteSvg(model: Rc<RouteMapModel>) -> Element {
    let zoom = use_signal(ZoomTransform::default);
    let mut unit = use_signal(|| 1.0_f64);
    let legend = use_signal(LegendState::default);
    let (w, h) = ROUTE_MAP_SIZE;
    let entries: Vec<RouteEntry> = model.routes.iter().map(|r| r.entry.clone()).collect();
    let multiple = has_multiple_trains(&entries);
    let k = zoom.read().k.max(1e-6);
    let r = STATION_RADIUS / k;
    let font = LABEL_PX * unit() / k;
    let order = legend.read().draw_order(&entries);
    let count = entries.len();
    let summary = if count == 1 { "1 route".to_owned() } else { format!("{count} routes") };
    rsx! {
        div { class: "map-frame",
            svg {
                id: SVG_ID,
                class: "map-svg map-zoom-area",
                view_box: "0 0 {w} {h}",
                "role": "img",
                "aria-label": "Route map with {summary}. The stations of each route are listed in order on this page.",
                onmounted: move |_| {
                    let mut zoom = zoom;
                    unit.set(interop::unit_scale(SVG_ID, ROUTE_MAP_SIZE.0));
                    interop::attach_zoom(SVG_ID, LAYER_ID, ROUTE_MAP_SIZE, move |t| {
                        unit.set(interop::unit_scale(SVG_ID, ROUTE_MAP_SIZE.0));
                        zoom.set(t);
                    });
                },
                rect { class: "map-ocean route-map-ocean", x: "0", y: "0", width: "{w}", height: "{h}" }
                g { id: LAYER_ID,
                    for (i, d) in model.land.iter().enumerate() {
                        path { key: "land-{i}", class: "map-land route-map-land", d: "{d}" }
                    }
                    for i in order.iter().copied() {
                        {
                            let route = &model.routes[i];
                            let emphasis = legend.read().emphasis(&route.entry.id);
                            let color = route.entry.color_class.clone();
                            rsx! {
                                g { key: "{route.entry.id}", "data-route": "{route.entry.id}",
                                    if let Some(d) = route.line.clone() {
                                        path { class: route_element_class("route-line", &color, emphasis), d: "{d}" }
                                    }
                                    for (j, s) in route.stations.iter().enumerate() {
                                        circle {
                                            key: "{j}",
                                            class: route_element_class("route-station", &color, emphasis),
                                            cx: "{s.x}",
                                            cy: "{s.y}",
                                            r: "{r}",
                                            title { "{s.name}" }
                                        }
                                    }
                                }
                            }
                        }
                    }
                    g { class: "route-labels", "aria-hidden": "true",
                        for (i, l) in model.labels.iter().enumerate() {
                            text {
                                key: "{i}",
                                class: "route-station-label",
                                x: "{l.x + r * 1.6}",
                                y: "{l.y - r * 0.6}",
                                "font-size": "{font}",
                                "{l.name}"
                            }
                        }
                    }
                }
            }
            ZoomControls { svg_id: SVG_ID }
            RouteLegend { entries, multiple, legend }
        }
    }
}

/// Legend: one toggle button per route with its color swatch (Req 7.3, 7.4).
#[component]
pub fn RouteLegend(entries: Vec<RouteEntry>, multiple: bool, legend: Signal<LegendState>) -> Element {
    rsx! {
        div { class: "mt-3",
            h3 { class: "text-sm font-semibold", id: "route-legend-heading", "Routes on the map" }
            p { class: "text-sm text-muted-foreground", "Select a route to highlight it. Select it again to show all routes." }
            ul { class: "mt-2 flex flex-wrap gap-2", "aria-labelledby": "route-legend-heading",
                for e in entries.iter() {
                    {
                        let id = e.id.clone();
                        let pressed = legend.read().is_pressed(&e.id);
                        rsx! {
                            li { key: "{e.id}",
                                button {
                                    r#type: "button",
                                    class: "route-legend-btn",
                                    "aria-pressed": if pressed { "true" } else { "false" },
                                    onclick: move |_| legend.write().toggle(&id),
                                    span { class: "route-swatch {e.color_class}", "aria-hidden": "true" }
                                    "{legend_label(e, multiple)}"
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

#[cfg(all(test, feature = "ssr"))]
mod tests {
    use super::*;
    use crate::islands::island_component;

    #[test]
    fn mount_renders_island_marker_fallback_and_station_lists() {
        let cat = catalog();
        let ids: Vec<String> = cat.routes().iter().take(3).map(|r| r.id.clone()).collect();
        let props_ids = ids.clone();
        let html = dioxus::ssr::render_element(rsx! { RouteMapMount { route_ids: props_ids } });
        assert!(html.contains(r#"data-island="route-map""#), "{html}");
        assert!(html.contains(&format!(r#"data-routes="{}""#, ids.join(" "))), "{html}");
        assert!(html.contains("data-island-fallback"), "{html}");
        assert_eq!(html.matches("<ol").count(), ids.len(), "{html}");
        for id in &ids {
            for s in &cat.route(id).unwrap().station_ids {
                assert!(html.contains(&cat.station(s).unwrap().name), "{s}");
            }
        }
        assert!(!html.contains("style="), "{html}");

        let without = dioxus::ssr::render_element(rsx! { RouteMapMount { route_ids: ids.clone(), station_lists: false } });
        assert!(!without.contains("<ol"), "{without}");
        assert!(dioxus::ssr::render_element(rsx! { RouteMapMount { route_ids: vec!["nope".to_owned()] } }).is_empty());
    }

    #[test]
    fn island_is_registered_and_shows_a_status_on_the_host() {
        let root = island_component(ROUTE_MAP_ISLAND).expect("route-map registered");
        let mut vdom = VirtualDom::new(root);
        vdom.rebuild_in_place();
        let html = dioxus::ssr::render(&vdom);
        // No `data-routes` outside a mount, so the island reports failure.
        assert!(html.contains("role=\"status\""), "{html}");
    }
}
