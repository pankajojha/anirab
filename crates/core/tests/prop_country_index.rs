//! Property 1: Country index matches catalog.

mod common;

use std::collections::{BTreeMap, BTreeSet};

use atlas_core::catalog::build_country_index;
use common::strategies::*;
use proptest::prelude::*;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(256))]

    // Feature: world-train-atlas, Property 1
    /// **Validates: Requirements 1.1, 1.2**
    #[test]
    fn country_index_matches_catalog(catalog in arb_catalog()) {
        let index = build_country_index(&catalog);

        // Reference model computed independently from the catalog.
        let mut expected: BTreeMap<String, (usize, usize)> = BTreeMap::new();
        for t in catalog.trains() {
            let unique: BTreeSet<&str> = t.served_countries.iter().map(|c| c.as_str()).collect();
            for c in unique {
                expected.entry(c.to_owned()).or_default().0 += 1;
            }
        }
        for p in catalog.development_projects() {
            expected.entry(p.country.to_string()).or_default().1 += 1;
        }

        // Set of countries equals the referenced set, with no duplicates.
        let codes: Vec<String> = index.iter().map(|e| e.code.to_string()).collect();
        let code_set: BTreeSet<String> = codes.iter().cloned().collect();
        prop_assert_eq!(codes.len(), code_set.len(), "duplicate entries in index");
        let expected_set: BTreeSet<String> = expected.keys().cloned().collect();
        prop_assert_eq!(&code_set, &expected_set);

        // Counts match and every entry reflects its catalog country.
        for e in &index {
            let (trains, projects) = expected[&e.code.to_string()];
            prop_assert_eq!(e.train_count, trains, "train count for {}", e.code);
            prop_assert_eq!(e.project_count, projects, "project count for {}", e.code);
            prop_assert!(e.train_count + e.project_count > 0);
            let country = catalog.country(e.code.as_str());
            prop_assert!(country.is_some(), "index entry {} not in catalog", e.code);
            prop_assert_eq!(&e.name, &country.unwrap().name);
        }

        // Sorted by name, then code.
        for w in index.windows(2) {
            prop_assert!(
                (w[0].name.as_str(), w[0].code.as_str()) <= (w[1].name.as_str(), w[1].code.as_str()),
                "index not sorted by name then code"
            );
        }
    }
}
