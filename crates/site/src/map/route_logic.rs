//! Pure logic behind the RouteMap island (Req 7.1–7.6): which routes are
//! drawn, their color classes, legend emphasis state, and the projected
//! model the island renders. No DOM or JS here, so it is unit tested on the
//! host.

use std::collections::{BTreeMap, BTreeSet};

use atlas_core::catalog::Catalog;
use atlas_core::geo::{assign_route_colors, route_to_geojson, FeatureCollection, StationIndex, ROUTE_PALETTE};
use serde::Deserialize;

use super::logic::ProjectedCountry;

/// RouteMap SVG size in user units (`viewBox`).
pub const ROUTE_MAP_SIZE: (f64, f64) = (960.0, 600.0);
/// Minimum span in degrees of the fitted view, so a short route still shows
/// some surroundings.
pub const ROUTE_MIN_SPAN_DEG: f64 = 3.0;
/// Station marker radius in user units at zoom level 1.
pub const STATION_RADIUS: f64 = 4.0;
/// Station label size in CSS pixels.
pub const LABEL_PX: f64 = 11.0;

// ---------------------------------------------------------------------------
// Routes and colors
// ---------------------------------------------------------------------------

/// CSS class of the palette entry `color` (`route-color-0` .. `route-color-11`,
/// defined in `tailwind.css`). Colors go through classes because the CSP
/// forbids `style` attributes. Unknown colors fall back to `route-color-0`.
pub fn color_class_for(color: &str) -> String {
    let i = ROUTE_PALETTE.iter().position(|c| c.eq_ignore_ascii_case(color)).unwrap_or(0);
    format!("route-color-{i}")
}

/// Color class per route id, from [`assign_route_colors`] (Req 7.3).
pub fn route_color_classes(ids: &[String]) -> BTreeMap<String, String> {
    assign_route_colors(ids).into_iter().map(|(id, color)| (id, color_class_for(&color))).collect()
}

/// Parses the island's `data-routes` attribute (space-separated ids) and
/// keeps only routes in the catalog, de-duplicated, in first-seen order.
pub fn parse_route_ids(attr: &str, catalog: &Catalog) -> Vec<String> {
    let mut seen = BTreeSet::new();
    attr.split_whitespace()
        .filter(|id| catalog.route(id).is_some() && seen.insert(*id))
        .map(str::to_owned)
        .collect()
}

/// One route as shown in the legend and station list.
#[derive(Debug, Clone, PartialEq)]
pub struct RouteEntry {
    pub id: String,
    /// "Tokyo – Shin-Osaka".
    pub label: String,
    pub train_name: String,
    pub color_class: String,
    /// Station ids and names in route order.
    pub stations: Vec<(String, String)>,
}

impl RouteEntry {
    pub fn origin(&self) -> &str {
        self.stations.first().map(|s| s.1.as_str()).unwrap_or_default()
    }
    pub fn destination(&self) -> &str {
        self.stations.last().map(|s| s.1.as_str()).unwrap_or_default()
    }
    pub fn station_names(&self) -> Vec<String> {
        self.stations.iter().map(|s| s.1.clone()).collect()
    }
}

/// Legend label of a route: train name prefixed when the map shows routes of
/// more than one train.
pub fn legend_label(entry: &RouteEntry, multiple_trains: bool) -> String {
    if multiple_trains {
        format!("{}: {}", entry.train_name, entry.label)
    } else {
        entry.label.clone()
    }
}

/// True when `entries` belong to more than one train.
pub fn has_multiple_trains(entries: &[RouteEntry]) -> bool {
    entries.iter().map(|e| e.train_name.as_str()).collect::<BTreeSet<_>>().len() > 1
}

/// Builds legend entries for `route_ids` (unknown ids are skipped).
pub fn build_route_entries(catalog: &Catalog, route_ids: &[String]) -> Vec<RouteEntry> {
    let classes = route_color_classes(route_ids);
    route_ids
        .iter()
        .filter_map(|id| catalog.route(id))
        .map(|r| {
            let stations: Vec<(String, String)> = r
                .station_ids
                .iter()
                .map(|s| (s.clone(), catalog.station(s).map(|x| x.name.clone()).unwrap_or_else(|| s.clone())))
                .collect();
            let origin = stations.first().map(|s| s.1.clone()).unwrap_or_default();
            let destination = stations.last().map(|s| s.1.clone()).unwrap_or_default();
            RouteEntry {
                id: r.id.clone(),
                label: format!("{origin} – {destination}"),
                train_name: catalog.train(&r.train_id).map(|t| t.name.clone()).unwrap_or_else(|| r.train_id.clone()),
                color_class: classes.get(&r.id).cloned().unwrap_or_else(|| "route-color-0".to_owned()),
                stations,
            }
        })
        .collect()
}

