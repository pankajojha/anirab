//! Base layout: skip link, header with logo, responsive navigation and theme
//! switcher, main landmark, footer (Req 12.1, 12.2, 12.3).
//!
//! Below 1200 px (`lg`) the navigation collapses into a "Menu" button built on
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
    /// Worker-rendered India timetable pages (`/in/...`); used by the shell template.
    India,
    InDevelopment,
    Deals,
    Docs,
    None,
}

impl Section {
    pub fn of(route: &SiteRoute) -> Self {
        match route {
            SiteRoute::Home | SiteRoute::Country { .. } => Section::Home,
            SiteRoute::Trains | SiteRoute::Train { .. } => Section::Trains,
            SiteRoute::InDevelopment => Section::InDevelopment,
            SiteRoute::Deals => Section::Deals,
            SiteRoute::Docs => Section::Docs,
            SiteRoute::Credits
            | SiteRoute::Support
            | SiteRoute::SupportSent
            | SiteRoute::SupportError
            | SiteRoute::NotFound => Section::None,
        }
    }
}

/// Site name shown in the logo, titles, and footer.
pub const SITE_NAME: &str = "i love train";

const NAV: [(&str, &str, Section); 6] = [
    ("/", "Countries", Section::Home),
    ("/trains", "Trains", Section::Trains),
    ("/in", "India timetable", Section::India),
    ("/in-development", "In development", Section::InDevelopment),
    ("/deals", "Deals", Section::Deals),
    ("/docs", "MCP", Section::Docs),
];

/// Themes offered by the switcher: (value, label). Purple is the default.
/// Keep in sync with `html[data-theme]` in tailwind.css and assets/theme.js.
pub const THEMES: [(&str, &str); 5] =
    [("purple", "Purple"), ("midnight", "Midnight"), ("light", "Light"), ("teal", "Teal"), ("sunset", "Sunset")];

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
                        class: "hdr-link hdr-focus",
                        "aria-current": if section == current { "page" } else { "false" },
                        "{label}"
                    }
                }
            }
        }
    }
}

/// The "i love train" mark: a heart with a small train in it. Decorative; the
/// link around it carries the accessible name.
#[component]
pub fn LogoMark() -> Element {
    rsx! {
        svg {
            class: "logo-mark",
            view_box: "0 0 32 32",
            width: "32",
            height: "32",
            "aria-hidden": "true",
            "focusable": "false",
            path {
                class: "logo-heart",
                d: "M16 29C3.5 20 1.5 11.5 7.5 7 11.5 4.2 15 6.2 16 9.2 17 6.2 20.5 4.2 24.5 7 30.5 11.5 28.5 20 16 29Z",
            }
            rect { class: "logo-train", x: "10.5", y: "10.5", width: "11", height: "10", rx: "2.4" }
            rect { class: "logo-train-detail", x: "12", y: "12", width: "8", height: "4", rx: "1" }
            circle { class: "logo-train-detail", cx: "13", cy: "18.4", r: "0.9" }
            circle { class: "logo-train-detail", cx: "19", cy: "18.4", r: "0.9" }
            path { class: "logo-train", d: "M12 22.2l-1.4 1.8M20 22.2l1.4 1.8", stroke: "#ffffff", "stroke-width": "1.2", "stroke-linecap": "round" }
        }
    }
}

/// Radio group that picks the theme. Hidden without JavaScript (`js-only`);
/// /assets/theme.js applies and stores the choice. `group` keeps radio names
/// and ids unique because the group is rendered twice (header and menu).
#[component]
fn ThemeSwitcher(group: &'static str, labelled: bool) -> Element {
    let legend_class = if labelled { "mb-1" } else { "sr-only" };
    let opt_class = if labelled { "theme-opt theme-opt-labelled" } else { "theme-opt" };
    let text_class = if labelled { "" } else { "sr-only" };
    rsx! {
        fieldset { class: "theme-switcher js-only",
            legend { class: legend_class, "Theme" }
            div { class: "theme-options",
                for (value, label) in THEMES {
                    label { key: "{value}", class: opt_class,
                        input {
                            r#type: "radio",
                            name: "theme-{group}",
                            value,
                            "data-theme-option": "",
                            checked: value == "purple",
                        }
                        span { class: "theme-swatch theme-swatch-{value}", "aria-hidden": "true", "\u{2713}" }
                        span { class: text_class, "{label}" }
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
            header { class: "border-b border-header-border bg-header text-header-foreground",
                div { class: "site-container flex items-center justify-between gap-3 py-2",
                    a {
                        href: "/",
                        class: "brand-link hdr-focus",
                        "aria-label": "{SITE_NAME}, home",
                        LogoMark {}
                        span { "aria-hidden": "true", "{SITE_NAME}" }
                    }
                    div { class: "hidden items-center gap-4 lg:flex",
                        nav { "aria-label": "Main",
                            NavLinks { current, mobile: false }
                        }
                        ThemeSwitcher { group: "bar", labelled: false }
                    }
                    details { class: "relative lg:hidden", "data-nav-menu": "",
                        summary { class: "hdr-menu-btn hdr-focus",
                            span { "aria-hidden": "true", "\u{2630}" }
                            "Menu"
                        }
                        div { class: "hdr-panel",
                            nav { "aria-label": "Main",
                                NavLinks { current, mobile: true }
                            }
                            div { class: "border-t border-header-border px-1 pt-3 pb-1",
                                ThemeSwitcher { group: "menu", labelled: true }
                            }
                        }
                    }
                }
            }
            main { id: "main", tabindex: "-1", class: "site-container flex-1 py-6 focus:outline-none",
                {children}
            }
            footer { class: "border-t border-header-border bg-header text-header-foreground",
                div { class: "site-container flex flex-col gap-2 py-6 text-sm md:flex-row md:justify-between",
                    p { "{SITE_NAME}: prices are indicative. The final fare is set on the operator's website." }
                    p {
                        "Map data: Natural Earth via world-atlas. Flags: flag-icons. "
                        a { href: "/support", class: "underline", "Support" }
                        " \u{b7} "
                        a { href: "/credits", class: "underline", "Photo and video credits" }
                    }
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
