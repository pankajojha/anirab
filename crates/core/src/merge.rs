//! Priority merge of Provider results (Req 9.5, 9.8).
//!
//! The Refresh_Job runs every enabled Provider, validates each record, and
//! hands the per-provider outcomes to [`merge_by_priority`]. The merge keeps
//! one record per key (`route_id|service_class_id`):
//!
//! * Among successful Providers, the one with the highest priority wins. Equal
//!   priorities are broken by the lexicographically smallest `provider_id`, and
//!   within one Provider the first record returned for a key wins, so the result
//!   is deterministic.
//! * For every failed Provider, the previous published records attributed to it
//!   are retained unchanged for keys that no successful Provider returned.

use std::collections::{BTreeMap, BTreeSet};

use crate::schema::{PriceDataset, PriceRecord, PublishedPrice};

/// What one Provider produced in a run.
#[derive(Debug, Clone, PartialEq)]
pub enum ProviderOutcome {
    /// The Provider answered; records are already validated.
    Ok(Vec<PriceRecord>),
    /// The Provider failed or timed out. The message is for logs only.
    Failed(String),
}

/// One Provider's result for a run.
#[derive(Debug, Clone, PartialEq)]
pub struct ProviderResult {
    pub provider_id: String,
    /// Higher wins on conflicting keys.
    pub priority: i32,
    pub outcome: ProviderOutcome,
}

impl ProviderResult {
    pub fn succeeded(&self) -> bool {
        matches!(self.outcome, ProviderOutcome::Ok(_))
    }
}

/// Output of [`merge_by_priority`]. Each key appears in exactly one of
/// `fresh` or `retained`; both vectors are sorted by key.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct MergedRecords {
    /// Winning records from Providers that succeeded in this run.
    pub fresh: Vec<PriceRecord>,
    /// Previous published records kept unchanged because their Provider failed
    /// and no successful Provider returned the key (Req 9.8).
    pub retained: Vec<PublishedPrice>,
    /// Ids of Providers that succeeded, sorted.
    pub succeeded_providers: Vec<String>,
    /// Ids of Providers that failed, sorted.
    pub failed_providers: Vec<String>,
}

impl MergedRecords {
    /// True when no Provider succeeded (including when none ran). The
    /// Refresh_Job must then leave the published dataset unchanged and alert
    /// (Req 9.9).
    pub fn all_failed(&self) -> bool {
        self.succeeded_providers.is_empty()
    }

    /// True when at least one Provider failed but not all did.
    pub fn partial_failure(&self) -> bool {
        !self.failed_providers.is_empty() && !self.all_failed()
    }

