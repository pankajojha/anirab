//! Input, adapted from rust-ui `ui/input.rs` (MIT).
//! Changes: Dioxus 0.6, `cn` instead of `tw_merge!`, no `strum` (type names
//! are a plain match), `aria-label`/`autocomplete` props added.

use dioxus::prelude::*;

use super::cn::cn;

#[derive(Default, Clone, Copy, PartialEq, Eq, Debug)]
pub enum InputType {
    #[default]
    Text,
    Search,
    Number,
    Email,
    Url,
}

impl InputType {
    pub const fn as_str(&self) -> &'static str {
        match self {
            Self::Text => "text",
            Self::Search => "search",
            Self::Number => "number",
            Self::Email => "email",
            Self::Url => "url",
        }
    }
}

const BASE: &str = "text-foreground placeholder:text-muted-foreground border-input flex h-9 w-full min-w-0 rounded-md border bg-background px-3 py-1 text-base shadow-xs transition-[color,box-shadow] outline-none disabled:pointer-events-none disabled:cursor-not-allowed disabled:opacity-50 md:text-sm focus-visible:border-ring focus-visible:ring-2 focus-visible:ring-ring/50 aria-invalid:border-destructive";

#[component]
pub fn Input(
    #[props(into, optional)] class: Option<String>,
    #[props(default)] r#type: InputType,
    #[props(into, optional)] placeholder: Option<String>,
    #[props(into, optional)] name: Option<String>,
    #[props(into, optional)] id: Option<String>,
    #[props(into, optional)] value: Option<String>,
    #[props(into, optional)] aria_label: Option<String>,
    #[props(into, optional)] autocomplete: Option<String>,
    #[props(optional)] disabled: bool,
    #[props(optional)] required: bool,
    #[props(optional)] oninput: Option<EventHandler<FormEvent>>,
) -> Element {
    let class = cn(&[BASE, class.as_deref().unwrap_or("")]);
    rsx! {
        input {
            r#type: r#type.as_str(),
            class,
            placeholder,
            value,
            name,
            id,
            autocomplete,
            "aria-label": aria_label,
            disabled,
            required,
            oninput: move |e| {
                if let Some(handler) = &oninput {
                    handler.call(e);
                }
            },
        }
    }
}
