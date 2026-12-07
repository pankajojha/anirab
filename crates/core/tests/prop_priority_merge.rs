// Feature: world-train-atlas, Property 17: Priority merge
//
// For any set of successful provider results, `merge_by_priority` returns
// exactly one record per key in the union, from the highest-priority provider
// that returned the key. Equal priorities are broken by the alphabetically
// smallest provider id, and within one provider the first record for a key
// wins.
//
// **Validates: Requirements 9.5**
mod common;
use std::collections::{BTreeMap, BTreeSet};

use atlas_core::merge::{merge_by_priority, ProviderOutcome, ProviderResult};
use atlas_core::schema::PriceRecord;
use common::strategies::*;
use proptest::prelude::*;

const PROVIDER_IDS: [&str; 6] = ["alpha", "beta", "curated", "delta", "echo", "partner"];
const ROUTES: [&str; 3] = ["r1", "r2", "r3"];
const CLASSES: [&str; 2] = ["eco", "first"];

/// One record for a small key space so providers overlap often. `min` carries
/// a unique tag so records that share a key remain distinguishable.
fn arb_record(provider: String) -> impl Strategy<Value = PriceRecord> {
    (
        0..ROUTES.len(),
        0..CLASSES.len(),
        arb_currency(),
        arb_min_max(),
        arb_availability(),
        any::<bool>(),
        arb_retrieved_at(),
    )
        .prop_map(move |(r, c, currency, (min, max), availability, promotion, retrieved_at)| {
            PriceRecord {
                route_id: ROUTES[r].to_string(),
                service_class_id: CLASSES[c].to_string(),
                currency,
                min,
                max,
                availability,
                promotion,
                provider_id: provider.clone(),
                retrieved_at,
            }
        })
}

/// One provider result. Priorities come from a tiny range so equal
/// priorities are common; about one in four providers fails.
fn arb_provider_result(provider: String) -> impl Strategy<Value = ProviderResult> {
    let records = prop::collection::vec(arb_record(provider.clone()), 0..8);
    (-2i32..=2, prop::bool::weighted(0.75), records).prop_map(move |(priority, ok, records)| {
        ProviderResult {
            provider_id: provider.clone(),
            priority,
            outcome: if ok {
                ProviderOutcome::Ok(records)
            } else {
                ProviderOutcome::Failed("timeout".into())
            },
        }
    })
}

/// Results from a random subset of distinct provider ids, in random order.
fn arb_provider_results() -> impl Strategy<Value = Vec<ProviderResult>> {
    prop::sample::subsequence(PROVIDER_IDS.to_vec(), 0..=PROVIDER_IDS.len())
        .prop_flat_map(|ids| {
            ids.into_iter()
                .map(|id| arb_provider_result(id.to_string()))
                .collect::<Vec<_>>()
        })
        .prop_shuffle()
}

/// Reference winner per key, computed independently of the implementation.
fn oracle(results: &[ProviderResult]) -> BTreeMap<String, PriceRecord> {
    let mut winners: BTreeMap<String, (i32, String, PriceRecord)> = BTreeMap::new();
    for r in results {
        let ProviderOutcome::Ok(records) = &r.outcome else { continue };
        let mut seen = BTreeSet::new();
        for rec in records {
            let key = format!("{}|{}", rec.route_id, rec.service_class_id);
            if !seen.insert(key.clone()) {
                continue; // first record per key within one provider
            }
            let beats = match winners.get(&key) {
                None => true,
                Some((p, id, _)) => {
                    r.priority > *p || (r.priority == *p && r.provider_id < *id)
                }
            };
            if beats {
                winners.insert(key, (r.priority, r.provider_id.clone(), rec.clone()));
            }
        }
    }
    winners.into_iter().map(|(k, (_, _, rec))| (k, rec)).collect()
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(256))]

    #[test]
    fn priority_merge_picks_highest_priority_record(results in arb_provider_results()) {
        let merged = merge_by_priority(&results, None);
        let expected = oracle(&results);

        // No key appears twice across fresh and retained.
        let fresh_keys: Vec<String> = merged.fresh.iter().map(PriceRecord::key).collect();
        let unique: BTreeSet<&String> = fresh_keys.iter().collect();
        prop_assert_eq!(unique.len(), fresh_keys.len(), "duplicate key in fresh");
        prop_assert!(merged.retained.is_empty(), "no previous dataset, nothing to retain");
        prop_assert_eq!(merged.len(), merged.keys().len());

        // Exactly the union of successful keys, each from the oracle winner.
        let expected_keys: Vec<String> = expected.keys().cloned().collect();
        prop_assert_eq!(&fresh_keys, &expected_keys, "fresh must be the sorted key union");
        for rec in &merged.fresh {
            prop_assert_eq!(Some(rec), expected.get(&rec.key()));
        }
    }
}
