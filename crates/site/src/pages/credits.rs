//! `/credits`: attribution for every photo and video on the site.
use dioxus::prelude::*;

use crate::gallery::{PhotoCredit, VideoCredit};
use crate::media::{asset_url, TrainMedia};
use crate::routes::train_path;

/// (train name, slug, media) for every Train that has photos or videos, in catalog order.
pub fn credited() -> Vec<(String, String, &'static TrainMedia)> {
    crate::catalog_data::catalog()
        .trains()
        .iter()
        .filter_map(|t| {
            crate::media::for_train(&t.slug)
                .filter(|m| !m.photos.is_empty() || !m.videos.is_empty())
                .map(|m| (t.name.clone(), t.slug.clone(), m))
        })
        .collect()
}

#[component]
pub fn CreditsPage() -> Element {
    let entries = credited();
    rsx! {
        h1 { class: "text-2xl font-bold md:text-3xl", "Photo and video credits" }
        p { class: "mt-2 max-w-prose",
            "Photos are freely licensed files from Wikimedia Commons (CC0, public domain, CC BY or CC BY-SA). "
            "We scaled and compressed them and host copies on this site. Follow a licence link for the terms of reuse."
        }
        for (name, slug, media) in entries {
            section { key: "{slug}", class: "mt-8", "aria-labelledby": "credits-{slug}", "data-credits-train": "{slug}",
                h2 { id: "credits-{slug}", class: "mb-3 text-xl font-semibold",
                    a { href: train_path(&slug), class: "underline-offset-2 hover:underline", "{name}" }
                }
                ul { class: "flex flex-col gap-3",
                    for p in media.photos.iter() {
                        li { key: "{p.file}", class: "flex items-start gap-3",
                            img { src: asset_url(&p.thumb), alt: "", width: "96", height: "{(p.height * 96).div_ceil(p.width)}", loading: "lazy", decoding: "async", class: "w-24 shrink-0 rounded-md border border-border" }
                            div { class: "text-sm",
                                p { class: "font-medium", "{p.title}" }
                                p { class: "text-muted-foreground", PhotoCredit { photo: p.clone() } }
                            }
                        }
                    }
                    for v in media.videos.iter() {
                        li { key: "{v.url}", class: "text-sm",
                            p { class: "font-medium", "{v.title}" }
                            p { class: "text-muted-foreground", VideoCredit { video: v.clone() } }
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

    #[test]
    fn lists_every_photo_and_video_with_attribution() {
        let html = dioxus::ssr::render_element(rsx! { CreditsPage {} });
        let all = crate::media::all();
        assert!(!all.is_empty());
        for (slug, m) in all {
            assert!(html.contains(&format!("data-credits-train=\"{slug}\"")), "{slug}");
            for p in &m.photos {
                assert!(html.contains(&format!("href=\"{}\"", p.source_url)), "{}", p.file);
                assert!(html.contains(&format!("href=\"{}\"", p.license_url)), "{}", p.file);
                assert!(html.contains(&format!("Photo: {}, ", p.author.replace('&', "&amp;"))), "{}: {html}", p.file);
            }
            for v in &m.videos {
                assert!(html.contains(&format!("href=\"{}\"", v.source_url)), "{}", v.url);
            }
        }
        assert!(!html.contains("style=") && !html.contains("<script"), "no inline code");
    }
}
