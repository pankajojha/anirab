//! URL query-string encoding of the train list's [`FilterState`] (Req 8.4).
//!
//! # Query format
//!
//! Parameters are emitted in this fixed order, and only when non-empty:
//!
//! | Param           | Value                                              |
//! |-----------------|----------------------------------------------------|
//! | `q`             | free text, `application/x-www-form-urlencoded`     |
//! | `country`       | comma-separated ISO alpha-2 codes, e.g. `FR,JP`    |
//! | `type`          | comma-separated [`TrainType`] wire names           |
//! | `min_speed_kmh` | decimal `u32`                                      |
//! | `availability`  | comma-separated [`AvailabilityStatus`] wire names  |
//! | `sort`          | `name` \| `speed` \| `price`                       |
//! | `dir`           | `asc` \| `desc`                                    |
//!
//! The output has no leading `?`; an all-default state encodes to `""`.
//!
//! # Canonical form
//!
//! [`normalize_filter_state`] defines the canonical form, and
//! `query_to_filter_state(&filter_state_to_query(s)) == normalize_filter_state(s)`
//! holds for every `FilterState`:
//!
//! * `q: Some("")` becomes `None`. Other text, including whitespace, is kept
//!   verbatim.
//! * `country`, `type`, and `availability` are sorted ascending and deduplicated.
//! * `min_speed_kmh`, `sort`, and `dir` are kept as they are.
//!
//! # Lenient decoding
//!
//! [`query_to_filter_state`] never fails. It accepts an optional leading `?`,
//! ignores unknown parameters, skips invalid list items individually (keeping
//! the valid ones), ignores invalid scalar values, accepts list values either
//! comma-separated or as repeated parameters, accepts lowercase country codes,
//! and lets the last valid occurrence of a scalar parameter win.

use url::form_urlencoded;

use crate::schema::{AvailabilityStatus, FilterState, IsoAlpha2, SortDir, SortKey, TrainType};

const P_Q: &str = "q";
const P_COUNTRY: &str = "country";
const P_TYPE: &str = "type";
const P_MIN_SPEED: &str = "min_speed_kmh";
const P_AVAILABILITY: &str = "availability";
const P_SORT: &str = "sort";
const P_DIR: &str = "dir";

fn sort_key_str(k: SortKey) -> &'static str {
    match k {
        SortKey::Name => "name",
        SortKey::Speed => "speed",
        SortKey::Price => "price",
    }
}

fn parse_sort_key(s: &str) -> Option<SortKey> {
    match s {
        "name" => Some(SortKey::Name),
        "speed" => Some(SortKey::Speed),
        "price" => Some(SortKey::Price),
        _ => None,
    }
}

fn sort_dir_str(d: SortDir) -> &'static str {
    match d {
        SortDir::Asc => "asc",
        SortDir::Desc => "desc",
    }
}

fn parse_sort_dir(s: &str) -> Option<SortDir> {
    match s {
        "asc" => Some(SortDir::Asc),
        "desc" => Some(SortDir::Desc),
        _ => None,
    }
}

fn parse_train_type(s: &str) -> Option<TrainType> {
    TrainType::ALL.into_iter().find(|t| t.as_str() == s)
}

fn parse_availability(s: &str) -> Option<AvailabilityStatus> {
    AvailabilityStatus::ALL.into_iter().find(|a| a.as_str() == s)
}

fn parse_country(s: &str) -> Option<IsoAlpha2> {
    IsoAlpha2::parse(&s.to_ascii_uppercase()).ok()
}

fn sort_dedup<T: Ord>(v: &mut Vec<T>) {
    v.sort();
    v.dedup();
}

/// Returns the canonical form of `s` (see the module docs).
pub fn normalize_filter_state(s: &FilterState) -> FilterState {
    let mut out = s.clone();
    if out.q.as_deref() == Some("") {
        out.q = None;
    }
    sort_dedup(&mut out.country);
    sort_dedup(&mut out.r#type);
    sort_dedup(&mut out.availability);
    out
}

fn join<'a>(items: impl Iterator<Item = &'a str>) -> String {
    items.collect::<Vec<_>>().join(",")
}