    /// Total number of merged records.
    pub fn len(&self) -> usize {
        self.fresh.len() + self.retained.len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// All merged keys, sorted.
    pub fn keys(&self) -> BTreeSet<String> {
        self.fresh
            .iter()
            .map(PriceRecord::key)
            .chain(self.retained.iter().map(|p| p.record.key()))
            .collect()
    }
}

/// Merge Provider results by priority, retaining failed Providers' previous
/// records for keys no successful Provider returned.
pub fn merge_by_priority(
    results: &[ProviderResult],
    previous: Option<&PriceDataset>,
) -> MergedRecords {
    // Successful providers in winning order: priority desc, then id asc.
    let mut successes: Vec<(&ProviderResult, &Vec<PriceRecord>)> = results
        .iter()
        .filter_map(|r| match &r.outcome {
            ProviderOutcome::Ok(records) => Some((r, records)),
            ProviderOutcome::Failed(_) => None,
        })
        .collect();
    successes.sort_by(|(a, _), (b, _)| {
        b.priority
            .cmp(&a.priority)
            .then_with(|| a.provider_id.cmp(&b.provider_id))
    });

    let mut fresh: BTreeMap<String, PriceRecord> = BTreeMap::new();
    for (_, records) in &successes {
        for record in records.iter() {
            fresh.entry(record.key()).or_insert_with(|| record.clone());
        }
    }

    let failed: BTreeSet<&str> = results
        .iter()
        .filter(|r| !r.succeeded())
        .map(|r| r.provider_id.as_str())
        .collect();

    let mut retained: BTreeMap<String, PublishedPrice> = BTreeMap::new();
    if let Some(prev) = previous {
        for p in &prev.records {
            if !failed.contains(p.record.provider_id.as_str()) {
                continue;
            }
            let key = p.record.key();
            if fresh.contains_key(&key) {
                continue;
            }
            retained.entry(key).or_insert_with(|| p.clone());
        }
    }

    let succeeded_providers: BTreeSet<String> =
        successes.iter().map(|(r, _)| r.provider_id.clone()).collect();

    MergedRecords {
        fresh: fresh.into_values().collect(),
        retained: retained.into_values().collect(),
        succeeded_providers: succeeded_providers.into_iter().collect(),
        failed_providers: failed.into_iter().map(str::to_owned).collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::schema::AvailabilityStatus;
    use chrono::{TimeZone, Utc};

    fn rec(provider: &str, route: &str, class: &str, min: f64) -> PriceRecord {
        PriceRecord {
            route_id: route.into(),
            service_class_id: class.into(),
            currency: "EUR".into(),
            min,
            max: None,
            availability: AvailabilityStatus::Available,
            promotion: false,
            provider_id: provider.into(),
            retrieved_at: Utc.with_ymd_and_hms(2025, 1, 1, 0, 0, 0).unwrap(),
        }
    }

    fn ok(id: &str, priority: i32, records: Vec<PriceRecord>) -> ProviderResult {
        ProviderResult { provider_id: id.into(), priority, outcome: ProviderOutcome::Ok(records) }
    }

    fn failed(id: &str, priority: i32) -> ProviderResult {
        ProviderResult {
            provider_id: id.into(),
            priority,
            outcome: ProviderOutcome::Failed("timeout".into()),
        }
    }

    fn published(r: PriceRecord) -> PublishedPrice {
        PublishedPrice { record: r, is_deal: false, deal_reason: None, savings_pct: None, median_min_30d: None }
    }

    fn dataset(records: Vec<PriceRecord>) -> PriceDataset {
        PriceDataset {
            schema_version: crate::PRICE_DATASET_SCHEMA_VERSION,
            generated_at: Utc.with_ymd_and_hms(2025, 1, 1, 0, 0, 0).unwrap(),
            deal_threshold_pct: 15.0,
            records: records.into_iter().map(published).collect(),
        }
    }

    #[test]
    fn higher_priority_wins_regardless_of_order() {
        let low = ok("curated", 0, vec![rec("curated", "r1", "eco", 50.0), rec("curated", "r2", "eco", 30.0)]);
        let high = ok("partner", 10, vec![rec("partner", "r1", "eco", 40.0)]);
        for results in [vec![low.clone(), high.clone()], vec![high, low]] {
            let m = merge_by_priority(&results, None);
            assert_eq!(m.fresh.len(), 2);
            assert_eq!(m.fresh[0].provider_id, "partner");
            assert_eq!(m.fresh[0].min, 40.0);
            assert_eq!(m.fresh[1].provider_id, "curated");
            assert!(m.retained.is_empty());
            assert!(!m.all_failed());
            assert!(!m.partial_failure());
        }
    }

    #[test]
    fn equal_priority_breaks_ties_by_provider_id() {
        let a = ok("alpha", 5, vec![rec("alpha", "r1", "eco", 10.0)]);
        let b = ok("beta", 5, vec![rec("beta", "r1", "eco", 20.0)]);
        assert_eq!(merge_by_priority(&[b.clone(), a.clone()], None).fresh[0].provider_id, "alpha");
        assert_eq!(merge_by_priority(&[a, b], None).fresh[0].provider_id, "alpha");
    }

    #[test]
    fn duplicate_key_within_one_provider_keeps_first() {
        let p = ok("p", 0, vec![rec("p", "r1", "eco", 10.0), rec("p", "r1", "eco", 99.0)]);
        let m = merge_by_priority(&[p], None);
        assert_eq!(m.fresh.len(), 1);
        assert_eq!(m.fresh[0].min, 10.0);
    }

    #[test]
    fn failed_provider_records_are_retained_unless_covered() {
        let prev = dataset(vec![
            rec("partner", "r1", "eco", 40.0),  // covered by curated now -> not retained
            rec("partner", "r3", "first", 90.0), // not covered -> retained
            rec("curated", "r2", "eco", 30.0),  // curated succeeded -> not retained
        ]);
        let results = vec![
            ok("curated", 0, vec![rec("curated", "r1", "eco", 55.0)]),
            failed("partner", 10),
        ];
        let m = merge_by_priority(&results, Some(&prev));
        assert_eq!(m.fresh.len(), 1);
        assert_eq!(m.fresh[0].provider_id, "curated");
        assert_eq!(m.retained.len(), 1);
        assert_eq!(m.retained[0], prev.records[1]);
        assert_eq!(m.failed_providers, vec!["partner".to_string()]);
        assert_eq!(m.succeeded_providers, vec!["curated".to_string()]);
        assert!(m.partial_failure());
        assert_eq!(m.len(), 2);
        assert_eq!(m.keys().into_iter().collect::<Vec<_>>(), vec!["r1|eco", "r3|first"]);
    }

    #[test]
    fn records_of_unknown_or_disabled_providers_are_not_retained() {
        let prev = dataset(vec![rec("gone", "r1", "eco", 40.0)]);
        let m = merge_by_priority(&[ok("curated", 0, vec![])], Some(&prev));
        assert!(m.is_empty());
    }

    #[test]
    fn all_failed_retains_previous_and_reports() {
        let prev = dataset(vec![rec("curated", "r1", "eco", 40.0)]);
        let m = merge_by_priority(&[failed("curated", 0)], Some(&prev));
        assert!(m.all_failed());
        assert!(!m.partial_failure());
        assert!(m.fresh.is_empty());
        assert_eq!(m.retained, prev.records);
    }

    #[test]
    fn no_providers_counts_as_all_failed() {
        let m = merge_by_priority(&[], None);
        assert!(m.all_failed());
        assert!(m.is_empty());
    }
}
