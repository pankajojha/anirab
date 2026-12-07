// Feature: world-train-atlas, Property 13: Sorting orders a permutation
//
// For any trains, key, and direction, `sort_trains` returns a permutation
// ordered by the key in that direction, with missing-value trains last.
// Price never converts currency: priced trains are grouped by currency code
// (always A to Z) and amounts follow the direction within each group. Ties
// break by slug ascending then id in both directions, so the result does not
// depend on input order.
//
// **Validates: Requirements 8.3**

mod common;

use std::cmp::Ordering;

use atlas_core::filters::{train_views, TrainView};
use atlas_core::schema::{Money, SortDir, SortKey};
use atlas_core::search::normalize_text;
use atlas_core::sort::sort_trains;
use common::strategies::*;
use proptest::prelude::*;

fn directed(o: Ordering, dir: SortDir) -> Ordering {
    match dir {
        SortDir::Asc => o,
        SortDir::Desc => o.reverse(),
    }
}

fn tiebreak(a: &TrainView, b: &TrainView) -> Ordering {
    a.slug.cmp(&b.slug).then_with(|| a.id.cmp(&b.id))
}

/// Checks that `a` may come immediately before `b` under the rule.
fn check_pair(a: &TrainView, b: &TrainView, key: SortKey, dir: SortDir) -> Result<(), TestCaseError> {
    let ctx = || format!("{key:?} {dir:?}: {a:?} before {b:?}");
    let primary = match key {
        SortKey::Name => directed(normalize_text(&a.name).cmp(&normalize_text(&b.name)), dir),
        SortKey::Speed => match (a.top_speed_kmh, b.top_speed_kmh) {
            (Some(x), Some(y)) => directed(x.cmp(&y), dir),
            (None, Some(_)) => return Err(TestCaseError::fail(format!("missing speed before known: {}", ctx()))),
            (Some(_), None) => Ordering::Less,
            (None, None) => Ordering::Equal,
        },
        SortKey::Price => match (&a.lowest_price, &b.lowest_price) {
            (Some(x), Some(y)) => x
                .currency
                .cmp(&y.currency)
                .then_with(|| directed(x.amount.total_cmp(&y.amount), dir)),
            (None, Some(_)) => return Err(TestCaseError::fail(format!("missing price before known: {}", ctx()))),
            (Some(_), None) => Ordering::Less,
            (None, None) => Ordering::Equal,
        },
    };
    let full = primary.then_with(|| tiebreak(a, b));
    prop_assert!(full != Ordering::Greater, "out of order: {}", ctx());
    Ok(())
}

fn check_sort(input: &[TrainView], shuffled: &[TrainView], key: SortKey, dir: SortDir) -> Result<(), TestCaseError> {
    let mut out = input.to_vec();
    sort_trains(&mut out, key, dir);

    // Permutation: same multiset of views (ids are unique in the catalog).
    let by_id = |v: &[TrainView]| {
        let mut v = v.to_vec();
        v.sort_by(|a, b| a.id.cmp(&b.id));
        v
    };
    prop_assert_eq!(by_id(&out), by_id(input));

    for w in out.windows(2) {
        check_pair(&w[0], &w[1], key, dir)?;
    }

    // Independent of input order.
    let mut out2 = shuffled.to_vec();
    sort_trains(&mut out2, key, dir);
    prop_assert_eq!(out2, out);
    Ok(())
}

/// Views from a generated catalog and dataset, with optional overrides drawn
/// from small pools so ties, missing values, and mixed currencies are common.
fn arb_views() -> impl Strategy<Value = Vec<TrainView>> {
    arb_catalog_and_dataset()
        .prop_map(|(c, ds)| train_views(&c, Some(&ds), reference_now()))
        .prop_flat_map(|views| {
            let n = views.len();
            let name = prop::option::of(prop::sample::select(vec!["Acela", "acela", "Ácela", "Zug", "Éclair", "eurostar"]));
            let speed = prop::option::of(prop::option::of(prop::sample::select(vec![160u32, 250, 300, 320])));
            let price = prop::option::of(prop::option::of((
                prop::sample::select(vec!["EUR", "JPY", "USD"]),
                prop::sample::select(vec![10.0f64, 20.0, 55.5]),
            )));
            (Just(views), prop::collection::vec((name, speed, price), n))
        })
        .prop_map(|(mut views, overrides)| {
            for (v, (name, speed, price)) in views.iter_mut().zip(overrides) {
                if let Some(n) = name {
                    v.name = n.to_owned();
                }
                if let Some(s) = speed {
                    v.top_speed_kmh = s;
                }
                if let Some(p) = price {
                    v.lowest_price = p.map(|(c, a)| Money { amount: a, currency: c.to_owned() });
                }
            }
            views
        })
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(256))]

    // Feature: world-train-atlas, Property 13
    #[test]
    fn sorting_orders_a_permutation(
        (views, shuffled) in arb_views().prop_flat_map(|v| (Just(v.clone()), Just(v).prop_shuffle())),
        key in arb_sort_key(),
        dir in arb_sort_dir(),
    ) {
        check_sort(&views, &shuffled, key, dir)?;
    }
}
