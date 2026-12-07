//! CloudFront cache invalidation for `/data/prices.json` (Req 9.7).
//!
//! [`RetryingInvalidator`] makes one attempt plus up to [`MAX_RETRIES`]
//! retries with exponential backoff (1 s, 2 s, 4 s by default). All attempts
//! of one call share a `CallerReference`, so CloudFront treats a retry of a
//! request that actually succeeded as the same invalidation. After the last
//! failure the error is returned so the orchestrator can alert.

use std::future::Future;
use std::pin::Pin;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;

use crate::providers::SecretRegistry;

/// Path invalidated after each publish.
pub const PRICES_PATH: &str = "/data/prices.json";
/// Retries after the first failed attempt.
pub const MAX_RETRIES: u32 = 3;
/// Delay before the first retry; doubles for each further retry.
pub const BASE_BACKOFF: Duration = Duration::from_secs(1);
pub const DISTRIBUTION_ID_ENV: &str = "DISTRIBUTION_ID";

/// Invalidates the published price dataset in the CDN cache.
#[async_trait]
pub trait Invalidator: Send + Sync {
    /// Returns the invalidation id on success.
    async fn invalidate_prices(&self) -> anyhow::Result<String>;
}

/// One `CreateInvalidation` attempt.
#[async_trait]
pub trait InvalidationApi: Send + Sync {
    async fn create_invalidation(&self, paths: &[String], caller_reference: &str) -> anyhow::Result<String>;
}

/// Future returned by a [`SleepFn`].
pub type SleepFuture = Pin<Box<dyn Future<Output = ()> + Send>>;
/// Injectable sleep, so tests can observe backoff without waiting.
pub type SleepFn = Arc<dyn Fn(Duration) -> SleepFuture + Send + Sync>;

/// `tokio::time::sleep`.
pub fn tokio_sleep() -> SleepFn {
    Arc::new(|d| Box::pin(tokio::time::sleep(d)))
}

/// Backoff before retry number `retry` (1-based): `base * 2^(retry-1)`.
pub fn backoff_delay(base: Duration, retry: u32) -> Duration {
    base.saturating_mul(1u32 << retry.saturating_sub(1).min(16))
}

/// [`Invalidator`] that retries an [`InvalidationApi`].
pub struct RetryingInvalidator<A> {
    api: A,
    paths: Vec<String>,
    max_retries: u32,
    base_backoff: Duration,
    sleep: SleepFn,
    redactor: SecretRegistry,
}

impl<A: InvalidationApi> RetryingInvalidator<A> {
    /// Invalidates [`PRICES_PATH`] with the default retry policy.
    pub fn new(api: A, redactor: SecretRegistry) -> Self {
        Self {
            api,
            paths: vec![PRICES_PATH.to_owned()],
            max_retries: MAX_RETRIES,
            base_backoff: BASE_BACKOFF,
            sleep: tokio_sleep(),
            redactor,
        }
    }

    pub fn with_sleep(mut self, sleep: SleepFn) -> Self {
        self.sleep = sleep;
        self
    }

    pub fn with_backoff(mut self, base: Duration) -> Self {
        self.base_backoff = base;
        self
    }

    pub fn api(&self) -> &A {
        &self.api
    }
}

fn caller_reference() -> String {
    static SEQ: AtomicU64 = AtomicU64::new(0);
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or_default();
    format!("train-atlas-refresh-{nanos}-{}", SEQ.fetch_add(1, Ordering::Relaxed))
}

#[async_trait]
impl<A: InvalidationApi> Invalidator for RetryingInvalidator<A> {
    async fn invalidate_prices(&self) -> anyhow::Result<String> {
        let reference = caller_reference();
        let mut retry = 0;
        loop {
            match self.api.create_invalidation(&self.paths, &reference).await {
                Ok(id) => {
                    tracing::info!(invalidation_id = %id, paths = ?self.paths, attempts = retry + 1, "cache invalidated");
                    return Ok(id);
                }
                Err(err) if retry < self.max_retries => {
                    retry += 1;
                    let delay = backoff_delay(self.base_backoff, retry);
                    tracing::warn!(
                        error = %self.redactor.redact_error(&err),
                        retry,
                        delay_ms = delay.as_millis() as u64,
                        "invalidation failed; retrying"
                    );
                    (self.sleep)(delay).await;
                }
                Err(err) => {
                    let msg = self.redactor.redact_error(&err);
                    tracing::error!(error = %msg, attempts = retry + 1, "invalidation failed; giving up");
                    anyhow::bail!(
                        "CreateInvalidation for {:?} failed after {} attempts: {msg}",
                        self.paths,
                        retry + 1
                    );
                }
            }
        }
    }
}

/// [`InvalidationApi`] over the CloudFront SDK.
#[derive(Clone)]
pub struct CloudFrontApi {
    client: aws_sdk_cloudfront::Client,
    distribution_id: String,
}

impl CloudFrontApi {
    pub fn new(client: aws_sdk_cloudfront::Client, distribution_id: impl Into<String>) -> Self {
        Self { client, distribution_id: distribution_id.into() }
    }

