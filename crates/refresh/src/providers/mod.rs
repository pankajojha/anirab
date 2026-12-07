//! Price providers: the provider interface, run context, `PROVIDERS` config,
//! and the typed registry (Req 9.2, 9.3).
//!
//! # Configuration
//!
//! The `PROVIDERS` env var holds a JSON array of [`ProviderConfig`]:
//!
//! ```json
//! [{"id": "curated", "enabled": true, "priority": 0}]
//! ```
//!
//! - `enabled` defaults to `true`.
//! - `priority` is optional. When present it **overrides** the provider's own
//!   [`PriceProvider::priority`]; when absent the provider default is used.
//!   Higher priority wins on conflicting records (Req 9.5).
//! - When `PROVIDERS` is unset or blank, [`default_configs`] applies: only
//!   `curated`, enabled, priority 0.
//! - Invalid JSON is an error (the run must not silently fall back).
//!
//! Only ids present in the [`Registry`] and enabled are run. Unregistered ids
//! are logged with `tracing::warn!` and skipped; duplicate ids keep the first
//! entry (Req 9.3).

pub mod curated;

use std::collections::{BTreeMap, BTreeSet};
use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use anyhow::Context as _;
use async_trait::async_trait;
use atlas_core::catalog::CatalogIndex;
use atlas_core::schema::RawPriceRecord;
use serde::{Deserialize, Serialize};

pub use curated::{CuratedProvider, CURATED_ID};

/// Name of the env var holding the provider config JSON.
pub const PROVIDERS_ENV: &str = "PROVIDERS";

/// Per-provider time budget for one run.
pub const PROVIDER_TIMEOUT: Duration = Duration::from_secs(60);

/// Future returned by a [`SecretFn`].
pub type SecretFuture = Pin<Box<dyn Future<Output = anyhow::Result<String>> + Send>>;

/// Injectable secret getter. Takes a secret name (resolved under
/// `train-atlas/providers/` in Secrets Manager, see [`crate::secrets`]) and
/// returns its value.
pub type SecretFn = Arc<dyn Fn(String) -> SecretFuture + Send + Sync>;

/// Replacement text for redacted secret values.
pub const REDACTED: &str = "[REDACTED]";

/// Records every secret value fetched through [`SecretRegistry::wrap`] so
/// error messages, log fields, and alert bodies can be passed through
/// [`SecretRegistry::redact`] before they leave the process (Req 13.9).
/// Clones share the same recorded values.
#[derive(Debug, Clone, Default)]
pub struct SecretRegistry {
    values: Arc<Mutex<BTreeSet<String>>>,
}

impl SecretRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    /// Wraps `inner` so every successfully fetched non-empty value is recorded.
    pub fn wrap(&self, inner: SecretFn) -> SecretFn {
        let values = Arc::clone(&self.values);
        Arc::new(move |name: String| {
            let fut = inner(name);
            let values = Arc::clone(&values);
            Box::pin(async move {
                let v = fut.await?;
                if !v.is_empty() {
                    values.lock().expect("secret registry poisoned").insert(v.clone());
                }
                Ok(v)
            })
        })
    }

    /// Snapshot of the recorded secret values.
    pub fn values(&self) -> Vec<String> {
        self.values
            .lock()
            .expect("secret registry poisoned")
            .iter()
            .cloned()
            .collect()
    }

    /// Records `value` directly (e.g. a credential obtained outside `wrap`).
    /// Empty values are ignored.
    pub fn record(&self, value: impl Into<String>) {
        let v = value.into();
        if !v.is_empty() {
            self.values.lock().expect("secret registry poisoned").insert(v);
        }
    }

    /// Returns `text` with every occurrence of any recorded secret replaced by
    /// [`REDACTED`]. Overlapping or adjacent occurrences (including of
    /// different secrets) collapse into one marker, so no fragment of a
    /// secret survives.
    pub fn redact(&self, text: &str) -> String {
        let values = self.values.lock().expect("secret registry poisoned");
        redact_with(text, values.iter().map(String::as_str))
    }

    /// Redacted `{err:#}` (the full anyhow context chain).
    pub fn redact_error(&self, err: &anyhow::Error) -> String {
        self.redact(&format!("{err:#}"))
    }
}

