//! Property 7: Development projects sorted by completion.
//!
//! **Validates: Requirements 4.5**
mod common;

use atlas_core::schema::{DevelopmentProject, HttpsUrl, IsoAlpha2, PartialDate, ProjectStatus, TrainType};
use atlas_core::sort::{cmp_project_dates, sort_projects_by_completion};
use chrono::{Datelike, NaiveDate};
use common::strategies::*;
use proptest::prelude::*;

/// Partial dates over a narrow window so that same-start-day ties across
/// precisions (e.g. `2030`, `2030-01`, `2030-01-01`) are common.
fn arb_tight_partial_date() -> impl Strategy<Value = PartialDate> {
    prop_oneof![
        (2029i32..=2031).prop_map(PartialDate::Year),
        (2029i32..=2031, 1u8..=3).prop_map(|(y, m)| PartialDate::YearMonth(y, m)),
        (2029i32..=2031, 1u32..=3, prop_oneof![Just(1u32), 1u32..=28])
            .prop_map(|(y, m, d)| PartialDate::Full(NaiveDate::from_ymd_opt(y, m, d).unwrap())),
    ]
}

fn arb_completion() -> impl Strategy<Value = Option<PartialDate>> {
    prop_oneof![
        1 => Just(None),
        2 => arb_tight_partial_date().prop_map(Some),
        1 => arb_partial_date().prop_map(Some),
    ]
}

fn project(id: String, planned: Option<PartialDate>) -> DevelopmentProject {
    DevelopmentProject {
        slug: id.clone(),
        name: id.clone(),
        id,
        country: IsoAlpha2::parse("JP").unwrap(),
        sponsor: "Sponsor".to_owned(),
        planned_type: TrainType::Maglev,
        planned_top_speed_kmh: None,
        endpoints: ["A".to_owned(), "B".to_owned()],
        station_ids: None,
        status: ProjectStatus::Announced,
        construction_start: None,
        planned_completion: planned,
        original_planned_completion: None,
        project_url: None,
        in_service_train_id: None,
        source_url: HttpsUrl::parse("https://example.com").unwrap(),
        last_verified: NaiveDate::from_ymd_opt(2024, 1, 1).unwrap(),
    }
}

/// Ids from a small alphabet so duplicate ids (full ties) also occur.
fn arb_projects() -> impl Strategy<Value = Vec<DevelopmentProject>> {
    prop::collection::vec(("[a-e]{1,2}", arb_completion()), 0..20)
        .prop_map(|v| v.into_iter().map(|(id, d)| project(id, d)).collect())
}

/// Independent reference key: (year, month, day) of the earliest possible
/// day, then precision rank (Full=0, YearMonth=1, Year=2).
fn reference_key(d: &PartialDate) -> ((i32, u32, u32), u8) {
    match *d {
        PartialDate::Full(n) => ((n.year(), n.month(), n.day()), 0),
        PartialDate::YearMonth(y, m) => ((y, u32::from(m), 1), 1),
        PartialDate::Year(y) => ((y, 1, 1), 2),
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(256))]

    // Feature: world-train-atlas, Property 7
    #[test]
    fn projects_sorted_by_completion_tba_last(input in arb_projects()) {
        let mut out = input.clone();
        sort_projects_by_completion(&mut out);

        // Permutation: same length and same multiset of projects.
        prop_assert_eq!(out.len(), input.len());
        for p in &input {
            let in_count = input.iter().filter(|q| *q == p).count();
            let out_count = out.iter().filter(|q| *q == p).count();
            prop_assert_eq!(in_count, out_count);
        }

        // TBA last: once an undated project appears, all following are undated.
        let first_tba = out.iter().position(|p| p.planned_completion.is_none()).unwrap_or(out.len());
        prop_assert!(out[first_tba..].iter().all(|p| p.planned_completion.is_none()));
        prop_assert!(out[..first_tba].iter().all(|p| p.planned_completion.is_some()));

        // Dated projects non-decreasing by the reference key; ties by id.
        for w in out[..first_tba].windows(2) {
            let ka = reference_key(w[0].planned_completion.as_ref().unwrap());
            let kb = reference_key(w[1].planned_completion.as_ref().unwrap());
            prop_assert!(ka <= kb, "{:?} before {:?}", w[0].planned_completion, w[1].planned_completion);
            if ka == kb {
                prop_assert!(w[0].id <= w[1].id);
            }
        }
        // Undated projects ordered by id.
        for w in out[first_tba..].windows(2) {
            prop_assert!(w[0].id <= w[1].id);
        }

        // Public comparator agrees with the output order.
        for w in out.windows(2) {
            prop_assert_ne!(
                cmp_project_dates(w[0].planned_completion.as_ref(), w[1].planned_completion.as_ref()),
                std::cmp::Ordering::Greater
            );
        }
    }
}
