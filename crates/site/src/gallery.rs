//! Photo gallery, video list and credit lines (Train page, cards, `/credits`).
//!
//! All images are self-hosted (CSP `img-src 'self' data:`). Every photo shows
//! its credit under it: "Photo: {author}, {license} via Wikimedia Commons",
//! linking to the licence and to the Commons file page.
use dioxus::prelude::*;

use crate::links::ExternalLink;
use crate::media::{asset_url, Photo, Video, THUMB_WIDTH};

const LINK: &str = "underline";

/// "Photo: {author}, {license} via Wikimedia Commons" with licence and source links.
#[component]
pub fn PhotoCredit(photo: Photo, #[props(into, default = "Photo".to_owned())] label: String) -> Element {
    rsx! {
        span { "data-credit": "photo",
            "{label}: {photo.author}, "
            ExternalLink { href: photo.license_url.clone(), class: LINK, "{photo.license}" }
            " via "
            ExternalLink { href: photo.source_url.clone(), class: LINK, "Wikimedia Commons" }
        }
    }
}

/// Responsive gallery: first photo full width and eager, the rest lazy in a
/// two-column grid. `width`/`height` reserve each box (no layout shift).
#[component]
pub fn PhotoGallery(photos: Vec<Photo>) -> Element {
    if photos.is_empty() {
        return rsx! {};
    }
    rsx! {
        div { class: "grid max-w-4xl grid-cols-1 gap-4 sm:grid-cols-2", "data-gallery": "",
            for (i, p) in photos.iter().enumerate() {
                figure { key: "{p.file}", class: if i == 0 { "sm:col-span-2" } else { "" },
                    img {
                        src: asset_url(&p.file),
                        srcset: format!("{} {THUMB_WIDTH}w, {} {}w", asset_url(&p.thumb), asset_url(&p.file), p.width),
                        "sizes": if i == 0 { "(min-width: 56rem) 56rem, 100vw" } else { "(min-width: 40rem) 28rem, 100vw" },
                        alt: "{p.alt}",
                        width: "{p.width}",
                        height: "{p.height}",
                        class: "photo h-auto w-full rounded-lg border border-border",
                        loading: if i == 0 { "eager" } else { "lazy" },
                        "fetchpriority": if i == 0 { "high" } else { "auto" },
                        decoding: "async",
                    }
                    figcaption { class: "mt-1 text-xs text-muted-foreground", PhotoCredit { photo: p.clone() } }
                }
            }
        }
    }
}

/// Credit line of a video: "Video: {author}, {license} via Wikimedia Commons".
#[component]
pub fn VideoCredit(video: Video) -> Element {
    rsx! {
        span { "data-credit": "video",
            "Video: {video.author}"
            if let Some(l) = video.license.clone() {
                ", "
                if let Some(u) = video.license_url.clone() {
                    ExternalLink { href: u, class: LINK, "{l}" }
                } else {
                    "{l}"
                }
            }
            " via "
            ExternalLink { href: video.source_url.clone(), class: LINK, "{video_host(&video)}" }
        }
    }
}

/// Where the video lives, for the credit line.
fn video_host(v: &Video) -> &'static str {
    if v.source_url.contains("commons.wikimedia.org") {
        "Wikimedia Commons"
    } else if v.source_url.contains("youtube.com") || v.source_url.contains("youtu.be") {
        "YouTube"
    } else {
        "the source"
    }
}