/// Encodes `f` as a percent-encoded query string without a leading `?`,
/// in canonical form and fixed parameter order. Empty fields are omitted.
pub fn filter_state_to_query(f: &FilterState) -> String {
    let f = normalize_filter_state(f);
    let mut ser = form_urlencoded::Serializer::new(String::new());
    if let Some(q) = &f.q {
        ser.append_pair(P_Q, q);
    }
    if !f.country.is_empty() {
        ser.append_pair(P_COUNTRY, &join(f.country.iter().map(|c| c.as_str())));
    }
    if !f.r#type.is_empty() {
        ser.append_pair(P_TYPE, &join(f.r#type.iter().map(|t| t.as_str())));
    }
    if let Some(speed) = f.min_speed_kmh {
        ser.append_pair(P_MIN_SPEED, &speed.to_string());
    }
    if !f.availability.is_empty() {
        ser.append_pair(P_AVAILABILITY, &join(f.availability.iter().map(|a| a.as_str())));
    }
    if let Some(sort) = f.sort {
        ser.append_pair(P_SORT, sort_key_str(sort));
    }
    if let Some(dir) = f.dir {
        ser.append_pair(P_DIR, sort_dir_str(dir));
    }
    ser.finish()
}

/// Decodes a query string (with or without a leading `?`) into a canonical
/// [`FilterState`]. Never fails: unknown or invalid input is ignored.
pub fn query_to_filter_state(q: &str) -> FilterState {
    let q = q.strip_prefix('?').unwrap_or(q);
    let mut f = FilterState::default();
    for (key, value) in form_urlencoded::parse(q.as_bytes()) {
        let list = || value.split(',').map(str::trim).filter(|s| !s.is_empty());
        match key.as_ref() {
            P_Q => f.q = Some(value.into_owned()),
            P_COUNTRY => f.country.extend(list().filter_map(parse_country)),
            P_TYPE => f.r#type.extend(list().filter_map(parse_train_type)),
            P_AVAILABILITY => f.availability.extend(list().filter_map(parse_availability)),
            P_MIN_SPEED => {
                if let Ok(v) = value.trim().parse::<u32>() {
                    f.min_speed_kmh = Some(v);
                }
            }
            P_SORT => {
                if let Some(v) = parse_sort_key(value.trim()) {
                    f.sort = Some(v);
                }
            }
            P_DIR => {
                if let Some(v) = parse_sort_dir(value.trim()) {
                    f.dir = Some(v);
                }
            }
            _ => {}
        }
    }
    normalize_filter_state(&f)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cc(s: &str) -> IsoAlpha2 {
        IsoAlpha2::parse(s).unwrap()
    }

    fn full_state() -> FilterState {
        FilterState {
            q: Some("Zürich & Genève".into()),
            country: vec![cc("JP"), cc("FR")],
            r#type: vec![TrainType::Sleeper, TrainType::HighSpeed],
            min_speed_kmh: Some(250),
            availability: vec![AvailabilityStatus::SoldOut, AvailabilityStatus::Available],
            sort: Some(SortKey::Price),
            dir: Some(SortDir::Desc),
        }
    }

    #[test]
    fn default_state_encodes_to_empty_string() {
        assert_eq!(filter_state_to_query(&FilterState::default()), "");
        assert_eq!(query_to_filter_state(""), FilterState::default());
        assert_eq!(query_to_filter_state("?"), FilterState::default());
    }

    #[test]
    fn encodes_in_stable_order_with_percent_encoding() {
        assert_eq!(
            filter_state_to_query(&full_state()),
            "q=Z%C3%BCrich+%26+Gen%C3%A8ve&country=FR%2CJP&type=high_speed%2Csleeper\
             &min_speed_kmh=250&availability=available%2Csold_out&sort=price&dir=desc"
        );
    }

    #[test]
    fn round_trips_to_canonical_form() {
        let s = full_state();
        assert_eq!(
            query_to_filter_state(&filter_state_to_query(&s)),
            normalize_filter_state(&s)
        );
    }

    #[test]
    fn empty_q_and_duplicates_are_canonicalized() {
        let s = FilterState {
            q: Some(String::new()),
            country: vec![cc("FR"), cc("FR")],
            ..Default::default()
        };
        assert_eq!(filter_state_to_query(&s), "country=FR");
        let back = query_to_filter_state(&filter_state_to_query(&s));
        assert_eq!(back.q, None);
        assert_eq!(back.country, vec![cc("FR")]);
    }

    #[test]
    fn whitespace_q_is_preserved() {
        let s = FilterState { q: Some("  ".into()), ..Default::default() };
        assert_eq!(query_to_filter_state(&filter_state_to_query(&s)), s);
    }

    #[test]
    fn decoding_is_lenient() {
        let f = query_to_filter_state(
            "?foo=bar&country=fr,XX1,&country=DE&type=maglev,warp\
             &min_speed_kmh=-5&availability=limited&sort=bogus&dir=up&dir=asc",
        );
        assert_eq!(f.q, None);
        assert_eq!(f.country, vec![cc("DE"), cc("FR")]);
        assert_eq!(f.r#type, vec![TrainType::Maglev]);
        assert_eq!(f.min_speed_kmh, None);
        assert_eq!(f.availability, vec![AvailabilityStatus::Limited]);
        assert_eq!(f.sort, None);
        assert_eq!(f.dir, Some(SortDir::Asc));
    }

    #[test]
    fn malformed_percent_encoding_does_not_panic() {
        let f = query_to_filter_state("q=%ZZ%&min_speed_kmh=300");
        assert_eq!(f.min_speed_kmh, Some(300));
        assert!(f.q.is_some());
    }
}
