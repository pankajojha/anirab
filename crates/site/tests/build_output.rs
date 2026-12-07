//! Build-output tests for `crates/site/dist/` (task 8.15; Req 1.6, 2.1, 5.3, 5.4).
//!
//! These tests read the pre-rendered site, so they need `make build-site`
//! first. They are `#[ignore]` so `cargo test --workspace` (and `make test`)
//! stays independent of the Node/dx toolchain. Run them with:
//!
//! ```text
//! make test-site-dist          # builds dist/ then runs these tests
//! cargo test -p site --test build_output -- --ignored   # dist/ already built
//! ```
//!
//! If `dist/` is missing the tests fail with a message to run `make build-site`.

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

use atlas_core::catalog::build_country_index;
use scraper::{Html, Selector};
use site::catalog_data::catalog;

fn dist_dir() -> PathBuf {
    let dist = Path::new(env!("CARGO_MANIFEST_DIR")).join("dist");
    assert!(
        dist.join("index.html").is_file(),
        "{} is missing or incomplete; run `make build-site` first (or `make test-site-dist`)",
        dist.display()
    );
    dist
}

/// Every `*.html` file under `dir`, as paths relative to `dir` with `/` separators.
fn html_files(dir: &Path) -> Vec<String> {
    fn walk(root: &Path, dir: &Path, out: &mut Vec<String>) {
        for entry in fs::read_dir(dir).unwrap_or_else(|e| panic!("read {}: {e}", dir.display())) {
            let path = entry.expect("dir entry").path();
            if path.is_dir() {
                walk(root, &path, out);
            } else if path.extension().and_then(|e| e.to_str()) == Some("html") {
                let rel = path.strip_prefix(root).expect("under root");
                out.push(rel.components().map(|c| c.as_os_str().to_string_lossy()).collect::<Vec<_>>().join("/"));
            }
        }
    }
    let mut out = Vec::new();
    walk(dir, dir, &mut out);
    out.sort();
    out
}

/// Names of the subdirectories of `dist/{section}/`.
fn page_dirs(dist: &Path, section: &str) -> BTreeSet<String> {
    let dir = dist.join(section);
    fs::read_dir(&dir)
        .unwrap_or_else(|e| panic!("read {}: {e}", dir.display()))
        .filter_map(|e| {
            let e = e.expect("dir entry");
            e.path().is_dir().then(|| e.file_name().to_string_lossy().into_owned())
        })
        .collect()
}

/// True when `url` has a scheme (`https:`, `mailto:`, ...) or is protocol-relative.
fn is_absolute(url: &str) -> bool {
    let url = url.trim();
    if url.starts_with("//") {
        return true;
    }
    match url.find(':') {
        Some(i) => {
            let scheme = &url[..i];
            !scheme.is_empty()
                && scheme.starts_with(|c: char| c.is_ascii_alphabetic())
                && scheme.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.'))
                // A colon after `/`, `?` or `#` is not a scheme separator.
                && !url[..i].contains(['/', '?', '#'])
        }
        None => false,
    }
}

fn snippet(el: &scraper::ElementRef<'_>) -> String {
    let html = el.html();
    let end = html.find('>').map_or(html.len(), |i| i + 1);
    html[..end].chars().take(200).collect()
}

/// Req 1.6, 2.1: one page per indexed country and per train, at the expected
/// URLs, plus the fixed pages, and no pages for unknown entries.
#[test]
#[ignore = "needs `make build-site`; run via `make test-site-dist`"]
fn one_page_per_country_and_train() {
    let dist = dist_dir();
    let cat = catalog();

    let mut missing = Vec::new();
    for fixed in ["index.html", "trains/index.html", "in-development/index.html", "deals/index.html", "404.html"] {
        if !dist.join(fixed).is_file() {
            missing.push(fixed.to_owned());
        }
    }

    let expected_countries: BTreeSet<String> =
        build_country_index(cat).iter().map(|c| c.code.as_str().to_ascii_lowercase()).collect();
    let expected_trains: BTreeSet<String> = cat.trains().iter().map(|t| t.slug.clone()).collect();
    assert!(!expected_countries.is_empty(), "catalog has no indexed countries");
    assert!(!expected_trains.is_empty(), "catalog has no trains");

    for code in &expected_countries {
        let f = format!("country/{code}/index.html");
        if !dist.join(&f).is_file() {
            missing.push(f);
        }
    }
    for slug in &expected_trains {
        let f = format!("train/{slug}/index.html");
        if !dist.join(&f).is_file() {
            missing.push(f);
        }
    }
    assert!(missing.is_empty(), "missing pages in dist/:\n  {}", missing.join("\n  "));

    let extra_countries: Vec<_> = page_dirs(&dist, "country").difference(&expected_countries).cloned().collect();
    let extra_trains: Vec<_> = page_dirs(&dist, "train").difference(&expected_trains).cloned().collect();
    assert!(extra_countries.is_empty(), "country pages for unknown/unindexed countries: {extra_countries:?}");
    assert!(extra_trains.is_empty(), "train pages for unknown trains: {extra_trains:?}");
}

