//! Train detail page at `/train/{slug}` (Req 2.1–2.7, 3.1, 5.1, 7.6).
//!
//! [`TrainView::build`] resolves everything the page shows from the Catalog
//! into plain strings, so [`TrainDetail`] is a pure render of that view and
//! tests can check the content without a browser.

use atlas_core::a2ui::train_type_label;
use atlas_core::catalog::Catalog;
use atlas_core::format::{format_optional, kmh_to_mph, NOT_AVAILABLE};
use atlas_core::schema::{HttpsUrl, ServiceClass, Train};
use dioxus::prelude::*;

use crate::links::{BookingLink, ExternalLink};
use crate::map::{RouteMapMount, RouteStationList};
use crate::prices::PriceCellIsland;
use crate::routes::country_path;

/// One served country: display name and `/country/{code}` link.
#[derive(Debug, Clone, PartialEq)]
pub struct CountryLink {
    pub name: String,
    pub href: String,
}

/// One Route as shown on the page.
#[derive(Debug, Clone, PartialEq)]
pub struct RouteView {
    pub id: String,
    pub origin: String,
    pub destination: String,
    pub duration: String,
    /// Station names in route order.
    pub stations: Vec<String>,
}

/// Comfort rating and its source.
#[derive(Debug, Clone, PartialEq)]
pub struct ComfortView {
    pub rating: u8,
    pub source: String,
    pub source_url: Option<HttpsUrl>,
}

/// Everything the Train detail page renders.
#[derive(Debug, Clone, PartialEq)]
pub struct TrainView {
    pub slug: String,
    pub name: String,
    pub operator: String,
    pub type_label: String,
    /// Decorative illustration matching the Train_Type.
    pub art: &'static str,
    /// Freely licensed photos and videos of this Train (`data/media.json`).
    pub photos: Vec<crate::media::Photo>,
    pub videos: Vec<crate::media::Video>,
    pub countries: Vec<CountryLink>,
    /// "320 km/h (199 mph)" or "Not available".
    pub top_speed: String,
    pub introduced: String,
    pub features: Vec<String>,
    pub service_classes: Vec<ServiceClass>,
    pub comfort: Option<ComfortView>,
    pub routes: Vec<RouteView>,
    pub booking_url: Option<HttpsUrl>,
    pub operator_homepage: Option<HttpsUrl>,
    pub source_url: HttpsUrl,
    pub last_verified: String,
    /// `/in-development#{project-id}` when the Train came from a project.
    pub former_project: Option<(String, String)>,
}

/// "2 h 15 min", "45 min", "3 h".
pub fn format_duration(minutes: u32) -> String {
    match (minutes / 60, minutes % 60) {
        (0, m) => format!("{m} min"),
        (h, 0) => format!("{h} h"),
        (h, m) => format!("{h} h {m} min"),
    }
}

/// "320 km/h (199 mph)".
pub fn format_speed(kmh: u32) -> String {
    format!("{kmh} km/h ({} mph)", kmh_to_mph(kmh))
}

/// Anchor id of a Development_Project on `/in-development`.
pub fn project_anchor(project_id: &str) -> String {
    format!("/in-development#{project_id}")
}

