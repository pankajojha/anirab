//! Orchestrator integration tests: fake providers, in-memory storage, a fake
//! clock, and faked AWS (CloudFront invalidation API, alert channel).
//!
//! **Validates: Requirements 9.3, 9.6, 9.7, 9.8, 9.9**

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

use async_trait::async_trait;
use atlas_core::schema::{
    AvailabilityStatus, DealReason, HistorySnapshot, PriceDataset, PriceRecord, PublishedPrice,
    RawPriceRecord,
};
use chrono::{DateTime, Days, NaiveDate, TimeZone, Utc};
use refresh::alert::{AlertKind, MemoryAlerter};
use refresh::catalog_data::embedded_catalog;
use refresh::invalidate::{InvalidationApi, Invalidator, RetryingInvalidator, SleepFn};
use refresh::orchestrator::{Orchestrator, ProviderStatus, RunReport};
use refresh::providers::curated::Clock;
use refresh::providers::{
    no_secrets, parse_provider_configs, CuratedProvider, PriceProvider, ProviderContext, Registry,
    SecretFn, SecretRegistry,
};
use refresh::storage::{history_key, MemoryStorage, Storage, PRICES_KEY};

// ---------------------------------------------------------------------------
// Fixtures
// ---------------------------------------------------------------------------

fn now() -> DateTime<Utc> {
    Utc.with_ymd_and_hms(2026, 12, 8, 6, 0, 0).unwrap()
}

fn today() -> NaiveDate {
    now().date_naive()
}

fn days_ago(n: u64) -> NaiveDate {
    today().checked_sub_days(Days::new(n)).unwrap()
}

/// Fake clock: a settable instant shared with the orchestrator.
#[derive(Clone)]
struct FakeClock(Arc<Mutex<DateTime<Utc>>>);

impl FakeClock {
    fn new(t: DateTime<Utc>) -> Self {
        Self(Arc::new(Mutex::new(t)))
    }
    fn set(&self, t: DateTime<Utc>) {
        *self.0.lock().unwrap() = t;
    }
    fn clock(&self) -> Clock {
        let inner = Arc::clone(&self.0);
        Arc::new(move || *inner.lock().unwrap())
    }
}

/// Distinct valid `(route_id, service_class_id, currency)` keys from the catalog.
fn keys() -> &'static [(String, String, String)] {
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
        assert!(out.len() >= 3, "embedded catalog has at least 3 priced keys");
        out
    })
}

fn key_str(i: usize) -> String {
    format!("{}|{}", keys()[i].0, keys()[i].1)
}

fn raw(i: usize, min: f64) -> RawPriceRecord {
    let (route, class, currency) = &keys()[i];
    RawPriceRecord {
        route_id: route.clone(),
        service_class_id: class.clone(),
        currency: currency.clone(),
        min,
        max: None,
        availability: AvailabilityStatus::Available,
        promotion: None,
        retrieved_at: Some(now()),
    }
}

fn record(i: usize, min: f64, provider: &str, at: DateTime<Utc>) -> PriceRecord {
    let (route, class, currency) = &keys()[i];
    PriceRecord {
        route_id: route.clone(),
        service_class_id: class.clone(),
        currency: currency.clone(),
        min,
        max: None,
        availability: AvailabilityStatus::Limited,
        promotion: false,
        provider_id: provider.into(),
        retrieved_at: at,
    }
}

fn published(r: PriceRecord) -> PublishedPrice {
    PublishedPrice { record: r, is_deal: false, deal_reason: None, savings_pct: None, median_min_30d: None }
}

#[derive(Clone)]
enum Behavior {
    Ok(Vec<RawPriceRecord>),
    Fail(String),
    /// Fetches the named secret, then fails with a message containing it.
    LeakSecret(String),
}

struct FakeProvider {
    id: String,
    priority: i32,
    behavior: Behavior,
    calls: Arc<AtomicUsize>,
}

