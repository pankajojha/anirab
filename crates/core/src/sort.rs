//! Sorting helpers for list pages (Req 4.5, 8.3).

use std::cmp::Ordering;

use chrono::NaiveDate;

use crate::filters::TrainView;
use crate::schema::{DevelopmentProject, PartialDate, SortDir, SortKey};
use crate::search::normalize_text;

/// Sort key for a [`PartialDate`]: the earliest calendar day the date can
/// denote, then precision (more precise first).
///
/// Ordering rules:
/// - `Year(y)` is treated as `y-01-01`, `YearMonth(y, m)` as `y-m-01`.
/// - When two dates start on the same day, the more precise one sorts first:
///   `Full(2030-01-01)` < `YearMonth(2030, 1)` < `Year(2030)`.
///
/// This is a total order consistent with equality of `PartialDate`.
pub fn partial_date_key(d: &PartialDate) -> (NaiveDate, u8) {
    match *d {
        PartialDate::Full(date) => (date, 0),
        PartialDate::YearMonth(y, m) => (first_day(y, u32::from(m)), 1),
        PartialDate::Year(y) => (first_day(y, 1), 2),
    }
}

fn first_day(year: i32, month: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(year, month, 1)
        .or_else(|| NaiveDate::from_ymd_opt(year, 1, 1))
        .unwrap_or(NaiveDate::MIN)
}

/// Compares two optional project dates; `None` (TBA) sorts after any date.
pub fn cmp_project_dates(a: Option<&PartialDate>, b: Option<&PartialDate>) -> Ordering {
    match (a, b) {
        (Some(a), Some(b)) => partial_date_key(a).cmp(&partial_date_key(b)),
        (Some(_), None) => Ordering::Less,
        (None, Some(_)) => Ordering::Greater,
        (None, None) => Ordering::Equal,
    }
}

/// Sorts projects by planned completion, earliest first; projects with no
/// planned completion (TBA) come last. Ties break by `id` so the order is
/// deterministic (Req 4.5).
pub fn sort_projects_by_completion(p: &mut [DevelopmentProject]) {
    p.sort_by(|a, b| {
        cmp_project_dates(a.planned_completion.as_ref(), b.planned_completion.as_ref())
            .then_with(|| a.id.cmp(&b.id))
    });
}

/// Orders `a` and `b` by `dir`, with `None` after any value in both
/// directions.
fn cmp_missing_last<T>(a: Option<T>, b: Option<T>, dir: SortDir, cmp: impl Fn(&T, &T) -> Ordering) -> Ordering {
    match (a, b) {
        (Some(a), Some(b)) => match dir {
            SortDir::Asc => cmp(&a, &b),
            SortDir::Desc => cmp(&b, &a),
        },
        (Some(_), None) => Ordering::Less,
        (None, Some(_)) => Ordering::Greater,
        (None, None) => Ordering::Equal,
    }
}

