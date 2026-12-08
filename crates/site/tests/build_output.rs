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
    for fixed in ["index.html", "trains/index.html", "in-development/index.html", "deals/index.html", "credits/index.html", "support/index.html", "support/sent/index.html", "support/error/index.html", "docs/index.html", "404.html"] {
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

/// Contract with the Worker that renders the India timetable pages: it fetches
/// `/shell.html` and replaces the title and content markers. Also checks the
/// theme script is wired into every page the way the CSP and no-flash design need.
#[test]
#[ignore = "needs `make build-site`; run via `make test-site-dist`"]
fn shell_template_and_theme_script() {
    let dist = dist_dir();
    assert!(dist.join("assets/theme.js").is_file(), "assets/theme.js missing");
    assert!(dist.join("assets/img/bullet.svg").is_file(), "artwork missing");
    let shell = fs::read_to_string(dist.join("shell.html")).expect("shell.html");
    assert!(shell.contains("<title>{{TITLE}} \u{b7} i love train</title>"), "title marker");
    assert_eq!(shell.matches("<!--PAGE-CONTENT-->").count(), 1);
    assert!(shell.contains("<meta name=\"robots\" content=\"noindex\">"));
    let doc = Html::parse_document(&shell);
    let main = doc.select(&Selector::parse("main#main").unwrap()).next().expect("main#main");
    assert_eq!(main.inner_html(), "<!--PAGE-CONTENT-->", "main holds only the content marker");
    for sel in ["header a[href=\"/\"][aria-label=\"i love train, home\"]", "header a[href=\"/in\"]", "footer", "input[data-theme-option]"] {
        assert!(doc.select(&Selector::parse(sel).unwrap()).next().is_some(), "shell lacks {sel}");
    }
    for rel_path in html_files(&dist) {
        let text = fs::read_to_string(dist.join(&rel_path)).unwrap();
        let doc = Html::parse_document(&text);
        let head_scripts: Vec<_> = doc.select(&Selector::parse("head script").unwrap()).collect();
        // theme.js and boot.js everywhere; support.js / docs.js (deferred) only on their page.
        let page_script = match rel_path.as_str() {
            "support/index.html" => Some("/assets/support.js"),
            "docs/index.html" => Some("/assets/docs.js"),
            _ => None,
        };
        assert_eq!(head_scripts.len(), 2 + usize::from(page_script.is_some()), "{rel_path}: theme.js, boot.js and the page script");
        if let Some(src) = page_script {
            assert_eq!(head_scripts[2].value().attr("src"), Some(src), "{rel_path}");
            assert!(head_scripts[2].value().attr("defer").is_some(), "{rel_path}: page script is deferred");
            assert!(dist.join(src.trim_start_matches('/')).is_file(), "{src} missing from dist");
        }
        let theme = head_scripts[0].value();
        assert_eq!(theme.attr("src"), Some("/assets/theme.js"), "{rel_path}");
        assert!(theme.attr("type").is_none() && theme.attr("defer").is_none() && theme.attr("async").is_none(), "{rel_path}: theme.js must be a blocking classic script");
        assert!(text.find("/assets/theme.js").unwrap() < text.find("/assets/tailwind.css").unwrap(), "{rel_path}");
        assert!(!text.contains("World Train Atlas"), "{rel_path}: old brand");
        assert!(text.contains("aria-label=\"i love train, home\""), "{rel_path}: logo name");
    }
}

/// Photos, credits, support form and docs page in the built site.
#[test]
#[ignore = "needs `make build-site`; run via `make test-site-dist`"]
fn media_support_and_docs_pages() {
    let dist = dist_dir();
    let read = |f: &str| fs::read_to_string(dist.join(f)).unwrap_or_else(|e| panic!("read {f}: {e}"));
    let media: serde_json::Value = serde_json::from_str(&fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data/media.json")).unwrap()).unwrap();
    let credits = read("credits/index.html");
    for (slug, entry) in media.as_object().unwrap() {
        let page = read(&format!("train/{slug}/index.html"));
        assert!(page.contains("Report a correction") && page.contains(&format!("/support?topic=data-correction&train={slug}")), "{slug}");
        for p in entry["photos"].as_array().unwrap() {
            for k in ["file", "thumb"] {
                assert!(dist.join("assets").join(p[k].as_str().unwrap()).is_file(), "{slug}: {k}");
            }
            assert!(page.contains("via ") && page.contains(p["source_url"].as_str().unwrap()), "{slug}: credit line");
            assert!(credits.contains(p["source_url"].as_str().unwrap()), "{slug}: on /credits");
        }
        if !entry["videos"].as_array().unwrap().is_empty() {
            assert!(page.contains("Videos"), "{slug}: videos section");
        }
    }
    let footer = read("index.html");
    assert!(footer.contains("href=\"/support\"") && footer.contains("href=\"/credits\"") && footer.contains("href=\"/docs\""));
    let support = Html::parse_document(&read("support/index.html"));
    let form = Selector::parse("form[method=post][action=\"/api/support\"]").unwrap();
    assert!(support.select(&form).next().is_some(), "support form");
    assert!(!read("support/index.html").contains("mailto:"));
    assert!(read("support/sent/index.html").contains("Thanks, we got your message"));
    assert!(read("support/error/index.html").contains("Sorry, we could not send your message"));
    assert!(read("docs/index.html").contains("https://anirab.com/mcp"));
    let india = read("country/in/index.html");
    assert!(india.contains("href=\"/in\"") && india.contains("href=\"/in/types\""));
}