impl FakeProvider {
    fn new(id: &str, priority: i32, behavior: Behavior) -> Self {
        Self { id: id.into(), priority, behavior, calls: Arc::default() }
    }
}

#[async_trait]
impl PriceProvider for FakeProvider {
    fn id(&self) -> &str {
        &self.id
    }
    fn priority(&self) -> i32 {
        self.priority
    }
    async fn fetch_prices(&self, ctx: &ProviderContext) -> anyhow::Result<Vec<RawPriceRecord>> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        match &self.behavior {
            Behavior::Ok(recs) => Ok(recs.clone()),
            Behavior::Fail(msg) => anyhow::bail!("{msg}"),
            Behavior::LeakSecret(name) => {
                let token = (ctx.get_secret)(name.clone()).await?;
                anyhow::bail!("partner API returned 401 for token {token}")
            }
        }
    }
}

/// Fake CloudFront `CreateInvalidation`: fails the first `failures` calls.
#[derive(Default)]
struct FakeCloudFront {
    failures: usize,
    calls: Mutex<Vec<Vec<String>>>,
}

#[async_trait]
impl InvalidationApi for FakeCloudFront {
    async fn create_invalidation(&self, paths: &[String], _reference: &str) -> anyhow::Result<String> {
        let mut calls = self.calls.lock().unwrap();
        calls.push(paths.to_vec());
        if calls.len() <= self.failures {
            anyhow::bail!("Throttling: rate exceeded")
        }
        Ok(format!("I-{}", calls.len()))
    }
}

/// Simple invalidator counting calls; always succeeds.
#[derive(Default)]
struct CountingInvalidator {
    calls: AtomicUsize,
}

#[async_trait]
impl Invalidator for CountingInvalidator {
    async fn invalidate_prices(&self) -> anyhow::Result<String> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        Ok("I-count".into())
    }
}

fn no_sleep() -> SleepFn {
    Arc::new(|_| Box::pin(async {}))
}

struct Harness {
    storage: Arc<MemoryStorage>,
    alerter: Arc<MemoryAlerter>,
    clock: FakeClock,
    orch: Orchestrator,
}

fn harness_with(invalidator: Arc<dyn Invalidator>, get_secret: SecretFn) -> Harness {
    let storage = Arc::new(MemoryStorage::in_memory());
    let secrets = SecretRegistry::new();
    let alerter = Arc::new(MemoryAlerter::new(secrets.clone()));
    let clock = FakeClock::new(now());
    let orch = Orchestrator::new(
        embedded_catalog().index().clone(),
        storage.clone(),
        invalidator,
        alerter.clone(),
        clock.clock(),
        secrets,
        get_secret,
    );
    Harness { storage, alerter, clock, orch }
}

fn harness() -> (Harness, Arc<CountingInvalidator>) {
    let inv = Arc::new(CountingInvalidator::default());
    (harness_with(inv.clone(), no_secrets()), inv)
}

async fn seed_prices(storage: &MemoryStorage, records: Vec<PublishedPrice>) {
    let ds = PriceDataset {
        schema_version: 1,
        generated_at: now() - chrono::Duration::days(1),
        deal_threshold_pct: 15.0,
        records,
    };
    storage.write_prices(&ds).await.unwrap();
}

fn site_body(s: &MemoryStorage) -> Option<Vec<u8>> {
    s.store().object("site", PRICES_KEY).map(|o| o.body)
}

fn history_body(s: &MemoryStorage, d: NaiveDate) -> Option<Vec<u8>> {
    s.store().object("data", &history_key(d)).map(|o| o.body)
}

// ---------------------------------------------------------------------------
// Success: publish, history append, invalidation
// ---------------------------------------------------------------------------

