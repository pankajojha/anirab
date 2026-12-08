//! Pre-renders every static route and assembles `crates/site/dist/`.
//!
//! Usage (from the workspace root):
//!   cargo run --release -p site --features ssr --bin prerender -- \
//!       [--out crates/site/dist] [--assets crates/site/assets] [--client <dx public dir>] \
//!       [--litert crates/site/litert-build]
//!
//! Steps:
//! 1. Recreate the output directory (its name must be `dist`).
//! 2. Copy `assets/` to `dist/assets/` (Tailwind CSS, favicon, TopoJSON, flags).
//! 3. Copy the WASM client from the `dx build` public dir (everything except
//!    its generated `index.html`, which has an inline loader script, and
//!    `.br` files), and write `assets/boot.js` pointing at its hashed files.
//! 4. Write one HTML file per route, plus `shell.html` (layout with `{{TITLE}}`
//!    and `<!--PAGE-CONTENT-->` markers for the Worker's dynamic pages).
//!
//! `--litert` (optional LiteRT ranker, task 8.13) copies the output of
//! `npm run litert` to `dist/assets/litert/`. Without it no LiteRT files
//! are written.

use std::fs;
use std::path::{Path, PathBuf};

use site::catalog_data::catalog;
use site::render::{boot_script, render_document, render_shell};
use site::routes::all_routes;

struct Args {
    out: PathBuf,
    assets: PathBuf,
    client: Option<PathBuf>,
    litert: Option<PathBuf>,
}

fn parse_args() -> Result<Args, String> {
    let crate_dir = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut args = Args { out: crate_dir.join("dist"), assets: crate_dir.join("assets"), client: None, litert: None };
    let mut it = std::env::args().skip(1);
    while let Some(flag) = it.next() {
        let mut value = || it.next().map(PathBuf::from).ok_or_else(|| format!("{flag} needs a value"));
        match flag.as_str() {
            "--out" => args.out = value()?,
            "--assets" => args.assets = value()?,
            "--client" => args.client = Some(value()?),
            "--litert" => args.litert = Some(value()?),
            other => return Err(format!("unknown argument `{other}`")),
        }
    }
    Ok(args)
}

fn copy_dir(from: &Path, to: &Path, skip: &dyn Fn(&Path) -> bool) -> std::io::Result<usize> {
    let mut copied = 0;
    fs::create_dir_all(to)?;
    for entry in fs::read_dir(from)? {
        let entry = entry?;
        let src = entry.path();
        if skip(&src) {
            continue;
        }
        let dst = to.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            copied += copy_dir(&src, &dst, skip)?;
        } else {
            fs::copy(&src, &dst)?;
            copied += 1;
        }
    }
    Ok(copied)
}

/// Finds the hashed wasm-bindgen glue (`site-<hash>.js`) and binary
/// (`site_bg-<hash>.wasm`) in the dx public `assets/` directory and returns
/// their URL paths.
fn find_client_bundle(dir: &Path) -> Result<(String, String), String> {
    let mut js = None;
    let mut wasm = None;
    for entry in fs::read_dir(dir).map_err(|e| format!("read {}: {e}", dir.display()))? {
        let name = entry.map_err(|e| e.to_string())?.file_name().to_string_lossy().into_owned();
        if name.starts_with("site_bg-") && name.ends_with(".wasm") {
            wasm = Some(format!("/assets/{name}"));
        } else if name.starts_with("site-") && name.ends_with(".js") {
            js = Some(format!("/assets/{name}"));
        }
    }
    match (js, wasm) {
        (Some(js), Some(wasm)) => Ok((js, wasm)),
        _ => Err(format!("no site-*.js / site_bg-*.wasm in {}; run `dx build` first", dir.display())),
    }
}

fn run() -> Result<(), String> {
    let args = parse_args()?;
    if args.out.file_name().and_then(|n| n.to_str()) != Some("dist") {
        return Err(format!("refusing to clear {}: output directory must be named `dist`", args.out.display()));
    }
    if args.out.exists() {
        fs::remove_dir_all(&args.out).map_err(|e| format!("clear {}: {e}", args.out.display()))?;
    }
    fs::create_dir_all(&args.out).map_err(|e| e.to_string())?;

    let css = args.assets.join("tailwind.css");
    if !css.exists() {
        return Err(format!("{} is missing; run `npm run css` in crates/site first", css.display()));
    }
    let skip_meta = |p: &Path| p.file_name().is_some_and(|n| n == ".gitkeep" || n == ".DS_Store");
    let n = copy_dir(&args.assets, &args.out.join("assets"), &skip_meta)
        .map_err(|e| format!("copy assets: {e}"))?;
    println!("copied {n} asset files");

    if let Some(litert) = &args.litert {
        // Optional LiteRT.js ranker assets (task 8.13), from `npm run litert`.
        let n = copy_dir(litert, &args.out.join("assets/litert"), &skip_meta)
            .map_err(|e| format!("copy LiteRT assets {}: {e}", litert.display()))?;
        println!("copied {n} LiteRT files from {}", litert.display());
    }

    let mut client_paths = None;
    if let Some(client) = &args.client {
        // Skip dx's index.html (inline loader script) and its precompressed
        // `.br` copies (CloudFront compresses at the edge).
        let skip = |p: &Path| {
            skip_meta(p)
                || p.extension().is_some_and(|e| e == "br")
                || (p.parent() == Some(client.as_path()) && p.ends_with("index.html"))
        };
        let n = copy_dir(client, &args.out, &skip).map_err(|e| format!("copy client {}: {e}", client.display()))?;
        println!("copied {n} client files from {}", client.display());
        client_paths = Some(find_client_bundle(&client.join("assets"))?);
    }
    let boot = match &client_paths {
        Some((js, wasm)) => boot_script(Some((js, wasm))),
        None => boot_script(None),
    };
    fs::write(args.out.join("assets/boot.js"), boot).map_err(|e| format!("write boot.js: {e}"))?;

    let routes = all_routes(catalog());
    for route in &routes {
        let path = args.out.join(route.output_file());
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        fs::write(&path, render_document(route)).map_err(|e| format!("write {}: {e}", path.display()))?;
    }
    // Template for Worker-rendered pages (India timetable): see render_shell.
    fs::write(args.out.join("shell.html"), render_shell()).map_err(|e| format!("write shell.html: {e}"))?;
    println!("rendered {} pages to {}", routes.len(), args.out.display());
    Ok(())
}

fn main() {
    if let Err(e) = run() {
        eprintln!("prerender: {e}");
        std::process::exit(1);
    }
}
