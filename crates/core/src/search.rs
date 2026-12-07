//! Text search over Trains and Development_Projects (Req 8.1).
//!
//! Matching is a substring test on normalized text: lowercased, NFD
//! decomposed, and stripped of combining marks, so "ZÜRICH", "Zürich" and
//! "zurich" all match each other.

use std::collections::HashMap;

use serde::{Deserialize, Serialize};
use unicode_normalization::char::is_combining_mark;
use unicode_normalization::UnicodeNormalization;

use crate::schema::{Country, DevelopmentProject, Operator, Route, Station, Train};

/// Whether a search entry is an operating Train or a Development_Project.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SearchEntryKind {
    Train,
    DevelopmentProject,
}

/// One searchable item. Holds display text only; matching normalizes on the fly.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SearchEntry {
    pub kind: SearchEntryKind,
    pub id: String,
    pub slug: String,
    pub name: String,
    /// Operator name for a Train, sponsor for a Development_Project.
    pub operator: String,
    pub country_names: Vec<String>,
    pub station_names: Vec<String>,
}

impl SearchEntry {
    /// True if any searchable field contains `normalized_query`, which must
    /// already be the output of [`normalize_text`].
    fn matches_normalized(&self, normalized_query: &str) -> bool {
        let hit = |s: &str| normalize_text(s).contains(normalized_query);
        hit(&self.name)
            || hit(&self.operator)
            || self.country_names.iter().any(|s| hit(s))
            || self.station_names.iter().any(|s| hit(s))
    }
}

/// Lowercase, NFD-decompose, and strip combining marks.
///
/// Lowercasing happens first so characters whose lowercase form introduces
/// a combining mark (such as `İ`) are also folded.
pub fn normalize_text(s: &str) -> String {
    s.to_lowercase()
        .nfd()
        .filter(|c| !is_combining_mark(*c))
        .collect()
}

/// Entries whose name, operator, country names, or station names contain the
/// query, ignoring case and diacritics. An empty or whitespace-only query
/// returns every entry. Input order is preserved.
pub fn search(entries: &[SearchEntry], query: &str) -> Vec<SearchEntry> {
    let q = normalize_text(query.trim());
    if q.is_empty() {
        return entries.to_vec();
    }
    entries
        .iter()
        .filter(|e| e.matches_normalized(&q))
        .cloned()
        .collect()
}