/// GeoJSON for each route (Req 7.1, 7.2, 7.5), in `route_ids` order.
pub fn route_collections(catalog: &Catalog, route_ids: &[String]) -> Vec<FeatureCollection> {
    let idx = StationIndex::new(catalog.stations());
    route_ids.iter().filter_map(|id| catalog.route(id)).map(|r| route_to_geojson(r, &idx)).collect()
}

/// Options passed to `TrainAtlasMap.routeGeometry`.
pub fn route_geometry_opts(url: &str, collections: &[FeatureCollection]) -> serde_json::Value {
    serde_json::json!({
        "url": url,
        "width": ROUTE_MAP_SIZE.0,
        "height": ROUTE_MAP_SIZE.1,
        "minSpan": ROUTE_MIN_SPAN_DEG,
        "routes": collections,
    })
}

// ---------------------------------------------------------------------------
// Legend state
// ---------------------------------------------------------------------------

/// How a route is drawn given the legend selection (Req 7.4).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Emphasis {
    /// No route selected.
    Normal,
    Emphasized,
    Muted,
}

impl Emphasis {
    pub fn class(self) -> &'static str {
        match self {
            Emphasis::Normal => "",
            Emphasis::Emphasized => "route-emphasized",
            Emphasis::Muted => "route-muted",
        }
    }
}

/// Legend selection: at most one emphasized route.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LegendState {
    pub selected: Option<String>,
}

impl LegendState {
    /// Selecting a route emphasizes it; selecting it again clears emphasis.
    pub fn toggle(&mut self, id: &str) {
        if self.selected.as_deref() == Some(id) {
            self.selected = None;
        } else {
            self.selected = Some(id.to_owned());
        }
    }

    pub fn is_pressed(&self, id: &str) -> bool {
        self.selected.as_deref() == Some(id)
    }

    pub fn emphasis(&self, id: &str) -> Emphasis {
        match &self.selected {
            None => Emphasis::Normal,
            Some(s) if s == id => Emphasis::Emphasized,
            Some(_) => Emphasis::Muted,
        }
    }

    /// Indices of `entries` in drawing order: the emphasized route last, so
    /// it is drawn on top.
    pub fn draw_order(&self, entries: &[RouteEntry]) -> Vec<usize> {
        let mut order: Vec<usize> = (0..entries.len()).collect();
        order.sort_by_key(|&i| self.is_pressed(&entries[i].id));
        order
    }
}

/// Class list of an SVG element of a route (`base` is `route-line` or
/// `route-station`).
pub fn route_element_class(base: &str, color_class: &str, emphasis: Emphasis) -> String {
    let e = emphasis.class();
    if e.is_empty() {
        format!("{base} {color_class}")
    } else {
        format!("{base} {color_class} {e}")
    }
}

// ---------------------------------------------------------------------------
// Projected model
// ---------------------------------------------------------------------------

/// One projected route returned by `routeGeometry`.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct ProjectedRoute {
    pub line: Option<String>,
    #[serde(default)]
    pub stations: Vec<Option<[f64; 2]>>,
}

/// Result of `TrainAtlasMap.routeGeometry`.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct RouteProjection {
    pub countries: Vec<ProjectedCountry>,
    pub routes: Vec<ProjectedRoute>,
}

/// A drawn station marker.
#[derive(Debug, Clone, PartialEq)]
pub struct StationMarker {
    pub name: String,
    pub x: f64,
    pub y: f64,
}

/// A drawn route: entry, line path, and station markers.
#[derive(Debug, Clone, PartialEq)]
pub struct DrawnRoute {
    pub entry: RouteEntry,
    pub line: Option<String>,
    pub stations: Vec<StationMarker>,
}

/// A station label, drawn once per station even when several routes stop there.
#[derive(Debug, Clone, PartialEq)]
pub struct StationLabel {
    pub name: String,
    pub x: f64,
    pub y: f64,
}