    /// Client from `config`, distribution from `DISTRIBUTION_ID`.
    pub fn from_env(config: &aws_config::SdkConfig) -> anyhow::Result<Self> {
        Ok(Self::new(
            aws_sdk_cloudfront::Client::new(config),
            crate::storage::required_env(DISTRIBUTION_ID_ENV)?,
        ))
    }
}

/// Production invalidator.
pub type CloudFrontInvalidator = RetryingInvalidator<CloudFrontApi>;

#[async_trait]
impl InvalidationApi for CloudFrontApi {
    async fn create_invalidation(&self, paths: &[String], caller_reference: &str) -> anyhow::Result<String> {
        use aws_sdk_cloudfront::types::{InvalidationBatch, Paths};
        let paths = Paths::builder()
            .quantity(paths.len() as i32)
            .set_items(Some(paths.to_vec()))
            .build()?;
        let batch = InvalidationBatch::builder()
            .paths(paths)
            .caller_reference(caller_reference)
            .build()?;
        let out = self
            .client
            .create_invalidation()
            .distribution_id(&self.distribution_id)
            .invalidation_batch(batch)
            .send()
            .await
            .map_err(|err| {
                anyhow::anyhow!(
                    "CreateInvalidation on {} failed: {}",
                    self.distribution_id,
                    aws_sdk_cloudfront::error::DisplayErrorContext(&err)
                )
            })?;
        Ok(out
            .invalidation()
            .map(|i| i.id().to_owned())
            .unwrap_or_default())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    /// Fails the first `failures` calls, then succeeds.
    #[derive(Default)]
    struct FlakyApi {
        failures: u32,
        calls: Mutex<Vec<(Vec<String>, String)>>,
    }

    #[async_trait]
    impl InvalidationApi for FlakyApi {
        async fn create_invalidation(&self, paths: &[String], r: &str) -> anyhow::Result<String> {
            let mut calls = self.calls.lock().unwrap();
            calls.push((paths.to_vec(), r.to_owned()));
            if calls.len() as u32 <= self.failures {
                anyhow::bail!("throttled (token sekrit)")
            }
            Ok("I123".into())
        }
    }

    fn recording_sleep() -> (SleepFn, Arc<Mutex<Vec<Duration>>>) {
        let log = Arc::new(Mutex::new(Vec::new()));
        let l = Arc::clone(&log);
        let f: SleepFn = Arc::new(move |d| {
            l.lock().unwrap().push(d);
            Box::pin(async {})
        });
        (f, log)
    }

    fn invalidator(failures: u32) -> (RetryingInvalidator<FlakyApi>, Arc<Mutex<Vec<Duration>>>) {
        let (sleep, log) = recording_sleep();
        let reg = SecretRegistry::new();
        reg.record("sekrit");
        let inv = RetryingInvalidator::new(FlakyApi { failures, ..Default::default() }, reg)
            .with_sleep(sleep);
        (inv, log)
    }

    #[test]
    fn backoff_doubles() {
        let b = Duration::from_secs(1);
        assert_eq!(
            (1..=3).map(|r| backoff_delay(b, r)).collect::<Vec<_>>(),
            vec![Duration::from_secs(1), Duration::from_secs(2), Duration::from_secs(4)]
        );
    }

    #[tokio::test]
    async fn succeeds_first_try_without_sleeping() {
        let (inv, sleeps) = invalidator(0);
        assert_eq!(inv.invalidate_prices().await.unwrap(), "I123");
        let calls = inv.api().calls.lock().unwrap();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].0, vec!["/data/prices.json".to_owned()]);
        assert!(sleeps.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn retries_with_backoff_and_same_reference() {
        let (inv, sleeps) = invalidator(3);
        assert_eq!(inv.invalidate_prices().await.unwrap(), "I123");
        let calls = inv.api().calls.lock().unwrap();
        assert_eq!(calls.len(), 4);
        assert!(calls.iter().all(|c| c.1 == calls[0].1));
        assert_eq!(
            *sleeps.lock().unwrap(),
            vec![Duration::from_secs(1), Duration::from_secs(2), Duration::from_secs(4)]
        );
    }

    #[tokio::test]
    async fn gives_up_after_three_retries_with_redacted_error() {
        let (inv, sleeps) = invalidator(10);
        let err = inv.invalidate_prices().await.unwrap_err().to_string();
        assert_eq!(inv.api().calls.lock().unwrap().len(), 4);
        assert_eq!(sleeps.lock().unwrap().len(), 3);
        assert!(err.contains("after 4 attempts"), "{err}");
        assert!(err.contains("[REDACTED]") && !err.contains("sekrit"), "{err}");
    }

    #[tokio::test]
    async fn each_call_uses_a_new_reference() {
        let (inv, _) = invalidator(0);
        inv.invalidate_prices().await.unwrap();
        inv.invalidate_prices().await.unwrap();
        let calls = inv.api().calls.lock().unwrap();
        assert_ne!(calls[0].1, calls[1].1);
    }
}
