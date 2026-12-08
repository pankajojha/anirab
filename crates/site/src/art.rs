//! Original train illustrations (`assets/img/*.svg`, drawn for this site).
//! Decorative: always `alt=""`.
use atlas_core::schema::TrainType;
use dioxus::prelude::*;

pub const BULLET: &str = "/assets/img/bullet.svg";
pub const STEAM: &str = "/assets/img/steam.svg";
pub const EXPRESS: &str = "/assets/img/express.svg";
pub const RACK: &str = "/assets/img/rack.svg";

/// Artwork that fits a Train_Type.
pub fn train_art(t: TrainType) -> &'static str {
    match t {
        TrainType::HighSpeed | TrainType::Maglev => BULLET,
        TrainType::Heritage => STEAM,
        TrainType::Regional => RACK,
        TrainType::Intercity | TrainType::Sleeper | TrainType::Luxury | TrainType::Commuter => EXPRESS,
    }
}

/// Decorative illustration. `eager` for images in the first screen; the rest
/// are lazy-loaded. Width/height reserve the box (aspect 8:3).
#[component]
pub fn TrainArt(
    src: &'static str,
    #[props(into, default = "train-art".to_owned())] class: String,
    #[props(default = false)] eager: bool,
) -> Element {
    rsx! {
        img {
            src,
            alt: "",
            width: "320",
            height: "120",
            class,
            loading: if eager { "eager" } else { "lazy" },
            decoding: "async",
        }
    }
}

#[cfg(all(test, feature = "ssr"))]
mod tests {
    use super::*;

    #[test]
    fn every_type_has_existing_art() {
        for t in TrainType::ALL {
            let src = train_art(t);
            let path = format!("{}/assets{}", env!("CARGO_MANIFEST_DIR"), src.trim_start_matches("/assets"));
            assert!(std::path::Path::new(&path).exists(), "{src}");
        }
    }

    #[test]
    fn art_is_decorative_and_lazy_by_default() {
        let html = dioxus::ssr::render_element(rsx! { TrainArt { src: BULLET } });
        assert!(html.contains("alt=\"\"") && html.contains("loading=\"lazy\""), "{html}");
    }
}

/// Card picture: the first photo's thumbnail when the Train has one, else the
/// type illustration. Decorative (`alt=""`): the Train name sits next to it.
#[component]
pub fn TrainVisual(
    slug: String,
    art: &'static str,
    #[props(into, default = "train-art".to_owned())] class: String,
) -> Element {
    match crate::media::first_photo(&slug) {
        Some(p) => rsx! {
            img {
                src: crate::media::asset_url(&p.thumb),
                alt: "",
                width: "{crate::media::THUMB_WIDTH.min(p.width)}",
                height: "{p.thumb_height()}",
                class: "train-photo {class}",
                loading: "lazy",
                decoding: "async",
            }
        },
        None => rsx! { TrainArt { src: art, class: format!("train-art {class}") } },
    }
}
