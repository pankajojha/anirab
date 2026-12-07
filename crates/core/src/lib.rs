//! Shared domain types and pure logic for World Train Atlas.
//!
//! Used by the static site (`crates/site`), the MCP server (`crates/mcp`),
//! and the Refresh Lambda (`crates/refresh`). Modules are filled in by later
//! tasks: schema, catalog, prices, deals, merge, search, filters, sort, geo,
//! format, urls, a2ui.

pub mod a2ui;
pub mod catalog;
pub mod currency;
pub mod filters;
pub mod format;
pub mod geo;
pub mod deals;
pub mod merge;
pub mod prices;
pub mod schema;
pub mod search;
pub mod sort;
pub mod urls;

/// Version of the published price dataset format (`PriceDataset.schema_version`).
pub const PRICE_DATASET_SCHEMA_VERSION: u8 = 1;
