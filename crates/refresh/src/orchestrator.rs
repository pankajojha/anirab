//! Refresh run orchestration (Req 9.2, 9.4–9.9, 10.1–10.4).
//!
//! One [`Orchestrator::run`]:
//!
//! 1. Runs every resolved provider concurrently (`join_all`), each wrapped in
//!    `tokio::time::timeout` (default [`PROVIDER_TIMEOUT`]). A timeout or
//!    error marks that provider failed.
//! 2. Validates every raw record with `validate_price_record`; rejects are
//!    dropped and counted per [`RejectReason::as_str`].
//! 3. Merges with `merge_by_priority` against the published dataset, so
//!    failed providers keep their previous records.
//! 4. If every provider failed: no writes, no invalidation, all-failed alert.
//! 5. Otherwise runs `detect_deal` on the fresh records only (against the 30
//!    days of history before today), publishes `data/prices.json`, upserts the
//!    fresh records into today's history snapshot, invalidates the CDN path
//!    (alerting on failure without failing the run), and sends a
//!    partial-failure alert when some providers failed.
//!
//! Every side effect is injected ([`Storage`], [`Invalidator`], [`Alerter`],
//! clock, [`SecretRegistry`]) so tests run against in-memory fakes.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use atlas_core::catalog::CatalogIndex;
use atlas_core::deals::{detect_deal, DEFAULT_DEAL_THRESHOLD_PCT};
use atlas_core::merge::{merge_by_priority, ProviderOutcome, ProviderResult};
use atlas_core::prices::validate_price_record;
use atlas_core::schema::{HistorySnapshot, PriceDataset, PriceRecord, PublishedPrice};
use atlas_core::PRICE_DATASET_SCHEMA_VERSION;
use chrono::{DateTime, Utc};
use serde::Serialize;

use crate::alert::{Alert, Alerter, ProviderFailure};
use crate::invalidate::{Invalidator, PRICES_PATH};
use crate::providers::curated::Clock;
use crate::providers::{PriceProvider, ProviderContext, SecretFn, SecretRegistry, PROVIDER_TIMEOUT};
use crate::storage::{load_recent_history, Storage};

/// Env var overriding the Deal_Threshold percentage.
pub const DEAL_THRESHOLD_ENV: &str = "DEAL_THRESHOLD_PCT";

/// Parses a Deal_Threshold value. Blank or missing yields the default; the
/// value must be a finite number strictly between 0 and 100.
pub fn parse_deal_threshold(raw: Option<&str>) -> anyhow::Result<f64> {
    match raw.map(str::trim) {
        None | Some("") => Ok(DEFAULT_DEAL_THRESHOLD_PCT),
        Some(s) => {
            let v: f64 = s
                .parse()
                .map_err(|_| anyhow::anyhow!("{DEAL_THRESHOLD_ENV}={s:?} is not a number"))?;
            if v.is_finite() && v > 0.0 && v < 100.0 {
                Ok(v)
            } else {
                anyhow::bail!("{DEAL_THRESHOLD_ENV}={s:?} must be between 0 and 100 (exclusive)")
            }
        }
    }
}

/// Reads [`DEAL_THRESHOLD_ENV`].
pub fn deal_threshold_from_env() -> anyhow::Result<f64> {
    parse_deal_threshold(std::env::var(DEAL_THRESHOLD_ENV).ok().as_deref())
}

/// Outcome of one provider in a run.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ProviderStatus {
    Ok,
    Failed,
    TimedOut,
}

/// Per-provider line of the [`RunReport`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ProviderRun {
    pub provider_id: String,
    pub priority: i32,
    pub status: ProviderStatus,
    /// Raw records returned (0 on failure).
    pub fetched: usize,
    pub accepted: usize,
    pub rejected: usize,
    /// Redacted error message for failed or timed-out providers.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    pub duration_ms: u64,
}

