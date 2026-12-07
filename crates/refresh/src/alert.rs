//! Alerts on partial provider failure, total provider failure, and failed
//! cache invalidation (Req 9.8, 9.9, 9.7), published to SNS
//! (`ALERT_TOPIC_ARN`). Subjects and bodies are passed through
//! [`SecretRegistry::redact`] before they leave the process (Req 13.9).

use std::sync::{Arc, Mutex};

use async_trait::async_trait;

use crate::providers::SecretRegistry;

pub const ALERT_TOPIC_ARN_ENV: &str = "ALERT_TOPIC_ARN";
/// SNS subject limit.
const MAX_SUBJECT_LEN: usize = 100;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AlertKind {
    /// Some enabled providers failed; their previous records were kept.
    PartialFailure,
    /// Every enabled provider failed; nothing was published.
    AllFailed,
    /// The dataset was published but the CDN invalidation failed.
    InvalidationFailed,
}

/// One provider failure for an alert body.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProviderFailure {
    pub provider_id: String,
    pub error: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Alert {
    pub kind: AlertKind,
    pub subject: String,
    pub body: String,
}

fn failure_lines(failed: &[ProviderFailure]) -> String {
    failed
        .iter()
        .map(|f| format!("- {}: {}", f.provider_id, f.error))
        .collect::<Vec<_>>()
        .join("\n")
}

impl Alert {
    pub fn partial_failure(failed: &[ProviderFailure], succeeded: &[String]) -> Self {
        Self {
            kind: AlertKind::PartialFailure,
            subject: format!("World Train Atlas refresh: {} provider(s) failed", failed.len()),
            body: format!(
                "The price refresh completed, but some providers failed. Their previous \
                 records were kept.\n\nFailed providers:\n{}\n\nSucceeded providers: {}\n",
                failure_lines(failed),
                if succeeded.is_empty() { "none".to_owned() } else { succeeded.join(", ") }
            ),
        }
    }

    pub fn all_failed(failed: &[ProviderFailure]) -> Self {
        Self {
            kind: AlertKind::AllFailed,
            subject: "World Train Atlas refresh: all providers failed".to_owned(),
            body: format!(
                "Every enabled provider failed. The published price dataset and the \
                 price history were left unchanged and no invalidation was made.\n\n\
                 Failed providers:\n{}\n",
                failure_lines(failed)
            ),
        }
    }

    pub fn invalidation_failed(path: &str, error: &str) -> Self {
        Self {
            kind: AlertKind::InvalidationFailed,
            subject: "World Train Atlas refresh: cache invalidation failed".to_owned(),
            body: format!(
                "The new price dataset was published, but invalidating {path} failed after \
                 retries. Visitors may see the previous prices until the cache expires.\n\n\
                 Error: {error}\n"
            ),
        }
    }

    /// Copy with secrets redacted and the subject made SNS-safe (single line,
    /// at most 100 characters).
    pub fn redacted(&self, registry: &SecretRegistry) -> Self {
        let subject: String = registry
            .redact(&self.subject)
            .chars()
            .map(|c| if c.is_control() { ' ' } else { c })
            .take(MAX_SUBJECT_LEN)
            .collect();
        Self { kind: self.kind, subject, body: registry.redact(&self.body) }
    }
}

#[async_trait]
pub trait Alerter: Send + Sync {
    async fn send(&self, alert: &Alert) -> anyhow::Result<()>;
}

/// Publishes alerts to an SNS topic, redacting secrets first.
#[derive(Clone)]
pub struct SnsAlerter {
    client: aws_sdk_sns::Client,
    topic_arn: String,
    redactor: SecretRegistry,
}

impl SnsAlerter {
    pub fn new(client: aws_sdk_sns::Client, topic_arn: impl Into<String>, redactor: SecretRegistry) -> Self {
        Self { client, topic_arn: topic_arn.into(), redactor }
    }

    /// Client from `config`, topic from `ALERT_TOPIC_ARN`.
    pub fn from_env(config: &aws_config::SdkConfig, redactor: SecretRegistry) -> anyhow::Result<Self> {
        Ok(Self::new(
            aws_sdk_sns::Client::new(config),
            crate::storage::required_env(ALERT_TOPIC_ARN_ENV)?,
            redactor,
        ))
    }
}

#[async_trait]
impl Alerter for SnsAlerter {
    async fn send(&self, alert: &Alert) -> anyhow::Result<()> {
        let alert = alert.redacted(&self.redactor);
        self.client
            .publish()
            .topic_arn(&self.topic_arn)
            .subject(&alert.subject)
            .message(&alert.body)
            .send()
            .await
            .map_err(|err| {
                anyhow::anyhow!(
                    "SNS publish failed: {}",
                    self.redactor
                        .redact(&aws_sdk_sns::error::DisplayErrorContext(&err).to_string())
                )
            })?;
        tracing::info!(kind = ?alert.kind, "alert sent");
        Ok(())
    }
}

/// In-memory [`Alerter`] for tests; records redacted alerts like SNS would
/// receive them. Clones share the same log.
#[derive(Debug, Clone, Default)]
pub struct MemoryAlerter {
    sent: Arc<Mutex<Vec<Alert>>>,
    redactor: SecretRegistry,
}

impl MemoryAlerter {
    pub fn new(redactor: SecretRegistry) -> Self {
        Self { sent: Arc::default(), redactor }
    }

    pub fn sent(&self) -> Vec<Alert> {
        self.sent.lock().expect("alerter poisoned").clone()
    }
}

#[async_trait]
impl Alerter for MemoryAlerter {
    async fn send(&self, alert: &Alert) -> anyhow::Result<()> {
        self.sent
            .lock()
            .expect("alerter poisoned")
            .push(alert.redacted(&self.redactor));
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn failed() -> Vec<ProviderFailure> {
        vec![ProviderFailure { provider_id: "partner".into(), error: "401 for key tok-123".into() }]
    }

    #[test]
    fn messages_name_providers_and_kind() {
        let a = Alert::partial_failure(&failed(), &["curated".into()]);
        assert_eq!(a.kind, AlertKind::PartialFailure);
        assert!(a.body.contains("- partner: 401") && a.body.contains("Succeeded providers: curated"));
        let a = Alert::all_failed(&failed());
        assert_eq!(a.kind, AlertKind::AllFailed);
        assert!(a.body.contains("left unchanged"));
        let a = Alert::invalidation_failed("/data/prices.json", "boom");
        assert_eq!(a.kind, AlertKind::InvalidationFailed);
        assert!(a.body.contains("/data/prices.json") && a.body.contains("boom"));
    }

    #[tokio::test]
    async fn alerts_are_redacted_before_sending() {
        let reg = SecretRegistry::new();
        reg.record("tok-123");
        let alerter = MemoryAlerter::new(reg);
        alerter.send(&Alert::all_failed(&failed())).await.unwrap();
        let sent = alerter.sent();
        assert_eq!(sent.len(), 1);
        assert!(sent[0].body.contains("key [REDACTED]"));
        assert!(!sent[0].body.contains("tok-123"));
    }

    #[test]
    fn subject_is_single_line_and_bounded() {
        let a = Alert { kind: AlertKind::AllFailed, subject: format!("a\nb{}", "x".repeat(200)), body: String::new() };
        let r = a.redacted(&SecretRegistry::new());
        assert_eq!(r.subject.chars().count(), 100);
        assert!(r.subject.starts_with("a b"));
    }
}
