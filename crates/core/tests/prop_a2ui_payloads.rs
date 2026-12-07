// Feature: world-train-atlas, Property 25: A2UI payloads reference only catalog components and carry no code
//
// **Validates: Requirements 15.1, 15.2**
//
// For any catalog (with hostile markup injected into free-text names) and
// any price dataset, with and without prices, every payload built by
// `trains_to_a2ui`, `country_to_a2ui`, `train_detail_to_a2ui`,
// `deals_to_a2ui`, and `projects_to_a2ui`:
// - references only `A2uiComponent::ALL` variants, also after a JSON
//   round trip;
// - carries no string with an HTML tag, `javascript:` URL, `<script`, or
//   inline event-handler attribute (checked by an independent walk over the
//   serialized `serde_json::Value`, plus the library helper);
// - gives every `TrainCard` the indicative-price note and an https operator link.

mod common;

use atlas_core::a2ui::{
    country_to_a2ui, deals_to_a2ui, payload_is_data_only, projects_to_a2ui, train_detail_to_a2ui,
    trains_to_a2ui, walk, A2uiComponent, A2uiPayload,
};
use atlas_core::catalog::{validate_catalog, Catalog};
use atlas_core::deals::select_deals_page;
use atlas_core::filters::train_views;
use atlas_core::format::INDICATIVE_PRICE_NOTE;
use atlas_core::schema::{PriceDataset, RawCatalog};
use common::strategies::*;
use proptest::prelude::*;
use proptest::sample::select;
use serde_json::Value;

/// Hostile free text a contributor might put into a catalog name.
const HOSTILE: &[&str] = &[
    "<script>alert(1)</script>",
    "<img src=x onerror=alert(1)>",
    "javascript:alert(document.cookie)",
    "<a href=\"javascript:alert(1)\">x</a>",
    "<svg onload=alert(1)>",
    "</div><iframe src=//evil>",
    "<!-- comment -->",
    "JaVaScRiPt:void(0)",
    "x\" onmouseover=\"alert(1)",
    "Plain & safe name",
];

/// Prefixes or suffixes `name` with hostile text (or leaves it alone).
fn poison(name: &mut String, hostile: &str, mode: u8) {
    *name = match mode % 3 {
        0 => format!("{hostile}{name}"),
        1 => format!("{name} {hostile}"),
        _ => hostile.to_owned(),
    };
}

