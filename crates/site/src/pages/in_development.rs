//! Trains in development at `/in-development` (Req 4.1–4.7, 5.2).
//!
//! [`ProjectView::build`] resolves every field shown for a
//! Development_Project into plain strings, and [`ProjectList`] renders a list
//! of views in the given order. [`InDevelopmentPage`] sorts the Catalog's
//! projects with `sort_projects_by_completion` (earliest first, TBA last).

use atlas_core::a2ui::{project_status_label, train_type_label};
use atlas_core::catalog::Catalog;
use atlas_core::format::{format_optional, format_project_date};
use atlas_core::schema::{DevelopmentProject, HttpsUrl, ProjectStatus};
use atlas_core::sort::sort_projects_by_completion;
use dioxus::prelude::*;

use crate::catalog_data::catalog;
use crate::components::{Badge, BadgeVariant, Card, CardContent, CardHeader};
use crate::layout::ResponsiveGrid;
use crate::links::ExternalLink;
use crate::pages::train::format_speed;
use crate::routes::country_path;

/// Label of the link to a project's official page.
pub const OFFICIAL_PROJECT_PAGE: &str = "Official project page";

/// Everything one project entry renders.
#[derive(Debug, Clone, PartialEq)]
pub struct ProjectView {
    pub id: String,
    pub name: String,
    pub country_name: String,
    pub country_href: String,
    pub sponsor: String,
    pub type_label: String,
    /// "320 km/h (199 mph)" or "Not available".
    pub top_speed: String,
    pub origin: String,
    pub destination: String,
    pub status: ProjectStatus,
    pub construction_start: String,
    /// Planned completion, or "TBA".
    pub planned_completion: String,
    /// Original planned completion, present when the date was revised.
    pub original_planned_completion: Option<String>,
    pub project_url: Option<HttpsUrl>,
    pub source_url: HttpsUrl,
    pub last_verified: String,
    /// (Train name, `/train/{slug}`) once the project is in service.
    pub in_service_train: Option<(String, String)>,
}

impl ProjectView {
    pub fn build(p: &DevelopmentProject, catalog: &Catalog) -> Self {
        let code = p.country.as_str();
        ProjectView {
            id: p.id.clone(),
            name: p.name.clone(),
            country_name: catalog.country(code).map(|c| c.name.clone()).unwrap_or_else(|| code.to_owned()),
            country_href: country_path(code),
            sponsor: p.sponsor.clone(),
            type_label: train_type_label(p.planned_type).to_owned(),
            top_speed: format_optional(p.planned_top_speed_kmh, |k| format_speed(*k)),
            origin: p.endpoints[0].clone(),
            destination: p.endpoints[1].clone(),
            status: p.status,
            construction_start: format_project_date(p.construction_start.as_ref()),
            planned_completion: format_project_date(p.planned_completion.as_ref()),
            original_planned_completion: p.original_planned_completion.as_ref().map(|d| d.to_string()),
            project_url: p.project_url.clone(),
            source_url: p.source_url.clone(),
            last_verified: p.last_verified.format("%Y-%m-%d").to_string(),
            in_service_train: p
                .in_service_train_id
                .as_ref()
                .and_then(|id| catalog.train(id))
                .map(|t| (t.name.clone(), format!("/train/{}", t.slug))),
        }
    }
}

/// All Catalog projects as views, sorted by planned completion (TBA last).
pub fn sorted_project_views(catalog: &Catalog) -> Vec<ProjectView> {
    let mut projects = catalog.development_projects().to_vec();
    sort_projects_by_completion(&mut projects);
    projects.iter().map(|p| ProjectView::build(p, catalog)).collect()
}

/// "2036-05 (originally 2026-12)" or "2029".
pub fn completion_text(v: &ProjectView) -> String {
    match &v.original_planned_completion {
        Some(orig) => format!("{} (originally {orig})", v.planned_completion),
        None => v.planned_completion.clone(),
    }
}