#[tokio::test]
async fn success_publishes_dataset_appends_history_and_invalidates_once() {
    let (h, inv) = harness();
    let curated = CuratedProvider::with_clock(h.clock.clock());
    let report = h.orch.run(&[curated]).await.unwrap();

    assert!(report.published && report.history_written && report.invalidated);
    assert_eq!(report.providers_ok, vec!["curated".to_owned()]);
    assert!(report.providers_failed.is_empty());
    assert!(report.alerts.is_empty());
    assert!(h.alerter.sent().is_empty());
    assert_eq!(inv.calls.load(Ordering::SeqCst), 1);

    // Dataset object with headers (Req 9.6).
    let obj = h.storage.store().object("site", PRICES_KEY).expect("prices.json written");
    assert_eq!(obj.opts.content_type, "application/json");
    assert_eq!(obj.opts.cache_control.as_deref(), Some("public, max-age=300, s-maxage=86400"));
    let ds: PriceDataset = serde_json::from_slice(&obj.body).unwrap();
    assert_eq!(ds.schema_version, 1);
    assert_eq!(ds.generated_at, now());
    assert_eq!(ds.records.len(), report.records);
    assert!(!ds.records.is_empty());
    assert!(ds.records.windows(2).all(|w| w[0].record.key() < w[1].record.key()));
    assert!(ds.records.iter().all(|p| p.record.provider_id == "curated"));

    // Today's history snapshot holds exactly the accepted records.
    let hist = h.storage.store().object("data", &history_key(today())).expect("history written");
    assert_eq!(hist.opts.content_type, "application/json");
    let snap: HistorySnapshot = serde_json::from_slice(&hist.body).unwrap();
    assert_eq!(snap.date, today());
    let published: Vec<PriceRecord> = ds.records.iter().map(|p| p.record.clone()).collect();
    assert_eq!(snap.records, published);
    assert_eq!(snap.records.len(), report.accepted);
}

#[tokio::test]
async fn second_run_same_day_replaces_history_by_key() {
    let (h, inv) = harness();
    let first = FakeProvider::new("alpha", 0, Behavior::Ok(vec![raw(0, 100.0), raw(1, 50.0)]));
    h.orch.run(&[first]).await.unwrap();

    h.clock.set(now() + chrono::Duration::hours(6));
    let second = FakeProvider::new("alpha", 0, Behavior::Ok(vec![raw(0, 90.0), raw(2, 30.0)]));
    h.orch.run(&[second]).await.unwrap();

    let snap = h.storage.read_history(today()).await.unwrap().unwrap();
    let got: Vec<(String, f64)> = snap.records.iter().map(|r| (r.key(), r.min)).collect();
    let mut want = vec![(key_str(0), 90.0), (key_str(1), 50.0), (key_str(2), 30.0)];
    want.sort_by(|a, b| a.0.cmp(&b.0));
    assert_eq!(got, want, "upserted by key without duplicates");
    assert_eq!(inv.calls.load(Ordering::SeqCst), 2);
    // Only one history object for the day.
    let history_objects = h.storage.store().keys().into_iter().filter(|(b, _)| b == "data").count();
    assert_eq!(history_objects, 1);
}

// ---------------------------------------------------------------------------
// Invalidation through RetryingInvalidator over a faked CloudFront API
// ---------------------------------------------------------------------------

fn retrying(failures: usize) -> Arc<RetryingInvalidator<FakeCloudFront>> {
    Arc::new(
        RetryingInvalidator::new(FakeCloudFront { failures, ..Default::default() }, SecretRegistry::new())
            .with_sleep(no_sleep()),
    )
}

#[tokio::test]
async fn invalidation_succeeds_within_three_retries() {
    let inv = retrying(3);
    let h = harness_with(inv.clone(), no_secrets());
    let report = h.orch.run(&[FakeProvider::new("alpha", 0, Behavior::Ok(vec![raw(0, 10.0)]))]).await.unwrap();

    assert!(report.published && report.invalidated);
    assert_eq!(report.invalidation_id.as_deref(), Some("I-4"));
    assert!(report.alerts.is_empty());
    let calls = inv.api().calls.lock().unwrap();
    assert_eq!(calls.len(), 4);
    assert!(calls.iter().all(|p| p == &vec!["/data/prices.json".to_owned()]));
}