/// Sorts the train list in place (Req 8.3).
///
/// - `Name`: by [`normalize_text`] of the name, so case and diacritics do not
///   affect order.
/// - `Speed`: by `top_speed_kmh`; trains with unknown speed come last in both
///   directions.
/// - `Price`: by `lowest_price`; trains without a price come last in both
///   directions. No currency conversion is done: priced trains are grouped by
///   currency code (always alphabetical, A to Z), and amounts are ordered by
///   `dir` within each currency group.
///
/// Ties break by `slug` ascending, then `id`, so the result is deterministic
/// regardless of input order.
pub fn sort_trains(trains: &mut [TrainView], key: SortKey, dir: SortDir) {
    let primary = |a: &TrainView, b: &TrainView| -> Ordering {
        match key {
            SortKey::Name => {
                let (na, nb) = (normalize_text(&a.name), normalize_text(&b.name));
                match dir {
                    SortDir::Asc => na.cmp(&nb),
                    SortDir::Desc => nb.cmp(&na),
                }
            }
            SortKey::Speed => cmp_missing_last(a.top_speed_kmh, b.top_speed_kmh, dir, |x, y| x.cmp(y)),
            SortKey::Price => match (&a.lowest_price, &b.lowest_price) {
                (Some(pa), Some(pb)) => pa.currency.cmp(&pb.currency).then_with(|| match dir {
                    SortDir::Asc => pa.amount.total_cmp(&pb.amount),
                    SortDir::Desc => pb.amount.total_cmp(&pa.amount),
                }),
                (pa, pb) => cmp_missing_last(pa.as_ref(), pb.as_ref(), dir, |_, _| Ordering::Equal),
            },
        }
    };
    trains.sort_by(|a, b| primary(a, b).then_with(|| a.slug.cmp(&b.slug)).then_with(|| a.id.cmp(&b.id)));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::schema::{HttpsUrl, IsoAlpha2, Money, ProjectStatus, TrainType};

    fn project(id: &str, planned: Option<PartialDate>) -> DevelopmentProject {
        DevelopmentProject {
            id: id.to_owned(),
            slug: id.to_owned(),
            name: id.to_owned(),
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

    fn ids(p: &[DevelopmentProject]) -> Vec<&str> {
        p.iter().map(|x| x.id.as_str()).collect()
    }

    #[test]
    fn earliest_first_and_tba_last() {
        let mut p = vec![
            project("tba-b", None),
            project("y2035", Some(PartialDate::Year(2035))),
            project("tba-a", None),
            project("m2030-06", Some(PartialDate::YearMonth(2030, 6))),
            project(
                "d2030-02-15",
                Some(PartialDate::Full(NaiveDate::from_ymd_opt(2030, 2, 15).unwrap())),
            ),
        ];
        sort_projects_by_completion(&mut p);
        assert_eq!(ids(&p), ["d2030-02-15", "m2030-06", "y2035", "tba-a", "tba-b"]);
    }

    #[test]
    fn same_start_day_more_precise_first_then_id() {
        let jan1 = PartialDate::Full(NaiveDate::from_ymd_opt(2030, 1, 1).unwrap());
        let mut p = vec![
            project("c", Some(PartialDate::Year(2030))),
            project("b", Some(PartialDate::YearMonth(2030, 1))),
            project("z", Some(jan1)),
            project("a", Some(jan1)),
        ];
        sort_projects_by_completion(&mut p);
        assert_eq!(ids(&p), ["a", "z", "b", "c"]);
    }

    #[test]
    fn empty_and_single_are_unchanged() {
        let mut empty: Vec<DevelopmentProject> = vec![];
        sort_projects_by_completion(&mut empty);
        assert!(empty.is_empty());
        let mut one = vec![project("x", None)];
        sort_projects_by_completion(&mut one);
        assert_eq!(ids(&one), ["x"]);
    }

    fn view(slug: &str, name: &str, speed: Option<u32>, price: Option<(&str, f64)>) -> TrainView {
        TrainView {
            id: slug.into(),
            slug: slug.into(),
            name: name.into(),
            operator_id: "op".into(),
            operator_name: "Op".into(),
            operator_homepage_url: "https://example.com/".into(),
            booking_url: None,
            r#type: TrainType::HighSpeed,
            served_countries: vec![],
            top_speed_kmh: speed,
            introduced_year: None,
            primary_currency: "EUR".into(),
            lowest_price: price.map(|(c, a)| Money { amount: a, currency: c.into() }),
            lowest_price_stale: false,
            availability: vec![],
            has_deal: false,
            best_savings_pct: None,
        }
    }

    fn slugs(v: &[TrainView]) -> Vec<&str> {
        v.iter().map(|t| t.slug.as_str()).collect()
    }

    fn sorted(mut v: Vec<TrainView>, key: SortKey, dir: SortDir) -> Vec<String> {
        sort_trains(&mut v, key, dir);
        slugs(&v).into_iter().map(String::from).collect()
    }

    #[test]
    fn sort_by_name_ignores_case_and_diacritics() {
        let v = vec![
            view("c", "Zug", None, None),
            view("a", "Éclair", None, None),
            view("b", "eurostar", None, None),
            view("d", "acela", None, None),
        ];
        assert_eq!(sorted(v.clone(), SortKey::Name, SortDir::Asc), ["d", "a", "b", "c"]);
        assert_eq!(sorted(v, SortKey::Name, SortDir::Desc), ["c", "b", "a", "d"]);
    }

    #[test]
    fn sort_by_speed_missing_last_both_directions() {
        let v = vec![
            view("none", "x", None, None),
            view("fast", "x", Some(320), None),
            view("slow", "x", Some(160), None),
            view("mid", "x", Some(250), None),
        ];
        assert_eq!(sorted(v.clone(), SortKey::Speed, SortDir::Asc), ["slow", "mid", "fast", "none"]);
        assert_eq!(sorted(v, SortKey::Speed, SortDir::Desc), ["fast", "mid", "slow", "none"]);
    }

    #[test]
    fn sort_by_price_groups_currency_and_missing_last() {
        let v = vec![
            view("none", "x", None, None),
            view("jpy", "x", None, Some(("JPY", 5000.0))),
            view("eur-hi", "x", None, Some(("EUR", 90.0))),
            view("eur-lo", "x", None, Some(("EUR", 20.0))),
        ];
        assert_eq!(sorted(v.clone(), SortKey::Price, SortDir::Asc), ["eur-lo", "eur-hi", "jpy", "none"]);
        assert_eq!(sorted(v, SortKey::Price, SortDir::Desc), ["eur-hi", "eur-lo", "jpy", "none"]);
    }

    #[test]
    fn ties_break_by_slug_ascending() {
        let v = vec![
            view("b", "Same", Some(300), Some(("EUR", 10.0))),
            view("a", "same", Some(300), Some(("EUR", 10.0))),
            view("c", "x", None, None),
            view("aa", "y", None, None),
        ];
        for dir in [SortDir::Asc, SortDir::Desc] {
            assert_eq!(sorted(v.clone(), SortKey::Speed, dir), ["a", "b", "aa", "c"]);
            assert_eq!(sorted(v.clone(), SortKey::Price, dir), ["a", "b", "aa", "c"]);
        }
        let mut rev = v.clone();
        rev.reverse();
        assert_eq!(sorted(rev, SortKey::Name, SortDir::Asc), sorted(v, SortKey::Name, SortDir::Asc));
    }
}