fn status_variant(s: ProjectStatus) -> BadgeVariant {
    match s {
        ProjectStatus::Announced => BadgeVariant::Info,
        ProjectStatus::UnderConstruction => BadgeVariant::Secondary,
        ProjectStatus::Testing => BadgeVariant::Success,
        ProjectStatus::Delayed => BadgeVariant::Warning,
    }
}

#[component]
pub fn InDevelopmentPage() -> Element {
    rsx! {
        h1 { class: "mb-2 text-2xl font-bold md:text-3xl", "Trains in development" }
        p { class: "mb-6 text-muted-foreground",
            "Announced, under-construction, and testing rail projects, sorted by planned completion date (earliest first)."
        }
        ProjectList { projects: sorted_project_views(catalog()) }
    }
}

#[component]
pub fn ProjectList(projects: Vec<ProjectView>) -> Element {
    if projects.is_empty() {
        return rsx! { p { "No projects in development are listed yet." } };
    }
    rsx! {
        ResponsiveGrid {
            for v in projects {
                ProjectEntry { key: "{v.id}", view: v.clone() }
            }
        }
    }
}

const DT: &str = "text-muted-foreground";
const DD: &str = "font-medium";

#[component]
fn ProjectEntry(view: ProjectView) -> Element {
    let v = view;
    let status = project_status_label(v.status);
    let completion = completion_text(&v);
    rsx! {
        article { id: "{v.id}", class: "scroll-mt-4", "aria-labelledby": "{v.id}-title",
            Card { class: "h-full",
                CardHeader {
                    Badge { variant: status_variant(v.status), "Status: {status}" }
                    h2 { id: "{v.id}-title", class: "text-lg font-semibold leading-tight", "{v.name}" }
                    p { class: "text-sm",
                        a { href: "{v.country_href}", class: "underline", "{v.country_name}" }
                    }
                }
                CardContent {
                    dl { class: "grid grid-cols-1 gap-y-2 text-sm",
                        div { dt { class: DT, "Operator or sponsor" } dd { class: DD, "{v.sponsor}" } }
                        div { dt { class: DT, "Planned train type" } dd { class: DD, "{v.type_label}" } }
                        div { dt { class: DT, "Planned top speed" } dd { class: DD, "{v.top_speed}" } }
                        div { dt { class: DT, "Planned route" } dd { class: DD, "{v.origin} – {v.destination}" } }
                        div { dt { class: DT, "Construction start" } dd { class: DD, "{v.construction_start}" } }
                        div { dt { class: DT, "Planned completion" } dd { class: DD, "{completion}" } }
                    }
                    if let Some((name, href)) = v.in_service_train.clone() {
                        p { class: "mt-3 text-sm",
                            "Now in service: "
                            a { href: "{href}", class: "underline", "{name}" }
                        }
                    }
                    p { class: "mt-3 flex flex-wrap gap-x-4 gap-y-1 text-sm",
                        if let Some(url) = v.project_url.clone() {
                            ExternalLink { href: url, class: "inline-block py-1 underline", "{OFFICIAL_PROJECT_PAGE}" }
                        }
                        span {
                            ExternalLink { href: v.source_url.clone(), class: "inline-block py-1 underline", "Source" }
                            ", last verified "
                            time { datetime: "{v.last_verified}", "{v.last_verified}" }
                        }
                    }
                }
            }
        }
    }
}

#[cfg(all(test, feature = "ssr"))]
mod tests {
    use super::*;
    use atlas_core::format::{NOT_AVAILABLE, TBA};
    use atlas_core::schema::PartialDate;

    fn render(projects: Vec<ProjectView>) -> String {
        dioxus::ssr::render_element(rsx! { ProjectList { projects } })
    }

    fn base() -> DevelopmentProject {
        catalog().development_projects().first().expect("a project in catalog").clone()
    }

    fn with(id: &str, completion: Option<&str>) -> DevelopmentProject {
        let mut p = base();
        p.id = id.to_owned();
        p.slug = id.to_owned();
        p.name = format!("Project {id}");
        p.planned_completion = completion.map(|s| PartialDate::parse(s).unwrap());
        p.original_planned_completion = None;
        p
    }