/// Summary of one run, returned by the Lambda and logged as JSON.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct RunReport {
    pub started_at: DateTime<Utc>,
    pub deal_threshold_pct: f64,
    pub providers: Vec<ProviderRun>,
    pub providers_ok: Vec<String>,
    pub providers_failed: Vec<String>,
    /// Records that passed validation across all successful providers.
    pub accepted: usize,
    /// Rejected record counts keyed by `RejectReason::as_str()`.
    pub rejected: BTreeMap<String, usize>,
    pub rejected_total: usize,
    /// Merged fresh records (one per key) published from this run.
    pub fresh: usize,
    /// Previous records kept for failed providers.
    pub retained: usize,
    /// Records in the published dataset.
    pub records: usize,
    /// Deals among the fresh records.
    pub deals: usize,
    pub published: bool,
    pub history_written: bool,
    pub invalidated: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub invalidation_id: Option<String>,
    /// Alert kinds sent during the run.
    pub alerts: Vec<String>,
}

/// Runs refreshes against injected dependencies.
pub struct Orchestrator {
    pub catalog: CatalogIndex,
    pub storage: Arc<dyn Storage>,
    pub invalidator: Arc<dyn Invalidator>,
    pub alerter: Arc<dyn Alerter>,
    pub clock: Clock,
    pub secrets: SecretRegistry,
    /// Secret getter handed to providers; should be wrapped by `secrets`.
    pub get_secret: SecretFn,
    pub deal_threshold_pct: f64,
    pub provider_timeout: Duration,
}

impl Orchestrator {
    /// Orchestrator with the default threshold and timeout. `get_secret` is
    /// wrapped by `secrets` so fetched values are redacted from logs.
    pub fn new(
        catalog: CatalogIndex,
        storage: Arc<dyn Storage>,
        invalidator: Arc<dyn Invalidator>,
        alerter: Arc<dyn Alerter>,
        clock: Clock,
        secrets: SecretRegistry,
        get_secret: SecretFn,
    ) -> Self {
        let get_secret = secrets.wrap(get_secret);
        Self {
            catalog,
            storage,
            invalidator,
            alerter,
            clock,
            secrets,
            get_secret,
            deal_threshold_pct: DEFAULT_DEAL_THRESHOLD_PCT,
            provider_timeout: PROVIDER_TIMEOUT,
        }
    }

    pub fn with_deal_threshold(mut self, pct: f64) -> Self {
        self.deal_threshold_pct = pct;
        self
    }

    pub fn with_provider_timeout(mut self, timeout: Duration) -> Self {
        self.provider_timeout = timeout;
        self
    }

