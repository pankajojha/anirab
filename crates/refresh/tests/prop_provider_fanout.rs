//! Property test for the Refresh_Job provider fan-out.
//!
//! Feature: world-train-atlas, Property 15: Every enabled provider is called once.
//!
//! **Validates: Requirements 9.2**

use std::collections::{BTreeMap, BTreeSet};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use async_trait::async_trait;
use atlas_core::schema::{AvailabilityStatus, RawPriceRecord};
use chrono::{DateTime, TimeZone, Utc};
use proptest::prelude::*;
use refresh::alert::MemoryAlerter;
use refresh::catalog_data::embedded_catalog;
use refresh::invalidate::Invalidator;
use refresh::orchestrator::{Orchestrator, ProviderStatus};
use refresh::providers::{
    no_secrets, PriceProvider, ProviderConfig, ProviderContext, Registry, SecretRegistry,
};
use refresh::storage::MemoryStorage;

/// Pool of candidate provider ids; a random subset is registered.
const POOL: usize = 8;
/// Per-provider timeout used in the property; slow providers sleep far longer.
const TIMEOUT: Duration = Duration::from_millis(40);

fn pool_id(i: usize) -> String {
    format!("prov-{i}")
}

fn now() -> DateTime<Utc> {
    Utc.with_ymd_and_hms(2026, 12, 8, 6, 0, 0).unwrap()
}

/// Valid `(route_id, service_class_id, currency)` triples from the embedded catalog.
fn valid_keys() -> &'static [(String, String, String)] {
    static KEYS: OnceLock<Vec<(String, String, String)>> = OnceLock::new();
    KEYS.get_or_init(|| {
        let cat = embedded_catalog();
        let mut out = Vec::new();
        for route in cat.routes() {
            let train = cat.train(&route.train_id).expect("route train exists");
            for class in &train.service_classes {
                out.push((route.id.clone(), class.id.clone(), train.primary_currency.clone()));
            }
        }
        assert!(!out.is_empty(), "embedded catalog has priced keys");
        out
    })
}

#[derive(Debug, Clone)]
enum Outcome {
    /// Returns records for these indices into `valid_keys()` with these mins.
    Ok(Vec<(usize, u32)>),
    Error,
    Slow,
}

impl Outcome {
    fn expected_status(&self) -> ProviderStatus {
        match self {
            Outcome::Ok(_) => ProviderStatus::Ok,
            Outcome::Error => ProviderStatus::Failed,
            Outcome::Slow => ProviderStatus::TimedOut,
        }
    }
}

struct FakeProvider {
    id: String,
    priority: i32,
    outcome: Outcome,
    calls: Arc<AtomicUsize>,
}

#[async_trait]
impl PriceProvider for FakeProvider {
    fn id(&self) -> &str {
        &self.id
    }
    fn priority(&self) -> i32 {
        self.priority
    }
    async fn fetch_prices(&self, _: &ProviderContext) -> anyhow::Result<Vec<RawPriceRecord>> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        match &self.outcome {
            Outcome::Ok(recs) => {
                let keys = valid_keys();
                Ok(recs
                    .iter()
                    .map(|&(k, min)| {
                        let (route, class, currency) = &keys[k % keys.len()];
                        RawPriceRecord {
                            route_id: route.clone(),
                            service_class_id: class.clone(),
                            currency: currency.clone(),
                            min: f64::from(min),
                            max: None,
                            availability: AvailabilityStatus::Available,
                            promotion: None,
                            retrieved_at: Some(now()),
                        }
                    })
                    .collect())
            }
            Outcome::Error => anyhow::bail!("provider {} failed", self.id),
            Outcome::Slow => {
                tokio::time::sleep(Duration::from_secs(30)).await;
                Ok(Vec::new())
            }
        }
    }
}

struct NoopInvalidator;

#[async_trait]
impl Invalidator for NoopInvalidator {
    async fn invalidate_prices(&self) -> anyhow::Result<String> {
        Ok("I-test".into())
    }
}

#[derive(Debug, Clone)]
struct Registered {
    default_priority: i32,
    outcome: Outcome,
}

#[derive(Debug, Clone)]
struct Scenario {
    /// Registered providers keyed by pool index.
    registered: BTreeMap<usize, Registered>,
    /// Config entries: (pool index, enabled, priority override). Ids may repeat
    /// and may be unregistered.
    configs: Vec<(usize, bool, Option<i32>)>,
}