/// Replaces every occurrence of each non-empty `secret` in `text` with
/// [`REDACTED`], merging overlapping matches.
pub fn redact_with<'a>(text: &str, secrets: impl IntoIterator<Item = &'a str>) -> String {
    let mut ranges: Vec<(usize, usize)> = Vec::new();
    for secret in secrets {
        if secret.is_empty() {
            continue;
        }
        // Find every occurrence, including self-overlapping ones ("aa" in "aaa").
        let mut from = 0;
        while let Some(i) = text[from..].find(secret) {
            let start = from + i;
            ranges.push((start, start + secret.len()));
            let step = text[start..].chars().next().map_or(1, char::len_utf8);
            from = start + step;
        }
    }
    if ranges.is_empty() {
        return text.to_owned();
    }
    ranges.sort_unstable();
    let mut out = String::with_capacity(text.len());
    let mut pos = 0;
    let mut iter = ranges.into_iter();
    let mut cur = iter.next().expect("non-empty");
    for (s, e) in iter {
        if s <= cur.1 {
            cur.1 = cur.1.max(e);
        } else {
            out.push_str(&text[pos..cur.0]);
            out.push_str(REDACTED);
            pos = cur.1;
            cur = (s, e);
        }
    }
    out.push_str(&text[pos..cur.0]);
    out.push_str(REDACTED);
    out.push_str(&text[cur.1..]);
    out
}

/// A [`SecretFn`] that always fails; for runs where no provider needs secrets.
pub fn no_secrets() -> SecretFn {
    Arc::new(|name: String| {
        Box::pin(async move { anyhow::bail!("no secret source configured (requested {name:?})") })
    })
}

/// What a provider receives for one run.
#[derive(Clone)]
pub struct ProviderContext {
    pub catalog: CatalogIndex,
    /// Instant by which the provider must have returned.
    pub deadline: Instant,
    pub get_secret: SecretFn,
}

impl ProviderContext {
    /// Context with the deadline set to now + [`PROVIDER_TIMEOUT`].
    pub fn new(catalog: CatalogIndex, get_secret: SecretFn) -> Self {
        Self {
            catalog,
            deadline: Instant::now() + PROVIDER_TIMEOUT,
            get_secret,
        }
    }

    /// Time left before the deadline (zero once passed).
    pub fn remaining(&self) -> Duration {
        self.deadline.saturating_duration_since(Instant::now())
    }
}

impl std::fmt::Debug for ProviderContext {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ProviderContext")
            .field("deadline", &self.deadline)
            .finish_non_exhaustive()
    }
}

/// The provider interface (Req 9.3). Object-safe via `async_trait`.
#[async_trait]
pub trait PriceProvider: Send + Sync {
    fn id(&self) -> &str;
    /// Default priority; higher wins on conflicts. May be overridden by config.
    fn priority(&self) -> i32;
    async fn fetch_prices(&self, ctx: &ProviderContext) -> anyhow::Result<Vec<RawPriceRecord>>;
}

/// One entry of the `PROVIDERS` config.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProviderConfig {
    pub id: String,
    #[serde(default = "default_true")]
    pub enabled: bool,
    /// Overrides the provider's default priority when set.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub priority: Option<i32>,
}

fn default_true() -> bool {
    true
}

/// Config used when `PROVIDERS` is unset: curated enabled at priority 0.
pub fn default_configs() -> Vec<ProviderConfig> {
    vec![ProviderConfig {
        id: CURATED_ID.to_owned(),
        enabled: true,
        priority: Some(0),
    }]
}

/// Parses the `PROVIDERS` value. `None` or blank yields [`default_configs`].
pub fn parse_provider_configs(raw: Option<&str>) -> anyhow::Result<Vec<ProviderConfig>> {
    match raw.map(str::trim) {
        None | Some("") => Ok(default_configs()),
        Some(s) => serde_json::from_str(s).context("invalid PROVIDERS JSON"),
    }
}

/// Reads and parses the `PROVIDERS` env var.
pub fn configs_from_env() -> anyhow::Result<Vec<ProviderConfig>> {
    let raw = std::env::var(PROVIDERS_ENV).ok();
    parse_provider_configs(raw.as_deref())
}

/// A registered provider together with its effective priority.
pub struct ConfiguredProvider {
    inner: Box<dyn PriceProvider>,
    priority: i32,
}

impl ConfiguredProvider {
    pub fn new(inner: Box<dyn PriceProvider>, priority_override: Option<i32>) -> Self {
        let priority = priority_override.unwrap_or_else(|| inner.priority());
        Self { inner, priority }
    }
}

