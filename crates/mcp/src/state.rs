//! Server state: the embedded Catalog plus the published price dataset.
//!
//! The price dataset is loaded once per cold start from a [`PriceSource`]
//! (S3 on Lambda, a file in local mode, a fake in tests). Any load failure
//! is logged and leaves the dataset as `None`, so tools still answer with
//! catalog data, no prices, and Availability_Status unknown (Req 14.8).

use std::path::PathBuf;
use std::sync::Arc;

use anyhow::{bail, Context};
use arc_swap::ArcSwap;
use async_trait::async_trait;
use atlas_core::catalog::Catalog;
use atlas_core::schema::PriceDataset;
use atlas_core::PRICE_DATASET_SCHEMA_VERSION;

/// Default object key of the published price dataset in the site bucket.
pub const DEFAULT_PRICES_KEY: &str = "data/prices.json";

/// Shared state behind every MCP request.
pub struct TrainAtlas {
    catalog: Catalog,
    prices: ArcSwap<Option<PriceDataset>>,
}

impl TrainAtlas {
    pub fn new(catalog: Catalog, prices: Option<PriceDataset>) -> Self {
        Self { catalog, prices: ArcSwap::from_pointee(prices) }
    }

    /// The build-time Catalog with no prices loaded yet.
    pub fn embedded() -> Self {
        Self::new(crate::catalog_data::embedded_catalog().clone(), None)
    }

    pub fn catalog(&self) -> &Catalog {
        &self.catalog
    }

    /// Current price dataset; `None` when it could not be read.
    pub fn prices(&self) -> Arc<Option<PriceDataset>> {
        self.prices.load_full()
    }

    pub fn set_prices(&self, prices: Option<PriceDataset>) {
        self.prices.store(Arc::new(prices));
    }

    /// Loads prices from `source`. On failure logs and keeps the current
    /// value (`None` on a cold start). Returns whether a dataset was loaded.
    pub async fn load_prices(&self, source: &dyn PriceSource) -> bool {
        match source.fetch().await {
            Ok(ds) => {
                tracing::info!(
                    source = %source.describe(),
                    records = ds.records.len(),
                    generated_at = %ds.generated_at,
                    "price dataset loaded"
                );
                self.set_prices(Some(ds));
                true
            }
            Err(err) => {
                tracing::warn!(
                    source = %source.describe(),
                    error = %format!("{err:#}"),
                    "price dataset unavailable; serving catalog without prices"
                );
                false
            }
        }
    }
}

/// Where the published price dataset comes from.
#[async_trait]
pub trait PriceSource: Send + Sync {
    async fn fetch(&self) -> anyhow::Result<PriceDataset>;
    /// Human-readable location for logs.
    fn describe(&self) -> String;
}

/// Parses `prices.json` bytes and checks the schema version.
pub fn parse_price_dataset(bytes: &[u8]) -> anyhow::Result<PriceDataset> {
    let ds: PriceDataset = serde_json::from_slice(bytes).context("prices.json is not a valid price dataset")?;
    if ds.schema_version != PRICE_DATASET_SCHEMA_VERSION {
        bail!(
            "unsupported price dataset schema_version {} (expected {})",
            ds.schema_version,
            PRICE_DATASET_SCHEMA_VERSION
        );
    }
    Ok(ds)
}

/// Reads `s3://{bucket}/{key}` (Lambda mode).
pub struct S3PriceSource {
    client: aws_sdk_s3::Client,
    bucket: String,
    key: String,
}

impl S3PriceSource {
    pub fn new(client: aws_sdk_s3::Client, bucket: impl Into<String>, key: impl Into<String>) -> Self {
        Self { client, bucket: bucket.into(), key: key.into() }
    }

    /// Builds from `SITE_BUCKET` (required) and `PRICES_KEY` (optional).
    pub async fn from_env() -> anyhow::Result<Self> {
        let bucket = std::env::var("SITE_BUCKET").context("SITE_BUCKET is not set")?;
        let key = std::env::var("PRICES_KEY").unwrap_or_else(|_| DEFAULT_PRICES_KEY.to_owned());
        let config = aws_config::load_from_env().await;
        Ok(Self::new(aws_sdk_s3::Client::new(&config), bucket, key))
    }
}

#[async_trait]
impl PriceSource for S3PriceSource {
    async fn fetch(&self) -> anyhow::Result<PriceDataset> {
        let out = self
            .client
            .get_object()
            .bucket(&self.bucket)
            .key(&self.key)
            .send()
            .await
            .with_context(|| format!("GetObject {}", self.describe()))?;
        let bytes = out.body.collect().await.context("reading prices.json body")?.into_bytes();
        parse_price_dataset(&bytes)
    }

    fn describe(&self) -> String {
        format!("s3://{}/{}", self.bucket, self.key)
    }
}

/// Reads a local `prices.json` (local dev mode).
pub struct FilePriceSource {
    path: PathBuf,
}

impl FilePriceSource {
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self { path: path.into() }
    }
}

#[async_trait]
impl PriceSource for FilePriceSource {
    async fn fetch(&self) -> anyhow::Result<PriceDataset> {
        let bytes = tokio::fs::read(&self.path)
            .await
            .with_context(|| format!("reading {}", self.path.display()))?;
        parse_price_dataset(&bytes)
    }

    fn describe(&self) -> String {
        self.path.display().to_string()
    }
}
