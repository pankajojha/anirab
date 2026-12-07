//! Not-found page, written to `dist/404.html` (Req 13.11).
//!
//! CloudFront serves this file with status 404 for any missing path, so the
//! page can appear at any depth (`/train/unknown/x`). Every link and asset URL
//! is root-absolute so it resolves the same everywhere. No islands: the page
//! never loads the WASM client.
use dioxus::prelude::*;

/// Helpful destinations, all root-absolute.
pub const NOT_FOUND_LINKS: [(&str, &str); 5] = [
    ("/", "Home page"),
    ("/#countries", "Country index"),
    ("/trains", "All trains"),
    ("/in-development", "Trains in development"),
    ("/deals", "Train deals"),
];

#[component]
pub fn NotFoundPage() -> Element {
    rsx! {
        h1 { class: "text-2xl font-bold md:text-3xl", "Page not found" }
        p { class: "mt-2 max-w-prose",
            "The page you asked for does not exist. It may have moved, or the link may be mistyped. "
            "Try one of these pages instead."
        }
        nav { "aria-label": "Helpful links", class: "mt-4",
            ul { class: "flex flex-col gap-2",
                for (href, label) in NOT_FOUND_LINKS {
                    li { key: "{href}",
                        a { href, class: "underline underline-offset-2", "{label}" }
                    }
                }
            }
        }
    }
}

#[cfg(all(test, feature = "ssr"))]
mod tests {
    use super::*;
    use crate::render::render_document;
    use crate::routes::SiteRoute;

    fn attr_values<'a>(html: &'a str, attr: &str) -> Vec<&'a str> {
        let needle = format!("{attr}=\"");
        html.match_indices(&needle)
            .map(|(i, _)| {
                let rest = &html[i + needle.len()..];
                &rest[..rest.find('"').unwrap()]
            })
            .collect()
    }

    #[test]
    fn renders_heading_links_and_noindex_to_404_html() {
        let route = SiteRoute::NotFound;
        assert_eq!(route.output_file(), "404.html");
        let html = render_document(&route);
        assert!(html.contains(">Page not found</h1>"));
        assert!(html.contains("<meta name=\"robots\" content=\"noindex\">"));
        for (href, label) in NOT_FOUND_LINKS {
            assert!(html.contains(&format!("href=\"{href}\"")), "link {href}");
            assert!(html.contains(label), "label {label}");
        }
        assert!(!html.contains("data-island"), "no islands on the 404 page");
    }

    #[test]
    fn every_url_is_root_absolute_or_fragment() {
        let html = render_document(&SiteRoute::NotFound);
        for url in attr_values(&html, "href").into_iter().chain(attr_values(&html, "src")) {
            let ok = url.starts_with('/') && !url.starts_with("//") || url.starts_with('#') || url.starts_with("https://");
            assert!(ok, "relative URL on 404 page: {url}");
        }
    }

    #[test]
    fn country_index_link_matches_home_anchor() {
        let expected = format!("/#{}", crate::pages::home::COUNTRIES_ID);
        assert_eq!(NOT_FOUND_LINKS[1].0, expected);
    }

    #[test]
    fn other_pages_are_indexable() {
        let html = render_document(&SiteRoute::Home);
        assert!(!html.contains("name=\"robots\""));
    }
}