fn outcome_strategy() -> impl Strategy<Value = Outcome> {
    prop_oneof![
        5 => prop::collection::vec((0usize..1000, 1u32..5000), 0..6).prop_map(Outcome::Ok),
        3 => Just(Outcome::Error),
        1 => Just(Outcome::Slow),
    ]
}

fn scenario_strategy() -> impl Strategy<Value = Scenario> {
    let registered = prop::collection::btree_map(
        0..POOL,
        (-5i32..=5, outcome_strategy())
            .prop_map(|(default_priority, outcome)| Registered { default_priority, outcome }),
        0..=POOL,
    );
    let configs = prop::collection::vec(
        (0..POOL, prop::bool::weighted(0.7), prop::option::of(-10i32..=10)),
        0..12,
    );
    (registered, configs).prop_map(|(registered, configs)| Scenario { registered, configs })
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(256))]

    // Feature: world-train-atlas, Property 15: Every enabled provider is called once
    #[test]
    fn every_enabled_registered_provider_is_called_once(s in scenario_strategy()) {
        // Build the registry with one shared call counter per registered id.
        let mut registry = Registry::new();
        let mut counters: BTreeMap<usize, Arc<AtomicUsize>> = BTreeMap::new();
        for (&i, reg) in &s.registered {
            let calls = Arc::new(AtomicUsize::new(0));
            counters.insert(i, Arc::clone(&calls));
            let id = pool_id(i);
            let reg = reg.clone();
            registry.register(id.clone(), move || {
                Box::new(FakeProvider {
                    id: id.clone(),
                    priority: reg.default_priority,
                    outcome: reg.outcome.clone(),
                    calls: Arc::clone(&calls),
                }) as Box<dyn PriceProvider>
            });
        }

        let configs: Vec<ProviderConfig> = s
            .configs
            .iter()
            .map(|&(i, enabled, priority)| ProviderConfig { id: pool_id(i), enabled, priority })
            .collect();

        // Reference model: first occurrence per id decides; it must be registered and enabled.
        let mut seen = BTreeSet::new();
        let mut expected: Vec<(usize, i32)> = Vec::new(); // (pool index, effective priority)
        for &(i, enabled, priority) in &s.configs {
            if !seen.insert(i) {
                continue;
            }
            if let Some(reg) = s.registered.get(&i) {
                if enabled {
                    expected.push((i, priority.unwrap_or(reg.default_priority)));
                }
            }
        }

        let resolved = registry.resolve(&configs);

        let storage = Arc::new(MemoryStorage::in_memory());
        let secrets = SecretRegistry::new();
        let alerter = Arc::new(MemoryAlerter::new(secrets.clone()));
        let orch = Orchestrator::new(
            embedded_catalog().index().clone(),
            storage,
            Arc::new(NoopInvalidator),
            alerter,
            Arc::new(now),
            secrets,
            no_secrets(),
        )
        .with_provider_timeout(TIMEOUT);

        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_time()
            .build()
            .expect("tokio runtime");
        let report = rt.block_on(orch.run(&resolved)).expect("run succeeds with in-memory storage");

        // Each enabled registered provider (first occurrence) is called exactly once;
        // every other registered provider is never called.
        let expected_ids: BTreeSet<usize> = expected.iter().map(|&(i, _)| i).collect();
        for (i, calls) in &counters {
            let want = usize::from(expected_ids.contains(i));
            prop_assert_eq!(
                calls.load(Ordering::SeqCst),
                want,
                "provider {} call count", pool_id(*i)
            );
        }

        // The report lists each resolved provider once, in config order, with
        // its effective priority and the status matching its outcome.
        prop_assert_eq!(report.providers.len(), expected.len());
        for (run, &(i, priority)) in report.providers.iter().zip(&expected) {
            prop_assert_eq!(&run.provider_id, &pool_id(i));
            prop_assert_eq!(run.priority, priority);
            prop_assert_eq!(&run.status, &s.registered[&i].outcome.expected_status());
        }
        let ok: BTreeSet<String> = expected
            .iter()
            .filter(|(i, _)| matches!(s.registered[i].outcome, Outcome::Ok(_)))
            .map(|&(i, _)| pool_id(i))
            .collect();
        let failed: BTreeSet<String> = expected
            .iter()
            .filter(|(i, _)| !matches!(s.registered[i].outcome, Outcome::Ok(_)))
            .map(|&(i, _)| pool_id(i))
            .collect();
        prop_assert_eq!(report.providers_ok.iter().cloned().collect::<BTreeSet<_>>(), ok);
        prop_assert_eq!(report.providers_failed.iter().cloned().collect::<BTreeSet<_>>(), failed);
    }
}