#[async_trait]
impl PriceProvider for ConfiguredProvider {
    fn id(&self) -> &str {
        self.inner.id()
    }

    fn priority(&self) -> i32 {
        self.priority
    }

    async fn fetch_prices(&self, ctx: &ProviderContext) -> anyhow::Result<Vec<RawPriceRecord>> {
        self.inner.fetch_prices(ctx).await
    }
}

/// Constructor stored in the registry.
pub type ProviderCtor = Box<dyn Fn() -> Box<dyn PriceProvider> + Send + Sync>;

/// Typed map of provider id to constructor.
#[derive(Default)]
pub struct Registry {
    ctors: BTreeMap<String, ProviderCtor>,
}

impl Registry {
    /// An empty registry.
    pub fn new() -> Self {
        Self::default()
    }

    /// The providers shipped with this build.
    pub fn builtin() -> Self {
        let mut r = Self::new();
        r.register(CURATED_ID, || Box::new(CuratedProvider::new()));
        r
    }

    /// Registers (or replaces) a constructor under `id`.
    pub fn register<F>(&mut self, id: impl Into<String>, ctor: F)
    where
        F: Fn() -> Box<dyn PriceProvider> + Send + Sync + 'static,
    {
        self.ctors.insert(id.into(), Box::new(ctor));
    }

    pub fn is_registered(&self, id: &str) -> bool {
        self.ctors.contains_key(id)
    }

