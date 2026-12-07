// Feature: world-train-atlas, Property 11
//! Property 11: Search is complete and insensitive to case and diacritics.
//!
//! *For any* entries and query, every entry whose name, operator, country, or
//! station name contains the normalized query is returned, no other is, and
//! changing case or adding diacritics to the query leaves the result
//! unchanged.
//!
//! **Validates: Requirements 8.1**

mod common;

use atlas_core::catalog::Catalog;
use atlas_core::search::{normalize_text, search, search_entries, SearchEntry};
use common::strategies::*;
use proptest::prelude::*;
use proptest::sample::Index;
use unicode_normalization::UnicodeNormalization;

const CASES: u32 = 256;

/// Combining marks inserted after letters to build diacritic variants:
/// acute, grave, diaeresis, macron, circumflex, tilde.
const MARKS: &[char] = &['\u{0301}', '\u{0300}', '\u{0308}', '\u{0304}', '\u{0302}', '\u{0303}'];

fn entries_of(c: &Catalog) -> Vec<SearchEntry> {
    search_entries(
        c.countries(),
        c.operators(),
        c.stations(),
        c.trains(),
        c.routes(),
        c.development_projects(),
    )
}

fn fields(e: &SearchEntry) -> Vec<&str> {
    let mut v = vec![e.name.as_str(), e.operator.as_str()];
    v.extend(e.country_names.iter().map(String::as_str));
    v.extend(e.station_names.iter().map(String::as_str));
    v
}

/// Reference rule: blank (after trim) returns all; otherwise an entry matches
/// iff one of its fields, normalized, contains the normalized query.
fn oracle(entries: &[SearchEntry], query: &str) -> Vec<SearchEntry> {
    let q = normalize_text(query.trim());
    entries
        .iter()
        .filter(|e| q.is_empty() || fields(e).iter().any(|f| normalize_text(f).contains(&q)))
        .cloned()
        .collect()
}

fn ids(v: &[SearchEntry]) -> Vec<(String, String)> {
    v.iter().map(|e| (format!("{:?}", e.kind), e.id.clone())).collect()
}

/// True if `sub` appears in `full` in order (by full equality of entries).
fn is_subsequence(sub: &[SearchEntry], full: &[SearchEntry]) -> bool {
    let mut it = full.iter();
    sub.iter().all(|s| it.any(|f| f == s))
}

/// Picks a field of an entry and a char-boundary substring of its normalized form.
fn pick_substring(entries: &[SearchEntry], e: Index, f: Index, a: Index, b: Index) -> Option<(usize, String)> {
    if entries.is_empty() {
        return None;
    }
    let ei = e.index(entries.len());
    let fs = fields(&entries[ei]);
    let norm: Vec<char> = normalize_text(fs[f.index(fs.len())]).chars().collect();
    if norm.is_empty() {
        return None;
    }
    let start = a.index(norm.len());
    let len = 1 + b.index(norm.len() - start);
    Some((ei, norm[start..start + len].iter().collect()))
}

/// Adds a combining mark after each letter chosen by `mask`.
fn add_marks(q: &str, mask: &[Index]) -> String {
    let mut out = String::new();
    for (i, ch) in q.chars().enumerate() {
        out.push(ch);
        if ch.is_alphabetic() && !mask.is_empty() {
            let pick = mask[i % mask.len()].index(MARKS.len() + 1);
            if pick < MARKS.len() {
                out.push(MARKS[pick]);
            }
        }
    }
    out
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(CASES))]

    /// Completeness and soundness: result equals the oracle filter, and is an
    /// order-preserving subsequence of the input.
    #[test]
    fn search_matches_oracle(
        catalog in arb_catalog(),
        query in prop_oneof![
            arb_query_text(),
            "[ a-zA-ZéüöōÖÜ-]{0,8}",
        ],
    ) {
        let entries = entries_of(&catalog);
        let got = search(&entries, &query);
        prop_assert_eq!(ids(&got), ids(&oracle(&entries, &query)));
        prop_assert!(is_subsequence(&got, &entries));
    }

    /// A substring of any field, in any case/diacritic variant, returns the
    /// source entry and the same result set as the plain substring.
    #[test]
    fn case_and_diacritic_variants_agree(
        catalog in arb_catalog(),
        e in any::<Index>(), f in any::<Index>(), a in any::<Index>(), b in any::<Index>(),
        mask in prop::collection::vec(any::<Index>(), 1..6),
    ) {
        let entries = entries_of(&catalog);
        let Some((ei, base)) = pick_substring(&entries, e, f, a, b) else {
            return Ok(());
        };
        let expected = ids(&search(&entries, &base));
        prop_assert!(expected.contains(&ids(&entries[ei..=ei])[0]),
            "source entry missing for query {:?}", base);

        let upper = base.to_uppercase();
        let marked = add_marks(&base, &mask);
        let marked_upper = add_marks(&upper, &mask);
        let variants = [
            upper,
            marked.clone(),                          // decomposed (NFD-style)
            marked.nfc().collect::<String>(),        // precomposed forms
            marked_upper.nfc().collect::<String>(),  // upper + precomposed
            marked_upper,
        ];
        for v in &variants {
            prop_assert_eq!(&ids(&search(&entries, v)), &expected, "variant {:?} of {:?}", v, base);
        }
    }
}
