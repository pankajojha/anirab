//! Storage for the Refresh_Job (Req 9.6, 9.8, 9.9):
//!
//! - `data/prices.json` in the **site** bucket (`SITE_BUCKET`), written with
//!   `Content-Type: application/json` and [`PRICES_CACHE_CONTROL`].
//! - Daily history snapshots `history/YYYY-MM-DD.json` in the **data** bucket
//!   (`DATA_BUCKET`).
//!
//! [`ObjectStorage`] maps these documents onto any [`ObjectStore`]. Two stores
//! are provided: [`S3ObjectStore`] for Lambda and [`MemoryObjectStore`] as an
//! in-memory fake for tests ([`MemoryStorage`]).

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use anyhow::Context as _;
use async_trait::async_trait;
use atlas_core::schema::{HistorySnapshot, PriceDataset};
use chrono::{Days, NaiveDate};

/// Object key of the published price dataset in the site bucket.
pub const PRICES_KEY: &str = "data/prices.json";
/// `Cache-Control` for `data/prices.json`.
pub const PRICES_CACHE_CONTROL: &str = "public, max-age=300, s-maxage=86400";
/// Content type of every JSON document written.
pub const JSON_CONTENT_TYPE: &str = "application/json";
/// Prefix of history snapshot keys in the data bucket.
pub const HISTORY_PREFIX: &str = "history/";
/// Days of history loaded for deal detection.
pub const HISTORY_WINDOW_DAYS: u32 = 30;

pub const SITE_BUCKET_ENV: &str = "SITE_BUCKET";
pub const DATA_BUCKET_ENV: &str = "DATA_BUCKET";

/// Key of the history snapshot for `date`: `history/YYYY-MM-DD.json`.
pub fn history_key(date: NaiveDate) -> String {
    format!("{HISTORY_PREFIX}{}.json", date.format("%Y-%m-%d"))
}

/// The documents the Refresh_Job reads and writes.
#[async_trait]
pub trait Storage: Send + Sync {
    /// The currently published dataset, `None` if it does not exist yet.
    async fn read_prices(&self) -> anyhow::Result<Option<PriceDataset>>;
    async fn write_prices(&self, dataset: &PriceDataset) -> anyhow::Result<()>;
    /// The snapshot for `date`, `None` if that day has none.
    async fn read_history(&self, date: NaiveDate) -> anyhow::Result<Option<HistorySnapshot>>;
    /// Writes the snapshot under `history_key(snapshot.date)`.
    async fn write_history(&self, snapshot: &HistorySnapshot) -> anyhow::Result<()>;
}

/// Loads the snapshots for the `HISTORY_WINDOW_DAYS` days before `today`
/// (`today` itself excluded, so the current run never counts). Issues at most
/// 30 reads; missing days are skipped. Result is ordered oldest first.
pub async fn load_recent_history(
    storage: &dyn Storage,
    today: NaiveDate,
) -> anyhow::Result<Vec<HistorySnapshot>> {
    let mut out = Vec::new();
    for back in (1..=HISTORY_WINDOW_DAYS).rev() {
        let Some(date) = today.checked_sub_days(Days::new(back.into())) else {
            continue;
        };
        if let Some(snap) = storage.read_history(date).await? {
            out.push(snap);
        }
    }
    Ok(out)
}

/// Options for one object write.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PutOptions {
    pub content_type: String,
    pub cache_control: Option<String>,
}

/// Minimal bucket/key object store.
#[async_trait]
pub trait ObjectStore: Send + Sync {
    /// Object body, `None` when the key does not exist.
    async fn get(&self, bucket: &str, key: &str) -> anyhow::Result<Option<Vec<u8>>>;
    async fn put(&self, bucket: &str, key: &str, body: Vec<u8>, opts: PutOptions) -> anyhow::Result<()>;
}

/// Bucket names, normally from `SITE_BUCKET` / `DATA_BUCKET`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Buckets {
    pub site: String,
    pub data: String,
}

