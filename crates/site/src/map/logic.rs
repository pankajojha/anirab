//! Pure logic behind the WorldMap and CountryMap islands: which countries are
//! highlighted, keyboard focus order, tooltip text and placement. No DOM or
//! JS here, so it is unit tested on the host.

use std::cmp::Ordering;

use atlas_core::catalog::{Catalog, CountryIndexEntry};
use atlas_core::geo::iso_numeric_to_alpha2;
use serde::Deserialize;

use crate::routes::country_path;

/// World map SVG size in user units (`viewBox`).
pub const WORLD_SIZE: (f64, f64) = (960.0, 500.0);
/// Country_Page map SVG size in user units.
pub const COUNTRY_SIZE: (f64, f64) = (960.0, 600.0);
/// Countries whose projected area is below this (user units²) are hard to
/// see and hit, so they get a focusable marker instead (Req 6.1, 6.5).
pub const SMALL_AREA: f64 = 40.0;
/// Marker radius in user units at zoom level 1.
pub const MARKER_RADIUS: f64 = 5.0;

// ---------------------------------------------------------------------------
// Data returned by `TrainAtlasMap.geometry()` (assets/js/map.js)
// ---------------------------------------------------------------------------

/// One projected country from the TopoJSON. `id` is the ISO 3166-1 numeric
/// code used by world-atlas (may be empty for disputed areas).
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct ProjectedCountry {
    pub id: String,
    /// SVG path data.
    pub d: String,
    /// Projected area in user units².
    pub area: f64,
    /// Centroid of the largest polygon, in user units.
    pub cx: Option<f64>,
    pub cy: Option<f64>,
}

/// Result of projecting the map geometry plus the requested extra points.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Projection {
    pub countries: Vec<ProjectedCountry>,
    /// Projected `[x, y]` for each requested `[lon, lat]` point, same order.
    #[serde(default)]
    pub points: Vec<Option<[f64; 2]>>,
}

// ---------------------------------------------------------------------------
// Text
// ---------------------------------------------------------------------------

fn count(n: usize, singular: &str, plural: &str) -> String {
    format!("{n} {}", if n == 1 { singular } else { plural })
}

/// Tooltip text and accessible name for a highlighted country (Req 6.2):
/// `"Japan: 5 trains, 1 in development"`.
pub fn country_summary(entry: &CountryIndexEntry) -> String {
    format!(
        "{}: {}, {} in development",
        entry.name,
        count(entry.train_count, "train", "trains"),
        entry.project_count
    )
}

// ---------------------------------------------------------------------------
// Highlighted set
// ---------------------------------------------------------------------------

/// The index entry a TopoJSON feature should be highlighted as, if any: its
/// ISO numeric id maps to an alpha-2 code that is in the country index
/// (countries with at least one Train or Development_Project, Req 6.1).
pub fn highlighted_entry<'a>(numeric_id: &str, index: &'a [CountryIndexEntry]) -> Option<&'a CountryIndexEntry> {
    let code = iso_numeric_to_alpha2(numeric_id)?;
    index.iter().find(|e| e.code == code)
}

/// Mean `[lon, lat]` of a country's catalog stations. Used to place a marker
/// for a country the TopoJSON does not include (e.g. small states at 110m).
pub fn station_centroid(catalog: &Catalog, code: &str) -> Option<[f64; 2]> {
    let (mut lon, mut lat, mut n) = (0.0, 0.0, 0usize);
    for s in catalog.stations().iter().filter(|s| s.country.as_str() == code) {
        lon += s.lon;
        lat += s.lat;
        n += 1;
    }
    (n > 0).then(|| [lon / n as f64, lat / n as f64])
}

/// A keyboard-focusable highlighted country on the World_Map.
#[derive(Debug, Clone, PartialEq)]
pub struct MapTarget {
    /// Catalog alpha-2 code (upper case).
    pub code: String,
    /// Tooltip text and accessible name.
    pub label: String,
    /// Country_Page URL.
    pub href: String,
    /// Anchor point in user units (centroid or marker position).
    pub x: f64,
    pub y: f64,
    /// Drawn and focused as a marker instead of the country shape.
    pub marker: bool,
}

/// How one country shape is drawn.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PathRole {
    /// Not in the country index.
    Land,
    /// Highlighted; the shape itself is the focusable control for `target`.
    Target(usize),
    /// Highlighted but too small to hit; `target` is drawn as a marker.
    HighlightOnly(usize),
}

