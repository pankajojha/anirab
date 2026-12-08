//! Validation of `data/media.json`. Plain `serde_json::Value` and `std` only,
//! so `build.rs` (which cannot use this crate) includes this file with
//! `#[path]` and the crate's own tests call the same code.
use std::collections::HashSet;
use std::path::Path;

use serde_json::Value;

/// Licences accepted for hosted media: CC0, public domain, CC BY and CC BY-SA
/// (any version). NC and ND variants are rejected.
pub fn license_allowed(license: &str) -> bool {
    let l = license.trim();
    if l == "CC0" || l.starts_with("CC0 ") || l.eq_ignore_ascii_case("public domain") {
        return true;
    }
    let version_ok = |rest: &str| {
        let v = rest.trim_start_matches('-').trim();
        !v.is_empty() && v.chars().all(|c| c.is_ascii_digit() || c == '.')
    };
    l.strip_prefix("CC BY-SA ").is_some_and(version_ok) || l.strip_prefix("CC BY ").is_some_and(version_ok)
}

fn https(v: &str) -> bool {
    v.len() > "https://x".len() && v.starts_with("https://") && !v.contains(char::is_whitespace)
}

fn text<'a>(o: &'a Value, key: &str) -> Option<&'a str> {
    o.get(key).and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty())
}

/// Returns one line per problem (empty when valid). `assets_dir` is
/// `crates/site/assets`; media `file`/`thumb`/`poster` paths are relative to it.
pub fn check(json: &str, train_slugs: &HashSet<String>, assets_dir: &Path) -> Vec<String> {
    let mut errs = Vec::new();
    let root: Value = match serde_json::from_str(json) {
        Ok(v) => v,
        Err(e) => return vec![format!("media.json: {e}")],
    };
    let Some(map) = root.as_object() else { return vec!["media.json: top level must be an object".into()] };
    for (slug, entry) in map {
        let at = |what: String| format!("media.json/{slug}: {what}");
        if !train_slugs.contains(slug) {
            errs.push(at("no train with this slug".into()));
        }
        let list = |key: &str| entry.get(key).and_then(Value::as_array).cloned().unwrap_or_default();
        let file_exists = |p: &str| !p.starts_with('/') && !p.contains("..") && assets_dir.join(p).is_file();
        for (i, p) in list("photos").iter().enumerate() {
            let at = |what: &str| format!("media.json/{slug}: photos[{i}] {what}");
            for k in ["alt", "title", "author"] {
                if text(p, k).is_none() {
                    errs.push(at(&format!("`{k}` is empty")));
                }
            }
            for k in ["file", "thumb"] {
                match text(p, k) {
                    Some(f) if file_exists(f) => {}
                    other => errs.push(at(&format!("`{k}` file missing: {other:?}"))),
                }
            }
            for k in ["license_url", "source_url"] {
                if !text(p, k).is_some_and(https) {
                    errs.push(at(&format!("`{k}` must be an https URL")));
                }
            }
            if !text(p, "license").is_some_and(license_allowed) {
                errs.push(at(&format!("licence not allowed: {:?}", text(p, "license"))));
            }
            for k in ["width", "height"] {
                if p.get(k).and_then(Value::as_u64).filter(|n| *n > 0).is_none() {
                    errs.push(at(&format!("`{k}` must be a positive integer")));
                }
            }
        }
        for (i, v) in list("videos").iter().enumerate() {
            let at = |what: &str| format!("media.json/{slug}: videos[{i}] {what}");
            let kind = text(v, "kind");
            if !matches!(kind, Some("file" | "link")) {
                errs.push(at("`kind` must be \"file\" or \"link\""));
            }
            for k in ["title", "author"] {
                if text(v, k).is_none() {
                    errs.push(at(&format!("`{k}` is empty")));
                }
            }
            for k in ["url", "source_url"] {
                if !text(v, k).is_some_and(https) {
                    errs.push(at(&format!("`{k}` must be an https URL")));
                }
            }
            match text(v, "license") {
                Some(l) if !license_allowed(l) => errs.push(at(&format!("licence not allowed: {l:?}"))),
                None if kind == Some("file") => errs.push(at("self-hosted video needs `license`")),
                _ => {}
            }
            if kind == Some("file") {
                match text(v, "file") {
                    Some(f) if file_exists(f) => {}
                    other => errs.push(at(&format!("`file` missing: {other:?}"))),
                }
                if let Some(p) = text(v, "poster") {
                    if !file_exists(p) {
                        errs.push(at(&format!("`poster` missing: {p:?}")));
                    }
                }
            }
        }
    }
    errs
}

#[cfg(test)]
mod tests {
    use super::*;

    fn slugs() -> HashSet<String> {
        ["rajdhani-express".to_owned()].into()
    }

    #[test]
    fn licence_allowlist() {
        for ok in ["CC0", "Public domain", "CC BY 4.0", "CC BY-SA 3.0", "CC BY-SA 2.5"] {
            assert!(license_allowed(ok), "{ok}");
        }
        for bad in ["CC BY-NC 4.0", "CC BY-ND 2.0", "CC BY-NC-SA 3.0", "GODL-India", "", "CC BY"] {
            assert!(!license_allowed(bad), "{bad}");
        }
    }

    #[test]
    fn rejects_bad_entries() {
        let dir = std::env::temp_dir();
        let bad = r#"{"nope":{"photos":[{"file":"missing.jpg","thumb":"","alt":" ","title":"t","author":"",
            "license":"CC BY-NC 4.0","license_url":"http://x","source_url":"https://c.example/x","width":0,"height":1}],
            "videos":[{"kind":"link","url":"http://v","title":"v","author":"a","source_url":"https://c.example/v"}]}}"#;
        let errs = check(bad, &slugs(), &dir).join("\n");
        for needle in [
            "no train with this slug", "`alt` is empty", "`author` is empty", "`file` file missing",
            "`thumb` file missing", "licence not allowed", "`license_url` must be an https URL",
            "`width` must be a positive integer", "videos[0] `url` must be an https URL",
        ] {
            assert!(errs.contains(needle), "{needle}\n{errs}");
        }
        assert!(check("{}", &slugs(), &dir).is_empty());
        assert!(!check("[]", &slugs(), &dir).is_empty());
    }
}
