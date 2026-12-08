//! Country_Page at `/country/{code}` (Req 1.4, 1.5, 1.6, 3.6, 6.4, 7.3–7.6).
//!
//! [`CountryView::build`] resolves the country's Trains and
//! Development_Projects with `group_by_country`, and [`CountryDetail`]
//! renders them: the country map (country highlighted, neighbors muted),
//! Train cards with their lowest current price, a separate "In development"
//! section, and a RouteMap with every route of the country's Trains plus the
//! accessible station lists.

use atlas_core::a2ui::{project_status_label, train_type_label};
use atlas_core::catalog::{group_by_country, Catalog};
use atlas_core::format::format_optional;
use atlas_core::schema::{IsoAlpha2, TrainType};
use dioxus::prelude::*;

use crate::components::{Badge, BadgeVariant, Card, CardContent, CardHeader};
use crate::layout::ResponsiveGrid;
use crate::map::{CountryMapMount, RouteMapMount};
use crate::pages::home::{flag_src, projects_label, trains_label};
use crate::pages::in_development::{completion_text, ProjectView};
use crate::pages::not_found::NotFoundPage;
use crate::pages::train::{format_speed, project_anchor};
use crate::prices::LowestPriceIsland;
use crate::routes::train_path;

/// One Train card on the Country_Page.
#[derive(Debug, Clone, PartialEq)]
pub struct CountryTrainView {
    pub id: String,
    pub name: String,
    pub href: String,
    pub slug: String,
    pub operator: String,
    pub type_label: String,
    pub kind: TrainType,
    pub art: &'static str,
    /// "320 km/h (199 mph)" or "Not available".
    pub top_speed: String,
}

/// Everything the Country_Page renders.
#[derive(Debug, Clone, PartialEq)]
pub struct CountryView {
    /// Catalog alpha-2 code (upper case).
    pub code: String,
    pub name: String,
    pub trains: Vec<CountryTrainView>,
    pub projects: Vec<ProjectView>,
    /// Every route of the country's Trains, in Train order, deduplicated.
    pub route_ids: Vec<String>,
}

