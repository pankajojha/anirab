//! Build-time catalog gate (Req 11.2, 11.3).
//!
//! Parses `data/catalog/*.json` with the Core_Crate schema types and runs
//! `validate_catalog`. Any parse or reference error fails the build with one
//! line per error (`collection/id: field -> problem`). The same files are
//! embedded with `include_str!` in `src/catalog_data.rs`, so the MCP server only
//! ever serves a catalog that passed this check.

use std::path::PathBuf;

use atlas_core::catalog::validate_catalog;
use atlas_core::schema::{RawCatalog, CATALOG_FILES};

fn main() {
    let manifest_dir = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR"));
    let catalog_dir = manifest_dir.join("../../data/catalog");

    println!("cargo:rerun-if-changed=build.rs");
    check_renderer_bundle(&manifest_dir);
    for name in CATALOG_FILES {
        println!("cargo:rerun-if-changed={}", catalog_dir.join(name).display());
    }

    let raw = match RawCatalog::from_json_files(|name| {
        std::fs::read_to_string(catalog_dir.join(name)).map_err(|e| e.to_string())
    }) {
        Ok(raw) => raw,
        Err(e) => fail(&[format!("data/catalog/{e}")]),
    };

    if let Err(errors) = validate_catalog(&raw) {
        let lines: Vec<String> = errors.iter().map(ToString::to_string).collect();
        fail(&lines);
    }
}

/// The A2UI renderer bundle embedded as `ui://train-atlas/renderer`
/// (`src/resources.rs`, Req 14.10) must exist and be the renderer.
fn check_renderer_bundle(manifest_dir: &std::path::Path) {
    let bundle = manifest_dir.join("../../a2ui-renderer/dist/index.html");
    println!("cargo:rerun-if-changed={}", bundle.display());
    let html = std::fs::read_to_string(&bundle).unwrap_or_else(|e| {
        panic!(
            "A2UI renderer bundle missing at {} ({e}).\n  \
             Build it first: `cd a2ui-renderer && npm install && npm run build` (or `make build-renderer`).",
            bundle.display()
        )
    });
    if !html.contains("<a2ui-surface") {
        panic!(
            "A2UI renderer bundle at {} has no `<a2ui-surface>` element; rebuild it with `npm run build` in a2ui-renderer/.",
            bundle.display()
        );
    }
}

fn fail(lines: &[String]) -> ! {
    // `cargo:warning` lines show in normal cargo output; the panic message
    // carries the full list for CI logs.
    for line in lines {
        println!("cargo:warning=catalog error: {line}");
    }
    panic!(
        "catalog validation failed with {} error(s):\n  {}",
        lines.len(),
        lines.join("\n  ")
    );
}