    /// One refresh run over `providers` (already resolved: enabled and
    /// registered). Storage read/write errors fail the run before or after
    /// partial writes are possible; provider, invalidation, and alert
    /// failures do not.
    pub async fn run<P: PriceProvider>(&self, providers: &[P]) -> anyhow::Result<RunReport> {
        let now = (self.clock)();
        let mut ctx = ProviderContext::new(self.catalog.clone(), Arc::clone(&self.get_secret));
        ctx.deadline = Instant::now() + self.provider_timeout;

        // 1. Fetch concurrently with a per-provider timeout.
        let fetches = providers.iter().map(|p| {
            let ctx = &ctx;
            async move {
                let started = Instant::now();
                let res = tokio::time::timeout(self.provider_timeout, p.fetch_prices(ctx)).await;
                (p, res, started.elapsed())
            }
        });
        let outcomes = futures_util::future::join_all(fetches).await;

        // 2. Validate.
        let mut runs = Vec::with_capacity(outcomes.len());
        let mut results = Vec::with_capacity(outcomes.len());
        let mut failures = Vec::new();
        let mut rejected: BTreeMap<String, usize> = BTreeMap::new();
        let mut accepted_total = 0;
        for (p, res, elapsed) in outcomes {
            let id = p.id().to_owned();
            let priority = p.priority();
            let duration_ms = u64::try_from(elapsed.as_millis()).unwrap_or(u64::MAX);
            let (status, outcome, fetched, accepted, rejected_n, error) = match res {
                Ok(Ok(raw)) => {
                    let mut ok = Vec::with_capacity(raw.len());
                    let mut rej = 0;
                    for r in &raw {
                        match validate_price_record(r, &self.catalog, &id, now) {
                            Ok(rec) => ok.push(rec),
                            Err(reason) => {
                                rej += 1;
                                *rejected.entry(reason.as_str().to_owned()).or_default() += 1;
                                tracing::debug!(
                                    provider = %id,
                                    key = %format!("{}|{}", r.route_id, r.service_class_id),
                                    reason = reason.as_str(),
                                    "price record rejected"
                                );
                            }
                        }
                    }
                    accepted_total += ok.len();
                    let n = ok.len();
                    (ProviderStatus::Ok, ProviderOutcome::Ok(ok), raw.len(), n, rej, None)
                }
                Ok(Err(err)) => {
                    let msg = self.secrets.redact_error(&err);
                    (ProviderStatus::Failed, ProviderOutcome::Failed(msg.clone()), 0, 0, 0, Some(msg))
                }
                Err(_) => {
                    let msg = format!("timed out after {} s", self.provider_timeout.as_secs_f64());
                    (ProviderStatus::TimedOut, ProviderOutcome::Failed(msg.clone()), 0, 0, 0, Some(msg))
                }
            };
            if let Some(e) = &error {
                tracing::warn!(provider = %id, error = %e, "provider failed");
                failures.push(ProviderFailure { provider_id: id.clone(), error: e.clone() });
            }
            runs.push(ProviderRun {
                provider_id: id.clone(),
                priority,
                status,
                fetched,
                accepted,
                rejected: rejected_n,
                error,
                duration_ms,
            });
            results.push(ProviderResult { provider_id: id, priority, outcome });
        }

        // 3. Merge against the published dataset.
        let previous = self.storage.read_prices().await?;
        let merged = merge_by_priority(&results, previous.as_ref());

        let mut report = RunReport {
            started_at: now,
            deal_threshold_pct: self.deal_threshold_pct,
            providers: runs,
            providers_ok: merged.succeeded_providers.clone(),
            providers_failed: merged.failed_providers.clone(),
            accepted: accepted_total,
            rejected_total: rejected.values().sum(),
            rejected,
            fresh: merged.fresh.len(),
            retained: merged.retained.len(),
            records: 0,
            deals: 0,
            published: false,
            history_written: false,
            invalidated: false,
            invalidation_id: None,
            alerts: Vec::new(),
        };

        // 4. Every provider failed: leave everything untouched.
        if merged.all_failed() {
            report.fresh = 0;
            report.retained = 0;
            report.records = previous.as_ref().map_or(0, |p| p.records.len());
            self.alert(&Alert::all_failed(&failures), "all_failed", &mut report).await;
            self.log_report(&report);
            return Ok(report);
        }

        // 5. Deals on fresh records only, against history before today.
        let today = now.date_naive();
        let history = load_recent_history(self.storage.as_ref(), today).await?;
        let mut mins: BTreeMap<String, Vec<f64>> = BTreeMap::new();
        for snap in &history {
            for r in &snap.records {
                mins.entry(r.key()).or_default().push(r.min);
            }
        }
        let mut records: Vec<PublishedPrice> = merged
            .fresh
            .iter()
            .map(|r| {
                let hist = mins.get(&r.key()).map_or(&[][..], Vec::as_slice);
                detect_deal(r, hist, self.deal_threshold_pct).publish(r.clone())
            })
            .collect();
        report.deals = records.iter().filter(|p| p.is_deal).count();
        records.extend(merged.retained.iter().cloned());
        records.sort_by(|a, b| {
            a.record
                .key()
                .cmp(&b.record.key())
                .then_with(|| a.record.provider_id.cmp(&b.record.provider_id))
        });
        report.records = records.len();

        let dataset = PriceDataset {
            schema_version: PRICE_DATASET_SCHEMA_VERSION,
            generated_at: now,
            deal_threshold_pct: self.deal_threshold_pct,
            records,
        };
        self.storage.write_prices(&dataset).await?;
        report.published = true;

        // History: upsert fresh records into today's snapshot by key.
        let mut by_key: BTreeMap<String, PriceRecord> = self
            .storage
            .read_history(today)
            .await?
            .map(|s| s.records.into_iter().map(|r| (r.key(), r)).collect())
            .unwrap_or_default();
        for r in &merged.fresh {
            by_key.insert(r.key(), r.clone());
        }
        let snapshot = HistorySnapshot { date: today, records: by_key.into_values().collect() };
        self.storage.write_history(&snapshot).await?;
        report.history_written = true;

        // Invalidate; failure alerts but does not fail the run.
        match self.invalidator.invalidate_prices().await {
            Ok(id) => {
                report.invalidated = true;
                report.invalidation_id = Some(id);
            }
            Err(err) => {
                let msg = self.secrets.redact_error(&err);
                self.alert(&Alert::invalidation_failed(PRICES_PATH, &msg), "invalidation_failed", &mut report)
                    .await;
            }
        }

        if merged.partial_failure() {
            self.alert(
                &Alert::partial_failure(&failures, &merged.succeeded_providers),
                "partial_failure",
                &mut report,
            )
            .await;
        }

        self.log_report(&report);
        Ok(report)
    }