/// Req 5.3, 5.4 and the CSP: external anchors are https, open in a new tab with
/// `rel="noopener noreferrer"`; scripts, styles and images are same-origin; no
/// inline scripts and no `style=` attributes.
#[test]
#[ignore = "needs `make build-site`; run via `make test-site-dist`"]
fn external_links_and_csp_hygiene() {
    let dist = dist_dir();
    let files = html_files(&dist);
    assert!(!files.is_empty(), "no HTML files under {}", dist.display());

    let anchors = Selector::parse("a[href]").unwrap();
    let resources = Selector::parse(
        "script[src], link[href], img[src], img[srcset], source[src], source[srcset], iframe[src], \
         video[src], audio[src], embed[src], object[data], image[href], use[href]",
    )
    .unwrap();
    let scripts = Selector::parse("script").unwrap();
    let styled = Selector::parse("[style]").unwrap();

    let mut problems = Vec::new();
    let mut external_count = 0usize;

    for rel_path in &files {
        let text = fs::read_to_string(dist.join(rel_path)).unwrap_or_else(|e| panic!("read {rel_path}: {e}"));
        let doc = Html::parse_document(&text);
        let mut report = |el: &scraper::ElementRef<'_>, why: &str| {
            problems.push(format!("{rel_path}: {why}: {}", snippet(el)));
        };

        for a in doc.select(&anchors) {
            let href = a.value().attr("href").unwrap_or_default().trim();
            if !is_absolute(href) {
                continue;
            }
            external_count += 1;
            if !href.to_ascii_lowercase().starts_with("https://") {
                report(&a, "external link is not https");
            }
            if a.value().attr("target") != Some("_blank") {
                report(&a, "external link lacks target=\"_blank\"");
            }
            let rel: BTreeSet<String> = a
                .value()
                .attr("rel")
                .unwrap_or_default()
                .split_ascii_whitespace()
                .map(str::to_ascii_lowercase)
                .collect();
            if !rel.contains("noopener") || !rel.contains("noreferrer") {
                report(&a, "external link rel lacks noopener and/or noreferrer");
            }
        }

        for el in doc.select(&resources) {
            for attr in ["src", "href", "data"] {
                if let Some(v) = el.value().attr(attr) {
                    if is_absolute(v) && !v.trim().starts_with("data:") {
                        report(&el, &format!("cross-origin `{attr}` (CSP requires same-origin)"));
                    }
                }
            }
            if let Some(srcset) = el.value().attr("srcset") {
                if srcset.split(',').any(|c| is_absolute(c.split_whitespace().next().unwrap_or(""))) {
                    report(&el, "cross-origin `srcset` (CSP requires same-origin)");
                }
            }
        }

        for s in doc.select(&scripts) {
            let ty = s.value().attr("type").unwrap_or_default().to_ascii_lowercase();
            // JSON data blocks are not executed and are allowed by CSP.
            let is_data = ty.contains("json");
            if s.value().attr("src").is_none() && !is_data {
                report(&s, "inline <script> (CSP forbids inline scripts)");
            }
        }

        for el in doc.select(&styled) {
            report(&el, "`style=` attribute (CSP forbids inline styles)");
        }
    }

    assert!(external_count > 0, "expected at least one external link in dist/ (operator/source links)");
    assert!(problems.is_empty(), "{} problem(s) in dist/**/*.html:\n  {}", problems.len(), problems.join("\n  "));
}

#[test]
fn is_absolute_classifies_urls() {
    for abs in ["https://x.org", "http://x", "//cdn.x/a.js", "mailto:a@b.c", "javascript:alert(1)", "HTTPS://X"] {
        assert!(is_absolute(abs), "{abs}");
    }
    for rel in ["/trains", "train/eurostar", "#main", "?q=a:b", "/a:b", "", "data"] {
        assert!(!is_absolute(rel), "{rel}");
    }
}
