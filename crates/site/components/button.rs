//! Button, adapted from rust-ui `ui/button.rs` (MIT).
//! Changes: Dioxus 0.6, `cn` instead of `tw_merge!`, `href` renders a plain
//! `<a>` (no router), pointer handlers dropped (only `onclick` is used).

use dioxus::prelude::*;

use super::cn::cn;

#[derive(Default, Clone, Copy, PartialEq, Eq, Debug)]
pub enum ButtonVariant {
    #[default]
    Default,
    Destructive,
    Outline,
    Secondary,
    Ghost,
    Link,
}

#[derive(Default, Clone, Copy, PartialEq, Eq, Debug)]
pub enum ButtonSize {
    #[default]
    Default,
    Sm,
    Lg,
    Icon,
}

impl ButtonVariant {
    pub const fn as_str(&self) -> &'static str {
        match self {
            Self::Default => "bg-primary text-primary-foreground shadow-xs hover:bg-primary/90",
            Self::Destructive => "bg-destructive text-white shadow-xs hover:bg-destructive/90",
            Self::Outline => "border border-input bg-background shadow-xs hover:bg-accent hover:text-accent-foreground",
            Self::Secondary => "bg-secondary text-secondary-foreground shadow-xs hover:bg-secondary/80",
            Self::Ghost => "hover:bg-accent hover:text-accent-foreground",
            Self::Link => "text-primary underline-offset-4 hover:underline",
        }
    }
}

impl ButtonSize {
    pub const fn as_str(&self) -> &'static str {
        match self {
            Self::Default => "h-9 px-4 py-2",
            Self::Sm => "h-8 gap-1.5 px-3",
            Self::Lg => "h-10 px-6",
            Self::Icon => "size-9",
        }
    }
}

const BASE: &str = "inline-flex items-center justify-center gap-2 whitespace-nowrap rounded-md text-sm font-medium transition-all disabled:pointer-events-none disabled:opacity-50 shrink-0 outline-none focus-visible:ring-[3px] focus-visible:ring-ring/50 w-fit cursor-pointer touch-manipulation select-none";

pub fn button_class(variant: ButtonVariant, size: ButtonSize, extra: &str) -> String {
    cn(&[BASE, variant.as_str(), size.as_str(), extra])
}

#[component]
pub fn Button(
    #[props(into, optional)] class: Option<String>,
    #[props(into, optional)] id: Option<String>,
    #[props(default)] variant: ButtonVariant,
    #[props(default)] size: ButtonSize,
    #[props(optional)] disabled: bool,
    /// Internal link target; renders an `<a>` instead of a `<button>`.
    #[props(into, optional)]
    href: Option<String>,
    #[props(into, optional)] button_type: Option<String>,
    #[props(optional)] onclick: Option<EventHandler<MouseEvent>>,
    #[props(into, optional)] aria_label: Option<String>,
    children: Element,
) -> Element {
    let class = button_class(variant, size, class.as_deref().unwrap_or(""));
    if let Some(href) = href {
        rsx! {
            a { id, class, href, "aria-label": aria_label, {children} }
        }
    } else {
        rsx! {
            button {
                id,
                class,
                r#type: button_type.unwrap_or_else(|| "button".into()),
                disabled,
                "aria-label": aria_label,
                onclick: move |e| {
                    if let Some(handler) = &onclick {
                        handler.call(e);
                    }
                },
                {children}
            }
        }
    }
}
