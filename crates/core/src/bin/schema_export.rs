//! Writes the Catalog, price, filter, and A2UI JSON Schema files to `schema/`.
//!
//! Usage: `cargo run -p core --bin schema-export [-- <out-dir>]`.
//! The default output directory is the workspace `schema/` folder.

use std::path::PathBuf;
use std::process::ExitCode;

fn main() -> ExitCode {
    let out_dir = std::env::args_os()
        .nth(1)
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../schema"));

    if let Err(e) = std::fs::create_dir_all(&out_dir) {
        eprintln!("schema-export: cannot create {}: {e}", out_dir.display());
        return ExitCode::FAILURE;
    }

    for (name, schema) in atlas_core::schema::json_schemas() {
        let path = out_dir.join(name);
        let mut text = serde_json::to_string_pretty(&schema).expect("schema serializes");
        text.push('\n');
        if let Err(e) = std::fs::write(&path, text) {
            eprintln!("schema-export: cannot write {}: {e}", path.display());
            return ExitCode::FAILURE;
        }
        println!("wrote {}", path.display());
    }
    ExitCode::SUCCESS
}