/// Injects hostile text into every free-text name field. References and
/// ids are untouched, so the catalog stays valid.
fn poison_catalog(mut raw: RawCatalog, picks: &[(&'static str, u8)]) -> RawCatalog {
    let mut i = 0usize;
    let mut next = || {
        let p = picks[i % picks.len()];
        i += 1;
        p
    };
    for c in &mut raw.countries {
        let (h, m) = next();
        poison(&mut c.name, h, m);
    }
    for o in &mut raw.operators {
        let (h, m) = next();
        poison(&mut o.name, h, m);
    }
    for s in &mut raw.stations {
        let (h, m) = next();
        poison(&mut s.name, h, m);
    }
    for t in &mut raw.trains {
        let (h, m) = next();
        poison(&mut t.name, h, m);
        for f in &mut t.features {
            let (h, m) = next();
            poison(f, h, m);
        }
        for sc in &mut t.service_classes {
            let (h, m) = next();
            poison(&mut sc.name, h, m);
            let (h, m) = next();
            poison(&mut sc.description, h, m);
            for a in &mut sc.amenities {
                let (h, m) = next();
                poison(a, h, m);
            }
        }
        if let Some(c) = &mut t.comfort {
            let (h, m) = next();
            poison(&mut c.source, h, m);
        }
    }
    for p in &mut raw.development_projects {
        let (h, m) = next();
        poison(&mut p.name, h, m);
        let (h, m) = next();
        poison(&mut p.sponsor, h, m);
        for e in &mut p.endpoints {
            let (h, m) = next();
            poison(e, h, m);
        }
    }
    raw
}

/// A valid catalog with hostile names, at least one priceable route, and a
/// dataset keyed to it.
fn arb_hostile_catalog_and_dataset() -> impl Strategy<Value = (Catalog, PriceDataset)> {
    let picks = prop::collection::vec((select(HOSTILE), any::<u8>()), 1..=16);
    (arb_raw_catalog_with_trains(1), picks)
        .prop_filter("needs a priceable route", |(raw, _)| raw.trains.iter().any(|t| !t.route_ids.is_empty()))
        .prop_map(|(raw, picks)| {
            let raw = poison_catalog(raw, &picks);
            validate_catalog(&raw).unwrap_or_else(|e| panic!("poisoned catalog is invalid: {e:#?}"))
        })
        .prop_flat_map(|c| {
            let ds = arb_price_dataset(&c);
            (Just(c), ds)
        })
}

/// Independent check for markup or code in one string.
fn is_executable_text(s: &str) -> Option<&'static str> {
    let lower = s.to_ascii_lowercase();
    let bytes = lower.as_bytes();
    for (i, b) in bytes.iter().enumerate() {
        if *b == b'<' {
            if let Some(n) = bytes.get(i + 1) {
                if n.is_ascii_alphabetic() || *n == b'/' || *n == b'!' {
                    return Some("HTML tag");
                }
            }
        }
    }
    if lower.contains("<script") {
        return Some("<script");
    }
    if lower.contains("javascript:") {
        return Some("javascript: URL");
    }
    // Inline event handler: `on<letters>=`, optionally with spaces before `=`,
    // preceded by a non-alphanumeric boundary.
    for (i, _) in lower.match_indices("on") {
        let boundary = i == 0 || !bytes[i - 1].is_ascii_alphanumeric();
        if !boundary {
            continue;
        }
        let rest = &lower[i + 2..];
        let letters = rest.bytes().take_while(u8::is_ascii_alphabetic).count();
        if letters == 0 {
            continue;
        }
        if rest[letters..].trim_start().starts_with('=') {
            return Some("event handler attribute");
        }
    }
    None
}

/// Walks every string (keys and values) in the serialized payload.
fn find_executable(v: &Value, path: &str) -> Option<String> {
    match v {
        Value::String(s) => is_executable_text(s).map(|why| format!("{path}: {why} in {s:?}")),
        Value::Array(a) => a.iter().enumerate().find_map(|(i, x)| find_executable(x, &format!("{path}[{i}]"))),
        Value::Object(o) => o.iter().find_map(|(k, x)| {
            is_executable_text(k)
                .map(|why| format!("{path}: {why} in key {k:?}"))
                .or_else(|| find_executable(x, &format!("{path}.{k}")))
        }),
        _ => None,
    }
}

/// Every `component` name in the serialized tree.
fn component_names(v: &Value, out: &mut Vec<String>) {
    if let Some(o) = v.as_object() {
        if let Some(c) = o.get("component") {
            out.push(c.as_str().unwrap_or("<non-string>").to_owned());
        }
        if let Some(Value::Array(children)) = o.get("children") {
            for c in children {
                component_names(c, out);
            }
        }
    }
}

/// Structural equality with numbers equal within a relative 1e-12.
fn approx_eq(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Number(x), Value::Number(y)) => {
            let (x, y) = (x.as_f64().unwrap_or(f64::NAN), y.as_f64().unwrap_or(f64::NAN));
            x == y || (x - y).abs() <= 1e-12 * x.abs().max(y.abs())
        }
        (Value::Array(x), Value::Array(y)) => x.len() == y.len() && x.iter().zip(y).all(|(a, b)| approx_eq(a, b)),
        (Value::Object(x), Value::Object(y)) => {
            x.len() == y.len() && x.iter().all(|(k, v)| y.get(k).is_some_and(|w| approx_eq(v, w)))
        }
        _ => a == b,
    }
}