impl CountryView {
    /// `None` when `code` is not a Catalog country.
    pub fn build(code: &str, catalog: &Catalog) -> Option<Self> {
        let upper = code.to_ascii_uppercase();
        let country = catalog.country(&upper)?;
        let iso = IsoAlpha2::parse(&upper).ok()?;
        let (trains, projects) = group_by_country(catalog, &iso);
        let mut route_ids: Vec<String> = Vec::new();
        for t in &trains {
            for r in &t.route_ids {
                if !route_ids.contains(r) {
                    route_ids.push(r.clone());
                }
            }
        }
        Some(CountryView {
            code: upper,
            name: country.name.clone(),
            trains: trains
                .iter()
                .map(|t| CountryTrainView {
                    id: t.id.clone(),
                    name: t.name.clone(),
                    href: train_path(&t.slug),
                    slug: t.slug.clone(),
                    operator: format_optional(catalog.operator(&t.operator_id), |o| o.name.clone()),
                    type_label: train_type_label(t.r#type).to_owned(),
                    kind: t.r#type,
                    art: crate::art::train_art(t.r#type),
                    top_speed: format_optional(t.top_speed_kmh, |k| format_speed(*k)),
                })
                .collect(),
            projects: projects.iter().map(|p| ProjectView::build(p, catalog)).collect(),
            route_ids,
        })
    }
}

/// Countries with at least this many trains list them in type groups.
const GROUPING_MIN_TRAINS: usize = 8;

/// Heading and members for a train type on a long country page.
fn type_group(kind: TrainType) -> (u8, &'static str) {
    match kind {
        TrainType::HighSpeed | TrainType::Maglev | TrainType::Intercity => (0, "Premium and intercity"),
        TrainType::Sleeper => (1, "Overnight express"),
        TrainType::Regional | TrainType::Commuter => (2, "Suburban and regional"),
        TrainType::Heritage => (3, "Heritage hill railways"),
        TrainType::Luxury => (4, "Luxury tourist trains"),
    }
}

/// Train cards grouped by type, in a fixed order. One unnamed group when the
/// country has few trains.
pub fn train_groups(trains: &[CountryTrainView]) -> Vec<(Option<&'static str>, Vec<CountryTrainView>)> {
    if trains.len() < GROUPING_MIN_TRAINS {
        return vec![(None, trains.to_vec())];
    }
    let mut groups: Vec<(u8, &'static str, Vec<CountryTrainView>)> = Vec::new();
    for t in trains {
        let (rank, name) = type_group(t.kind);
        match groups.iter_mut().find(|g| g.0 == rank) {
            Some(g) => g.2.push(t.clone()),
            None => groups.push((rank, name, vec![t.clone()])),
        }
    }
    groups.sort_by_key(|g| g.0);
    groups.into_iter().map(|(_, name, ts)| (Some(name), ts)).collect()
}

/// Page entry: looks the country up in the embedded Catalog.
#[component]
pub fn CountryPage(code: String) -> Element {
    match CountryView::build(&code, crate::catalog_data::catalog()) {
        Some(view) => rsx! { CountryDetail { view } },
        None => rsx! { NotFoundPage {} },
    }
}

const H2: &str = "mb-3 text-xl font-semibold";
const SECTION: &str = "mt-8";
const DT: &str = "text-muted-foreground";
const DD: &str = "font-medium";

#[component]
pub fn CountryDetail(view: CountryView) -> Element {
    let v = view;
    let summary = format!("{} · {}", trains_label(v.trains.len()), projects_label(v.projects.len()));
    rsx! {
        article { class: "flex flex-col",
            header { class: "flex flex-col gap-2",
                h1 { class: "flex items-center gap-3 text-2xl font-bold md:text-3xl",
                    // Decorative: the country name follows.
                    img {
                        src: flag_src(&v.code),
                        alt: "",
                        width: "48",
                        height: "36",
                        class: "h-9 w-12 shrink-0 rounded-sm border border-border",
                    }
                    span { "Trains in {v.name}" }
                }
                p { class: "text-muted-foreground", "{summary}" }
                if v.code == "IN" {
                    nav { "aria-label": "India timetable", class: "mt-2 flex flex-col gap-2 rounded-lg border border-border bg-card p-4 sm:flex-row sm:flex-wrap sm:items-center",
                        p { class: "font-medium", "Looking for a specific train? Browse the full Indian Railways timetable." }
                        a { href: "/in", class: "inline-flex items-center rounded-md bg-primary px-4 py-2 text-sm font-medium text-primary-foreground hover:bg-primary/90 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring", "India timetable" }
                        a { href: "/in/types", class: "inline-flex items-center rounded-md border border-border px-4 py-2 text-sm font-medium hover:bg-muted focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring", "All trains by category" }
                    }
                }
            }

            section { class: SECTION, "aria-labelledby": "country-map-heading",
                h2 { id: "country-map-heading", class: "sr-only", "Map of {v.name}" }
                CountryMapMount { code: v.code.clone() }
            }

            section { class: SECTION, "aria-labelledby": "trains-heading",
                h2 { id: "trains-heading", class: H2, "Trains" }
                if v.trains.is_empty() {
                    p { "No trains in service are listed for {v.name} yet." }
                } else {
                    for (name, group) in train_groups(&v.trains) {
                        if let Some(name) = name {
                            h3 { key: "{name}", class: "mb-2 mt-6 text-lg font-semibold", "data-train-group": "{name}", "{name}" }
                        }
                        ResponsiveGrid {
                            for t in group.iter() {
                                CountryTrainCard { key: "{t.id}", train: t.clone() }
                            }
                        }
                    }
                    p { class: "mt-3 text-sm text-muted-foreground",
                        "Prices are indicative. The final fare is set on the operator's website."
                    }
                }
            }

            section { class: SECTION, "aria-labelledby": "projects-heading", "data-section": "in-development",
                h2 { id: "projects-heading", class: H2, "In development" }
                if v.projects.is_empty() {
                    p { "No trains in development are listed for {v.name}." }
                } else {
                    ResponsiveGrid {
                        for p in v.projects.iter() {
                            CountryProjectCard { key: "{p.id}", project: p.clone() }
                        }
                    }
                }
            }

            if !v.route_ids.is_empty() {
                section { class: SECTION, "aria-labelledby": "routes-heading",
                    h2 { id: "routes-heading", class: H2, "Routes" }
                    RouteMapMount { route_ids: v.route_ids.clone(), station_lists: true }
                }
            }
        }
    }
}

#[component]
fn CountryTrainCard(train: CountryTrainView) -> Element {
    let t = train;
    rsx! {
        div { "data-train-card": "{t.id}",
            Card { class: "h-full overflow-hidden",
                crate::art::TrainVisual { slug: t.slug.clone(), art: t.art, class: "-mt-6" }
                CardHeader {
                    h3 { class: "text-lg font-semibold leading-tight",
                        a { href: "{t.href}", class: "underline-offset-2 hover:underline focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-ring", "{t.name}" }
                    }
                    p { class: "text-sm text-muted-foreground", "{t.operator}" }
                }
                CardContent {
                    dl { class: "grid grid-cols-1 gap-y-2 text-sm",
                        div { dt { class: DT, "Train type" } dd { class: DD, "{t.type_label}" } }
                        div { dt { class: DT, "Top speed" } dd { class: DD, "{t.top_speed}" } }
                        div {
                            dt { class: DT, "Lowest current price" }
                            dd { LowestPriceIsland { train_id: t.id.clone() } }
                        }
                    }
                }
            }
        }
    }
}

#[component]
fn CountryProjectCard(project: ProjectView) -> Element {
    let p = project;
    let status = project_status_label(p.status);
    let completion = completion_text(&p);
    let href = project_anchor(&p.id);
    rsx! {
        div { "data-project-card": "{p.id}",
            Card { class: "h-full",
                CardHeader {
                    Badge { variant: BadgeVariant::Secondary, "Status: {status}" }
                    h3 { class: "text-lg font-semibold leading-tight",
                        a { href: "{href}", class: "underline-offset-2 hover:underline focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-ring", "{p.name}" }
                    }
                    p { class: "text-sm text-muted-foreground", "{p.sponsor}" }
                }
                CardContent {
                    dl { class: "grid grid-cols-1 gap-y-2 text-sm",
                        div { dt { class: DT, "Planned train type" } dd { class: DD, "{p.type_label}" } }
                        div { dt { class: DT, "Planned top speed" } dd { class: DD, "{p.top_speed}" } }
                        div { dt { class: DT, "Planned route" } dd { class: DD, "{p.origin} – {p.destination}" } }
                        div { dt { class: DT, "Planned completion" } dd { class: DD, "{completion}" } }
                    }
                }
            }
        }
    }
}

#[cfg(all(test, feature = "ssr"))]
mod tests {
    use super::*;
    use crate::catalog_data::catalog;
    use crate::render::render_document;
    use crate::routes::SiteRoute;
    use atlas_core::catalog::build_country_index;

    fn render(code: &str) -> String {
        dioxus::ssr::render_element(rsx! { CountryPage { code: code.to_owned() } })
    }

    fn attr_set(html: &str, attr: &str) -> Vec<String> {
        let needle = format!("{attr}=\"");
        let mut v: Vec<String> = html
            .match_indices(&needle)
            .map(|(i, _)| {
                let rest = &html[i + needle.len()..];
                rest[..rest.find('"').unwrap()].to_owned()
            })
            .collect();
        v.sort();
        v
    }

    #[test]
    fn every_country_page_lists_exactly_its_trains_and_projects() {
        let cat = catalog();
        let index = build_country_index(cat);
        assert!(!index.is_empty());
        for e in &index {
            let code = e.code.as_str();
            let html = render(code);
            let (trains, projects) = group_by_country(cat, &e.code);

            let mut want_t: Vec<String> = trains.iter().map(|t| t.id.clone()).collect();
            want_t.sort();
            assert_eq!(attr_set(&html, "data-train-card"), want_t, "{code}: trains");
            for t in &trains {
                assert!(html.contains(&format!("href=\"/train/{}\"", t.slug)), "{code}: {}", t.slug);
                assert!(html.contains(&format!("data-island=\"lowest-price\" data-train=\"{}\"", t.id)), "{code}: price {}", t.id);
            }

            let mut want_p: Vec<String> = projects.iter().map(|p| p.id.clone()).collect();
            want_p.sort();
            assert_eq!(attr_set(&html, "data-project-card"), want_p, "{code}: projects");

            // Projects appear only inside the separate "In development" section.
            let dev = html.find("data-section=\"in-development\"").expect("dev section");
            let trains_at = html.find("id=\"trains-heading\"").expect("trains section");
            assert!(trains_at < dev, "{code}");
            for p in &projects {
                let pos = html.find(&format!("data-project-card=\"{}\"", p.id)).unwrap();
                assert!(pos > dev, "{code}: {} outside dev section", p.id);
                assert!(html.contains(&format!("href=\"/in-development#{}\"", p.id)), "{code}");
            }
            for t in &trains {
                let pos = html.find(&format!("data-train-card=\"{}\"", t.id)).unwrap();
                assert!(pos < dev, "{code}: train {} in dev section", t.id);
            }

            // Header, flag, map mounts.
            assert!(html.contains("<h1"), "{code}");
            assert!(html.contains(&format!("src=\"{}\" alt=\"\"", flag_src(code))), "{code}: flag");
            assert!(html.contains(&format!("data-island=\"country-map\" data-country=\"{code}\"")), "{code}");

            // Route map carries every route of the country's trains.
            let mut want_r: Vec<String> = Vec::new();
            for t in &trains {
                for r in &t.route_ids {
                    if !want_r.contains(r) {
                        want_r.push(r.clone());
                    }
                }
            }
            if want_r.is_empty() {
                assert!(!html.contains("data-island=\"route-map\""), "{code}");
            } else {
                let routes = attr_set(&html, "data-routes");
                assert_eq!(routes.len(), 1, "{code}: one route map");
                let mut got: Vec<&str> = routes[0].split(' ').collect();
                got.sort();
                let mut want: Vec<&str> = want_r.iter().map(String::as_str).collect();
                want.sort();
                assert_eq!(got, want, "{code}: route ids");
                assert!(html.contains("<ol"), "{code}: station lists");
            }

            assert!(!html.contains("style="), "{code}: no inline styles");
            assert!(!html.contains("<script"), "{code}: no inline scripts");
        }
    }

    #[test]
    fn url_is_lowercase_and_document_renders() {
        let e = build_country_index(catalog()).into_iter().next().unwrap();
        let route = SiteRoute::Country { code: e.code.as_str().to_owned() };
        let lower = e.code.as_str().to_ascii_lowercase();
        assert_eq!(route.path(), format!("/country/{lower}"));
        assert_eq!(route.output_file(), format!("country/{lower}/index.html"));
        let html = render_document(&route);
        assert!(html.contains(&format!("Trains in {}", e.name)), "{html}");
        // Lower-case input resolves to the same page.
        assert_eq!(render(&lower), render(e.code.as_str()));
    }

    #[test]
    fn unknown_code_renders_not_found() {
        let html = render("QQ");
        assert!(html.contains("Page not found"), "{html}");
        assert!(!html.contains("data-island"), "{html}");
    }

    #[test]
    fn empty_states_for_no_trains_and_no_projects() {
        let view = CountryView { code: "ZZ".into(), name: "Nowhere".into(), trains: vec![], projects: vec![], route_ids: vec![] };
        let html = dioxus::ssr::render_element(rsx! { CountryDetail { view } });
        assert!(html.contains("No trains in service are listed for Nowhere"), "{html}");
        assert!(html.contains("No trains in development are listed for Nowhere"), "{html}");
        assert!(!html.contains("data-island=\"route-map\""), "{html}");
    }
}
