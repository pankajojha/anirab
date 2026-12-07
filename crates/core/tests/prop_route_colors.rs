// Feature: world-train-atlas, Property 10: Route colors are distinct
//
// **Validates: Requirements 7.3**
//
// For any list of up to 12 distinct route ids, `assign_route_colors` assigns
// every id a color from the palette, no two share a color, and the assignment
// is deterministic (independent of input order and duplication). Beyond 12
// ids, colors cycle so each color is used at most ceil(n / 12) times.

use std::collections::{BTreeMap, BTreeSet};

use atlas_core::geo::{assign_route_colors, ROUTE_PALETTE};
use proptest::prelude::*;

fn route_id() -> impl Strategy<Value = String> {
    "[a-z0-9]{1,6}(-[a-z0-9]{1,6}){0,2}"
}

/// A list of ids with possible duplicates, plus a permuted/duplicated variant
/// covering the same set of ids.
fn ids_and_variant(max: usize) -> impl Strategy<Value = (Vec<String>, Vec<String>)> {
    prop::collection::vec(route_id(), 0..=max).prop_flat_map(|ids| {
        let n = ids.len();
        let dupes = if n == 0 {
            Just(Vec::new()).boxed()
        } else {
            prop::collection::vec(0..n, 0..=4).boxed()
        };
        (Just(ids), dupes).prop_flat_map(|(ids, dupes)| {
            let mut variant = ids.clone();
            variant.extend(dupes.into_iter().map(|i| ids[i].clone()));
            (Just(ids), Just(variant).prop_shuffle())
        })
    })
}

fn check_palette_and_coverage(ids: &[String], colors: &BTreeMap<String, String>) {
    let unique: BTreeSet<&String> = ids.iter().collect();
    assert_eq!(colors.len(), unique.len(), "one entry per unique id");
    for id in &unique {
        let c = colors.get(*id).unwrap_or_else(|| panic!("no color for {id}"));
        assert!(ROUTE_PALETTE.contains(&c.as_str()), "{c} not in palette");
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(256))]

    #[test]
    fn up_to_twelve_unique_ids_get_distinct_colors(
        ids in prop::collection::btree_set(route_id(), 0..=12)
    ) {
        let ids: Vec<String> = ids.into_iter().collect();
        let colors = assign_route_colors(&ids);
        check_palette_and_coverage(&ids, &colors);
        let distinct: BTreeSet<&String> = colors.values().collect();
        prop_assert_eq!(distinct.len(), colors.len());
    }

    #[test]
    fn assignment_ignores_order_and_duplicates((ids, variant) in ids_and_variant(20)) {
        let a = assign_route_colors(&ids);
        let b = assign_route_colors(&variant);
        check_palette_and_coverage(&variant, &b);
        prop_assert_eq!(&a, &b);
        // Deterministic across repeated calls.
        prop_assert_eq!(a, assign_route_colors(&ids));
    }

    #[test]
    fn colors_cycle_evenly_beyond_twelve(
        ids in prop::collection::btree_set(route_id(), 13..=40)
    ) {
        let ids: Vec<String> = ids.into_iter().collect();
        let n = ids.len();
        let colors = assign_route_colors(&ids);
        check_palette_and_coverage(&ids, &colors);
        let mut uses: BTreeMap<&String, usize> = BTreeMap::new();
        for c in colors.values() {
            *uses.entry(c).or_default() += 1;
        }
        let cap = n.div_ceil(ROUTE_PALETTE.len());
        for (c, k) in uses {
            prop_assert!(k <= cap, "{} used {} times, cap {}", c, k, cap);
        }
    }
}
