//! World Train Atlas Refresh_Job (AWS Lambda).
//!
//! Library half of the crate so the orchestrator and providers can be tested
//! without the Lambda runtime. Modules follow the design:
//!
//! - [`providers`]: the `PriceProvider` trait, `ProviderContext`, `PROVIDERS`
//!   config parsing, and the typed registry (task 12.1).
//! - [`orchestrator`]: concurrent provider runs, validation, merge, deals (task 12.4).
//! - [`storage`], [`invalidate`], [`alert`], [`secrets`]: AWS side effects
//!   behind traits with in-memory fakes, plus secret redaction (task 12.3).

pub mod alert;
pub mod catalog_data;
pub mod invalidate;
pub mod orchestrator;
pub mod providers;
pub mod secrets;
pub mod storage;

/// Installs a JSON `tracing` subscriber. Filter via `RUST_LOG` (default `info`).
/// Safe to call more than once; later calls are ignored.
pub fn init_tracing() {
    let filter = tracing_subscriber::EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info"));
    let _ = tracing_subscriber::fmt()
        .json()
        .with_env_filter(filter)
        .with_current_span(false)
        .try_init();
}