    /// Instantiates every enabled, registered provider in config order.
    /// Unregistered ids are logged and skipped; duplicates keep the first entry.
    pub fn resolve(&self, configs: &[ProviderConfig]) -> Vec<ConfiguredProvider> {
        let mut seen = BTreeSet::new();
        let mut out = Vec::new();
        for cfg in configs {
            if !seen.insert(cfg.id.as_str()) {
                tracing::warn!(provider = %cfg.id, "duplicate provider id in config; ignoring");
                continue;
            }
            let Some(ctor) = self.ctors.get(&cfg.id) else {
                tracing::warn!(provider = %cfg.id, "unregistered provider id; skipping");
                continue;
            };
            if !cfg.enabled {
                tracing::info!(provider = %cfg.id, "provider disabled; skipping");
                continue;
            }
            out.push(ConfiguredProvider::new(ctor(), cfg.priority));
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Fixed(&'static str, i32);

    #[async_trait]
    impl PriceProvider for Fixed {
        fn id(&self) -> &str {
            self.0
        }
        fn priority(&self) -> i32 {
            self.1
        }
        async fn fetch_prices(&self, _: &ProviderContext) -> anyhow::Result<Vec<RawPriceRecord>> {
            Ok(Vec::new())
        }
    }

    fn registry() -> Registry {
        let mut r = Registry::builtin();
        r.register("partner", || Box::new(Fixed("partner", 10)));
        r
    }

    fn ids(ps: &[ConfiguredProvider]) -> Vec<(&str, i32)> {
        ps.iter().map(|p| (p.id(), p.priority())).collect()
    }

    #[test]
    fn unset_or_blank_uses_default() {
        assert_eq!(parse_provider_configs(None).unwrap(), default_configs());
        assert_eq!(parse_provider_configs(Some("  ")).unwrap(), default_configs());
        let resolved = Registry::builtin().resolve(&default_configs());
        assert_eq!(ids(&resolved), vec![(CURATED_ID, 0)]);
    }

    #[test]
    fn parses_valid_config_with_defaults() {
        let cfg = parse_provider_configs(Some(
            r#"[{"id":"curated","enabled":false,"priority":3},{"id":"partner"}]"#,
        ))
        .unwrap();
        assert_eq!(
            cfg,
            vec![
                ProviderConfig { id: "curated".into(), enabled: false, priority: Some(3) },
                ProviderConfig { id: "partner".into(), enabled: true, priority: None },
            ]
        );
    }

    #[test]
    fn invalid_json_is_an_error() {
        assert!(parse_provider_configs(Some("not json")).is_err());
        assert!(parse_provider_configs(Some(r#"{"id":"curated"}"#)).is_err());
        assert!(parse_provider_configs(Some(r#"[{"enabled":true}]"#)).is_err());
        assert!(parse_provider_configs(Some(r#"[{"id":"x","bogus":1}]"#)).is_err());
    }

    #[test]
    fn unknown_ids_are_skipped() {
        let cfg = parse_provider_configs(Some(r#"[{"id":"nope"},{"id":"curated"}]"#)).unwrap();
        assert_eq!(ids(&registry().resolve(&cfg)), vec![(CURATED_ID, 0)]);
    }

    #[test]
    fn disabled_are_skipped() {
        let cfg = parse_provider_configs(Some(
            r#"[{"id":"curated","enabled":false},{"id":"partner","enabled":true}]"#,
        ))
        .unwrap();
        assert_eq!(ids(&registry().resolve(&cfg)), vec![("partner", 10)]);
    }

    #[test]
    fn config_priority_overrides_default() {
        let cfg = parse_provider_configs(Some(
            r#"[{"id":"partner","priority":-5},{"id":"curated","priority":7}]"#,
        ))
        .unwrap();
        assert_eq!(ids(&registry().resolve(&cfg)), vec![("partner", -5), (CURATED_ID, 7)]);
    }

    #[test]
    fn duplicate_ids_keep_first() {
        let cfg = parse_provider_configs(Some(
            r#"[{"id":"partner","priority":1},{"id":"partner","priority":2}]"#,
        ))
        .unwrap();
        assert_eq!(ids(&registry().resolve(&cfg)), vec![("partner", 1)]);
    }

    #[test]
    fn context_deadline_is_sixty_seconds() {
        let before = Instant::now();
        let ctx = ProviderContext::new(CatalogIndex::default(), no_secrets());
        let after = Instant::now();
        assert!(ctx.deadline >= before + PROVIDER_TIMEOUT);
        assert!(ctx.deadline <= after + PROVIDER_TIMEOUT);
        assert!(ctx.remaining() <= PROVIDER_TIMEOUT);
    }

    #[tokio::test]
    async fn secret_registry_records_fetched_values() {
        let reg = SecretRegistry::new();
        let inner: SecretFn =
            Arc::new(|name: String| Box::pin(async move { Ok(format!("value-of-{name}")) }));
        let get = reg.wrap(inner);
        assert_eq!(get("k".into()).await.unwrap(), "value-of-k");
        assert_eq!(reg.values(), vec!["value-of-k".to_owned()]);
        assert!(reg.wrap(no_secrets())("x".into()).await.is_err());
        assert_eq!(reg.values().len(), 1);
        assert_eq!(reg.redact("token=value-of-k;"), "token=[REDACTED];");
    }

    #[test]
    fn redact_replaces_multiple_secrets_everywhere() {
        let reg = SecretRegistry::new();
        reg.record("s3cr3t");
        reg.record("api-key-42");
        assert_eq!(
            reg.redact("a s3cr3t b api-key-42 c s3cr3t"),
            "a [REDACTED] b [REDACTED] c [REDACTED]"
        );
        assert_eq!(reg.redact("nothing here"), "nothing here");
    }

    #[test]
    fn redact_handles_overlapping_and_nested_secrets() {
        // Partially overlapping secrets: no fragment may survive.
        assert_eq!(redact_with("xabcdefy", ["abcd", "cdef"]), "x[REDACTED]y");
        // One secret contained in another.
        assert_eq!(redact_with("<abcdef>", ["cd", "abcdef"]), "<[REDACTED]>");
        // Self-overlapping occurrences.
        assert_eq!(redact_with("aaa", ["aa"]), "[REDACTED]");
        // Adjacent occurrences merge.
        assert_eq!(redact_with("abab-", ["ab"]), "[REDACTED]-");
        // Multi-byte text stays valid.
        assert_eq!(redact_with("é→pässwört←é", ["pässwört"]), "é→[REDACTED]←é");
    }

    #[test]
    fn redact_ignores_empty_secrets() {
        let reg = SecretRegistry::new();
        reg.record("");
        assert!(reg.values().is_empty());
        assert_eq!(redact_with("keep me", [""]), "keep me");
        assert_eq!(reg.redact("keep me"), "keep me");
    }

    #[test]
    fn redact_error_covers_context_chain() {
        let reg = SecretRegistry::new();
        reg.record("hunter2");
        let err = anyhow::anyhow!("bad credential hunter2").context("provider partner failed");
        assert_eq!(
            reg.redact_error(&err),
            "provider partner failed: bad credential [REDACTED]"
        );
    }
}
