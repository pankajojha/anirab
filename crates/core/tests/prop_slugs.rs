//! Property 3: Slugs are URL-safe and unique.
//!
//! **Validates: Requirements 2.1**

mod common;

use std::collections::BTreeSet;

use atlas_core::catalog::{slugify, unique_slugs, validate_catalog, CatalogErrorKind, FALLBACK_SLUG};
use common::strategies::*;
use proptest::prelude::*;

/// Hand-written check for `^[a-z0-9]+(-[a-z0-9]+)*$`.
fn matches_slug_format(s: &str) -> bool {
    !s.is_empty()
        && s.split('-')
            .all(|part| !part.is_empty() && part.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit()))
}

/// Fragments that exercise diacritics, punctuation, whitespace, digits,
/// non-Latin scripts, and names that fold to the same slug.
const FRAGMENTS: &[&str] = &[
    "Café", "cafe", "CAFE!", " café ", "Zürich", "São Paulo", "Ñandú", "Øresund", "Œuvre",
    "Shinkansen", "N700S", "ICE 4", "TGV-INOUI", "--", "  ", "!!!", "'", "&", "/", ".", "_",
    "新幹線", "Сапсан", "قطار", "🚄", "Ēlektrichka", "Ångström", "ﬁ", "123", "x",
];

/// Arbitrary Unicode names: fully random printable text, or concatenations
/// of tricky fragments.
fn arb_name() -> impl Strategy<Value = String> {
    prop_oneof![
        "\\PC{0,24}",
        any::<String>(),
        prop::collection::vec(prop::sample::select(FRAGMENTS), 0..5).prop_map(|v| v.concat()),
    ]
}

fn arb_distinct_names() -> impl Strategy<Value = Vec<String>> {
    prop::collection::btree_set(arb_name(), 0..20).prop_map(|s| s.into_iter().collect::<Vec<_>>())
        .prop_shuffle()
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(256))]

    // Feature: world-train-atlas, Property 3
    #[test]
    fn slugify_is_url_safe(name in arb_name()) {
        let slug = slugify(&name);
        prop_assert!(matches_slug_format(&slug), "slugify({:?}) = {:?}", name, slug);
        // Slugifying a slug is a no-op (stable URLs).
        prop_assert_eq!(slugify(&slug), slug.clone());
        if name.is_ascii() && !name.chars().any(|c| c.is_ascii_alphanumeric()) {
            prop_assert_eq!(slug, FALLBACK_SLUG);
        }
    }

    // Feature: world-train-atlas, Property 3
    #[test]
    fn unique_slugs_are_url_safe_and_unique(names in arb_distinct_names()) {
        let slugs = unique_slugs(&names);
        prop_assert_eq!(slugs.len(), names.len());
        let set: BTreeSet<&String> = slugs.iter().collect();
        prop_assert_eq!(set.len(), slugs.len(), "duplicate slugs: {:?}", slugs);
        for (k, (name, slug)) in names.iter().zip(&slugs).enumerate() {
            prop_assert!(matches_slug_format(slug), "{:?} -> {:?}", name, slug);
            let base = slugify(name);
            if !slugs[..k].contains(&base) {
                // Base not yet taken: it is kept as-is.
                prop_assert_eq!(slug, &base);
            } else {
                // Collision: base plus a numeric suffix of at least 2.
                let suffix = slug.strip_prefix(&format!("{base}-")).unwrap_or("");
                let n: u32 = suffix.parse().unwrap_or(0);
                prop_assert!(n >= 2, "{:?} -> {:?} (base {:?})", name, slug, base);
            }
        }
    }

    // Feature: world-train-atlas, Property 3
    #[test]
    fn validate_catalog_rejects_shared_train_slug(
        raw in arb_raw_catalog_with_trains(2),
        pick in any::<(prop::sample::Index, prop::sample::Index)>(),
    ) {
        prop_assert!(validate_catalog(&raw).is_ok());
        let n = raw.trains.len();
        let i = pick.0.index(n);
        let mut j = pick.1.index(n - 1);
        if j >= i { j += 1; }
        let mut bad = raw.clone();
        bad.trains[j].slug = bad.trains[i].slug.clone();
        let shared = bad.trains[i].slug.clone();
        let errors = validate_catalog(&bad).expect_err("duplicate slug must be rejected");
        prop_assert!(errors.iter().any(|e| e.collection == "trains"
            && e.field == "slug"
            && e.kind == CatalogErrorKind::Duplicate { value: shared.clone() }),
            "errors: {:?}", errors);
    }
}