#[derive(Debug, Clone, PartialEq)]
pub struct MapPath {
    pub d: String,
    pub role: PathRole,
}

/// Everything the WorldMap island renders.
#[derive(Debug, Clone, PartialEq)]
pub struct WorldModel {
    pub paths: Vec<MapPath>,
    /// Focusable targets in keyboard focus order.
    pub targets: Vec<MapTarget>,
}

/// Builds the world map model from projected geometry.
///
/// `projection.points[i]` is the fallback marker position for `index[i]`
/// (see [`station_centroid`]); it is used only when the country has no shape
/// with a centroid. Countries with neither are left to the text country list.
pub fn build_world_model(projection: &Projection, index: &[CountryIndexEntry]) -> WorldModel {
    let mut targets = Vec::new();
    let mut shape_of = Vec::new(); // (target position before sorting, path index)
    for (i, entry) in index.iter().enumerate() {
        let code = entry.code.as_str();
        let shape = projection
            .countries
            .iter()
            .enumerate()
            .filter(|(_, c)| iso_numeric_to_alpha2(&c.id).is_some_and(|a| a.as_str() == code))
            .max_by(|(_, a), (_, b)| a.area.total_cmp(&b.area));
        let anchor = match shape {
            Some((pi, c)) => match (c.cx, c.cy) {
                (Some(x), Some(y)) => Some((x, y, c.area < SMALL_AREA, Some(pi))),
                _ => fallback_point(projection, i).map(|(x, y)| (x, y, true, Some(pi))),
            },
            None => fallback_point(projection, i).map(|(x, y)| (x, y, true, None)),
        };
        let Some((x, y, marker, path_index)) = anchor else { continue };
        if let Some(pi) = path_index {
            shape_of.push((targets.len(), pi));
        }
        targets.push(MapTarget {
            code: code.to_owned(),
            label: country_summary(entry),
            href: country_path(code),
            x,
            y,
            marker,
        });
    }

    let order = focus_order(&targets);
    let mut new_pos = vec![0; targets.len()];
    for (pos, &old) in order.iter().enumerate() {
        new_pos[old] = pos;
    }
    let sorted: Vec<MapTarget> = order.iter().map(|&i| targets[i].clone()).collect();

    let mut paths: Vec<MapPath> =
        projection.countries.iter().map(|c| MapPath { d: c.d.clone(), role: PathRole::Land }).collect();
    for (old, pi) in shape_of {
        let t = new_pos[old];
        paths[pi].role = if sorted[t].marker { PathRole::HighlightOnly(t) } else { PathRole::Target(t) };
    }
    WorldModel { paths, targets: sorted }
}

fn fallback_point(projection: &Projection, i: usize) -> Option<(f64, f64)> {
    projection.points.get(i).copied().flatten().map(|[x, y]| (x, y))
}

// ---------------------------------------------------------------------------
// Keyboard focus
// ---------------------------------------------------------------------------

/// Keyboard focus order of targets: west to east, then north to south, then
/// by code. Returns indices into `targets`.
pub fn focus_order(targets: &[MapTarget]) -> Vec<usize> {
    let mut order: Vec<usize> = (0..targets.len()).collect();
    order.sort_by(|&a, &b| {
        let (ta, tb) = (&targets[a], &targets[b]);
        cmp_f64(ta.x, tb.x).then_with(|| cmp_f64(ta.y, tb.y)).then_with(|| ta.code.cmp(&tb.code))
    });
    order
}

fn cmp_f64(a: f64, b: f64) -> Ordering {
    a.total_cmp(&b)
}

/// A key that moves focus between highlighted countries (Req 6.5).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FocusMove {
    Next,
    Previous,
    First,
    Last,
}

/// Maps a `KeyboardEvent.key` value to a focus move.
pub fn focus_move_for_key(key: &str) -> Option<FocusMove> {
    match key {
        "ArrowRight" | "ArrowDown" => Some(FocusMove::Next),
        "ArrowLeft" | "ArrowUp" => Some(FocusMove::Previous),
        "Home" => Some(FocusMove::First),
        "End" => Some(FocusMove::Last),
        _ => None,
    }
}