/// "Videos" list. Self-hosted files use `<video controls preload="none">`;
/// everything else is a link to the source (no embedded players).
#[component]
pub fn VideoList(videos: Vec<Video>) -> Element {
    rsx! {
        ul { class: "grid max-w-4xl grid-cols-1 gap-6 sm:grid-cols-2", "data-videos": "",
            for v in videos.iter() {
                li { key: "{v.url}",
                    match (v.kind.as_str(), v.file.clone()) {
                        ("file", Some(file)) => rsx! {
                            figure {
                                video {
                                    controls: true,
                                    preload: "none",
                                    poster: v.poster.as_deref().map(asset_url),
                                    width: v.width.map(|w| w.to_string()),
                                    height: v.height.map(|h| h.to_string()),
                                    class: "h-auto w-full rounded-lg border border-border",
                                    "aria-label": "{v.title}",
                                    source { src: asset_url(&file), r#type: "video/webm" }
                                    "Your browser cannot play this video. "
                                    ExternalLink { href: v.source_url.clone(), class: LINK, "Open it on Wikimedia Commons" }
                                }
                                figcaption { class: "mt-1 text-xs text-muted-foreground",
                                    span { class: "font-medium text-foreground", "{v.title}. " }
                                    VideoCredit { video: v.clone() }
                                }
                            }
                        },
                        _ => rsx! {
                            p {
                                ExternalLink { href: v.url.clone(), class: "font-medium underline", "{v.title}" }
                            }
                            p { class: "text-xs text-muted-foreground", VideoCredit { video: v.clone() } }
                        },
                    }
                }
            }
        }
    }
}

#[cfg(all(test, feature = "ssr"))]
mod tests {
    use super::*;

    fn photo(n: u32) -> Photo {
        Photo {
            file: format!("img/photos/t-{n}.jpg"),
            thumb: format!("img/photos/t-{n}-thumb.jpg"),
            alt: format!("Alt {n}"),
            title: "T".into(),
            author: "Jane Doe".into(),
            license: "CC BY-SA 4.0".into(),
            license_url: "https://creativecommons.org/licenses/by-sa/4.0".into(),
            source_url: "https://commons.wikimedia.org/wiki/File:T.jpg".into(),
            width: 1024,
            height: 768,
        }
    }

    #[test]
    fn gallery_has_dimensions_lazy_loading_and_credits() {
        let html = dioxus::ssr::render_element(rsx! { PhotoGallery { photos: vec![photo(1), photo(2), photo(3)] } });
        assert_eq!(html.matches("<img").count(), 3, "{html}");
        assert_eq!(html.matches("loading=\"lazy\"").count(), 2, "first photo is eager: {html}");
        assert_eq!(html.matches("loading=\"eager\"").count(), 1, "{html}");
        assert_eq!(html.matches("width=\"1024\" height=\"768\"").count(), 3, "{html}");
        assert!(html.contains("alt=\"Alt 2\""), "{html}");
        assert_eq!(html.matches("data-credit=\"photo\"").count(), 3, "{html}");
        assert!(html.contains("Photo: Jane Doe, "), "{html}");
        assert!(html.contains("href=\"https://creativecommons.org/licenses/by-sa/4.0\""), "{html}");
        assert!(html.contains("href=\"https://commons.wikimedia.org/wiki/File:T.jpg\""), "{html}");
        assert!(html.contains("via "), "{html}");
        assert!(!html.contains("style=") && !html.contains("<script"), "{html}");
    }

    #[test]
    fn empty_gallery_renders_nothing() {
        assert_eq!(dioxus::ssr::render_element(rsx! { PhotoGallery { photos: vec![] } }), "");
    }

    #[test]
    fn videos_use_native_player_or_plain_link_never_iframe() {
        let file = Video {
            kind: "file".into(),
            file: Some("video/t.webm".into()),
            poster: Some("img/photos/t-1.jpg".into()),
            width: Some(640),
            height: Some(360),
            url: "https://commons.wikimedia.org/wiki/File:T.webm".into(),
            title: "A clip".into(),
            author: "Jane".into(),
            license: Some("CC BY 4.0".into()),
            license_url: Some("https://creativecommons.org/licenses/by/4.0".into()),
            source_url: "https://commons.wikimedia.org/wiki/File:T.webm".into(),
        };
        let link = Video { kind: "link".into(), file: None, poster: None, url: "https://www.youtube.com/watch?v=x".into(), source_url: "https://www.youtube.com/watch?v=x".into(), license: None, license_url: None, ..file.clone() };
        let html = dioxus::ssr::render_element(rsx! { VideoList { videos: vec![file, link] } });
        assert!(html.contains("<video"), "{html}");
        assert!(html.contains("preload=\"none\""), "{html}");
        assert!(html.contains("poster=\"/assets/img/photos/t-1.jpg\""), "{html}");
        assert!(html.contains("src=\"/assets/video/t.webm\""), "{html}");
        assert!(html.contains("href=\"https://www.youtube.com/watch?v=x\""), "{html}");
        assert!(!html.contains("<iframe"), "{html}");
    }
}
