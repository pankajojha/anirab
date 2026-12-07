//! Page components, one per [`SiteRoute`]. These are stubs filled in by
//! tasks 8.5 (home), 8.6 (country), 8.8 (train), 8.9 (in development),
//! 8.10 (trains explorer), 8.11 (deals), and 8.12 (404).

use dioxus::prelude::*;

use crate::catalog_data::catalog;
use crate::components::{Card, CardContent, CardHeader, CardTitle};
use crate::layout::{Layout, ResponsiveGrid, Section};
use crate::routes::{country_path, SiteRoute};

/// Root component rendered for every static route.
#[component]
pub fn Page(route: SiteRoute) -> Element {
    let section = Section::of(&route);
    let body = match route {
        SiteRoute::Home => rsx! { HomePage {} },
        SiteRoute::Trains => rsx! { TrainsPage {} },
        SiteRoute::Country { code } => rsx! { CountryPage { code } },
        SiteRoute::Train { slug } => rsx! { TrainPage { slug } },
        SiteRoute::InDevelopment => rsx! { InDevelopmentPage {} },
        SiteRoute::Deals => rsx! { DealsPage {} },
        SiteRoute::NotFound => rsx! { NotFoundPage {} },
    };
    rsx! {
        Layout { current: section, {body} }
    }
}

#[component]
fn HomePage() -> Element {
    let index = atlas_core::catalog::build_country_index(catalog());
    rsx! {
        h1 { class: "mb-4 text-2xl font-bold md:text-3xl", "Passenger trains of the world" }
        h2 { class: "mb-3 text-xl font-semibold", "Countries" }
        ResponsiveGrid {
            for entry in index {
                Card { key: "{entry.code.as_str()}",
                    CardHeader {
                        CardTitle {
                            a { href: country_path(entry.code.as_str()), class: "hover:underline", "{entry.name}" }
                        }
                    }
                    CardContent { class: "text-sm text-muted-foreground",
                        "{entry.train_count} trains, {entry.project_count} in development"
                    }
                }
            }
        }
    }
}

#[component]
fn TrainsPage() -> Element {
    rsx! { h1 { class: "text-2xl font-bold md:text-3xl", "All trains" } }
}

#[component]
fn CountryPage(code: String) -> Element {
    let name = catalog().country(&code).map(|c| c.name.clone()).unwrap_or_else(|| code.clone());
    rsx! { h1 { class: "text-2xl font-bold md:text-3xl", "Trains in {name}" } }
}

#[component]
fn TrainPage(slug: String) -> Element {
    let name = catalog().train_by_slug(&slug).map(|t| t.name.clone()).unwrap_or_else(|| slug.clone());
    rsx! { h1 { class: "text-2xl font-bold md:text-3xl", "{name}" } }
}

#[component]
fn InDevelopmentPage() -> Element {
    rsx! { h1 { class: "text-2xl font-bold md:text-3xl", "Trains in development" } }
}

#[component]
fn DealsPage() -> Element {
    rsx! { h1 { class: "text-2xl font-bold md:text-3xl", "Train deals" } }
}

#[component]
fn NotFoundPage() -> Element {
    rsx! {
        h1 { class: "text-2xl font-bold md:text-3xl", "Page not found" }
        p { class: "mt-2",
            a { href: "/", class: "underline", "Go to the home page" }
        }
    }
}
