//! The validated Catalog embedded at compile time.
//!
//! `build.rs` validates these exact files and fails the build on any error,
//! so `embedded_catalog()` cannot fail at runtime. The site and the MCP server
//! embed the same files, so price records are validated against the Catalog
//! visitors see.

use std::sync::OnceLock;

use atlas_core::catalog::{validate_catalog, Catalog};
use atlas_core::schema::RawCatalog;

macro_rules! catalog_file {
    ($name:literal) => {
        include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../data/catalog/", $name))
    };
}

fn embedded_file(name: &str) -> Result<String, String> {
    let text = match name {
        "countries.json" => catalog_file!("countries.json"),
        "operators.json" => catalog_file!("operators.json"),
        "stations.json" => catalog_file!("stations.json"),
        "trains.json" => catalog_file!("trains.json"),
        "routes.json" => catalog_file!("routes.json"),
        "development-projects.json" => catalog_file!("development-projects.json"),
        other => return Err(format!("unknown catalog file `{other}`")),
    };
    Ok(text.to_owned())
}

/// The validated Catalog. Parsed once per process.
pub fn embedded_catalog() -> &'static Catalog {
    static CATALOG: OnceLock<Catalog> = OnceLock::new();
    CATALOG.get_or_init(|| {
        let raw = RawCatalog::from_json_files(embedded_file).expect("catalog parsed in build.rs");
        validate_catalog(&raw).expect("catalog validated in build.rs")
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn embedded_catalog_has_routes() {
        assert!(embedded_catalog().index().route_ids().next().is_some());
    }
}
