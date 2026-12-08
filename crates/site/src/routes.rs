//! Static routes of the site and where each one is written in `dist/`.
//!
//! Every route maps to one pre-rendered HTML file. Directory-style URLs
//! (`/trains`) are written as `trains/index.html`; the CloudFront Function
//! rewrites extension-less paths to `index.html`.

use atlas_core::catalog::{build_country_index, Catalog};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SiteRoute {
    Home,
    Trains,
    /// ISO 3166-1 alpha-2 code, as stored in the catalog (upper case).
    Country { code: String },
    Train { slug: String },
    InDevelopment,
    Deals,
    /// Photo and video attributions.
    Credits,
    /// Contact form and its two static result pages.
    Support,
    SupportSent,
    SupportError,
    /// How to connect an AI assistant to the MCP server.
    Docs,
    NotFound,
}

impl SiteRoute {
    /// Public URL path. Country codes are lower-cased (`/country/jp`).
    pub fn path(&self) -> String {
        match self {
            SiteRoute::Home => "/".into(),
            SiteRoute::Trains => "/trains".into(),
            SiteRoute::Country { code } => country_path(code),
            SiteRoute::Train { slug } => train_path(slug),
            SiteRoute::InDevelopment => "/in-development".into(),
            SiteRoute::Deals => "/deals".into(),
            SiteRoute::Credits => "/credits".into(),
            SiteRoute::Support => "/support".into(),
            SiteRoute::SupportSent => "/support/sent".into(),
            SiteRoute::SupportError => "/support/error".into(),
            SiteRoute::Docs => "/docs".into(),
            SiteRoute::NotFound => "/404.html".into(),
        }
    }

    /// Output file relative to `dist/`.
    pub fn output_file(&self) -> String {
        match self {
            SiteRoute::Home => "index.html".into(),
            SiteRoute::NotFound => "404.html".into(),
            other => format!("{}/index.html", other.path().trim_start_matches('/')),
        }
    }

    /// Document title.
    pub fn title(&self, catalog: &Catalog) -> String {
        let page = match self {
            SiteRoute::Home => return "i love train".into(),
            SiteRoute::Trains => "All trains".to_owned(),
            SiteRoute::Country { code } => {
                let name = catalog.country(code).map(|c| c.name.clone()).unwrap_or_else(|| code.clone());
                format!("Trains in {name}")
            }
            SiteRoute::Train { slug } => {
                catalog.train_by_slug(slug).map(|t| t.name.clone()).unwrap_or_else(|| slug.clone())
            }
            SiteRoute::InDevelopment => "Trains in development".to_owned(),
            SiteRoute::Deals => "Train deals".to_owned(),
            SiteRoute::Credits => "Photo and video credits".to_owned(),
            SiteRoute::Support => "Support".to_owned(),
            SiteRoute::SupportSent => "Message sent".to_owned(),
            SiteRoute::SupportError => "Message not sent".to_owned(),
            SiteRoute::Docs => "Connect to your AI assistant (MCP)".to_owned(),
            SiteRoute::NotFound => "Page not found".to_owned(),
        };
        format!("{page} \u{b7} i love train")
    }
}

pub fn country_path(code: &str) -> String {
    format!("/country/{}", code.to_ascii_lowercase())
}

pub fn train_path(slug: &str) -> String {
    format!("/train/{slug}")
}

/// Every route to pre-render: fixed pages, one page per country in the
/// country index (Req 1.1, 1.6), and one page per Train (Req 2.1).
pub fn all_routes(catalog: &Catalog) -> Vec<SiteRoute> {
    let mut routes = vec![
        SiteRoute::Home,
        SiteRoute::Trains,
        SiteRoute::InDevelopment,
        SiteRoute::Deals,
        SiteRoute::Credits,
        SiteRoute::Support,
        SiteRoute::SupportSent,
        SiteRoute::SupportError,
        SiteRoute::Docs,
        SiteRoute::NotFound,
    ];
    routes.extend(
        build_country_index(catalog)
            .into_iter()
            .map(|c| SiteRoute::Country { code: c.code.as_str().to_owned() }),
    );
    routes.extend(catalog.trains().iter().map(|t| SiteRoute::Train { slug: t.slug.clone() }));
    routes
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn output_files_match_urls() {
        assert_eq!(SiteRoute::Home.output_file(), "index.html");
        assert_eq!(SiteRoute::NotFound.output_file(), "404.html");
        assert_eq!(SiteRoute::Trains.output_file(), "trains/index.html");
        assert_eq!(SiteRoute::Country { code: "JP".into() }.path(), "/country/jp");
        assert_eq!(SiteRoute::Country { code: "JP".into() }.output_file(), "country/jp/index.html");
        assert_eq!(SiteRoute::Train { slug: "eurostar".into() }.output_file(), "train/eurostar/index.html");
        assert_eq!(SiteRoute::InDevelopment.output_file(), "in-development/index.html");
        assert_eq!(SiteRoute::Deals.output_file(), "deals/index.html");
        assert_eq!(SiteRoute::Credits.output_file(), "credits/index.html");
        assert_eq!(SiteRoute::Support.output_file(), "support/index.html");
        assert_eq!(SiteRoute::SupportSent.output_file(), "support/sent/index.html");
        assert_eq!(SiteRoute::SupportError.path(), "/support/error");
        assert_eq!(SiteRoute::Docs.output_file(), "docs/index.html");
    }

    #[test]
    fn all_routes_cover_every_country_and_train_once() {
        let catalog = crate::catalog_data::catalog();
        let routes = all_routes(catalog);
        let files: std::collections::BTreeSet<_> = routes.iter().map(SiteRoute::output_file).collect();
        assert_eq!(files.len(), routes.len(), "output files are unique");
        let countries = build_country_index(catalog).len();
        assert_eq!(routes.len(), 10 + countries + catalog.trains().len());
    }
}
