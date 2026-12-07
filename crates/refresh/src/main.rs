//! World Train Atlas Refresh Lambda entry point.
//!
//! Builds the real AWS-backed dependencies once per cold start from env
//! (`SITE_BUCKET`, `DATA_BUCKET`, `DISTRIBUTION_ID`, `ALERT_TOPIC_ARN`,
//! `PROVIDERS`, `DEAL_THRESHOLD_PCT`), then runs one refresh per invocation.
//! Any event payload is accepted (EventBridge Scheduler, CDK trigger, manual).

use std::sync::Arc;

use chrono::Utc;
use lambda_runtime::{service_fn, LambdaEvent};
use refresh::alert::SnsAlerter;
use refresh::catalog_data::embedded_catalog;
use refresh::invalidate::{CloudFrontApi, RetryingInvalidator};
use refresh::orchestrator::{deal_threshold_from_env, Orchestrator, RunReport};
use refresh::providers::{configs_from_env, ConfiguredProvider, Registry, SecretRegistry};
use refresh::secrets::secrets_manager_secret_fn;
use refresh::storage::S3Storage;

struct App {
    orchestrator: Orchestrator,
    providers: Vec<ConfiguredProvider>,
    secrets: SecretRegistry,
}

async fn build_app() -> anyhow::Result<App> {
    let config = aws_config::load_from_env().await;
    let secrets = SecretRegistry::new();
    let storage = S3Storage::from_env(&config)?;
    let invalidator = RetryingInvalidator::new(CloudFrontApi::from_env(&config)?, secrets.clone());
    let alerter = SnsAlerter::from_env(&config, secrets.clone())?;
    let threshold = deal_threshold_from_env()?;
    let providers = Registry::builtin().resolve(&configs_from_env()?);
    let get_secret = secrets_manager_secret_fn(aws_sdk_secretsmanager::Client::new(&config));

    let orchestrator = Orchestrator::new(
        embedded_catalog().index().clone(),
        Arc::new(storage),
        Arc::new(invalidator),
        Arc::new(alerter),
        Arc::new(Utc::now),
        secrets.clone(),
        get_secret,
    )
    .with_deal_threshold(threshold);
    Ok(App { orchestrator, providers, secrets })
}

#[tokio::main]
async fn main() -> Result<(), lambda_runtime::Error> {
    refresh::init_tracing();
    let app = match build_app().await {
        Ok(app) => Arc::new(app),
        Err(err) => {
            tracing::error!(error = %format!("{err:#}"), "refresh init failed");
            return Err(format!("{err:#}").into());
        }
    };
    lambda_runtime::run(service_fn(move |event: LambdaEvent<serde_json::Value>| {
        let app = Arc::clone(&app);
        async move {
            tracing::info!(request_id = %event.context.request_id, "refresh invoked");
            match app.orchestrator.run(&app.providers).await {
                Ok(report) => Ok::<RunReport, lambda_runtime::Error>(report),
                Err(err) => {
                    let msg = app.secrets.redact_error(&err);
                    tracing::error!(error = %msg, "refresh run failed");
                    Err(msg.into())
                }
            }
        }
    }))
    .await
}