#[tokio::test]
async fn invalidation_failing_all_attempts_alerts_but_still_publishes() {
    let inv = retrying(usize::MAX);
    let h = harness_with(inv.clone(), no_secrets());
    let report = h.orch.run(&[FakeProvider::new("alpha", 0, Behavior::Ok(vec![raw(0, 10.0)]))]).await.unwrap();

    assert_eq!(inv.api().calls.lock().unwrap().len(), 4);
    assert!(report.published && report.history_written && !report.invalidated);
    assert_eq!(report.invalidation_id, None);
    assert_eq!(report.alerts, vec!["invalidation_failed".to_owned()]);
    let sent = h.alerter.sent();
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0].kind, AlertKind::InvalidationFailed);
    assert!(sent[0].body.contains("/data/prices.json"));
    assert!(sent[0].body.contains("after 4 attempts"), "{}", sent[0].body);
    assert!(h.storage.read_prices().await.unwrap().is_some());
}

// ---------------------------------------------------------------------------
// Partial and total provider failure (Req 9.8, 9.9)
// ---------------------------------------------------------------------------

#[tokio::test]
async fn partial_failure_retains_previous_records_and_alerts() {
    let (h, inv) = harness();
    let yesterday = now() - chrono::Duration::days(1);
    let prev_partner = published(record(1, 77.0, "partner", yesterday));
    seed_prices(
        &h.storage,
        vec![published(record(0, 500.0, "alpha", yesterday)), prev_partner.clone()],
    )
    .await;

    let providers = vec![
        FakeProvider::new("alpha", 0, Behavior::Ok(vec![raw(0, 120.0)])),
        FakeProvider::new("partner", 10, Behavior::Fail("connection reset".into())),
    ];
    let report = h.orch.run(&providers).await.unwrap();

    assert!(report.published && report.invalidated);
    assert_eq!(inv.calls.load(Ordering::SeqCst), 1);
    assert_eq!(report.providers_ok, vec!["alpha".to_owned()]);
    assert_eq!(report.providers_failed, vec!["partner".to_owned()]);
    assert_eq!((report.fresh, report.retained, report.records), (1, 1, 2));
    let partner_run = report.providers.iter().find(|p| p.provider_id == "partner").unwrap();
    assert_eq!(partner_run.status, ProviderStatus::Failed);
    assert!(partner_run.error.as_deref().unwrap().contains("connection reset"));
    assert_eq!(report.alerts, vec!["partial_failure".to_owned()]);

    let ds = h.storage.read_prices().await.unwrap().unwrap();
    let retained = ds.records.iter().find(|p| p.record.key() == key_str(1)).unwrap();
    assert_eq!(retained, &prev_partner, "failed provider's record kept unchanged");
    let fresh = ds.records.iter().find(|p| p.record.key() == key_str(0)).unwrap();
    assert_eq!((fresh.record.min, fresh.record.provider_id.as_str()), (120.0, "alpha"));

    // History only gains the fresh record.
    let snap = h.storage.read_history(today()).await.unwrap().unwrap();
    assert_eq!(snap.records.iter().map(PriceRecord::key).collect::<Vec<_>>(), vec![key_str(0)]);

    let sent = h.alerter.sent();
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0].kind, AlertKind::PartialFailure);
    assert!(sent[0].body.contains("- partner: connection reset"), "{}", sent[0].body);
}