    #[test]
    fn page_lists_every_project_in_sorted_order_with_anchors() {
        let html = dioxus::ssr::render_element(rsx! { InDevelopmentPage {} });
        let views = sorted_project_views(catalog());
        assert_eq!(views.len(), catalog().development_projects().len());
        let mut last = 0;
        for v in &views {
            let pos = html.find(&format!("id=\"{}\"", v.id)).unwrap_or_else(|| panic!("{}: anchor", v.id));
            assert!(pos >= last, "{} out of order", v.id);
            last = pos;
            assert!(html.contains(&format!("href=\"{}\"", v.country_href)), "{}", v.id);
            assert!(html.contains(&format!("Status: {}", project_status_label(v.status))), "{}", v.id);
        }
        assert!(html.contains("<h1"));
        assert!(!html.contains("style="), "no inline styles");
        assert!(!html.contains("<script"), "no inline scripts");
    }

    #[test]
    fn dated_projects_come_earliest_first_and_tba_last() {
        let mut ps = vec![with("c", None), with("b", Some("2030")), with("a", Some("2027-06"))];
        sort_projects_by_completion(&mut ps);
        let views: Vec<_> = ps.iter().map(|p| ProjectView::build(p, catalog())).collect();
        let html = render(views);
        let a = html.find("id=\"a\"").unwrap();
        let b = html.find("id=\"b\"").unwrap();
        let c = html.find("id=\"c\"").unwrap();
        assert!(a < b && b < c, "{html}");
        let tba_card = &html[c..];
        assert!(tba_card.contains(TBA), "{html}");
    }

    #[test]
    fn unknown_dates_and_speed_show_tba_and_not_available() {
        let mut p = with("x", None);
        p.construction_start = None;
        p.planned_top_speed_kmh = None;
        let html = render(vec![ProjectView::build(&p, catalog())]);
        assert_eq!(html.matches(TBA).count(), 2, "{html}");
        assert!(html.contains(NOT_AVAILABLE), "{html}");
    }

    #[test]
    fn revised_completion_shows_original_alongside() {
        let mut p = with("r", Some("2036-05"));
        p.original_planned_completion = Some(PartialDate::parse("2026-12").unwrap());
        let html = render(vec![ProjectView::build(&p, catalog())]);
        assert!(html.contains("2036-05 (originally 2026-12)"), "{html}");

        let p = with("n", Some("2029"));
        let html = render(vec![ProjectView::build(&p, catalog())]);
        assert!(!html.contains("originally"), "{html}");
    }

    #[test]
    fn project_link_is_external_and_optional() {
        let mut p = with("l", Some("2030"));
        p.project_url = Some(HttpsUrl::parse("https://project.example/").unwrap());
        let html = render(vec![ProjectView::build(&p, catalog())]);
        let start = html.find("href=\"https://project.example/\"").expect("project link");
        let tag = &html[html[..start].rfind("<a").unwrap()..];
        let tag = &tag[..tag.find('>').unwrap()];
        assert!(tag.contains("target=\"_blank\"") && tag.contains("rel=\"noopener noreferrer\""), "{tag}");
        assert!(html.contains(OFFICIAL_PROJECT_PAGE));

        p.project_url = None;
        let html = render(vec![ProjectView::build(&p, catalog())]);
        assert!(!html.contains(OFFICIAL_PROJECT_PAGE), "{html}");
    }

    #[test]
    fn in_service_project_links_to_train() {
        let train = catalog().trains().first().expect("a train").clone();
        let mut p = with("s", Some("2020"));
        p.in_service_train_id = Some(train.id.clone());
        let html = render(vec![ProjectView::build(&p, catalog())]);
        assert!(html.contains(&format!("href=\"/train/{}\"", train.slug)), "{html}");
        assert!(html.contains("Now in service"), "{html}");
    }
}
