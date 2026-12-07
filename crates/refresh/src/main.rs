//! World Train Atlas Refresh Lambda entry point. The Lambda handler is
//! implemented in task 12.4; for now this only resolves the provider config.

use refresh::providers::PriceProvider as _;

fn main() -> anyhow::Result<()> {
    refresh::init_tracing();
    let configs = refresh::providers::configs_from_env()?;
    let providers = refresh::providers::Registry::builtin().resolve(&configs);
    tracing::info!(
        schema_version = atlas_core::PRICE_DATASET_SCHEMA_VERSION,
        providers = ?providers.iter().map(|p| p.id().to_owned()).collect::<Vec<_>>(),
        "refresh placeholder"
    );
    Ok(())
}