impl Buckets {
    pub fn from_env() -> anyhow::Result<Self> {
        Ok(Self {
            site: required_env(SITE_BUCKET_ENV)?,
            data: required_env(DATA_BUCKET_ENV)?,
        })
    }
}

pub(crate) fn required_env(name: &str) -> anyhow::Result<String> {
    match std::env::var(name) {
        Ok(v) if !v.trim().is_empty() => Ok(v),
        _ => anyhow::bail!("environment variable {name} is not set"),
    }
}

/// [`Storage`] over an [`ObjectStore`].
pub struct ObjectStorage<O> {
    store: O,
    buckets: Buckets,
}

impl<O: ObjectStore> ObjectStorage<O> {
    pub fn new(store: O, buckets: Buckets) -> Self {
        Self { store, buckets }
    }

    pub fn store(&self) -> &O {
        &self.store
    }

    pub fn buckets(&self) -> &Buckets {
        &self.buckets
    }
}

#[async_trait]
impl<O: ObjectStore> Storage for ObjectStorage<O> {
    async fn read_prices(&self) -> anyhow::Result<Option<PriceDataset>> {
        let bucket = &self.buckets.site;
        match self.store.get(bucket, PRICES_KEY).await? {
            None => Ok(None),
            Some(body) => serde_json::from_slice(&body)
                .with_context(|| format!("invalid JSON in s3://{bucket}/{PRICES_KEY}"))
                .map(Some),
        }
    }

    async fn write_prices(&self, dataset: &PriceDataset) -> anyhow::Result<()> {
        let body = serde_json::to_vec(dataset)?;
        let opts = PutOptions {
            content_type: JSON_CONTENT_TYPE.to_owned(),
            cache_control: Some(PRICES_CACHE_CONTROL.to_owned()),
        };
        self.store.put(&self.buckets.site, PRICES_KEY, body, opts).await
    }

    async fn read_history(&self, date: NaiveDate) -> anyhow::Result<Option<HistorySnapshot>> {
        let bucket = &self.buckets.data;
        let key = history_key(date);
        match self.store.get(bucket, &key).await? {
            None => Ok(None),
            Some(body) => serde_json::from_slice(&body)
                .with_context(|| format!("invalid JSON in s3://{bucket}/{key}"))
                .map(Some),
        }
    }

    async fn write_history(&self, snapshot: &HistorySnapshot) -> anyhow::Result<()> {
        let body = serde_json::to_vec(snapshot)?;
        let opts = PutOptions {
            content_type: JSON_CONTENT_TYPE.to_owned(),
            cache_control: None,
        };
        self.store
            .put(&self.buckets.data, &history_key(snapshot.date), body, opts)
            .await
    }
}

// ---------------------------------------------------------------------------
// S3
// ---------------------------------------------------------------------------

/// [`ObjectStore`] backed by Amazon S3.
#[derive(Clone)]
pub struct S3ObjectStore {
    client: aws_sdk_s3::Client,
}

impl S3ObjectStore {
    pub fn new(client: aws_sdk_s3::Client) -> Self {
        Self { client }
    }
}

/// Production storage: S3 with buckets from env.
pub type S3Storage = ObjectStorage<S3ObjectStore>;

impl S3Storage {
    pub fn from_env(config: &aws_config::SdkConfig) -> anyhow::Result<Self> {
        Ok(ObjectStorage::new(
            S3ObjectStore::new(aws_sdk_s3::Client::new(config)),
            Buckets::from_env()?,
        ))
    }
}

