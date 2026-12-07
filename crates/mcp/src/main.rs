//! MCP server entry point.
//!
//! - Lambda (default): `lambda_http` serves the router on the Function URL.
//!   Prices come from `s3://$SITE_BUCKET/$PRICES_KEY` (default
//!   `data/prices.json`), read once per cold start.
//! - Local (`--local` or `MCP_LOCAL=1`): plain HTTP on
//!   `127.0.0.1:$MCP_PORT` (default 8787) at `/mcp`, for MCP Inspector.
//!   Prices come from the file at `$MCP_PRICES_FILE`, if set.

use std::sync::Arc;

use mcp::state::{FilePriceSource, S3PriceSource, TrainAtlas};
use mcp::{router, HostPolicy, MCP_PATH};

#[tokio::main]
async fn main() -> Result<(), lambda_http::Error> {
    let local = std::env::args().any(|a| a == "--local")
        || std::env::var("MCP_LOCAL").is_ok_and(|v| v == "1" || v.eq_ignore_ascii_case("true"));
    init_tracing(local);

    if local {
        run_local().await?;
        return Ok(());
    }
    run_lambda().await
}

fn init_tracing(local: bool) {
    let filter = tracing_subscriber::EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info"));
    let builder = tracing_subscriber::fmt().with_env_filter(filter);
    if local {
        builder.init();
    } else {
        // CloudWatch: structured JSON, no ANSI, timestamps added by Lambda.
        builder.json().with_ansi(false).without_time().init();
    }
}

async fn run_lambda() -> Result<(), lambda_http::Error> {
    let state = Arc::new(TrainAtlas::embedded());
    match S3PriceSource::from_env().await {
        Ok(source) => {
            state.load_prices(&source).await;
        }
        Err(err) => tracing::warn!(error = %format!("{err:#}"), "price source not configured; serving without prices"),
    }
    let app = router(state, &HostPolicy::from_env_or(HostPolicy::Any));
    lambda_http::run(app).await
}

async fn run_local() -> anyhow::Result<()> {
    let state = Arc::new(TrainAtlas::embedded());
    match std::env::var("MCP_PRICES_FILE") {
        Ok(path) => {
            state.load_prices(&FilePriceSource::new(path)).await;
        }
        Err(_) => tracing::info!("MCP_PRICES_FILE not set; serving without prices"),
    }
    let port: u16 = std::env::var("MCP_PORT").ok().and_then(|p| p.parse().ok()).unwrap_or(8787);
    let listener = tokio::net::TcpListener::bind(("127.0.0.1", port)).await?;
    tracing::info!("MCP server listening on http://{}{MCP_PATH}", listener.local_addr()?);
    let app = router(state, &HostPolicy::from_env_or(HostPolicy::Loopback));
    axum::serve(listener, app)
        .with_graceful_shutdown(async {
            let _ = tokio::signal::ctrl_c().await;
        })
        .await?;
    Ok(())
}
