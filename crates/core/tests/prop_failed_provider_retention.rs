// Feature: world-train-atlas, Property 18: Failed providers keep previous records
//
// For any previous dataset and split of providers into succeeded / failed /
// absent, `merge_by_priority` retains a previous record (unchanged) iff its
// provider FAILED this run and no successful provider returned its key.
// Records from providers absent from the results are dropped, and
// `all_failed()` is true iff no provider succeeded (including empty results).
//
// **Validates: Requirements 9.8**

mod common;

use std::collections::{BTreeMap, BTreeSet};

use atlas_core::catalog::Catalog;
use atlas_core::merge::{merge_by_priority, ProviderOutcome, ProviderResult};
use atlas_core::schema::{PriceDataset, PublishedPrice};
use common::strategies::*;
use proptest::prelude::*;
use proptest::sample::subsequence;

/// What a provider did in this run.
#[derive(Debug, Clone, Copy)]
enum Fate {
    Absent,
    Failed,
    Ok,
}

fn arb_fate() -> impl Strategy<Value = Fate> {
    prop_oneof![1 => Just(Fate::Absent), 2 => Just(Fate::Failed), 2 => Just(Fate::Ok)]
}

/// Results for one provider: `None` when absent from the run.
fn arb_provider_result(
    catalog: &Catalog,
    provider_id: &'static str,
    fate: Fate,
) -> BoxedStrategy<Option<ProviderResult>> {
    match fate {
        Fate::Absent => Just(None).boxed(),
        Fate::Failed => (-5i32..=5)
            .prop_map(move |priority| {
                Some(ProviderResult {
                    provider_id: provider_id.to_owned(),
                    priority,
                    outcome: ProviderOutcome::Failed("timeout".into()),
                })
            })
            .boxed(),
        Fate::Ok => {
            let catalog = catalog.clone();
            let keys = price_keys(&catalog);
            let n = keys.len();
            ((-5i32..=5), subsequence(keys, 0..=n))
                .prop_flat_map(move |(priority, keys)| {
                    let records: Vec<_> = keys
                        .into_iter()
                        .map(|(r, c)| arb_price_record_for(&catalog, r, c))
                        .collect();
                    records.prop_map(move |records| {
                        let records = records
                            .into_iter()
                            .map(|mut r| {
                                r.provider_id = provider_id.to_owned();
                                r
                            })
                            .collect();
                        Some(ProviderResult {
                            provider_id: provider_id.to_owned(),
                            priority,
                            outcome: ProviderOutcome::Ok(records),
                        })
                    })
                })
                .boxed()
        }
    }
}

/// A catalog, a previous dataset (or none), and this run's provider results
/// in a shuffled order.
fn arb_scenario() -> impl Strategy<Value = (Option<PriceDataset>, Vec<ProviderResult>)> {
    arb_priced_catalog().prop_flat_map(|catalog| {
        let fates = prop::collection::vec(arb_fate(), PROVIDER_IDS.len());
        let prev = prop::option::weighted(0.9, arb_price_dataset(&catalog));
        (Just(catalog), fates, prev).prop_flat_map(|(catalog, fates, prev)| {
            let results: Vec<_> = PROVIDER_IDS
                .iter()
                .zip(fates)
                .map(|(id, fate)| arb_provider_result(&catalog, id, fate))
                .collect();
            (Just(prev), results.prop_map(|r| r.into_iter().flatten().collect::<Vec<_>>()).prop_shuffle())
        })
    })
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(256))]

    #[test]
    fn failed_providers_keep_previous_records((prev, results) in arb_scenario()) {
        let merged = merge_by_priority(&results, prev.as_ref());

        let failed: BTreeSet<&str> = results
            .iter()
            .filter(|r| !r.succeeded())
            .map(|r| r.provider_id.as_str())
            .collect();
        let fresh_keys: BTreeSet<String> = results
            .iter()
            .filter_map(|r| match &r.outcome {
                ProviderOutcome::Ok(recs) => Some(recs.iter().map(|x| x.key())),
                ProviderOutcome::Failed(_) => None,
            })
            .flatten()
            .collect();

        // Oracle: previous records from failed providers whose key no
        // successful provider returned.
        let expected: BTreeMap<String, &PublishedPrice> = prev
            .iter()
            .flat_map(|ds| ds.records.iter())
            .filter(|p| failed.contains(p.record.provider_id.as_str()))
            .filter(|p| !fresh_keys.contains(&p.record.key()))
            .map(|p| (p.record.key(), p))
            .collect();

        let actual: BTreeMap<String, &PublishedPrice> =
            merged.retained.iter().map(|p| (p.record.key(), p)).collect();
        prop_assert_eq!(actual.len(), merged.retained.len(), "duplicate retained keys");
        prop_assert_eq!(
            actual.keys().collect::<Vec<_>>(),
            expected.keys().collect::<Vec<_>>()
        );

        // Retained records are unchanged: equal and byte-equal when serialized.
        for (key, exp) in &expected {
            let got = actual[key];
            prop_assert_eq!(got, *exp);
            prop_assert_eq!(
                serde_json::to_string(got).unwrap(),
                serde_json::to_string(*exp).unwrap()
            );
        }

        // No retained record belongs to a succeeded or absent provider, and
        // no retained key collides with a fresh key.
        for p in &merged.retained {
            prop_assert!(failed.contains(p.record.provider_id.as_str()));
            prop_assert!(!fresh_keys.contains(&p.record.key()));
        }
        let merged_fresh: BTreeSet<String> = merged.fresh.iter().map(|r| r.key()).collect();
        prop_assert_eq!(&merged_fresh, &fresh_keys);

        // all_failed iff no provider succeeded (including empty results).
        prop_assert_eq!(merged.all_failed(), !results.iter().any(|r| r.succeeded()));
        prop_assert_eq!(
            merged.failed_providers.iter().map(String::as_str).collect::<BTreeSet<_>>(),
            failed
        );
    }
}
