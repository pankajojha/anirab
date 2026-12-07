//! External links (Req 5.1–5.5).
//!
//! [`ExternalLink`] is the only component in the site that renders an anchor
//! to another origin. It always opens a new tab with
//! `rel="noopener noreferrer"`, tells screen-reader users so, and only links
//! `https` URLs: anything else renders as plain text with no anchor.

use atlas_core::format::OPERATOR_WEBSITE;
use atlas_core::schema::HttpsUrl;
use dioxus::prelude::*;

/// Label of the link to an Operator's official booking page.
pub const OFFICIAL_BOOKING: &str = "Book on the official website";

/// Visually hidden suffix announced by screen readers.
pub const OPENS_IN_NEW_TAB: &str = "(opens in new tab)";

/// Anchor to an external `https` URL.
///
/// `href` accepts a `String`, `&str`, or [`HttpsUrl`]. If it is not a valid
/// `https` URL, the children render inside a `<span>` instead of a link.
#[component]
pub fn ExternalLink(
    #[props(into)] href: String,
    #[props(into, optional)] class: Option<String>,
    children: Element,
) -> Element {
    let class = class.unwrap_or_default();
    match HttpsUrl::parse(&href) {
        Ok(url) => rsx! {
            a {
                href: url.as_str(),
                target: "_blank",
                rel: "noopener noreferrer",
                class,
                {children}
                span { class: "sr-only", " {OPENS_IN_NEW_TAB}" }
            }
        },
        Err(_) => rsx! { span { class, {children} } },
    }
}

/// Link to the Operator's official booking page, or to the Operator home
/// page labeled "Operator website" when the Catalog has no booking URL.
#[component]
pub fn BookingLink(
    booking_url: Option<HttpsUrl>,
    operator_homepage: HttpsUrl,
    #[props(into, optional)] class: Option<String>,
) -> Element {
    let (href, label) = match booking_url {
        Some(url) => (url, OFFICIAL_BOOKING),
        None => (operator_homepage, OPERATOR_WEBSITE),
    };
    rsx! { ExternalLink { href, class, "{label}" } }
}

#[cfg(all(test, feature = "ssr"))]
mod tests {
    use super::*;

    fn render(el: Element) -> String {
        dioxus::ssr::render_element(el)
    }

    fn url(s: &str) -> HttpsUrl {
        HttpsUrl::parse(s).unwrap()
    }

    #[test]
    fn external_link_has_new_tab_attributes_and_hint() {
        let html = render(rsx! { ExternalLink { href: "https://rail.example/book", "Book" } });
        assert!(html.contains("<a "), "{html}");
        assert!(html.contains("href=\"https://rail.example/book\""), "{html}");
        assert!(html.contains("target=\"_blank\""), "{html}");
        assert!(html.contains("rel=\"noopener noreferrer\""), "{html}");
        assert!(html.contains("class=\"sr-only\""), "{html}");
        assert!(html.contains(OPENS_IN_NEW_TAB), "{html}");
        assert!(html.contains("Book"), "{html}");
    }

    #[test]
    fn external_link_renders_plain_text_for_non_https() {
        for href in ["http://rail.example/", "javascript:alert(1)", "/relative", "", "ftp://x.example/"] {
            let html = render(rsx! { ExternalLink { href, "Label" } });
            assert!(!html.contains("<a"), "{href}: {html}");
            assert!(!html.contains("href="), "{href}: {html}");
            assert!(html.contains("<span"), "{href}: {html}");
            assert!(html.contains("Label"), "{href}: {html}");
        }
    }

    #[test]
    fn external_link_accepts_https_url_type() {
        let html = render(rsx! { ExternalLink { href: url("https://rail.example/"), "Go" } });
        assert!(html.contains("href=\"https://rail.example/\""), "{html}");
    }

    #[test]
    fn booking_link_uses_booking_url_when_present() {
        let html = render(rsx! {
            BookingLink {
                booking_url: Some(url("https://rail.example/book")),
                operator_homepage: url("https://rail.example/"),
            }
        });
        assert!(html.contains("href=\"https://rail.example/book\""), "{html}");
        assert!(html.contains(OFFICIAL_BOOKING), "{html}");
        assert!(!html.contains(OPERATOR_WEBSITE), "{html}");
        assert!(html.contains("rel=\"noopener noreferrer\""), "{html}");
    }

    #[test]
    fn booking_link_falls_back_to_operator_website() {
        let html = render(rsx! {
            BookingLink { booking_url: None, operator_homepage: url("https://rail.example/") }
        });
        assert!(html.contains("href=\"https://rail.example/\""), "{html}");
        assert!(html.contains(OPERATOR_WEBSITE), "{html}");
        assert!(!html.contains(OFFICIAL_BOOKING), "{html}");
        assert!(html.contains("target=\"_blank\""), "{html}");
    }
}
