//! Map geometry helpers: route GeoJSON, route colors, and ISO numeric codes.
//!
//! - [`route_to_geojson`] turns a [`Route`] into a GeoJSON `FeatureCollection`
//!   (Req 7.1, 7.2, 7.5).
//! - [`assign_route_colors`] gives each route a distinct, accessible color
//!   (Req 7.3).
//! - [`iso_numeric_to_alpha2`] maps the numeric ids used by Natural Earth /
//!   world-atlas TopoJSON to catalog country codes (Req 6.1).

use std::collections::{BTreeMap, BTreeSet, HashMap};

use serde::{Deserialize, Serialize};

use crate::schema::{IsoAlpha2, Route, Station};

// ---------------------------------------------------------------------------
// Station index
// ---------------------------------------------------------------------------

/// Lookup of stations by id.
#[derive(Debug, Clone, Default)]
pub struct StationIndex {
    by_id: HashMap<String, Station>,
}

impl StationIndex {
    /// Builds an index from a slice of stations. If two stations share an id,
    /// the later one wins (the catalog validator rejects duplicates anyway).
    pub fn new(stations: &[Station]) -> Self {
        let by_id = stations.iter().map(|s| (s.id.clone(), s.clone())).collect();
        StationIndex { by_id }
    }

    pub fn get(&self, id: &str) -> Option<&Station> {
        self.by_id.get(id)
    }

    pub fn len(&self) -> usize {
        self.by_id.len()
    }

    pub fn is_empty(&self) -> bool {
        self.by_id.is_empty()
    }
}

impl From<&[Station]> for StationIndex {
    fn from(stations: &[Station]) -> Self {
        StationIndex::new(stations)
    }
}

// ---------------------------------------------------------------------------
// Minimal GeoJSON types
// ---------------------------------------------------------------------------

/// GeoJSON position `[longitude, latitude]` (RFC 7946 §3.1.1).
pub type Position = [f64; 2];

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type")]
pub enum Geometry {
    Point { coordinates: Position },
    LineString { coordinates: Vec<Position> },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum FeatureProperties {
    /// The route line.
    Route { route_id: String, train_id: String },
    /// One station marker; `order` is the 0-based position on the route.
    Station { route_id: String, station_id: String, name: String, country: IsoAlpha2, order: usize },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename = "Feature")]
pub struct Feature {
    pub geometry: Geometry,
    pub properties: FeatureProperties,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename = "FeatureCollection")]
pub struct FeatureCollection {
    pub features: Vec<Feature>,
}

/// Converts a route to GeoJSON: the first feature is one `LineString` through
/// the stations in route order, followed by one `Point` per station carrying
/// its id and name. Stations in every country are included, so a cross-border
/// route is drawn in full (Req 7.5).
///
/// Station ids missing from `idx` are skipped. A validated catalog never has
/// them (`validate_catalog` rejects dangling station references).
pub fn route_to_geojson(route: &Route, idx: &StationIndex) -> FeatureCollection {
    let stations: Vec<&Station> = route.station_ids.iter().filter_map(|id| idx.get(id)).collect();

    let mut features = Vec::with_capacity(stations.len() + 1);
    features.push(Feature {
        geometry: Geometry::LineString { coordinates: stations.iter().map(|s| [s.lon, s.lat]).collect() },
        properties: FeatureProperties::Route { route_id: route.id.clone(), train_id: route.train_id.clone() },
    });
    features.extend(stations.iter().enumerate().map(|(order, s)| Feature {
        geometry: Geometry::Point { coordinates: [s.lon, s.lat] },
        properties: FeatureProperties::Station {
            route_id: route.id.clone(),
            station_id: s.id.clone(),
            name: s.name.clone(),
            country: s.country.clone(),
            order,
        },
    }));
    FeatureCollection { features }
}

// ---------------------------------------------------------------------------
// Route colors
// ---------------------------------------------------------------------------

/// Background color of the land fill under route lines on the Route_Map.
/// Every palette entry has at least 3:1 contrast against it (WCAG 2.2 SC
/// 1.4.11 non-text contrast); see the unit tests.
pub const MAP_BACKGROUND: &str = "#F8FAFC";

/// Twelve route colors (Tailwind 700/800 shades), all ≥ 3:1 against
/// [`MAP_BACKGROUND`] and against white.
pub const ROUTE_PALETTE: [&str; 12] = [
    "#1D4ED8", // blue-700
    "#B91C1C", // red-700
    "#15803D", // green-700
    "#7E22CE", // purple-700
    "#C2410C", // orange-700
    "#0F766E", // teal-700
    "#BE185D", // pink-700
    "#A16207", // yellow-700
    "#4338CA", // indigo-700
    "#0369A1", // sky-700
    "#4D7C0F", // lime-700
    "#92400E", // amber-800
];

