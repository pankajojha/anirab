//! Photos and videos per Train, from `data/media.json` (validated in
//! `build.rs` with [`crate::media_check`]). Every photo is self-hosted under
//! `assets/img/photos/` (CSP `img-src 'self' data:`); credits are rendered
//! next to each item and listed on `/credits`.
use std::collections::BTreeMap;
use std::sync::OnceLock;

use serde::Deserialize;

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Photo {
    /// Path under `assets/`, e.g. `img/photos/rajdhani-express-1.jpg` (about 1024 px wide).
    pub file: String,
    /// About 480 px wide.
    pub thumb: String,
    pub alt: String,
    pub title: String,
    pub author: String,
    pub license: String,
    pub license_url: String,
    /// Wikimedia Commons file page.
    pub source_url: String,
    pub width: u32,
    pub height: u32,
}

/// Width of every `thumb` file in pixels (the scaled-down copy for cards).
pub const THUMB_WIDTH: u32 = 480;

impl Photo {
    /// Thumbnail height, keeping the photo's aspect ratio.
    pub fn thumb_height(&self) -> u32 {
        (self.height * THUMB_WIDTH.min(self.width)).div_ceil(self.width).max(1)
    }
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Video {
    /// `file` is self-hosted; `link` opens `url` on another site.
    pub kind: String,
    #[serde(default)]
    pub file: Option<String>,
    #[serde(default)]
    pub poster: Option<String>,
    #[serde(default)]
    pub width: Option<u32>,
    #[serde(default)]
    pub height: Option<u32>,
    pub url: String,
    pub title: String,
    pub author: String,
    #[serde(default)]
    pub license: Option<String>,
    #[serde(default)]
    pub license_url: Option<String>,
    pub source_url: String,
}

#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TrainMedia {
    #[serde(default)]
    pub photos: Vec<Photo>,
    #[serde(default)]
    pub videos: Vec<Video>,
}

pub type MediaMap = BTreeMap<String, TrainMedia>;

const MEDIA_JSON: &str = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../data/media.json"));

/// Media of every Train, keyed by slug. Parsed once.
pub fn all() -> &'static MediaMap {
    static MEDIA: OnceLock<MediaMap> = OnceLock::new();
    MEDIA.get_or_init(|| serde_json::from_str(MEDIA_JSON).expect("media.json validated in build.rs"))
}

pub fn for_train(slug: &str) -> Option<&'static TrainMedia> {
    all().get(slug)
}

/// First photo of a Train, used for cards.
pub fn first_photo(slug: &str) -> Option<&'static Photo> {
    for_train(slug).and_then(|m| m.photos.first())
}

/// `/assets/...` URL of a media path.
pub fn asset_url(path: &str) -> String {
    format!("/assets/{path}")
}

/// Credit line for a photo: "Photo: {author}, {license} via Wikimedia Commons".
pub fn credit_text(p: &Photo) -> String {
    format!("Photo: {}, {} via Wikimedia Commons", p.author, p.license)
}
