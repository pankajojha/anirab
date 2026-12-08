//! Price refresh for the Cloudflare Cron Trigger.
//!
//! Same pipeline as `crates/refresh` (Req 9.2–9.8, 10.1–10.4), without I/O:
//! the Worker reads the published dataset from KV and the last 30 days of
//! history from D1, passes them in, and writes back what this returns.
//!
//! The only provider on the free tier is the curated file
//! (`data/curated-prices.json`, embedded at build time, Req 9.10).

use std::collections::BTreeMap;

use atlas_core::deals::{detect_deal, DEFAULT_DEAL_THRESHOLD_PCT};
use atlas_core::merge::{merge_by_priority, ProviderOutcome, ProviderResult};
use atlas_core::prices::validate_price_record;
use atlas_core::schema::{HistorySnapshot, PriceDataset, PriceRecord, PublishedPrice, RawPriceRecord};
use atlas_core::PRICE_DATASET_SCHEMA_VERSION;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

use crate::catalog_data::embedded_catalog;

pub const CURATED_PROVIDER_ID: &str = "curated";

const CURATED_PRICES_JSON: &str =
    include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../data/curated-prices.json"));

#[derive(Debug, Deserialize)]
pub struct RefreshInput {
    /// The currently published `prices.json`, if any.
    #[serde(default)]
    pub previous: Option<String>,
    /// History snapshots from the 30 days before today (any order).
    #[serde(default)]
    pub history: Vec<HistorySnapshot>,
    /// Today's snapshot if one was already written (same-day rerun).
    #[serde(default)]
    pub today: Option<HistorySnapshot>,
    pub now: DateTime<Utc>,
    #[serde(default)]
    pub deal_threshold_pct: Option<f64>,
}