const CATALOG_NAMES: &[&str] =
    &["TrainCard", "CountrySummary", "DealBadge", "RouteList", "ProjectCard", "PriceCell", "Text"];

fn check_payload(label: &str, p: &A2uiPayload) -> Result<(), TestCaseError> {
    // 1. Typed components are catalog variants.
    for n in walk(p) {
        prop_assert!(A2uiComponent::ALL.contains(&n.component), "{label}: non-catalog component {:?}", n.component);
    }

    // 2. Wire form re-parses and names only catalog components.
    let json = serde_json::to_string(p).expect("payload serializes");
    let reparsed: A2uiPayload = serde_json::from_str(&json).expect("payload re-parses");
    // serde_json's default float parser is not bit-exact, so numbers are
    // compared with a relative tolerance.
    let before = serde_json::to_value(p).unwrap();
    let after = serde_json::to_value(&reparsed).unwrap();
    prop_assert!(approx_eq(&before, &after), "{label}: round trip changed payload");
    let value: Value = serde_json::from_str(&json).unwrap();
    let mut names = Vec::new();
    component_names(&value.get("root").cloned().unwrap_or(Value::Null), &mut names);
    prop_assert_eq!(names.len(), walk(p).len(), "{}: node count mismatch", label);
    for n in &names {
        prop_assert!(CATALOG_NAMES.contains(&n.as_str()), "{}: wire component {:?} not in catalog", label, n);
    }

    // 3. Data only: independent walk + library helper.
    if let Some(bad) = find_executable(&value, "$") {
        return Err(TestCaseError::fail(format!("{label}: {bad}")));
    }
    prop_assert!(payload_is_data_only(p), "{label}: payload_is_data_only is false");

    // 4. Every TrainCard has the note and an https operator link.
    for n in walk(p).into_iter().filter(|n| n.component == A2uiComponent::TrainCard) {
        prop_assert_eq!(
            n.props.get("price_note").and_then(Value::as_str),
            Some(INDICATIVE_PRICE_NOTE),
            "{}: TrainCard missing price note",
            label
        );
        let url = n.props.pointer("/operator_link/url").and_then(Value::as_str);
        prop_assert!(
            url.is_some_and(|u| u.starts_with("https://")),
            "{label}: TrainCard operator link not https: {:?}",
            n.props.get("operator_link")
        );
    }
    Ok(())
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(256))]

    // Feature: world-train-atlas, Property 25
    #[test]
    fn a2ui_payloads_are_catalog_only_and_data_only((catalog, ds) in arb_hostile_catalog_and_dataset()) {
        let now = reference_now();
        for ds_opt in [Some(&ds), None] {
            let tag = if ds_opt.is_some() { "with prices" } else { "no prices" };

            let views = train_views(&catalog, ds_opt, now);
            check_payload(&format!("trains_to_a2ui ({tag})"), &trains_to_a2ui(&views, ds_opt, now))?;

            for c in catalog.countries() {
                let p = country_to_a2ui(&c.code, &catalog, ds_opt, now).expect("catalog country resolves");
                check_payload(&format!("country_to_a2ui {} ({tag})", c.code.as_str()), &p)?;
            }

            for t in catalog.trains() {
                let p = train_detail_to_a2ui(&t.slug, &catalog, ds_opt, now).expect("catalog slug resolves");
                check_payload(&format!("train_detail_to_a2ui {} ({tag})", t.slug), &p)?;
            }
        }

        let deals = select_deals_page(&ds, now);
        check_payload("deals_to_a2ui (catalog)", &deals_to_a2ui(&deals, Some(&catalog), now))?;
        check_payload("deals_to_a2ui (no catalog)", &deals_to_a2ui(&deals, None, now))?;
        // All records, including non-deals and stale ones.
        check_payload("deals_to_a2ui (all records)", &deals_to_a2ui(&ds.records, Some(&catalog), now))?;

        check_payload("projects_to_a2ui", &projects_to_a2ui(catalog.development_projects(), &catalog))?;
    }
}
