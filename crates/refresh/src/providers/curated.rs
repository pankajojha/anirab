//! Curated_Provider: published fare ranges from `data/curated-prices.json`
//! (Req 9.10).
//!
//! The file is embedded at build time and parsed once. Each entry carries the
//! [`RawPriceRecord`] fields plus documentation-only `source`, `source_url`
//! and `verified` fields; `RawPriceRecord` does not deny unknown fields, so
//! those are ignored when parsing. Every returned record has `retrieved_at`
//! set to the run time taken from the provider's clock.
use std::sync::{Arc, OnceLock};

use anyhow::anyhow;
use async_trait::async_trait;
use atlas_core::schema::RawPriceRecord;
use chrono::{DateTime, Utc};

use super::{PriceProvider, ProviderContext};

/// Registry id of the curated provider.
pub const CURATED_ID: &str = "curated";

/// The repository's curated price file, embedded at build time.
pub const CURATED_PRICES_JSON: &str = include_str!("../../../../data/curated-prices.json");

/// Injectable clock returning the run time.
pub type Clock = Arc<dyn Fn() -> DateTime<Utc> + Send + Sync>;

/// Parses a curated price file (a top-level JSON array of records).
pub fn parse_curated(text: &str) -> anyhow::Result<Vec<RawPriceRecord>> {
    serde_json::from_str(text).map_err(|e| anyhow!("invalid curated-prices.json: {e}"))
}

/// The embedded records, parsed once. A parse error is kept as a message.
fn embedded_records() -> &'static Result<Vec<RawPriceRecord>, String> {
    static RECORDS: OnceLock<Result<Vec<RawPriceRecord>, String>> = OnceLock::new();
    RECORDS.get_or_init(|| parse_curated(CURATED_PRICES_JSON).map_err(|e| e.to_string()))
}

/// Provider over the embedded curated fares. Priority 0.
#[derive(Clone)]
pub struct CuratedProvider {
    clock: Clock,
}

impl CuratedProvider {
    /// Provider using the system clock for `retrieved_at`.
    pub fn new() -> Self {
        Self::with_clock(Arc::new(Utc::now))
    }

    /// Provider using `clock` for `retrieved_at` (deterministic tests).
    pub fn with_clock(clock: Clock) -> Self {
        Self { clock }
    }
}

impl Default for CuratedProvider {
    fn default() -> Self {
        Self::new()
    }
}

impl std::fmt::Debug for CuratedProvider {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CuratedProvider").finish_non_exhaustive()
    }
}

#[async_trait]
impl PriceProvider for CuratedProvider {
    fn id(&self) -> &str {
        CURATED_ID
    }

    fn priority(&self) -> i32 {
        0
    }

    async fn fetch_prices(&self, _ctx: &ProviderContext) -> anyhow::Result<Vec<RawPriceRecord>> {
        let records = embedded_records().as_ref().map_err(|e| anyhow!("{e}"))?;
        let now = (self.clock)();
        Ok(records
            .iter()
            .cloned()
            .map(|mut r| {
                r.retrieved_at = Some(now);
                r
            })
            .collect())
    }
}

#[cfg(test)]
mod tests {
    use std::path::{Path, PathBuf};

    use atlas_core::catalog::{validate_catalog, Catalog};
    use atlas_core::prices::validate_price_record;
    use atlas_core::schema::RawCatalog;
    use chrono::TimeZone;

    use super::*;
    use crate::providers::no_secrets;

    fn load_catalog() -> Catalog {
        let dir: PathBuf = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data/catalog");
        let raw = RawCatalog::from_json_files(|name| {
            std::fs::read_to_string(dir.join(name)).map_err(|e| e.to_string())
        })
        .expect("catalog files parse");
        validate_catalog(&raw).unwrap_or_else(|errs| panic!("catalog invalid: {errs:?}"))
    }

    fn fixed_now() -> DateTime<Utc> {
        Utc.with_ymd_and_hms(2026, 12, 8, 6, 30, 0).unwrap()
    }

    fn provider() -> CuratedProvider {
        CuratedProvider::with_clock(Arc::new(fixed_now))
    }

    #[test]
    fn embedded_file_parses() {
        let records = embedded_records().as_ref().expect("embedded curated prices parse");
        assert!(!records.is_empty());
    }

    #[test]
    fn id_and_priority() {
        let p = CuratedProvider::new();
        assert_eq!(p.id(), "curated");
        assert_eq!(p.priority(), 0);
    }

    #[test]
    fn invalid_text_is_an_error() {
        assert!(parse_curated("{\"not\":\"an array\"}").is_err());
        assert!(parse_curated("not json").is_err());
    }

    #[tokio::test]
    async fn records_get_run_time_and_validate_against_catalog() {
        let catalog = load_catalog();
        let ctx = ProviderContext::new(catalog.index().clone(), no_secrets());
        let records = provider().fetch_prices(&ctx).await.unwrap();
        assert_eq!(records.len(), embedded_records().as_ref().unwrap().len());
        for r in &records {
            assert_eq!(r.retrieved_at, Some(fixed_now()));
            validate_price_record(r, catalog.index(), CURATED_ID, fixed_now()).unwrap_or_else(|e| {
                panic!("{}|{} rejected: {e:?}", r.route_id, r.service_class_id)
            });
        }
    }
}