/// Index to focus after `mv` from `current` among `len` targets. Next and
/// Previous wrap around. `None` when there are no targets.
pub fn next_focus(len: usize, current: usize, mv: FocusMove) -> Option<usize> {
    if len == 0 {
        return None;
    }
    let current = current.min(len - 1);
    Some(match mv {
        FocusMove::Next => (current + 1) % len,
        FocusMove::Previous => (current + len - 1) % len,
        FocusMove::First => 0,
        FocusMove::Last => len - 1,
    })
}

/// DOM id of the focusable element for the target at `index` in focus order.
pub fn target_dom_id(prefix: &str, index: usize) -> String {
    format!("{prefix}-{index}")
}

// ---------------------------------------------------------------------------
// Country_Page map
// ---------------------------------------------------------------------------

/// Everything the CountryMap island renders (Req 6.4).
#[derive(Debug, Clone, PartialEq)]
pub struct CountryModel {
    /// Path data and whether the shape is the selected country.
    pub paths: Vec<(String, bool)>,
    /// Marker position when the selected country is small or has no shape.
    pub marker: Option<(f64, f64)>,
}

/// Builds the Country_Page map model: shapes whose ISO numeric id maps to
/// `code` are selected, all others are de-emphasized. `projection.points[0]`
/// is the fallback marker position (see [`station_centroid`]).
pub fn build_country_model(projection: &Projection, code: &str) -> CountryModel {
    let is_selected = |c: &ProjectedCountry| iso_numeric_to_alpha2(&c.id).is_some_and(|a| a.as_str() == code);
    let paths = projection.countries.iter().map(|c| (c.d.clone(), is_selected(c))).collect();
    let main = projection.countries.iter().filter(|c| is_selected(c)).max_by(|a, b| a.area.total_cmp(&b.area));
    let marker = match main {
        Some(c) if c.area >= SMALL_AREA => None,
        Some(ProjectedCountry { cx: Some(x), cy: Some(y), .. }) => Some((*x, *y)),
        _ => fallback_point(projection, 0),
    };
    CountryModel { paths, marker }
}

// ---------------------------------------------------------------------------
// Zoom and tooltip geometry
// ---------------------------------------------------------------------------

/// d3-zoom transform `(k, x, y)`: screen = point * k + (x, y).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ZoomTransform {
    pub k: f64,
    pub x: f64,
    pub y: f64,
}

impl Default for ZoomTransform {
    fn default() -> Self {
        ZoomTransform { k: 1.0, x: 0.0, y: 0.0 }
    }
}

impl ZoomTransform {
    pub fn apply(&self, (px, py): (f64, f64)) -> (f64, f64) {
        (px * self.k + self.x, py * self.k + self.y)
    }

    /// Marker radius inside the zoomed layer, so markers keep a constant
    /// on-screen size.
    pub fn marker_radius(&self) -> f64 {
        MARKER_RADIUS / self.k.max(1e-6)
    }
}

/// Tooltip box in SVG user units.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TooltipBox {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
    pub font_size: f64,
    /// Text baseline position.
    pub text_x: f64,
    pub text_y: f64,
}