/// Assigns a palette color to each distinct id.
///
/// Ids are de-duplicated and sorted, then the i-th id gets
/// `ROUTE_PALETTE[i % 12]`. The result depends only on the set of ids, not
/// their input order. Up to 12 distinct ids get 12 distinct colors. Beyond
/// 12, colors repeat cyclically; the legend and station lists still tell
/// routes apart by name.
pub fn assign_route_colors(ids: &[String]) -> BTreeMap<String, String> {
    let unique: BTreeSet<&String> = ids.iter().collect();
    unique
        .into_iter()
        .enumerate()
        .map(|(i, id)| (id.clone(), ROUTE_PALETTE[i % ROUTE_PALETTE.len()].to_owned()))
        .collect()
}

// ---------------------------------------------------------------------------
// ISO 3166-1 numeric -> alpha-2
// ---------------------------------------------------------------------------

/// ISO 3166-1 numeric code to alpha-2 code, all 249 officially assigned codes.
const ISO_NUMERIC_ALPHA2: &[(u16, &str)] = &[
    (4, "AF"), (8, "AL"), (10, "AQ"), (12, "DZ"), (16, "AS"), (20, "AD"), (24, "AO"), (28, "AG"),
    (31, "AZ"), (32, "AR"), (36, "AU"), (40, "AT"), (44, "BS"), (48, "BH"), (50, "BD"), (51, "AM"),
    (52, "BB"), (56, "BE"), (60, "BM"), (64, "BT"), (68, "BO"), (70, "BA"), (72, "BW"), (74, "BV"),
    (76, "BR"), (84, "BZ"), (86, "IO"), (90, "SB"), (92, "VG"), (96, "BN"), (100, "BG"), (104, "MM"),
    (108, "BI"), (112, "BY"), (116, "KH"), (120, "CM"), (124, "CA"), (132, "CV"), (136, "KY"),
    (140, "CF"), (144, "LK"), (148, "TD"), (152, "CL"), (156, "CN"), (158, "TW"), (162, "CX"),
    (166, "CC"), (170, "CO"), (174, "KM"), (175, "YT"), (178, "CG"), (180, "CD"), (184, "CK"),
    (188, "CR"), (191, "HR"), (192, "CU"), (196, "CY"), (203, "CZ"), (204, "BJ"), (208, "DK"),
    (212, "DM"), (214, "DO"), (218, "EC"), (222, "SV"), (226, "GQ"), (231, "ET"), (232, "ER"),
    (233, "EE"), (234, "FO"), (238, "FK"), (239, "GS"), (242, "FJ"), (246, "FI"), (248, "AX"),
    (250, "FR"), (254, "GF"), (258, "PF"), (260, "TF"), (262, "DJ"), (266, "GA"), (268, "GE"),
    (270, "GM"), (275, "PS"), (276, "DE"), (288, "GH"), (292, "GI"), (296, "KI"), (300, "GR"),
    (304, "GL"), (308, "GD"), (312, "GP"), (316, "GU"), (320, "GT"), (324, "GN"), (328, "GY"),
    (332, "HT"), (334, "HM"), (336, "VA"), (340, "HN"), (344, "HK"), (348, "HU"), (352, "IS"),
    (356, "IN"), (360, "ID"), (364, "IR"), (368, "IQ"), (372, "IE"), (376, "IL"), (380, "IT"),
    (384, "CI"), (388, "JM"), (392, "JP"), (398, "KZ"), (400, "JO"), (404, "KE"), (408, "KP"),
    (410, "KR"), (414, "KW"), (417, "KG"), (418, "LA"), (422, "LB"), (426, "LS"), (428, "LV"),
    (430, "LR"), (434, "LY"), (438, "LI"), (440, "LT"), (442, "LU"), (446, "MO"), (450, "MG"),
    (454, "MW"), (458, "MY"), (462, "MV"), (466, "ML"), (470, "MT"), (474, "MQ"), (478, "MR"),
    (480, "MU"), (484, "MX"), (492, "MC"), (496, "MN"), (498, "MD"), (499, "ME"), (500, "MS"),
    (504, "MA"), (508, "MZ"), (512, "OM"), (516, "NA"), (520, "NR"), (524, "NP"), (528, "NL"),
    (531, "CW"), (533, "AW"), (534, "SX"), (535, "BQ"), (540, "NC"), (548, "VU"), (554, "NZ"),
    (558, "NI"), (562, "NE"), (566, "NG"), (570, "NU"), (574, "NF"), (578, "NO"), (580, "MP"),
    (581, "UM"), (583, "FM"), (584, "MH"), (585, "PW"), (586, "PK"), (591, "PA"), (598, "PG"),
    (600, "PY"), (604, "PE"), (608, "PH"), (612, "PN"), (616, "PL"), (620, "PT"), (624, "GW"),
    (626, "TL"), (630, "PR"), (634, "QA"), (638, "RE"), (642, "RO"), (643, "RU"), (646, "RW"),
    (652, "BL"), (654, "SH"), (659, "KN"), (660, "AI"), (662, "LC"), (663, "MF"), (666, "PM"),
    (670, "VC"), (674, "SM"), (678, "ST"), (682, "SA"), (686, "SN"), (688, "RS"), (690, "SC"),
    (694, "SL"), (702, "SG"), (703, "SK"), (704, "VN"), (705, "SI"), (706, "SO"), (710, "ZA"),
    (716, "ZW"), (724, "ES"), (728, "SS"), (729, "SD"), (732, "EH"), (740, "SR"), (744, "SJ"),
    (748, "SZ"), (752, "SE"), (756, "CH"), (760, "SY"), (762, "TJ"), (764, "TH"), (768, "TG"),
    (772, "TK"), (776, "TO"), (780, "TT"), (784, "AE"), (788, "TN"), (792, "TR"), (795, "TM"),
    (796, "TC"), (798, "TV"), (800, "UG"), (804, "UA"), (807, "MK"), (818, "EG"), (826, "GB"),
    (831, "GG"), (832, "JE"), (833, "IM"), (834, "TZ"), (840, "US"), (850, "VI"), (854, "BF"),
    (858, "UY"), (860, "UZ"), (862, "VE"), (876, "WF"), (882, "WS"), (887, "YE"), (894, "ZM"),
];