impl TrainView {
    pub fn build(train: &Train, catalog: &Catalog) -> Self {
        let operator = catalog.operator(&train.operator_id);
        let station_name = |id: &String| catalog.station(id).map(|s| s.name.clone()).unwrap_or_else(|| id.clone());
        let routes = train
            .route_ids
            .iter()
            .filter_map(|id| catalog.route(id))
            .map(|r| {
                let stations: Vec<String> = r.station_ids.iter().map(station_name).collect();
                RouteView {
                    id: r.id.clone(),
                    origin: stations.first().cloned().unwrap_or_else(|| NOT_AVAILABLE.to_owned()),
                    destination: stations.last().cloned().unwrap_or_else(|| NOT_AVAILABLE.to_owned()),
                    duration: format_optional(r.typical_duration_min, |m| format_duration(*m)),
                    stations,
                }
            })
            .collect();
        TrainView {
            slug: train.slug.clone(),
            name: train.name.clone(),
            operator: format_optional(operator, |o| o.name.clone()),
            type_label: train_type_label(train.r#type).to_owned(),
            art: crate::art::train_art(train.r#type),
            photos: crate::media::for_train(&train.slug).map(|m| m.photos.clone()).unwrap_or_default(),
            videos: crate::media::for_train(&train.slug).map(|m| m.videos.clone()).unwrap_or_default(),
            countries: train
                .served_countries
                .iter()
                .map(|c| CountryLink {
                    name: catalog.country(c.as_str()).map(|x| x.name.clone()).unwrap_or_else(|| c.to_string()),
                    href: country_path(c.as_str()),
                })
                .collect(),
            top_speed: format_optional(train.top_speed_kmh, |k| format_speed(*k)),
            introduced: format_optional(train.introduced_year, |y| y.to_string()),
            features: train.features.clone(),
            service_classes: train.service_classes.clone(),
            comfort: train.comfort.as_ref().map(|c| ComfortView {
                rating: c.rating.get(),
                source: c.source.clone(),
                source_url: c.source_url.clone(),
            }),
            routes,
            booking_url: train.booking_url.clone(),
            operator_homepage: operator.map(|o| o.homepage_url.clone()),
            source_url: train.source_url.clone(),
            last_verified: train.last_verified.format("%Y-%m-%d").to_string(),
            former_project: train.former_project_id.as_ref().map(|id| {
                let name = catalog.project(id).map(|p| p.name.clone()).unwrap_or_else(|| id.clone());
                (name, project_anchor(id))
            }),
        }
    }
}

/// Page entry: looks the Train up by slug in the embedded Catalog.
#[component]
pub fn TrainPage(slug: String) -> Element {
    let catalog = crate::catalog_data::catalog();
    match catalog.train_by_slug(&slug) {
        Some(train) => rsx! { TrainDetail { view: TrainView::build(train, catalog) } },
        None => rsx! {
            h1 { class: "text-2xl font-bold md:text-3xl", "Train not found" }
            p { class: "mt-2", a { href: "/trains", class: "underline", "Browse all trains" } }
        },
    }
}

const H2: &str = "mb-3 text-xl font-semibold";
const SECTION: &str = "mt-8";
const DT: &str = "text-sm text-muted-foreground";
const DD: &str = "font-medium";

#[component]
pub fn TrainDetail(view: TrainView) -> Element {
    let v = view;
    let route_ids: Vec<String> = v.routes.iter().map(|r| r.id.clone()).collect();
    rsx! {
        article { class: "flex flex-col",
            header { class: "flex flex-col gap-2",
                h1 { class: "text-2xl font-bold md:text-3xl", "{v.name}" }
                p { class: "text-muted-foreground", "{v.type_label} train operated by {v.operator}" }
                if v.photos.is_empty() {
                    crate::art::TrainArt { src: v.art, class: "hero-art max-w-lg", eager: true }
                } else {
                    crate::gallery::PhotoGallery { photos: v.photos.clone() }
                }
                p { class: "flex flex-wrap gap-3",
                    match v.operator_homepage.clone() {
                        Some(home) => rsx! {
                            BookingLink {
                                booking_url: v.booking_url.clone(),
                                operator_homepage: home,
                                class: "inline-flex items-center rounded-md bg-primary px-4 py-2 text-sm font-medium text-primary-foreground hover:bg-primary/90 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring",
                            }
                        },
                        None => match v.booking_url.clone() {
                            Some(url) => rsx! { ExternalLink { href: url, class: "underline", "{crate::links::OFFICIAL_BOOKING}" } },
                            None => rsx! { span { "{NOT_AVAILABLE}" } },
                        },
                    }
                }
            }

            p { class: "mt-4 text-sm",
                a { href: crate::pages::support::correction_href(&v.slug), class: "underline", "data-report-correction": "", "Report a correction" }
            }
            section { class: SECTION, "aria-labelledby": "specs-heading",
                h2 { id: "specs-heading", class: H2, "Specifications" }
                dl { class: "grid grid-cols-1 gap-x-6 gap-y-3 sm:grid-cols-2",
                    div { dt { class: DT, "Operator" } dd { class: DD, "{v.operator}" } }
                    div { dt { class: DT, "Train type" } dd { class: DD, "{v.type_label}" } }
                    div {
                        dt { class: DT, "Countries served" }
                        dd { class: DD,
                            if v.countries.is_empty() {
                                "{NOT_AVAILABLE}"
                            }
                            ul { class: "flex flex-wrap gap-x-3",
                                for c in v.countries.iter() {
                                    li { key: "{c.href}", a { href: "{c.href}", class: "underline", "{c.name}" } }
                                }
                            }
                        }
                    }
                    div { dt { class: DT, "Top operating speed" } dd { class: DD, "{v.top_speed}" } }
                    div { dt { class: DT, "Year introduced" } dd { class: DD, "{v.introduced}" } }
                    div {
                        dt { class: DT, "Comfort rating" }
                        dd { class: DD,
                            match v.comfort.clone() {
                                Some(c) => rsx! {
                                    span { "{c.rating} out of 5" }
                                    span { class: "text-muted-foreground font-normal",
                                        " (source: "
                                        match c.source_url {
                                            Some(url) => rsx! { ExternalLink { href: url, class: "underline", "{c.source}" } },
                                            None => rsx! { "{c.source}" },
                                        }
                                        ")"
                                    }
                                },
                                None => rsx! { "{NOT_AVAILABLE}" },
                            }
                        }
                    }
                }
            }

            if !v.videos.is_empty() {
                section { class: SECTION, "aria-labelledby": "videos-heading",
                    h2 { id: "videos-heading", class: H2, "Videos" }
                    crate::gallery::VideoList { videos: v.videos.clone() }
                }
            }
            section { class: SECTION, "aria-labelledby": "features-heading",
                h2 { id: "features-heading", class: H2, "Onboard features" }
                if v.features.is_empty() {
                    p { "{NOT_AVAILABLE}" }
                } else {
                    ul { class: "list-disc pl-6",
                        for f in v.features.iter() {
                            li { key: "{f}", "{f}" }
                        }
                    }
                }
            }

            section { class: SECTION, "aria-labelledby": "classes-heading",
                h2 { id: "classes-heading", class: H2, "Service classes" }
                if v.service_classes.is_empty() {
                    p { "{NOT_AVAILABLE}" }
                }
                ul { class: "grid grid-cols-1 gap-4 md:grid-cols-2",
                    for sc in v.service_classes.iter() {
                        li { key: "{sc.id}", class: "rounded-lg border border-border bg-card p-4",
                            h3 { class: "text-lg font-semibold", "{sc.name}" }
                            p { class: "mt-1 text-sm", "{sc.description}" }
                            if sc.amenities.is_empty() {
                                p { class: "mt-2 text-sm text-muted-foreground", "Amenities: {NOT_AVAILABLE}" }
                            } else {
                                ul { class: "mt-2 list-disc pl-6 text-sm", "aria-label": "{sc.name} amenities",
                                    for a in sc.amenities.iter() {
                                        li { key: "{a}", "{a}" }
                                    }
                                }
                            }
                        }
                    }
                }
            }

            section { class: SECTION, "aria-labelledby": "routes-heading",
                h2 { id: "routes-heading", class: H2, "Routes" }
                if v.routes.is_empty() {
                    p { "{NOT_AVAILABLE}" }
                }
                // RouteMap island; the station lists below are the accessible
                // text alternative (Req 7.6).
                RouteMapMount { route_ids: route_ids.clone(), station_lists: false }
                ul { class: "flex flex-col gap-4",
                    for r in v.routes.iter() {
                        li { key: "{r.id}", id: "route-{r.id}", class: "rounded-lg border border-border bg-card p-4",
                            h3 { class: "text-lg font-semibold", "{r.origin} – {r.destination}" }
                            dl { class: "mt-1 flex flex-wrap gap-x-6 text-sm",
                                div { class: "flex gap-1", dt { class: "text-muted-foreground", "Origin:" } dd { "{r.origin}" } }
                                div { class: "flex gap-1", dt { class: "text-muted-foreground", "Destination:" } dd { "{r.destination}" } }
                                div { class: "flex gap-1", dt { class: "text-muted-foreground", "Typical journey:" } dd { "{r.duration}" } }
                            }
                            h4 { class: "mt-3 text-sm font-semibold", "Stations" }
                            RouteStationList { origin: r.origin.clone(), destination: r.destination.clone(), stations: r.stations.clone() }
                        }
                    }
                }
            }

            section { class: SECTION, "aria-labelledby": "prices-heading",
                h2 { id: "prices-heading", class: H2, "Prices and availability" }
                if v.routes.is_empty() || v.service_classes.is_empty() {
                    p { "{atlas_core::format::PRICE_NOT_AVAILABLE}" }
                } else {
                    // Focusable so keyboard users can scroll the table on
                    // narrow screens (WCAG 2.1.1, axe scrollable-region-focusable).
                    div {
                        class: "overflow-x-auto rounded-md focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring",
                        tabindex: "0",
                        role: "region",
                        "aria-labelledby": "prices-heading",
                        table { class: "w-full border-collapse text-left text-sm",
                            caption { class: "sr-only", "Indicative prices by route and service class for {v.name}" }
                            thead {
                                tr {
                                    th { scope: "col", class: "border-b border-border p-2", "Route" }
                                    for sc in v.service_classes.iter() {
                                        th { key: "{sc.id}", scope: "col", class: "border-b border-border p-2", "{sc.name}" }
                                    }
                                }
                            }
                            tbody {
                                for r in v.routes.iter() {
                                    tr { key: "{r.id}",
                                        th { scope: "row", class: "border-b border-border p-2 align-top font-medium", "{r.origin} – {r.destination}" }
                                        for sc in v.service_classes.iter() {
                                            td { key: "{sc.id}", class: "border-b border-border p-2 align-top",
                                                PriceCellIsland { route_id: r.id.clone(), service_class_id: sc.id.clone() }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }

            section { class: SECTION, "aria-labelledby": "sources-heading",
                h2 { id: "sources-heading", class: H2, "Sources" }
                p { class: "text-sm",
                    ExternalLink { href: v.source_url.clone(), class: "underline", "Source" }
                    ", last verified "
                    time { datetime: "{v.last_verified}", "{v.last_verified}" }
                }
                if let Some((name, href)) = v.former_project.clone() {
                    p { class: "mt-2 text-sm",
                        "Formerly in development: "
                        a { href: "{href}", class: "underline", "{name}" }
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
    use atlas_core::format::OPERATOR_WEBSITE;
    use atlas_core::schema::{Comfort, ComfortRating};

    fn render(view: TrainView) -> String {
        dioxus::ssr::render_element(rsx! { TrainDetail { view } })
    }

    fn sample() -> Train {
        catalog().train_by_slug("n700s").expect("n700s in catalog").clone()
    }

    #[test]
    fn report_correction_links_to_prefilled_support_form() {
        let html = render(TrainView::build(&sample(), catalog()));
        assert!(html.contains("href=\"/support?topic=data-correction&train=n700s\""), "{html}");
        assert!(html.contains("Report a correction"));
    }
    #[test]
    fn formats_durations() {
        assert_eq!(format_duration(45), "45 min");
        assert_eq!(format_duration(180), "3 h");
        assert_eq!(format_duration(135), "2 h 15 min");
    }

    #[test]
    fn renders_key_fields_and_mph() {
        let train = sample();
        let html = render(TrainView::build(&train, catalog()));
        let op = catalog().operator(&train.operator_id).unwrap();
        assert!(html.contains("<h1"), "{html}");
        assert!(html.contains(&train.name));
        assert!(html.contains(&op.name));
        assert!(html.contains(train_type_label(train.r#type)));
        let kmh = train.top_speed_kmh.unwrap();
        assert!(html.contains(&format!("{kmh} km/h ({} mph)", kmh_to_mph(kmh))), "{html}");
        assert!(html.contains(&train.introduced_year.unwrap().to_string()));
        for c in &train.served_countries {
            assert!(html.contains(&format!("href=\"{}\"", country_path(c.as_str()))), "{html}");
        }
        for sc in &train.service_classes {
            assert!(html.contains(&sc.name) && html.contains(&sc.description));
        }
        for f in &train.features {
            assert!(html.contains(f.as_str()), "{f}");
        }
        assert!(html.contains("<ol"), "station list");
        assert!(html.contains("data-island=\"route-map\""), "route map island");
        assert!(html.contains("scope=\"col\"") && html.contains("scope=\"row\""));
    }

    #[test]
    fn one_price_cell_per_route_and_class() {
        let train = sample();
        let html = render(TrainView::build(&train, catalog()));
        let expected = train.route_ids.len() * train.service_classes.len();
        assert_eq!(html.matches("data-island=\"price-cell\"").count(), expected, "{html}");
        for r in &train.route_ids {
            for sc in &train.service_classes {
                assert!(html.contains(&format!("data-route=\"{r}\" data-class=\"{}\"", sc.id)), "{r}/{}", sc.id);
            }
        }
    }

    #[test]
    fn missing_attributes_show_not_available_and_comfort_text() {
        let mut train = sample();
        train.top_speed_kmh = None;
        train.introduced_year = None;
        train.features.clear();
        let html = render(TrainView::build(&train, catalog()));
        assert!(html.matches(NOT_AVAILABLE).count() >= 4, "{html}"); // speed, year, features, comfort
        assert!(!html.contains("km/h"));

        train.comfort = Some(Comfort { rating: ComfortRating::new(4).unwrap(), source: "Rail Review".into(), source_url: None });
        let html = render(TrainView::build(&train, catalog()));
        assert!(html.contains("4 out of 5") && html.contains("Rail Review"), "{html}");
    }

    #[test]
    fn booking_link_falls_back_and_former_project_links() {
        let mut train = sample();
        let op = catalog().operator(&train.operator_id).unwrap().clone();
        let html = render(TrainView::build(&train, catalog()));
        assert!(html.contains(crate::links::OFFICIAL_BOOKING));

        train.booking_url = None;
        if let Some(p) = catalog().development_projects().first() {
            train.former_project_id = Some(p.id.clone());
        }
        let html = render(TrainView::build(&train, catalog()));
        assert!(html.contains(OPERATOR_WEBSITE), "{html}");
        assert!(html.contains(&format!("href=\"{}\"", op.homepage_url.as_str())), "{html}");
        assert!(html.contains("rel=\"noopener noreferrer\""));
        if let Some(id) = &train.former_project_id {
            assert!(html.contains(&format!("href=\"/in-development#{id}\"")), "{html}");
        }
    }

    #[test]
    fn every_catalog_train_page_renders() {
        for t in catalog().trains() {
            let html = dioxus::ssr::render_element(rsx! { TrainPage { slug: t.slug.clone() } });
            assert!(html.contains(&t.name), "{}", t.slug);
            assert!(!html.contains("style="), "{}", t.slug);
        }
    }
}