/// Places a tooltip for `text_chars` characters above the anchor (below when
/// there is no room), clamped inside the `view` box. `unit_scale` is SVG
/// user units per CSS pixel, so the tooltip renders at a constant 13 px.
pub fn tooltip_box(anchor: (f64, f64), text_chars: usize, view: (f64, f64), unit_scale: f64) -> TooltipBox {
    let s = if unit_scale.is_finite() && unit_scale > 0.0 { unit_scale } else { 1.0 };
    let font_size = 13.0 * s;
    let pad = 8.0 * s;
    let gap = 10.0 * s;
    let margin = 4.0 * s;
    let width = (text_chars as f64 * 7.0 * s + 2.0 * pad).min(view.0 - 2.0 * margin).max(0.0);
    let height = font_size + 2.0 * pad;
    let x = (anchor.0 - width / 2.0).clamp(margin, (view.0 - width - margin).max(margin));
    let above = anchor.1 - gap - height;
    let y = if above >= margin { above } else { (anchor.1 + gap).min((view.1 - height - margin).max(margin)) };
    TooltipBox { x, y, width, height, font_size, text_x: x + pad, text_y: y + pad + font_size * 0.8 }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalog_data::catalog;
    use atlas_core::catalog::build_country_index;
    use atlas_core::schema::IsoAlpha2;

    fn entry(code: &str, name: &str, trains: usize, projects: usize) -> CountryIndexEntry {
        CountryIndexEntry {
            code: IsoAlpha2::parse(code).unwrap(),
            name: name.into(),
            flag: format!("/assets/flags/{}.svg", code.to_lowercase()),
            train_count: trains,
            project_count: projects,
        }
    }

    fn shape(id: &str, area: f64, cx: f64, cy: f64) -> ProjectedCountry {
        ProjectedCountry { id: id.into(), d: format!("M{cx},{cy}Z"), area, cx: Some(cx), cy: Some(cy) }
    }

    fn target(code: &str, x: f64, y: f64) -> MapTarget {
        MapTarget { code: code.into(), label: code.into(), href: country_path(code), x, y, marker: false }
    }

    #[test]
    fn summary_text_uses_counts_and_plurals() {
        assert_eq!(country_summary(&entry("JP", "Japan", 5, 1)), "Japan: 5 trains, 1 in development");
        assert_eq!(country_summary(&entry("CH", "Switzerland", 1, 0)), "Switzerland: 1 train, 0 in development");
    }

    #[test]
    fn highlighted_entry_maps_numeric_ids_through_the_index() {
        let index = vec![entry("JP", "Japan", 2, 0)];
        assert_eq!(highlighted_entry("392", &index).map(|e| e.name.as_str()), Some("Japan"));
        assert!(highlighted_entry("250", &index).is_none(), "France is not in this index");
        assert!(highlighted_entry("", &index).is_none());
        assert!(highlighted_entry("999", &index).is_none());
    }

    #[test]
    fn every_catalog_country_with_trains_is_highlighted_by_its_numeric_id() {
        let cat = catalog();
        let index = build_country_index(cat);
        assert!(!index.is_empty());
        for e in &index {
            let numeric = &cat.country(e.code.as_str()).unwrap().iso_numeric;
            assert_eq!(highlighted_entry(numeric, &index), Some(e), "{}", e.code.as_str());
        }
    }

    #[test]
    fn world_model_highlights_index_countries_only_and_orders_focus_west_to_east() {
        let index = vec![entry("JP", "Japan", 2, 0), entry("FR", "France", 3, 1), entry("CH", "Switzerland", 1, 0)];
        let projection = Projection {
            countries: vec![
                shape("392", 900.0, 800.0, 150.0), // JP
                shape("250", 50.0, 470.0, 120.0),  // FR (dropped polygon: smaller)
                shape("250", 600.0, 480.0, 110.0), // FR mainland
                shape("756", 12.0, 490.0, 112.0),  // CH, small
                shape("124", 9000.0, 200.0, 80.0), // CA, not in index
            ],
            points: vec![None, None, None],
        };
        let m = build_world_model(&projection, &index);
        let codes: Vec<&str> = m.targets.iter().map(|t| t.code.as_str()).collect();
        assert_eq!(codes, ["FR", "CH", "JP"]);
        assert_eq!((m.targets[0].x, m.targets[0].y), (480.0, 110.0), "largest shape's centroid");
        assert!(m.targets[1].marker && !m.targets[0].marker && !m.targets[2].marker);
        assert_eq!(m.targets[2].href, "/country/jp");
        assert_eq!(m.targets[2].label, "Japan: 2 trains, 0 in development");
        let roles: Vec<PathRole> = m.paths.iter().map(|p| p.role).collect();
        assert_eq!(
            roles,
            [PathRole::Target(2), PathRole::Land, PathRole::Target(0), PathRole::HighlightOnly(1), PathRole::Land]
        );
    }

    #[test]
    fn countries_without_a_shape_use_the_fallback_marker_or_are_skipped() {
        let index = vec![entry("SG", "Singapore", 1, 0), entry("LU", "Luxembourg", 1, 0)];
        let projection = Projection { countries: vec![], points: vec![Some([700.0, 260.0]), None] };
        let m = build_world_model(&projection, &index);
        assert_eq!(m.targets.len(), 1);
        assert_eq!(m.targets[0].code, "SG");
        assert!(m.targets[0].marker);
        assert!(m.paths.is_empty());
    }

    #[test]
    fn focus_order_breaks_ties_by_latitude_then_code() {
        let t = vec![target("B", 10.0, 5.0), target("A", 10.0, 5.0), target("C", 10.0, 1.0), target("D", 0.0, 9.0)];
        assert_eq!(focus_order(&t), [3, 2, 1, 0]);
    }

    #[test]
    fn arrow_keys_move_and_wrap() {
        assert_eq!(focus_move_for_key("ArrowRight"), Some(FocusMove::Next));
        assert_eq!(focus_move_for_key("ArrowDown"), Some(FocusMove::Next));
        assert_eq!(focus_move_for_key("ArrowLeft"), Some(FocusMove::Previous));
        assert_eq!(focus_move_for_key("ArrowUp"), Some(FocusMove::Previous));
        assert_eq!(focus_move_for_key("Home"), Some(FocusMove::First));
        assert_eq!(focus_move_for_key("End"), Some(FocusMove::Last));
        assert_eq!(focus_move_for_key("Enter"), None);
        assert_eq!(next_focus(3, 2, FocusMove::Next), Some(0));
        assert_eq!(next_focus(3, 0, FocusMove::Previous), Some(2));
        assert_eq!(next_focus(3, 1, FocusMove::Next), Some(2));
        assert_eq!(next_focus(3, 1, FocusMove::First), Some(0));
        assert_eq!(next_focus(3, 1, FocusMove::Last), Some(2));
        assert_eq!(next_focus(0, 0, FocusMove::Next), None);
        assert_eq!(next_focus(1, 0, FocusMove::Next), Some(0));
    }

    #[test]
    fn zoom_transform_and_marker_radius() {
        let z = ZoomTransform { k: 2.0, x: -100.0, y: 10.0 };
        assert_eq!(z.apply((100.0, 50.0)), (100.0, 110.0));
        assert_eq!(z.marker_radius(), MARKER_RADIUS / 2.0);
        assert_eq!(ZoomTransform::default().marker_radius(), MARKER_RADIUS);
    }

    #[test]
    fn tooltip_stays_inside_the_view() {
        let view = WORLD_SIZE;
        let mid = tooltip_box((480.0, 250.0), 20, view, 1.0);
        assert!(mid.y + mid.height <= 250.0, "above the anchor");
        assert!((mid.x + mid.width / 2.0 - 480.0).abs() < 1e-9, "centered");
        for anchor in [(0.0, 0.0), (960.0, 0.0), (0.0, 500.0), (960.0, 500.0), (5.0, 3.0)] {
            for scale in [0.5, 1.0, 3.0] {
                let b = tooltip_box(anchor, 40, view, scale);
                assert!(b.x >= 0.0 && b.x + b.width <= view.0 + 1e-9, "{anchor:?} {scale}: {b:?}");
                assert!(b.y >= 0.0 && b.y + b.height <= view.1 + 1e-9, "{anchor:?} {scale}: {b:?}");
            }
        }
        let top = tooltip_box((480.0, 5.0), 10, view, 1.0);
        assert!(top.y > 5.0, "flips below near the top edge");
        assert_eq!(tooltip_box((1.0, 1.0), 10, view, f64::NAN).font_size, 13.0);
    }

    #[test]
    fn dom_ids_use_the_focus_index() {
        assert_eq!(target_dom_id("world-map-t", 3), "world-map-t-3");
    }

    #[test]
    fn country_model_selects_only_the_country_and_marks_small_ones() {
        let big = Projection {
            countries: vec![shape("392", 900.0, 800.0, 150.0), shape("410", 300.0, 700.0, 160.0)],
            points: vec![Some([1.0, 2.0])],
        };
        let m = build_country_model(&big, "JP");
        assert_eq!(m.paths.iter().map(|p| p.1).collect::<Vec<_>>(), [true, false]);
        assert_eq!(m.marker, None);

        let small = Projection { countries: vec![shape("756", 12.0, 490.0, 112.0)], points: vec![None] };
        assert_eq!(build_country_model(&small, "CH").marker, Some((490.0, 112.0)));

        let missing = Projection { countries: vec![shape("392", 900.0, 1.0, 1.0)], points: vec![Some([5.0, 6.0])] };
        let m = build_country_model(&missing, "SG");
        assert!(m.paths.iter().all(|p| !p.1));
        assert_eq!(m.marker, Some((5.0, 6.0)));
    }
}