#[tokio::test]
async fn all_failed_leaves_dataset_and_history_unchanged() {
    let (h, inv) = harness();
    let yesterday = now() - chrono::Duration::days(1);
    seed_prices(&h.storage, vec![published(record(0, 42.0, "alpha", yesterday))]).await;
    h.storage
        .write_history(&HistorySnapshot { date: days_ago(1), records: vec![record(0, 42.0, "alpha", yesterday)] })
        .await
        .unwrap();
    h.storage
        .write_history(&HistorySnapshot { date: today(), records: vec![record(1, 9.0, "alpha", now())] })
        .await
        .unwrap();
    let before_keys = h.storage.store().keys();
    let before_prices = site_body(&h.storage).unwrap();
    let before_y = history_body(&h.storage, days_ago(1)).unwrap();
    let before_t = history_body(&h.storage, today()).unwrap();

    let providers = vec![
        FakeProvider::new("alpha", 0, Behavior::Fail("500 internal".into())),
        FakeProvider::new("partner", 5, Behavior::Fail("timeout".into())),
    ];
    let report = h.orch.run(&providers).await.unwrap();

    assert!(!report.published && !report.history_written && !report.invalidated);
    assert_eq!(report.providers_failed.len(), 2);
    assert_eq!(report.alerts, vec!["all_failed".to_owned()]);
    assert_eq!(inv.calls.load(Ordering::SeqCst), 0, "no invalidation");

    assert_eq!(h.storage.store().keys(), before_keys);
    assert_eq!(site_body(&h.storage).unwrap(), before_prices);
    assert_eq!(history_body(&h.storage, days_ago(1)).unwrap(), before_y);
    assert_eq!(history_body(&h.storage, today()).unwrap(), before_t);

    let sent = h.alerter.sent();
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0].kind, AlertKind::AllFailed);
    assert!(sent[0].body.contains("- alpha: 500 internal"));
    assert!(sent[0].body.contains("- partner: timeout"));
}

// ---------------------------------------------------------------------------
// Provider registry (Req 9.3)
// ---------------------------------------------------------------------------

