//! Select, adapted from rust-ui `ui/select.rs` (MIT).
//! Changes: upstream builds a custom popover listbox driven by JS helpers.
//! This version renders a native `<select>` with the upstream trigger
//! styling, so it works in pre-rendered HTML before WASM loads, needs no
//! inline script (CSP `script-src 'self'`), and keeps native keyboard and
//! screen-reader behavior (Req 12.3).

use dioxus::prelude::*;

use super::cn::cn;

const TRIGGER: &str = "h-9 w-full rounded-md border border-input bg-background px-2 text-sm font-medium text-foreground outline-none hover:bg-accent focus-visible:ring-2 focus-visible:ring-ring/50 disabled:cursor-not-allowed disabled:opacity-50";

#[derive(Clone, PartialEq, Debug)]
pub struct SelectOption {
    pub value: String,
    pub label: String,
}

impl SelectOption {
    pub fn new(value: impl Into<String>, label: impl Into<String>) -> Self {
        Self { value: value.into(), label: label.into() }
    }
}

#[component]
pub fn Select(
    #[props(into, optional)] class: Option<String>,
    #[props(into, optional)] id: Option<String>,
    #[props(into, optional)] name: Option<String>,
    #[props(into, optional)] aria_label: Option<String>,
    options: Vec<SelectOption>,
    /// Currently selected value; `None` selects the placeholder.
    #[props(into, optional)]
    value: Option<String>,
    /// Text of an empty-valued first option, e.g. "Any country".
    #[props(into, optional)]
    placeholder: Option<String>,
    #[props(optional)] disabled: bool,
    #[props(optional)] onchange: Option<EventHandler<FormEvent>>,
) -> Element {
    let class = cn(&[TRIGGER, class.as_deref().unwrap_or("")]);
    let selected = value.unwrap_or_default();
    rsx! {
        select {
            class,
            id,
            name,
            disabled,
            "aria-label": aria_label,
            onchange: move |e| {
                if let Some(handler) = &onchange {
                    handler.call(e);
                }
            },
            if let Some(placeholder) = placeholder {
                option { value: "", selected: selected.is_empty(), "{placeholder}" }
            }
            for opt in options {
                option { key: "{opt.value}", value: "{opt.value}", selected: opt.value == selected, "{opt.label}" }
            }
        }
    }
}
