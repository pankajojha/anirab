//! `/support`: contact form, and the two static pages the Worker redirects to.
//!
//! The form posts to `/api/support` (Worker). The Worker answers `303` to
//! `/support/sent` or `/support/error`. No e-mail address appears anywhere on
//! the site. `/assets/support.js` prefills `topic`, `train` and `page` from the
//! query string and `document.referrer`; the form works without it.
use dioxus::prelude::*;

/// Form action the Worker implements.
pub const ACTION: &str = "/api/support";
pub const NAME_MAX: u32 = 100;
pub const EMAIL_MAX: u32 = 200;
pub const MESSAGE_MIN: u32 = 10;
pub const MESSAGE_MAX: u32 = 5000;
pub const TRAIN_MAX: u32 = 50;
/// `topic` values and labels. The first is the default.
pub const TOPICS: [(&str, &str); 5] = [
    ("general", "General question"),
    ("data-correction", "Data correction"),
    ("mcp", "MCP server or AI assistant"),
    ("bug", "Bug report"),
    ("other", "Other"),
];

/// Link to the form with the topic and train prefilled (read by `support.js`).
pub fn correction_href(slug: &str) -> String {
    format!("/support?topic=data-correction&train={slug}")
}

const LABEL: &str = "text-sm font-semibold";
const HINT: &str = "text-xs text-muted-foreground";
const FIELD: &str = "flex flex-col gap-1";