    async fn alert(&self, alert: &Alert, kind: &str, report: &mut RunReport) {
        let alert = alert.redacted(&self.secrets);
        match self.alerter.send(&alert).await {
            Ok(()) => report.alerts.push(kind.to_owned()),
            Err(err) => {
                tracing::error!(kind, error = %self.secrets.redact_error(&err), "alert failed");
            }
        }
    }

    fn log_report(&self, report: &RunReport) {
        let json = serde_json::to_string(report).unwrap_or_else(|e| format!("{{\"error\":\"{e}\"}}"));
        tracing::info!(report = %self.secrets.redact(&json), "refresh run complete");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::alert::{AlertKind, MemoryAlerter};
    use crate::catalog_data::embedded_catalog;
    use crate::providers::{no_secrets, ConfiguredProvider, CuratedProvider};
    use crate::storage::MemoryStorage;
    use async_trait::async_trait;
    use atlas_core::schema::RawPriceRecord;
    use chrono::TimeZone;
    use std::sync::Mutex;

    fn now() -> DateTime<Utc> {
        Utc.with_ymd_and_hms(2026, 12, 8, 6, 0, 0).unwrap()
    }

    #[derive(Default)]
    struct FakeInvalidator {
        fail: bool,
        calls: Mutex<u32>,
    }

    #[async_trait]
    impl Invalidator for FakeInvalidator {
        async fn invalidate_prices(&self) -> anyhow::Result<String> {
            *self.calls.lock().unwrap() += 1;
            if self.fail {
                anyhow::bail!("throttled")
            }
            Ok("I1".into())
        }
    }

    struct Failing;

    #[async_trait]
    impl PriceProvider for Failing {
        fn id(&self) -> &str {
            "partner"
        }
        fn priority(&self) -> i32 {
            10
        }
        async fn fetch_prices(&self, _: &ProviderContext) -> anyhow::Result<Vec<RawPriceRecord>> {
            anyhow::bail!("boom")
        }
    }

    struct Fixture {
        storage: Arc<MemoryStorage>,
        inv: Arc<FakeInvalidator>,
        alerter: Arc<MemoryAlerter>,
        orch: Orchestrator,
    }

    fn fixture(fail_invalidation: bool) -> Fixture {
        let storage = Arc::new(MemoryStorage::in_memory());
        let inv = Arc::new(FakeInvalidator { fail: fail_invalidation, ..Default::default() });
        let secrets = SecretRegistry::new();
        let alerter = Arc::new(MemoryAlerter::new(secrets.clone()));
        let orch = Orchestrator::new(
            embedded_catalog().index().clone(),
            storage.clone(),
            inv.clone(),
            alerter.clone(),
            Arc::new(now),
            secrets,
            no_secrets(),
        );
        Fixture { storage, inv, alerter, orch }
    }

    fn curated() -> ConfiguredProvider {
        ConfiguredProvider::new(Box::new(CuratedProvider::with_clock(Arc::new(now))), None)
    }

    #[test]
    fn deal_threshold_parsing() {
        assert_eq!(parse_deal_threshold(None).unwrap(), 15.0);
        assert_eq!(parse_deal_threshold(Some(" ")).unwrap(), 15.0);
        assert_eq!(parse_deal_threshold(Some("20")).unwrap(), 20.0);
        for bad in ["abc", "0", "100", "-5", "NaN", "inf"] {
            assert!(parse_deal_threshold(Some(bad)).is_err(), "{bad}");
        }
    }

    #[tokio::test]
    async fn curated_run_publishes_history_and_invalidates() {
        let f = fixture(false);
        let report = f.orch.run(&[curated()]).await.unwrap();
        assert!(report.published && report.history_written && report.invalidated);
        assert_eq!(report.providers_ok, vec!["curated".to_owned()]);
        assert_eq!(report.rejected_total, 0);
        assert!(report.alerts.is_empty());

        let ds = f.storage.read_prices().await.unwrap().unwrap();
        assert_eq!(ds.schema_version, 1);
        assert_eq!(ds.generated_at, now());
        assert_eq!(ds.records.len(), report.records);
        assert!(ds.records.windows(2).all(|w| w[0].record.key() <= w[1].record.key()));
        let snap = f.storage.read_history(now().date_naive()).await.unwrap().unwrap();
        assert_eq!(snap.records.len(), report.fresh);
        assert_eq!(*f.inv.calls.lock().unwrap(), 1);

        // A second run on the same day replaces by key instead of duplicating.
        f.orch.run(&[curated()]).await.unwrap();
        let snap2 = f.storage.read_history(now().date_naive()).await.unwrap().unwrap();
        assert_eq!(snap2.records.len(), snap.records.len());
    }

    #[tokio::test]
    async fn all_failed_leaves_everything_untouched() {
        let f = fixture(false);
        let report = f.orch.run(&[Failing]).await.unwrap();
        assert!(!report.published && !report.history_written && !report.invalidated);
        assert_eq!(report.alerts, vec!["all_failed".to_owned()]);
        assert!(f.storage.store().keys().is_empty());
        assert_eq!(*f.inv.calls.lock().unwrap(), 0);
        assert_eq!(f.alerter.sent()[0].kind, AlertKind::AllFailed);
    }

    #[tokio::test]
    async fn invalidation_failure_alerts_without_failing() {
        let f = fixture(true);
        let report = f.orch.run(&[curated()]).await.unwrap();
        assert!(report.published && !report.invalidated);
        assert_eq!(report.alerts, vec!["invalidation_failed".to_owned()]);
        assert_eq!(f.alerter.sent()[0].kind, AlertKind::InvalidationFailed);
    }

    #[tokio::test]
    async fn partial_failure_alerts_after_publish() {
        let f = fixture(false);
        let providers: Vec<Box<dyn PriceProvider>> = vec![Box::new(curated()), Box::new(Failing)];
        let providers: Vec<ConfiguredProvider> =
            providers.into_iter().map(|p| ConfiguredProvider::new(p, None)).collect();
        let report = f.orch.run(&providers).await.unwrap();
        assert!(report.published);
        assert_eq!(report.providers_failed, vec!["partner".to_owned()]);
        assert_eq!(report.alerts, vec!["partial_failure".to_owned()]);
    }

    #[tokio::test]
    async fn slow_provider_times_out() {
        struct Slow;
        #[async_trait]
        impl PriceProvider for Slow {
            fn id(&self) -> &str {
                "slow"
            }
            fn priority(&self) -> i32 {
                1
            }
            async fn fetch_prices(&self, _: &ProviderContext) -> anyhow::Result<Vec<RawPriceRecord>> {
                tokio::time::sleep(Duration::from_secs(5)).await;
                Ok(vec![])
            }
        }
        let f = fixture(false);
        let orch = f.orch.with_provider_timeout(Duration::from_millis(20));
        let report = orch.run(&[Slow]).await.unwrap();
        assert_eq!(report.providers[0].status, ProviderStatus::TimedOut);
        assert_eq!(report.alerts, vec!["all_failed".to_owned()]);
    }
}