#[async_trait]
impl ObjectStore for S3ObjectStore {
    async fn get(&self, bucket: &str, key: &str) -> anyhow::Result<Option<Vec<u8>>> {
        let res = self.client.get_object().bucket(bucket).key(key).send().await;
        match res {
            Ok(out) => {
                let bytes = out
                    .body
                    .collect()
                    .await
                    .with_context(|| format!("reading body of s3://{bucket}/{key}"))?;
                Ok(Some(bytes.into_bytes().to_vec()))
            }
            Err(err) => {
                let not_found = err.as_service_error().is_some_and(|e| e.is_no_such_key())
                    || err.raw_response().is_some_and(|r| r.status().as_u16() == 404);
                if not_found {
                    Ok(None)
                } else {
                    Err(anyhow::anyhow!(
                        "GET s3://{bucket}/{key} failed: {}",
                        aws_sdk_s3::error::DisplayErrorContext(&err)
                    ))
                }
            }
        }
    }

    async fn put(&self, bucket: &str, key: &str, body: Vec<u8>, opts: PutOptions) -> anyhow::Result<()> {
        self.client
            .put_object()
            .bucket(bucket)
            .key(key)
            .body(aws_sdk_s3::primitives::ByteStream::from(body))
            .content_type(opts.content_type)
            .set_cache_control(opts.cache_control)
            .send()
            .await
            .map_err(|err| {
                anyhow::anyhow!(
                    "PUT s3://{bucket}/{key} failed: {}",
                    aws_sdk_s3::error::DisplayErrorContext(&err)
                )
            })?;
        Ok(())
    }
}

// ---------------------------------------------------------------------------
// In-memory fake
// ---------------------------------------------------------------------------

/// A stored object in [`MemoryObjectStore`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoredObject {
    pub body: Vec<u8>,
    pub opts: PutOptions,
}

/// In-memory [`ObjectStore`] for tests. Clones share the same contents.
/// Records every GET so tests can count reads.
#[derive(Debug, Clone, Default)]
pub struct MemoryObjectStore {
    objects: Arc<Mutex<BTreeMap<(String, String), StoredObject>>>,
    gets: Arc<Mutex<Vec<(String, String)>>>,
}

impl MemoryObjectStore {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn object(&self, bucket: &str, key: &str) -> Option<StoredObject> {
        self.objects
            .lock()
            .expect("memory store poisoned")
            .get(&(bucket.to_owned(), key.to_owned()))
            .cloned()
    }

    /// All `(bucket, key)` pairs currently stored.
    pub fn keys(&self) -> Vec<(String, String)> {
        self.objects.lock().expect("memory store poisoned").keys().cloned().collect()
    }

    /// Every GET issued, in order.
    pub fn gets(&self) -> Vec<(String, String)> {
        self.gets.lock().expect("memory store poisoned").clone()
    }

    /// Inserts raw bytes (e.g. to seed corrupt data).
    pub fn insert_raw(&self, bucket: &str, key: &str, body: Vec<u8>) {
        self.objects.lock().expect("memory store poisoned").insert(
            (bucket.to_owned(), key.to_owned()),
            StoredObject {
                body,
                opts: PutOptions { content_type: JSON_CONTENT_TYPE.to_owned(), cache_control: None },
            },
        );
    }
}

#[async_trait]
impl ObjectStore for MemoryObjectStore {
    async fn get(&self, bucket: &str, key: &str) -> anyhow::Result<Option<Vec<u8>>> {
        self.gets
            .lock()
            .expect("memory store poisoned")
            .push((bucket.to_owned(), key.to_owned()));
        Ok(self.object(bucket, key).map(|o| o.body))
    }

    async fn put(&self, bucket: &str, key: &str, body: Vec<u8>, opts: PutOptions) -> anyhow::Result<()> {
        self.objects
            .lock()
            .expect("memory store poisoned")
            .insert((bucket.to_owned(), key.to_owned()), StoredObject { body, opts });
        Ok(())
    }
}

/// In-memory storage fake.
pub type MemoryStorage = ObjectStorage<MemoryObjectStore>;