#[component]
pub fn SupportPage() -> Element {
    rsx! {
        h1 { class: "text-2xl font-bold md:text-3xl", "Support" }
        p { class: "mt-2 max-w-prose",
            "Found a wrong fact, a broken page, or have a question about the MCP server? Tell us below. "
            "All fields marked required must be filled in."
        }
        form { method: "post", action: ACTION, class: "mt-6 flex max-w-xl flex-col gap-4", "data-support-form": "",
            div { class: FIELD,
                label { r#for: "support-name", class: LABEL, "Your name " span { class: HINT, "(required)" } }
                input { id: "support-name", name: "name", r#type: "text", class: "form-control", required: "required", maxlength: "{NAME_MAX}", autocomplete: "name" }
            }
            div { class: FIELD,
                label { r#for: "support-email", class: LABEL, "Your email " span { class: HINT, "(required, used only to reply)" } }
                input { id: "support-email", name: "email", r#type: "email", class: "form-control", required: "required", maxlength: "{EMAIL_MAX}", autocomplete: "email" }
            }
            div { class: FIELD,
                label { r#for: "support-topic", class: LABEL, "Topic" }
                select { id: "support-topic", name: "topic", class: "form-control",
                    for (i, (value, label)) in TOPICS.iter().enumerate() {
                        option { key: "{value}", value: "{value}", selected: i == 0, "{label}" }
                    }
                }
            }
            div { class: FIELD,
                label { r#for: "support-train", class: LABEL, "Train " span { class: HINT, "(optional)" } }
                input { id: "support-train", name: "train", r#type: "text", class: "form-control", maxlength: "{TRAIN_MAX}", autocomplete: "off", "aria-describedby": "support-train-hint" }
                span { id: "support-train-hint", class: HINT, "A train name, slug or number this message is about, for example rajdhani-express or 12951." }
            }
            div { class: FIELD,
                label { r#for: "support-message", class: LABEL, "Message " span { class: HINT, "(required, {MESSAGE_MIN} to {MESSAGE_MAX} characters)" } }
                textarea { id: "support-message", name: "message", class: "form-control", rows: "7", required: "required", minlength: "{MESSAGE_MIN}", maxlength: "{MESSAGE_MAX}" }
            }
            // Honeypot: people never see or reach it; bots fill it in.
            div { class: "hp-field", "aria-hidden": "true",
                label { r#for: "support-website", "Leave this empty" }
                input { id: "support-website", name: "website", r#type: "text", tabindex: "-1", autocomplete: "off" }
            }
            input { r#type: "hidden", name: "page", value: "", "data-support-page": "" }
            div {
                button { r#type: "submit", class: "btn-primary", "Send message" }
            }
        }
        section { class: "mt-8 max-w-xl", "aria-labelledby": "support-privacy",
            h2 { id: "support-privacy", class: "mb-2 text-lg font-semibold", "Privacy" }
            p { class: "text-sm",
                "Your message is emailed to the site owner only. We use your email address to reply to you. "
                "We do not store your message or your address on this site."
            }
        }
    }
}

#[component]
pub fn SupportSentPage() -> Element {
    rsx! {
        h1 { class: "text-2xl font-bold md:text-3xl", "Thanks, we got your message" }
        p { class: "mt-2 max-w-prose", "We will reply to the email address you gave, as soon as we can." }
        p { class: "mt-4", a { href: "/", class: "underline", "Back to the home page" } }
    }
}

#[component]
pub fn SupportErrorPage() -> Element {
    rsx! {
        h1 { class: "text-2xl font-bold md:text-3xl", "Message not sent" }
        p { class: "mt-2 max-w-prose",
            "Sorry, we could not send your message. Please try again in a few minutes. "
            "Check that every required field is filled in and the message has at least {MESSAGE_MIN} characters."
        }
        p { class: "mt-4", a { href: "/support", class: "underline", "Back to the support form" } }
    }
}

#[cfg(all(test, feature = "ssr"))]
mod tests {
    use super::*;

    fn html() -> String {
        dioxus::ssr::render_element(rsx! { SupportPage {} })
    }

    #[test]
    fn form_follows_the_worker_contract() {
        let h = html();
        assert!(h.contains("<form method=\"post\" action=\"/api/support\""), "{h}");
        for needle in [
            "name=\"name\"", "maxlength=\"100\"", "name=\"email\"", "type=\"email\"", "maxlength=\"200\"",
            "name=\"topic\"", "name=\"message\"", "minlength=\"10\"", "maxlength=\"5000\"", "name=\"train\"",
            "maxlength=\"50\"", "name=\"website\"", "tabindex=\"-1\"", "autocomplete=\"off\"", "Leave this empty",
            "name=\"page\"", "type=\"hidden\"",
        ] {
            assert!(h.contains(needle), "{needle}\n{h}");
        }
        for v in ["general", "data-correction", "mcp", "bug", "other"] {
            assert!(h.contains(&format!("<option value=\"{v}\"")), "{v}");
        }
        assert_eq!(h.matches("<option").count(), 5);
        assert_eq!(h.matches("required=\"required\"").count(), 3, "name, email, message are required: {h}");
        assert!(h.contains("class=\"hp-field\""), "honeypot hidden by CSS class");
        assert!(h.contains("not store"), "privacy text");
        assert!(!h.contains('@') && !h.contains("mailto:"), "no email address published");
        assert!(!h.contains("style=") && !h.contains("<script"), "no inline code");
    }

    #[test]
    fn every_input_has_a_label() {
        let h = html();
        for id in ["name", "email", "topic", "train", "message", "website"] {
            assert!(h.contains(&format!("id=\"support-{id}\"")) && h.contains(&format!("for=\"support-{id}\"")), "{id}");
        }
    }

    #[test]
    fn result_pages_publish_no_address() {
        let sent = dioxus::ssr::render_element(rsx! { SupportSentPage {} });
        let err = dioxus::ssr::render_element(rsx! { SupportErrorPage {} });
        assert!(sent.contains("Thanks, we got your message"));
        assert!(err.contains("Sorry, we could not send your message"));
        assert!(!sent.contains('@') && !err.contains('@') && !err.contains("mailto:"));
    }

    #[test]
    fn correction_link_prefills_topic_and_train() {
        assert_eq!(correction_href("rajdhani-express"), "/support?topic=data-correction&train=rajdhani-express");
    }
}
