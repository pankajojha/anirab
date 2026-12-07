//! Base layout: skip link, header with responsive navigation, main landmark,
//! footer (Req 12.1, 12.2, 12.3).
//!
//! Below 768 px (`md`) the navigation collapses into a "Menu" button built on
//! `<details>/<summary>`, which is keyboard operable, announces its expanded
//! state, and works in the pre-rendered HTML without any script (CSP has no
//! `'unsafe-inline'`).

use dioxus::prelude::*;

use crate::routes::SiteRoute;

/// Which top-level section a route belongs to, for `aria-current`.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Section {
    Home,
    Trains,
    InDevelopment,
    Deals,
    None,
}

impl Section {
    pub fn of(route: &SiteRoute) -> Self {
        match route {
            SiteRoute::Home | SiteRoute::Country { .. } => Section::Home,
            SiteRoute::Trains | SiteRoute::Train { .. } => Section::Trains,
            SiteRoute::InDevelopment => Section::InDevelopment,
            SiteRoute::Deals => Section::Deals,
            SiteRoute::NotFound => Section::None,
        }
    }
}

const NAV: [(&str, &str, Section); 4] = [
    ("/", "Countries", Section::Home),
    ("/trains", "Trains", Section::Trains),
    ("/in-development", "In development", Section::InDevelopment),
    ("/deals", "Deals", Section::Deals),
];

#[component]
fn NavLinks(current: Section, mobile: bool) -> Element {
    let list_class = if mobile {
        "flex flex-col gap-1 py-2"
    } else {
        "flex items-center gap-1"
    };
    rsx! {
        ul { class: list_class,
            for (href, label, section) in NAV {
                li { key: "{href}",
                    a {
                        href,
                        class: "block rounded-md px-3 py-2 text-sm font-medium text-foreground hover:bg-accent focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring aria-[current=page]:bg-secondary",
                        "aria-current": if section == current { "page" } else { "false" },
                        "{label}"
                    }
                }
            }
        }
    }
}

#[component]
pub fn Layout(current: Section, children: Element) -> Element {
    rsx! {
        div { class: "flex min-h-screen flex-col bg-background text-foreground",
            a {
                href: "#main",
                class: "sr-only focus:not-sr-only focus:fixed focus:left-2 focus:top-2 focus:z-50 focus:rounded-md focus:bg-primary focus:px-4 focus:py-2 focus:text-primary-foreground",
                "Skip to main content"
            }
            header { class: "border-b border-border bg-card",
                div { class: "site-container flex items-center justify-between gap-4 py-3",
                    a {
                        href: "/",
                        class: "text-lg font-bold tracking-tight focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring rounded-md",
                        "World Train Atlas"
                    }
                    nav { "aria-label": "Main", class: "hidden md:block",
                        NavLinks { current, mobile: false }
                    }
                    details { class: "relative md:hidden", "data-nav-menu": "",
                        summary {
                            class: "flex h-9 cursor-pointer list-none items-center gap-2 rounded-md border border-input px-3 text-sm font-medium hover:bg-accent focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring",
                            span { "aria-hidden": "true", "☰" }
                            "Menu"
                        }
                        nav {
                            "aria-label": "Main",
                            class: "absolute right-0 z-40 mt-2 w-56 rounded-md border border-border bg-card px-2 shadow-lg",
                            NavLinks { current, mobile: true }
                        }
                    }
                }
            }
            main { id: "main", tabindex: "-1", class: "site-container flex-1 py-6 focus:outline-none",
                {children}
            }
            footer { class: "border-t border-border bg-card",
                div { class: "site-container flex flex-col gap-2 py-6 text-sm text-muted-foreground md:flex-row md:justify-between",
                    p { "Prices are indicative. The final fare is set on the operator's website." }
                    p { "Map data: Natural Earth via world-atlas. Flags: flag-icons." }
                }
            }
        }
    }
}

/// Responsive card grid: 1 column below 768 px, 2 from 768 px, 3 from 1200 px.
#[component]
pub fn ResponsiveGrid(#[props(into, optional)] class: Option<String>, children: Element) -> Element {
    let class = crate::components::cn(&[
        "grid grid-cols-1 gap-4 md:grid-cols-2 lg:grid-cols-3",
        class.as_deref().unwrap_or(""),
    ]);
    rsx! { div { class, {children} } }
}