/// Everything the RouteMap island renders.
#[derive(Debug, Clone, PartialEq)]
pub struct RouteMapModel {
    /// Base map land shapes.
    pub land: Vec<String>,
    pub routes: Vec<DrawnRoute>,
    pub labels: Vec<StationLabel>,
}

/// Combines entries with projected geometry. `projection.routes[i]` belongs
/// to `entries[i]`; its stations follow the entry's stations in order.
pub fn build_route_model(projection: &RouteProjection, entries: &[RouteEntry]) -> RouteMapModel {
    let mut routes = Vec::with_capacity(entries.len());
    let mut labels = Vec::new();
    let mut labelled = BTreeSet::new();
    for (entry, projected) in entries.iter().zip(&projection.routes) {
        let mut stations = Vec::new();
        for ((id, name), xy) in entry.stations.iter().zip(&projected.stations) {
            let Some([x, y]) = *xy else { continue };
            stations.push(StationMarker { name: name.clone(), x, y });
            if labelled.insert(id.clone()) {
                labels.push(StationLabel { name: name.clone(), x, y });
            }
        }
        routes.push(DrawnRoute { entry: entry.clone(), line: projected.line.clone(), stations });
    }
    RouteMapModel { land: projection.countries.iter().map(|c| c.d.clone()).collect(), routes, labels }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalog_data::catalog;
    use atlas_core::geo::{FeatureProperties, Geometry};

    fn entry(id: &str, train: &str, stations: &[&str]) -> RouteEntry {
        RouteEntry {
            id: id.into(),
            label: format!("{} – {}", stations[0], stations[stations.len() - 1]),
            train_name: train.into(),
            color_class: "route-color-0".into(),
            stations: stations.iter().map(|s| (s.to_lowercase(), s.to_string())).collect(),
        }
    }

    #[test]
    fn color_classes_follow_the_core_palette_and_are_distinct() {
        assert_eq!(color_class_for(ROUTE_PALETTE[0]), "route-color-0");
        assert_eq!(color_class_for(&ROUTE_PALETTE[11].to_lowercase()), "route-color-11");
        assert_eq!(color_class_for("#000000"), "route-color-0");

        let ids: Vec<String> = (0..12).map(|i| format!("r{i:02}")).collect();
        let classes = route_color_classes(&ids);
        assert_eq!(classes.len(), 12);
        assert_eq!(classes.values().collect::<BTreeSet<_>>().len(), 12, "{classes:?}");
        let mut reversed = ids.clone();
        reversed.reverse();
        assert_eq!(route_color_classes(&reversed), classes, "independent of order");
    }

    #[test]
    fn css_color_classes_match_the_core_palette() {
        let css = include_str!("../../tailwind.css");
        for (i, color) in ROUTE_PALETTE.iter().enumerate() {
            let rule = format!(".route-color-{i} {{ --route-color: {}; }}", color.to_lowercase());
            assert!(css.contains(&rule), "missing `{rule}` in tailwind.css");
        }
    }

    #[test]
    fn legend_toggles_emphasis_and_clears_on_second_select() {
        let mut s = LegendState::default();
        assert_eq!(s.emphasis("a"), Emphasis::Normal);
        assert!(!s.is_pressed("a"));
        s.toggle("a");
        assert!(s.is_pressed("a") && !s.is_pressed("b"));
        assert_eq!(s.emphasis("a"), Emphasis::Emphasized);
        assert_eq!(s.emphasis("b"), Emphasis::Muted);
        s.toggle("b");
        assert_eq!((s.emphasis("a"), s.emphasis("b")), (Emphasis::Muted, Emphasis::Emphasized));
        s.toggle("b");
        assert_eq!(s.selected, None);
        assert_eq!(s.emphasis("a"), Emphasis::Normal);
    }

    #[test]
    fn emphasized_route_is_drawn_last() {
        let entries = vec![entry("a", "T", &["X", "Y"]), entry("b", "T", &["X", "Z"]), entry("c", "T", &["Y", "Z"])];
        let mut s = LegendState::default();
        assert_eq!(s.draw_order(&entries), [0, 1, 2]);
        s.toggle("a");
        assert_eq!(s.draw_order(&entries), [1, 2, 0]);
    }

    #[test]
    fn element_classes_combine_base_color_and_emphasis() {
        assert_eq!(route_element_class("route-line", "route-color-3", Emphasis::Normal), "route-line route-color-3");
        assert_eq!(
            route_element_class("route-station", "route-color-3", Emphasis::Muted),
            "route-station route-color-3 route-muted"
        );
        assert_eq!(
            route_element_class("route-line", "route-color-1", Emphasis::Emphasized),
            "route-line route-color-1 route-emphasized"
        );
    }

    #[test]
    fn route_ids_are_parsed_against_the_catalog() {
        let cat = catalog();
        let first = cat.routes()[0].id.clone();
        let attr = format!("  {first} nope {first} ");
        assert_eq!(parse_route_ids(&attr, cat), [first]);
        assert!(parse_route_ids("", cat).is_empty());
    }

    #[test]
    fn catalog_entries_and_geojson_cover_every_station_in_order() {
        let cat = catalog();
        let ids: Vec<String> = cat.routes().iter().map(|r| r.id.clone()).collect();
        let entries = build_route_entries(cat, &ids);
        let collections = route_collections(cat, &ids);
        assert_eq!(entries.len(), ids.len());
        assert_eq!(collections.len(), ids.len());
        for ((e, fc), r) in entries.iter().zip(&collections).zip(cat.routes()) {
            assert_eq!(e.stations.iter().map(|s| s.0.clone()).collect::<Vec<_>>(), r.station_ids);
            assert_eq!(e.label, format!("{} – {}", e.origin(), e.destination()));
            assert!(e.color_class.starts_with("route-color-"));
            let points: Vec<&str> = fc
                .features
                .iter()
                .filter_map(|f| match (&f.geometry, &f.properties) {
                    (Geometry::Point { .. }, FeatureProperties::Station { station_id, .. }) => Some(station_id.as_str()),
                    _ => None,
                })
                .collect();
            assert_eq!(points, r.station_ids.iter().map(String::as_str).collect::<Vec<_>>());
        }
        let opts = route_geometry_opts("/x.json", &collections);
        assert_eq!(opts["routes"].as_array().map(Vec::len), Some(ids.len()));
        assert_eq!(opts["width"], ROUTE_MAP_SIZE.0);
    }

    #[test]
    fn legend_labels_name_the_train_only_when_needed() {
        let one = vec![entry("a", "N700S", &["Tokyo", "Osaka"]), entry("b", "N700S", &["Tokyo", "Hakata"])];
        assert!(!has_multiple_trains(&one));
        assert_eq!(legend_label(&one[0], false), "Tokyo – Osaka");
        let two = vec![one[0].clone(), entry("c", "E5", &["Tokyo", "Aomori"])];
        assert!(has_multiple_trains(&two));
        assert_eq!(legend_label(&two[1], true), "E5: Tokyo – Aomori");
    }

    #[test]
    fn model_skips_unprojected_stations_and_labels_shared_stations_once() {
        let entries = vec![entry("a", "T", &["Paris", "Lille", "London"]), entry("b", "T", &["Paris", "Brussels"])];
        let projection = RouteProjection {
            countries: vec![ProjectedCountry { id: "250".into(), d: "M0,0Z".into(), area: 1.0, cx: None, cy: None }],
            routes: vec![
                ProjectedRoute {
                    line: Some("M1,1L2,2L3,3".into()),
                    stations: vec![Some([1.0, 1.0]), None, Some([3.0, 3.0])],
                },
                ProjectedRoute { line: None, stations: vec![Some([1.0, 1.0]), Some([4.0, 4.0])] },
            ],
        };
        let m = build_route_model(&projection, &entries);
        assert_eq!(m.land, ["M0,0Z"]);
        assert_eq!(m.routes.len(), 2);
        assert_eq!(m.routes[0].stations.iter().map(|s| s.name.as_str()).collect::<Vec<_>>(), ["Paris", "London"]);
        assert_eq!(m.routes[1].line, None);
        assert_eq!(m.labels.iter().map(|l| l.name.as_str()).collect::<Vec<_>>(), ["Paris", "London", "Brussels"]);
    }

    #[test]
    fn projection_json_from_the_js_module_deserializes() {
        let json = r#"{"countries":[{"id":"392","d":"M0,0Z","area":3.5,"cx":1,"cy":2}],
            "routes":[{"line":"M1,2L3,4","stations":[[1,2],null]}]}"#;
        let p: RouteProjection = serde_json::from_str(json).unwrap();
        assert_eq!(p.routes[0].stations, [Some([1.0, 2.0]), None]);
    }
}