/// Build search entries from schema collections: all Trains first, then all
/// Development_Projects, each in input order.
///
/// Unknown references (operator, country, route, station ids) are skipped;
/// referential integrity is enforced by catalog validation. For a Train, the
/// operator field is the Operator name (falling back to `operator_id`), and
/// station names come from all its Routes, de-duplicated in first-seen
/// order. For a Development_Project, station names are its `station_ids`
/// resolved to names plus its two planned endpoints.
pub fn search_entries(
    countries: &[Country],
    operators: &[Operator],
    stations: &[Station],
    trains: &[Train],
    routes: &[Route],
    projects: &[DevelopmentProject],
) -> Vec<SearchEntry> {
    let country_name: HashMap<&str, &str> = countries
        .iter()
        .map(|c| (c.code.as_str(), c.name.as_str()))
        .collect();
    let operator_name: HashMap<&str, &str> = operators
        .iter()
        .map(|o| (o.id.as_str(), o.name.as_str()))
        .collect();
    let station_name: HashMap<&str, &str> = stations
        .iter()
        .map(|s| (s.id.as_str(), s.name.as_str()))
        .collect();
    let route_by_id: HashMap<&str, &Route> = routes.iter().map(|r| (r.id.as_str(), r)).collect();

    fn push_unique(v: &mut Vec<String>, s: &str) {
        if !v.iter().any(|x| x == s) {
            v.push(s.to_owned());
        }
    }

    let mut out = Vec::with_capacity(trains.len() + projects.len());

    for t in trains {
        let country_names = t
            .served_countries
            .iter()
            .filter_map(|c| country_name.get(c.as_str()).map(|n| (*n).to_owned()))
            .collect();
        let mut station_names = Vec::new();
        for rid in &t.route_ids {
            if let Some(r) = route_by_id.get(rid.as_str()) {
                for sid in &r.station_ids {
                    if let Some(n) = station_name.get(sid.as_str()) {
                        push_unique(&mut station_names, n);
                    }
                }
            }
        }
        out.push(SearchEntry {
            kind: SearchEntryKind::Train,
            id: t.id.clone(),
            slug: t.slug.clone(),
            name: t.name.clone(),
            operator: operator_name
                .get(t.operator_id.as_str())
                .map(|n| (*n).to_owned())
                .unwrap_or_else(|| t.operator_id.clone()),
            country_names,
            station_names,
        });
    }

    for p in projects {
        let mut station_names = Vec::new();
        for sid in p.station_ids.iter().flatten() {
            if let Some(n) = station_name.get(sid.as_str()) {
                push_unique(&mut station_names, n);
            }
        }
        for e in &p.endpoints {
            push_unique(&mut station_names, e);
        }
        out.push(SearchEntry {
            kind: SearchEntryKind::DevelopmentProject,
            id: p.id.clone(),
            slug: p.slug.clone(),
            name: p.name.clone(),
            operator: p.sponsor.clone(),
            country_names: country_name
                .get(p.country.as_str())
                .map(|n| vec![(*n).to_owned()])
                .unwrap_or_default(),
            station_names,
        });
    }

    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(id: &str, name: &str, operator: &str, countries: &[&str], stations: &[&str]) -> SearchEntry {
        SearchEntry {
            kind: SearchEntryKind::Train,
            id: id.into(),
            slug: id.into(),
            name: name.into(),
            operator: operator.into(),
            country_names: countries.iter().map(|s| s.to_string()).collect(),
            station_names: stations.iter().map(|s| s.to_string()).collect(),
        }
    }

    fn sample() -> Vec<SearchEntry> {
        vec![
            entry("ice", "ICE 4", "Deutsche Bahn", &["Germany", "Switzerland"], &["Berlin Hbf", "Zürich HB"]),
            entry("tgv", "TGV Lyria", "SNCF", &["France", "Switzerland"], &["Paris Gare de Lyon", "Genève"]),
            entry("n700s", "Shinkansen N700S", "JR Central", &["Japan"], &["Tōkyō", "Shin-Ōsaka"]),
        ]
    }

    fn ids(v: &[SearchEntry]) -> Vec<&str> {
        v.iter().map(|e| e.id.as_str()).collect()
    }

    #[test]
    fn normalize_strips_case_and_diacritics() {
        assert_eq!(normalize_text("Zürich"), "zurich");
        assert_eq!(normalize_text("ZÜRICH"), "zurich");
        assert_eq!(normalize_text("Genève"), "geneve");
        assert_eq!(normalize_text("Tōkyō"), "tokyo");
        assert_eq!(normalize_text("İstanbul"), "istanbul");
    }

    #[test]
    fn diacritics_match_both_ways() {
        let e = sample();
        assert_eq!(ids(&search(&e, "zurich")), ["ice"]);
        assert_eq!(ids(&search(&e, "ZÜRICH")), ["ice"]);
        assert_eq!(ids(&search(&e, "tokyo")), ["n700s"]);
        assert_eq!(ids(&search(&e, "Genève")), ["tgv"]);
    }

    #[test]
    fn matches_each_field_case_insensitively() {
        let e = sample();
        assert_eq!(ids(&search(&e, "shinkansen")), ["n700s"]); // name
        assert_eq!(ids(&search(&e, "sncf")), ["tgv"]); // operator
        assert_eq!(ids(&search(&e, "SWITZERLAND")), ["ice", "tgv"]); // country, order kept
        assert_eq!(ids(&search(&e, "hbf")), ["ice"]); // station
        assert!(search(&e, "madrid").is_empty());
    }

    #[test]
    fn blank_query_returns_all_in_order() {
        let e = sample();
        assert_eq!(search(&e, ""), e);
        assert_eq!(search(&e, "   "), e);
    }

    #[test]
    fn query_is_trimmed() {
        assert_eq!(ids(&search(&sample(), "  sncf ")), ["tgv"]);
    }
}
