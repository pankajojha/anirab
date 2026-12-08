//! Home page `/`: World_Map island, country index grid, and the Deals strip
//! slot (Req 1.1, 1.2, 1.3, 6.1).
use atlas_core::catalog::{build_country_index, CountryIndexEntry};
use dioxus::prelude::*;

use crate::catalog_data::catalog;
use crate::components::Card;
use crate::layout::ResponsiveGrid;
use crate::map::WorldMapMount;
use crate::pages::lookup::TrainNumberLookup;
use crate::routes::country_path;

/// `id` of the country index grid; the World_Map no-JS fallback links here.
pub const COUNTRIES_ID: &str = "countries";

/// Self-hosted flag SVG for an alpha-2 code (vendored from flag-icons with
/// lowercase file names, `assets/flags/{code}.svg`).
pub fn flag_src(code: &str) -> String {
    format!("/assets/flags/{}.svg", code.to_ascii_lowercase())
}

/// "1 train" / "3 trains".
pub fn trains_label(n: usize) -> String {
    if n == 1 { "1 train".to_owned() } else { format!("{n} trains") }
}

/// "1 project in development" / "2 projects in development".
pub fn projects_label(n: usize) -> String {
    if n == 1 {
        "1 project in development".to_owned()
    } else {
        format!("{n} projects in development")
    }
}

#[component]
pub fn HomePage() -> Element {
    let index = build_country_index(catalog());
    rsx! {
        section { class: "tt-hero mb-6",
            div { class: "grid items-center gap-4 md:grid-cols-[3fr_2fr]",
                div {
                    h1 { class: "mb-2 text-2xl font-bold md:text-4xl", "Passenger trains of the world" }
                    p { class: "max-w-prose text-base md:text-lg",
                        "Bullet trains, mountain railways, steam heritage lines and Indian expresses, country by country, with speeds, classes and indicative fares."
                    }
                }
                // Decorative banner: the heading above carries the meaning.
                crate::art::TrainArt { src: crate::art::BULLET, class: "hero-art", eager: true }
            }
        }
        section { "aria-labelledby": "world-map-heading", class: "home-split mb-8",
            div { class: "flex flex-col gap-4",
                h2 { id: "world-map-heading", class: "text-xl font-semibold", "World map" }
                p { class: "text-muted-foreground",
                    "Select a highlighted country to see its trains, or drag and zoom the map. Everything is also listed under Countries below."
                }
                div { class: "tt-card",
                    h3 { class: "mb-2 text-lg font-semibold", "Find an Indian train by number" }
                    TrainNumberLookup {}
                    p { class: "tt-muted mt-2 text-sm",
                        "Or browse the "
                        a { href: "/in", class: "tt-link", "India timetable" }
                        "."
                    }
                }
            }
            WorldMapMount {}
        }
        // Deals strip slot: filled by task 8.11 (featured Deals, Req 10.5).
        {deals_strip()}
        section { id: COUNTRIES_ID, "aria-labelledby": "countries-heading", class: "scroll-mt-4",
            h2 { id: "countries-heading", class: "mb-3 text-xl font-semibold", "Countries" }
            ResponsiveGrid {
                for entry in index {
                    CountryIndexCard { key: "{entry.code.as_str()}", entry: entry.clone() }
                }
            }
        }
    }
}

/// Featured Deals strip (top deals, link to `/deals`).
fn deals_strip() -> Element {
    rsx! { crate::pages::deals::DealsStrip {} }
}

#[component]
fn CountryIndexCard(entry: CountryIndexEntry) -> Element {
    let code = entry.code.as_str().to_owned();
    let trains = trains_label(entry.train_count);
    let projects = projects_label(entry.project_count);
    rsx! {
        Card { class: "transition-colors hover:bg-muted",
            a {
                href: country_path(&code),
                class: "flex items-center gap-4 px-6 focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-ring",
                // Decorative: the country name is the adjacent link text.
                img {
                    src: flag_src(&code),
                    alt: "",
                    width: "48",
                    height: "36",
                    class: "h-9 w-12 shrink-0 rounded-sm border border-border",
                }
                span { class: "flex flex-col",
                    span { class: "text-lg font-semibold leading-tight", "{entry.name}" }
                    span { class: "text-sm text-muted-foreground",
                        span { "{trains}" }
                        span { class: "sr-only", ", " }
                        span { aria_hidden: "true", " · " }
                        span { "{projects}" }
                    }
                }
            }
        }
    }
}

#[cfg(all(test, feature = "ssr"))]
mod tests {
    use super::*;

    fn render_home() -> String {
        dioxus::ssr::render_element(rsx! { HomePage {} })
    }

    #[test]
    fn labels_are_singular_and_plural() {
        assert_eq!(trains_label(0), "0 trains");
        assert_eq!(trains_label(1), "1 train");
        assert_eq!(trains_label(2), "2 trains");
        assert_eq!(projects_label(1), "1 project in development");
        assert_eq!(projects_label(3), "3 projects in development");
        assert_eq!(flag_src("FR"), "/assets/flags/fr.svg");
    }

    #[test]
    fn home_has_map_mount_and_country_list_anchor() {
        let html = render_home();
        assert!(html.contains("data-island=\"world-map\""), "map mount");
        assert!(html.contains("href=\"#countries\""), "map fallback link");
        assert!(html.contains("id=\"countries\""), "country index id");
        assert!(html.contains("<h1"), "h1");
        assert!(!html.contains("style="), "no inline styles");
    }

    #[test]
    fn home_lists_every_indexed_country_with_counts_and_link() {
        let html = render_home();
        let index = build_country_index(catalog());
        assert!(!index.is_empty());
        assert_eq!(html.matches("/assets/flags/").count(), index.len());
        for e in &index {
            let code = e.code.as_str();
            let href = format!("href=\"/country/{}\"", code.to_ascii_lowercase());
            let start = html.find(&href).unwrap_or_else(|| panic!("{code}: link"));
            let card = &html[start..];
            let card = &card[..card.find("</a>").unwrap()];
            assert!(card.contains(&e.name), "{code}: name");
            assert!(card.contains(&flag_src(code)), "{code}: flag");
            assert!(card.contains(&trains_label(e.train_count)), "{code}: trains");
            assert!(card.contains(&projects_label(e.project_count)), "{code}: projects");
            let path = format!("{}/assets/flags/{}.svg", env!("CARGO_MANIFEST_DIR"), code.to_ascii_lowercase());
            assert!(std::path::Path::new(&path).exists(), "{code}: vendored flag missing");
        }
    }
}
