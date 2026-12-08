//! "Find an Indian train by number" form. A plain GET form to `/in/train`;
//! the Worker redirects `/in/train?number=12951` to `/in/train/12951`.
use dioxus::prelude::*;

/// Form action; the Worker owns this path.
pub const LOOKUP_ACTION: &str = "/in/train";

/// `id` is the input id, unique per page (one form per page).
#[component]
pub fn TrainNumberLookup(#[props(default = "train-number")] id: &'static str) -> Element {
    rsx! {
        form {
            action: LOOKUP_ACTION,
            method: "get",
            class: "tt-lookup",
            role: "search",
            "aria-label": "Find an Indian train by number",
            label { r#for: id, "Train number" }
            input {
                id,
                name: "number",
                r#type: "text",
                inputmode: "numeric",
                pattern: "[0-9]{{5}}",
                maxlength: "5",
                minlength: "5",
                required: true,
                autocomplete: "off",
                placeholder: "12951",
                title: "A 5-digit train number, for example 12951",
            }
            button { r#type: "submit", class: "tt-btn", "Find train" }
        }
    }
}

#[cfg(all(test, feature = "ssr"))]
mod tests {
    use super::*;

    #[test]
    fn form_targets_worker_route() {
        let html = dioxus::ssr::render_element(rsx! { TrainNumberLookup {} });
        for needle in ["action=\"/in/train\"", "method=\"get\"", "name=\"number\"", "inputmode=\"numeric\"", "pattern=\"[0-9]{5}\"", "placeholder=\"12951\"", "Train number"] {
            assert!(html.contains(needle), "{needle}: {html}");
        }
    }
}