#[derive(Debug, Serialize, PartialEq)]
pub struct RefreshReport {
    pub started_at: DateTime<Utc>,
    pub deal_threshold_pct: f64,
    pub providers_ok: Vec<String>,
    pub providers_failed: Vec<String>,
    pub accepted: usize,
    pub rejected: BTreeMap<String, usize>,
    pub fresh: usize,
    pub retained: usize,
    pub records: usize,
    pub deals: usize,
    pub published: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct RefreshOutput {
    /// The dataset to publish, or `null` when nothing should change.
    pub dataset: Option<PriceDataset>,
    /// Today's history snapshot to write, or `null`.
    pub snapshot: Option<HistorySnapshot>,
    pub report: RefreshReport,
}

fn curated_records() -> Result<Vec<RawPriceRecord>, String> {
    serde_json::from_str(CURATED_PRICES_JSON).map_err(|e| format!("invalid curated-prices.json: {e}"))
}

pub fn run(input: RefreshInput) -> RefreshOutput {
    let now = input.now;
    let threshold = input
        .deal_threshold_pct
        .filter(|t| t.is_finite() && *t > 0.0 && *t < 100.0)
        .unwrap_or(DEFAULT_DEAL_THRESHOLD_PCT);
    let catalog = embedded_catalog();

    // A corrupt previous dataset is treated as absent, as the site does.
    let previous: Option<PriceDataset> = input
        .previous
        .as_deref()
        .and_then(|t| serde_json::from_str::<PriceDataset>(t).ok())
        .filter(|d| d.schema_version == PRICE_DATASET_SCHEMA_VERSION);

    let mut rejected: BTreeMap<String, usize> = BTreeMap::new();
    let mut error = None;
    let outcome = match curated_records() {
        Ok(raw) => {
            let mut ok = Vec::with_capacity(raw.len());
            for r in &raw {
                match validate_price_record(r, catalog.index(), CURATED_PROVIDER_ID, now) {
                    Ok(rec) => ok.push(rec),
                    Err(reason) => *rejected.entry(reason.as_str().to_owned()).or_default() += 1,
                }
            }
            ProviderOutcome::Ok(ok)
        }
        Err(e) => {
            error = Some(e.clone());
            ProviderOutcome::Failed(e)
        }
    };
    let accepted = match &outcome {
        ProviderOutcome::Ok(v) => v.len(),
        ProviderOutcome::Failed(_) => 0,
    };
    let results =
        vec![ProviderResult { provider_id: CURATED_PROVIDER_ID.to_owned(), priority: 0, outcome }];
    let merged = merge_by_priority(&results, previous.as_ref());

    let mut report = RefreshReport {
        started_at: now,
        deal_threshold_pct: threshold,
        providers_ok: merged.succeeded_providers.clone(),
        providers_failed: merged.failed_providers.clone(),
        accepted,
        rejected,
        fresh: merged.fresh.len(),
        retained: merged.retained.len(),
        records: 0,
        deals: 0,
        published: false,
        error,
    };

    // Every provider failed: leave the published dataset and history alone.
    if merged.all_failed() {
        report.fresh = 0;
        report.retained = 0;
        report.records = previous.as_ref().map_or(0, |p| p.records.len());
        return RefreshOutput { dataset: None, snapshot: None, report };
    }

    // Deals on fresh records only, against history before today.
    let today = now.date_naive();
    let mut mins: BTreeMap<String, Vec<f64>> = BTreeMap::new();
    let mut snaps: Vec<&HistorySnapshot> = input
        .history
        .iter()
        .filter(|s| s.date < today && (today - s.date).num_days() <= 30)
        .collect();
    snaps.sort_by_key(|s| s.date);
    for snap in snaps {
        for r in &snap.records {
            mins.entry(r.key()).or_default().push(r.min);
        }
    }
    let mut records: Vec<PublishedPrice> = merged
        .fresh
        .iter()
        .map(|r| {
            let hist = mins.get(&r.key()).map_or(&[][..], Vec::as_slice);
            detect_deal(r, hist, threshold).publish(r.clone())
        })
        .collect();
    report.deals = records.iter().filter(|p| p.is_deal).count();
    records.extend(merged.retained.iter().cloned());
    records.sort_by(|a, b| {
        a.record.key().cmp(&b.record.key()).then_with(|| a.record.provider_id.cmp(&b.record.provider_id))
    });
    report.records = records.len();
    report.published = true;

    let dataset = PriceDataset {
        schema_version: PRICE_DATASET_SCHEMA_VERSION,
        generated_at: now,
        deal_threshold_pct: threshold,
        records,
    };

    // Upsert fresh records into today's snapshot by key.
    let mut by_key: BTreeMap<String, PriceRecord> = input
        .today
        .filter(|s| s.date == today)
        .map(|s| s.records.into_iter().map(|r| (r.key(), r)).collect())
        .unwrap_or_default();
    for r in &merged.fresh {
        by_key.insert(r.key(), r.clone());
    }
    let snapshot = HistorySnapshot { date: today, records: by_key.into_values().collect() };

    RefreshOutput { dataset: Some(dataset), snapshot: Some(snapshot), report }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::{Duration, TimeZone};

    fn now() -> DateTime<Utc> {
        Utc.with_ymd_and_hms(2026, 12, 7, 6, 0, 0).unwrap()
    }

    fn input() -> RefreshInput {
        RefreshInput { previous: None, history: vec![], today: None, now: now(), deal_threshold_pct: None }
    }

    #[test]
    fn publishes_all_curated_records_sorted() {
        let out = run(input());
        assert!(out.report.published);
        assert_eq!(out.report.providers_ok, vec!["curated"]);
        assert!(out.report.rejected.is_empty(), "{:?}", out.report.rejected);
        let ds = out.dataset.unwrap();
        assert_eq!(ds.records.len(), out.report.accepted);
        assert!(ds.records.windows(2).all(|w| w[0].record.key() <= w[1].record.key()));
        assert!(ds.records.iter().all(|r| r.record.retrieved_at == now()));
        let snap = out.snapshot.unwrap();
        assert_eq!(snap.date, now().date_naive());
        assert_eq!(snap.records.len(), ds.records.len());
    }

    #[test]
    fn history_drives_price_drop_deals() {
        let first = run(input()).dataset.unwrap();
        let rec = first.records[0].record.clone();
        let history: Vec<HistorySnapshot> = (1..=7)
            .map(|d| {
                let mut r = rec.clone();
                r.min = rec.min * 2.0;
                HistorySnapshot { date: (now() - Duration::days(d)).date_naive(), records: vec![r] }
            })
            .collect();
        let out = run(RefreshInput { history, ..input() });
        let p = out.dataset.unwrap().records.into_iter().find(|p| p.record.key() == rec.key()).unwrap();
        assert!(p.is_deal);
        assert_eq!(p.savings_pct, Some(50.0));
    }

    #[test]
    fn same_day_rerun_upserts_snapshot() {
        let first = run(input());
        let out = run(RefreshInput { today: first.snapshot.clone(), ..input() });
        assert_eq!(out.snapshot.unwrap().records.len(), first.snapshot.unwrap().records.len());
    }
}