/// Maps an ISO 3166-1 numeric code to its alpha-2 code.
///
/// Accepts the zero-padded three-digit ids used in world-atlas TopoJSON
/// (`"004"`, `"392"`) as well as unpadded forms (`"4"`), with surrounding
/// whitespace ignored. Returns `None` for non-numeric input, values longer
/// than three digits, and unassigned codes such as Natural Earth's `"-99"`.
pub fn iso_numeric_to_alpha2(n: &str) -> Option<IsoAlpha2> {
    let n = n.trim();
    if n.is_empty() || n.len() > 3 || !n.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let code: u16 = n.parse().ok()?;
    ISO_NUMERIC_ALPHA2
        .binary_search_by_key(&code, |&(num, _)| num)
        .ok()
        .and_then(|i| IsoAlpha2::parse(ISO_NUMERIC_ALPHA2[i].1).ok())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn station(id: &str, country: &str, lat: f64, lon: f64) -> Station {
        Station { id: id.into(), name: format!("{id} Central"), country: IsoAlpha2::parse(country).unwrap(), lat, lon }
    }

    fn route(id: &str, stations: &[&str]) -> Route {
        Route {
            id: id.into(),
            train_id: "eurostar".into(),
            station_ids: stations.iter().map(|s| s.to_string()).collect(),
            typical_duration_min: Some(136),
        }
    }

    #[test]
    fn geojson_has_line_in_order_and_point_per_station_across_borders() {
        let stations = [
            station("brussels", "BE", 50.8355, 4.3363),
            station("london", "GB", 51.5319, -0.1263),
            station("lille", "FR", 50.6393, 3.0756),
        ];
        let idx = StationIndex::new(&stations);
        let fc = route_to_geojson(&route("lon-bru", &["london", "lille", "brussels"]), &idx);

        assert_eq!(fc.features.len(), 4);
        assert_eq!(
            fc.features[0].geometry,
            Geometry::LineString { coordinates: vec![[-0.1263, 51.5319], [3.0756, 50.6393], [4.3363, 50.8355]] }
        );
        let names: Vec<_> = fc.features[1..]
            .iter()
            .map(|f| match &f.properties {
                FeatureProperties::Station { name, order, .. } => (name.clone(), *order),
                _ => panic!("expected station"),
            })
            .collect();
        assert_eq!(
            names,
            vec![("london Central".into(), 0), ("lille Central".into(), 1), ("brussels Central".into(), 2)]
        );
        assert_eq!(fc.features[1].geometry, Geometry::Point { coordinates: [-0.1263, 51.5319] });
    }

    #[test]
    fn geojson_serializes_as_rfc7946() {
        let stations = [station("a", "JP", 35.0, 139.0), station("b", "JP", 34.0, 135.0)];
        let fc = route_to_geojson(&route("r", &["a", "b"]), &StationIndex::new(&stations));
        let v = serde_json::to_value(&fc).unwrap();
        assert_eq!(v["type"], "FeatureCollection");
        assert_eq!(v["features"][0]["type"], "Feature");
        assert_eq!(v["features"][0]["geometry"]["type"], "LineString");
        assert_eq!(v["features"][0]["geometry"]["coordinates"][0], serde_json::json!([139.0, 35.0]));
        assert_eq!(v["features"][1]["geometry"]["type"], "Point");
        assert_eq!(v["features"][1]["properties"]["kind"], "station");
        assert_eq!(v["features"][1]["properties"]["station_id"], "a");
        let back: FeatureCollection = serde_json::from_value(v).unwrap();
        assert_eq!(back, fc);
    }

    #[test]
    fn geojson_skips_unknown_station_ids() {
        let stations = [station("a", "JP", 35.0, 139.0), station("b", "JP", 34.0, 135.0)];
        let fc = route_to_geojson(&route("r", &["a", "ghost", "b"]), &StationIndex::new(&stations));
        assert_eq!(fc.features.len(), 3);
    }

    fn relative_luminance(hex: &str) -> f64 {
        let hex = hex.trim_start_matches('#');
        let ch = |i: usize| {
            let c = u8::from_str_radix(&hex[i..i + 2], 16).unwrap() as f64 / 255.0;
            if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
        };
        0.2126 * ch(0) + 0.7152 * ch(2) + 0.0722 * ch(4)
    }

    fn contrast(a: &str, b: &str) -> f64 {
        let (la, lb) = (relative_luminance(a), relative_luminance(b));
        (la.max(lb) + 0.05) / (la.min(lb) + 0.05)
    }

    #[test]
    fn palette_meets_non_text_contrast() {
        for c in ROUTE_PALETTE {
            let r = contrast(c, MAP_BACKGROUND);
            assert!(r >= 3.0, "{c} has contrast {r:.2} against {MAP_BACKGROUND}");
            assert!(contrast(c, "#FFFFFF") >= 3.0, "{c} vs white");
        }
        assert!((contrast("#000000", "#FFFFFF") - 21.0).abs() < 1e-9);
    }

    #[test]
    fn palette_entries_are_unique() {
        let set: BTreeSet<_> = ROUTE_PALETTE.iter().map(|c| c.to_ascii_uppercase()).collect();
        assert_eq!(set.len(), ROUTE_PALETTE.len());
    }

    #[test]
    fn colors_distinct_up_to_twelve_and_deterministic() {
        let ids: Vec<String> = (0..12).map(|i| format!("route-{i:02}")).collect();
        let colors = assign_route_colors(&ids);
        assert_eq!(colors.len(), 12);
        let distinct: BTreeSet<_> = colors.values().collect();
        assert_eq!(distinct.len(), 12);

        let mut shuffled = ids.clone();
        shuffled.reverse();
        shuffled.push(ids[3].clone());
        assert_eq!(assign_route_colors(&shuffled), colors);
    }

    #[test]
    fn colors_cycle_beyond_twelve() {
        let ids: Vec<String> = (0..14).map(|i| format!("r{i:02}")).collect();
        let colors = assign_route_colors(&ids);
        assert_eq!(colors.len(), 14);
        assert_eq!(colors["r12"], ROUTE_PALETTE[0]);
        assert_eq!(colors["r13"], ROUTE_PALETTE[1]);
        assert!(assign_route_colors(&[]).is_empty());
    }

    #[test]
    fn iso_table_is_sorted_unique_and_complete() {
        assert_eq!(ISO_NUMERIC_ALPHA2.len(), 249);
        assert!(ISO_NUMERIC_ALPHA2.windows(2).all(|w| w[0].0 < w[1].0));
        let alpha: BTreeSet<_> = ISO_NUMERIC_ALPHA2.iter().map(|&(_, a)| a).collect();
        assert_eq!(alpha.len(), 249);
        assert!(ISO_NUMERIC_ALPHA2.iter().all(|&(_, a)| IsoAlpha2::parse(a).is_ok()));
    }

    #[test]
    fn iso_numeric_lookup() {
        let a2 = |s: &str| iso_numeric_to_alpha2(s).map(|c| c.as_str().to_owned());
        assert_eq!(a2("392").as_deref(), Some("JP"));
        assert_eq!(a2("004").as_deref(), Some("AF"));
        assert_eq!(a2("4").as_deref(), Some("AF"));
        assert_eq!(a2("04").as_deref(), Some("AF"));
        assert_eq!(a2("250").as_deref(), Some("FR"));
        assert_eq!(a2("826").as_deref(), Some("GB"));
        assert_eq!(a2("840").as_deref(), Some("US"));
        assert_eq!(a2("356").as_deref(), Some("IN"));
        assert_eq!(a2("156").as_deref(), Some("CN"));
        assert_eq!(a2(" 276 ").as_deref(), Some("DE"));
        assert_eq!(a2("-99"), None);
        assert_eq!(a2("999"), None);
        assert_eq!(a2("0392"), None);
        assert_eq!(a2(""), None);
        assert_eq!(a2("abc"), None);
    }
}
