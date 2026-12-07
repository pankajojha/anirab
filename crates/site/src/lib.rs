//! World Train Atlas static website.
//!
//! The same component tree is used twice:
//! - the `prerender` binary (feature `ssr`) renders every [`routes::SiteRoute`]
//!   to `dist/**/index.html` with Dioxus SSR;
//! - the `site` binary, compiled to WASM by `dx build --platform web`,
//!   mounts interactive [`islands`] into that HTML.

#[path = "../components/mod.rs"]
pub mod components;

pub mod catalog_data;
pub mod islands;
pub mod layout;
pub mod links;
pub mod litert;
pub mod map;
pub mod pages;
pub mod prices;
pub mod routes;

#[cfg(feature = "ssr")]
pub mod render;