impl MemoryStorage {
    /// Fake with buckets `site` and `data`.
    pub fn in_memory() -> Self {
        ObjectStorage::new(
            MemoryObjectStore::new(),
            Buckets { site: "site".into(), data: "data".into() },
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use atlas_core::schema::{AvailabilityStatus, PriceRecord};
    use chrono::{TimeZone, Utc};

    fn date(y: i32, m: u32, d: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, d).unwrap()
    }

    fn record() -> PriceRecord {
        PriceRecord {
            route_id: "r1".into(),
            service_class_id: "std".into(),
            currency: "EUR".into(),
            min: 10.0,
            max: Some(20.0),
            availability: AvailabilityStatus::Available,
            promotion: false,
            provider_id: "curated".into(),
            retrieved_at: Utc.with_ymd_and_hms(2025, 1, 2, 3, 4, 5).unwrap(),
        }
    }

    #[test]
    fn history_keys_are_zero_padded_iso_dates() {
        assert_eq!(history_key(date(2025, 3, 7)), "history/2025-03-07.json");
        assert_eq!(history_key(date(2024, 12, 31)), "history/2024-12-31.json");
    }

    #[tokio::test]
    async fn prices_round_trip_with_headers_in_site_bucket() {
        let s = MemoryStorage::in_memory();
        assert_eq!(s.read_prices().await.unwrap(), None);
        let ds = PriceDataset {
            schema_version: 1,
            generated_at: Utc.with_ymd_and_hms(2025, 1, 2, 0, 0, 0).unwrap(),
            deal_threshold_pct: 15.0,
            records: vec![],
        };
        s.write_prices(&ds).await.unwrap();
        let obj = s.store().object("site", PRICES_KEY).unwrap();
        assert_eq!(obj.opts.content_type, "application/json");
        assert_eq!(obj.opts.cache_control.as_deref(), Some("public, max-age=300, s-maxage=86400"));
        assert_eq!(s.read_prices().await.unwrap(), Some(ds));
        assert_eq!(s.store().keys(), vec![("site".into(), PRICES_KEY.into())]);
    }

    #[tokio::test]
    async fn history_round_trip_in_data_bucket() {
        let s = MemoryStorage::in_memory();
        let snap = HistorySnapshot { date: date(2025, 1, 2), records: vec![record()] };
        s.write_history(&snap).await.unwrap();
        assert_eq!(
            s.store().keys(),
            vec![("data".into(), "history/2025-01-02.json".into())]
        );
        let obj = s.store().object("data", "history/2025-01-02.json").unwrap();
        assert_eq!(obj.opts.content_type, "application/json");
        assert_eq!(s.read_history(date(2025, 1, 2)).await.unwrap(), Some(snap));
        assert_eq!(s.read_history(date(2025, 1, 3)).await.unwrap(), None);
    }

    #[tokio::test]
    async fn corrupt_json_is_an_error() {
        let s = MemoryStorage::in_memory();
        s.store().insert_raw("site", PRICES_KEY, b"{".to_vec());
        assert!(s.read_prices().await.is_err());
    }

    #[tokio::test]
    async fn recent_history_reads_30_previous_days_and_skips_missing() {
        let s = MemoryStorage::in_memory();
        let today = date(2025, 3, 1);
        // In window: 1 day ago and 30 days ago. Outside: today, 31 days ago.
        for back in [0u64, 1, 30, 31] {
            let d = today.checked_sub_days(Days::new(back)).unwrap();
            s.write_history(&HistorySnapshot { date: d, records: vec![record()] }).await.unwrap();
        }
        let got = load_recent_history(&s, today).await.unwrap();
        let dates: Vec<_> = got.iter().map(|h| h.date).collect();
        assert_eq!(dates, vec![date(2025, 1, 30), date(2025, 2, 28)]);

        let gets = s.store().gets();
        assert_eq!(gets.len(), 30);
        assert!(gets.iter().all(|(b, _)| b == "data"));
        assert_eq!(gets.first().unwrap().1, "history/2025-01-30.json");
        assert_eq!(gets.last().unwrap().1, "history/2025-02-28.json");
    }
}
