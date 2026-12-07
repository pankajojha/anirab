//! Property 9: Route geometry preserves every station in order.
mod common;
use std::collections::BTreeSet;

use atlas_core::catalog::validate_catalog;
use atlas_core::geo::{route_to_geojson, FeatureProperties, Geometry, StationIndex};
use common::strategies::*;
use proptest::prelude::*;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(256))]
    // Feature: world-train-atlas, Property 9
    /// **Validates: Requirements 7.1, 7.2, 7.5**
    #[test]
    fn route_geometry_preserves_every_station_in_order(
        raw in arb_raw_catalog_with_trains(1)
            .prop_filter("needs at least one route", |raw| !raw.routes.is_empty()),
    ) {
        let catalog = validate_catalog(&raw)
            .unwrap_or_else(|e| panic!("generated catalog is invalid: {e:#?}"));
        let idx = StationIndex::new(catalog.stations());
        prop_assert!(!catalog.routes().is_empty());

        for route in catalog.routes() {
            let stations: Vec<_> = route
                .station_ids
                .iter()
                .map(|id| idx.get(id).expect("validated route references known stations"))
                .collect();
            let fc = route_to_geojson(route, &idx);

            // Exactly one LineString (first) plus one Point per station.
            prop_assert_eq!(fc.features.len(), stations.len() + 1);
            let line_count = fc
                .features
                .iter()
                .filter(|f| matches!(f.geometry, Geometry::LineString { .. }))
                .count();
            prop_assert_eq!(line_count, 1);

            // Req 7.1: line through stations' [lon, lat] in route order.
            let expected: Vec<[f64; 2]> = stations.iter().map(|s| [s.lon, s.lat]).collect();
            match (&fc.features[0].geometry, &fc.features[0].properties) {
                (Geometry::LineString { coordinates }, FeatureProperties::Route { route_id, train_id }) => {
                    prop_assert_eq!(coordinates, &expected);
                    prop_assert_eq!(route_id, &route.id);
                    prop_assert_eq!(train_id, &route.train_id);
                }
                other => prop_assert!(false, "first feature is not the route line: {:?}", other),
            }

            // Req 7.2, 7.5: one named Point per station, in order, every country.
            for (i, (feature, station)) in fc.features[1..].iter().zip(&stations).enumerate() {
                match (&feature.geometry, &feature.properties) {
                    (
                        Geometry::Point { coordinates },
                        FeatureProperties::Station { route_id, station_id, name, country, order },
                    ) => {
                        prop_assert_eq!(*coordinates, [station.lon, station.lat]);
                        prop_assert_eq!(route_id, &route.id);
                        prop_assert_eq!(station_id, &station.id);
                        prop_assert_eq!(name, &station.name);
                        prop_assert_eq!(country, &station.country);
                        prop_assert_eq!(*order, i);
                    }
                    other => prop_assert!(false, "feature {} is not a station point: {:?}", i + 1, other),
                }
            }

            // Req 7.5: every country the route passes through is represented.
            let expected_countries: BTreeSet<_> = stations.iter().map(|s| s.country.clone()).collect();
            let got_countries: BTreeSet<_> = fc.features[1..]
                .iter()
                .filter_map(|f| match &f.properties {
                    FeatureProperties::Station { country, .. } => Some(country.clone()),
                    _ => None,
                })
                .collect();
            prop_assert_eq!(got_countries, expected_countries);
        }
    }
}