#[tokio::test]
async fn unregistered_provider_id_is_skipped() {
    let (h, _inv) = harness();
    let alpha_calls = Arc::new(AtomicUsize::new(0));
    let mut registry = Registry::new();
    {
        let calls = Arc::clone(&alpha_calls);
        registry.register("alpha", move || {
            let mut p = FakeProvider::new("alpha", 0, Behavior::Ok(vec![raw(0, 10.0)]));
            p.calls = Arc::clone(&calls);
            Box::new(p) as Box<dyn PriceProvider>
        });
    }
    let configs = parse_provider_configs(Some(r#"[{"id":"ghost"},{"id":"alpha"}]"#)).unwrap();
    let resolved = registry.resolve(&configs);
    assert_eq!(resolved.iter().map(|p| p.id()).collect::<Vec<_>>(), vec!["alpha"]);

    let report = h.orch.run(&resolved).await.unwrap();
    assert_eq!(alpha_calls.load(Ordering::SeqCst), 1);
    assert_eq!(report.providers.len(), 1);
    assert_eq!(report.providers[0].provider_id, "alpha");
    assert!(report.providers_failed.is_empty());
    assert!(report.published && report.alerts.is_empty());
    assert!(!format!("{report:?}").contains("ghost"));
}

// ---------------------------------------------------------------------------
// Validation (Req 9.4) through the run
// ---------------------------------------------------------------------------

#[tokio::test]
async fn invalid_records_are_counted_by_reason_and_not_published() {
    let (h, _inv) = harness();
    let mut unknown_route = raw(1, 10.0);
    unknown_route.route_id = "no-such-route".into();
    let mut unknown_class = raw(1, 10.0);
    unknown_class.service_class_id = "no-such-class".into();
    let negative = raw(1, -1.0);
    let mut max_below = raw(1, 10.0);
    max_below.max = Some(5.0);
    let mut bad_currency = raw(2, 10.0);
    bad_currency.currency = "E1R".into();
    let mut bad_currency2 = raw(2, 10.0);
    bad_currency2.currency = "euro".into();

    let recs = vec![raw(0, 25.0), unknown_route, unknown_class, negative, max_below, bad_currency, bad_currency2];
    let report = h.orch.run(&[FakeProvider::new("alpha", 0, Behavior::Ok(recs))]).await.unwrap();

    assert_eq!(report.accepted, 1);
    assert_eq!(report.rejected_total, 6);
    let counts: Vec<(&str, usize)> = report.rejected.iter().map(|(k, v)| (k.as_str(), *v)).collect();
    assert_eq!(
        counts,
        vec![
            ("invalid_currency", 2),
            ("max_below_min", 1),
            ("negative_price", 1),
            ("unknown_route", 1),
            ("unknown_service_class", 1),
        ]
    );
    assert_eq!((report.providers[0].fetched, report.providers[0].rejected), (7, 6));

    let ds = h.storage.read_prices().await.unwrap().unwrap();
    assert_eq!(ds.records.len(), 1);
    assert_eq!((ds.records[0].record.key(), ds.records[0].record.min), (key_str(0), 25.0));
    let snap = h.storage.read_history(today()).await.unwrap().unwrap();
    assert_eq!(snap.records.len(), 1);
}

// ---------------------------------------------------------------------------
// Deal detection through history (Req 10.1–10.4 via the run)
// ---------------------------------------------------------------------------

#[tokio::test]
async fn deals_detected_from_history_and_promotion() {
    let (h, _inv) = harness();
    // Seven prior daily snapshots at 100 for key 0; key 1 has the same history
    // but stays at a normal price.
    for back in 1..=7u64 {
        let d = days_ago(back);
        let at = Utc.from_utc_datetime(&d.and_hms_opt(6, 0, 0).unwrap());
        h.storage
            .write_history(&HistorySnapshot {
                date: d,
                records: vec![record(0, 100.0, "alpha", at), record(1, 100.0, "alpha", at)],
            })
            .await
            .unwrap();
    }
    // A snapshot older than 30 days must not count.
    h.storage
        .write_history(&HistorySnapshot { date: days_ago(31), records: vec![record(2, 1000.0, "alpha", now())] })
        .await
        .unwrap();

    let mut promo = raw(2, 999.0);
    promo.promotion = Some(true);
    let recs = vec![raw(0, 80.0), raw(1, 95.0), promo];
    let report = h.orch.run(&[FakeProvider::new("alpha", 0, Behavior::Ok(recs))]).await.unwrap();
    assert_eq!(report.deals, 2);

    let ds = h.storage.read_prices().await.unwrap().unwrap();
    let get = |i: usize| ds.records.iter().find(|p| p.record.key() == key_str(i)).unwrap().clone();

    let drop = get(0);
    assert!(drop.is_deal);
    assert_eq!(drop.deal_reason, Some(DealReason::PriceDrop));
    assert_eq!(drop.savings_pct, Some(20.0));
    assert_eq!(drop.median_min_30d, Some(100.0));

    let normal = get(1);
    assert!(!normal.is_deal);
    assert_eq!(normal.savings_pct, None);
    assert_eq!(normal.median_min_30d, Some(100.0));

    let promotion = get(2);
    assert!(promotion.is_deal);
    assert_eq!(promotion.deal_reason, Some(DealReason::Promotion));
    assert_eq!(promotion.savings_pct, None);
}

#[tokio::test]
async fn fewer_than_seven_history_days_is_not_a_price_drop_deal() {
    let (h, _inv) = harness();
    for back in 1..=6u64 {
        h.storage
            .write_history(&HistorySnapshot { date: days_ago(back), records: vec![record(0, 100.0, "alpha", now())] })
            .await
            .unwrap();
    }
    let report = h.orch.run(&[FakeProvider::new("alpha", 0, Behavior::Ok(vec![raw(0, 10.0)]))]).await.unwrap();
    assert_eq!(report.deals, 0);
    let ds = h.storage.read_prices().await.unwrap().unwrap();
    assert!(!ds.records[0].is_deal);
}

// ---------------------------------------------------------------------------
// Secret redaction (Req 13.9) through the run
// ---------------------------------------------------------------------------

const SECRET: &str = "sk-live-9f8e7d6c5b4a";

fn fake_secrets() -> (SecretFn, Arc<Mutex<Vec<String>>>) {
    let requested = Arc::new(Mutex::new(Vec::new()));
    let r = Arc::clone(&requested);
    let f: SecretFn = Arc::new(move |name: String| {
        r.lock().unwrap().push(name);
        Box::pin(async { Ok(SECRET.to_owned()) })
    });
    (f, requested)
}

fn assert_redacted(report: &RunReport, h: &Harness) {
    let json = serde_json::to_string(report).unwrap();
    assert!(!json.contains(SECRET), "report leaks secret: {json}");
    assert!(!format!("{report:?}").contains(SECRET));
    for a in h.alerter.sent() {
        assert!(!a.body.contains(SECRET) && !a.subject.contains(SECRET), "alert leaks secret: {a:?}");
    }
}

#[tokio::test]
async fn secret_in_provider_error_is_redacted_in_report_and_alert() {
    let (get_secret, requested) = fake_secrets();
    let inv = Arc::new(CountingInvalidator::default());
    let h = harness_with(inv, get_secret);
    let providers = vec![
        FakeProvider::new("alpha", 0, Behavior::Ok(vec![raw(0, 10.0)])),
        FakeProvider::new("partner", 10, Behavior::LeakSecret("partner".into())),
    ];
    let report = h.orch.run(&providers).await.unwrap();

    assert_eq!(*requested.lock().unwrap(), vec!["partner".to_owned()]);
    let err = report.providers.iter().find(|p| p.provider_id == "partner").unwrap().error.clone().unwrap();
    assert_eq!(err, "partner API returned 401 for token [REDACTED]");
    assert_eq!(report.alerts, vec!["partial_failure".to_owned()]);
    let sent = h.alerter.sent();
    assert_eq!(sent.len(), 1);
    assert!(sent[0].body.contains("token [REDACTED]"), "{}", sent[0].body);
    assert_redacted(&report, &h);
}

#[tokio::test]
async fn secret_redacted_when_all_providers_fail() {
    let (get_secret, _) = fake_secrets();
    let h = harness_with(Arc::new(CountingInvalidator::default()), get_secret);
    let report = h
        .orch
        .run(&[FakeProvider::new("partner", 10, Behavior::LeakSecret("partner".into()))])
        .await
        .unwrap();
    assert_eq!(report.alerts, vec!["all_failed".to_owned()]);
    assert!(h.alerter.sent()[0].body.contains("[REDACTED]"));
    assert_redacted(&report, &h);
}

// Keep the per-provider timeout path covered end to end with a short budget.
#[tokio::test]
async fn slow_provider_times_out_and_others_publish() {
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
            tokio::time::sleep(Duration::from_secs(30)).await;
            Ok(vec![])
        }
    }
    let (h, _inv) = harness();
    let orch = h.orch.with_provider_timeout(Duration::from_millis(30));
    let providers: Vec<Box<dyn PriceProvider>> =
        vec![Box::new(FakeProvider::new("alpha", 0, Behavior::Ok(vec![raw(0, 10.0)]))), Box::new(Slow)];
    let providers: Vec<_> = providers
        .into_iter()
        .map(|p| refresh::providers::ConfiguredProvider::new(p, None))
        .collect();
    let report = orch.run(&providers).await.unwrap();
    assert!(report.published);
    assert_eq!(report.providers_failed, vec!["slow".to_owned()]);
    let slow = report.providers.iter().find(|p| p.provider_id == "slow").unwrap();
    assert_eq!(slow.status, ProviderStatus::TimedOut);
    assert_eq!(report.alerts, vec!["partial_failure".to_owned()]);
}
