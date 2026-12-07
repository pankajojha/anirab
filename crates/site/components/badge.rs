//! Badge, adapted from rust-ui `ui/badge.rs` (MIT).
//! Changes: Dioxus 0.6, `cn` instead of `tw_merge!`. Badges always carry
//! text, so status is never conveyed by color alone (Req 12.6).

use dioxus::prelude::*;

use super::cn::cn;

#[derive(Default, Clone, Copy, PartialEq, Eq, Debug)]
pub enum BadgeVariant {
    #[default]
    Default,
    Secondary,
    Muted,
    Destructive,
    Outline,
    Success,
    Warning,
    Info,
}

impl BadgeVariant {
    pub const fn as_str(&self) -> &'static str {
        match self {
            Self::Default => "border-transparent bg-primary text-primary-foreground",
            Self::Secondary => "border-transparent bg-secondary text-secondary-foreground",
            Self::Muted => "border-transparent bg-muted text-muted-foreground",
            Self::Destructive => "border-transparent bg-destructive-light text-destructive-dark",
            Self::Outline => "border-border text-foreground",
            Self::Success => "border-transparent bg-success-light text-success-dark",
            Self::Warning => "border-transparent bg-warning-light text-warning-dark",
            Self::Info => "border-transparent bg-info-light text-info-dark",
        }
    }
}

#[derive(Default, Clone, Copy, PartialEq, Eq, Debug)]
pub enum BadgeSize {
    #[default]
    Default,
    Sm,
    Lg,
}

impl BadgeSize {
    pub const fn as_str(&self) -> &'static str {
        match self {
            Self::Default => "px-2.5 py-0.5 text-xs",
            Self::Sm => "px-1.5 py-0.5 text-xs",
            Self::Lg => "px-3 py-1 text-sm",
        }
    }
}

#[component]
pub fn Badge(
    #[props(into, optional)] class: Option<String>,
    #[props(default)] variant: BadgeVariant,
    #[props(default)] size: BadgeSize,
    children: Element,
) -> Element {
    let class = cn(&[
        "inline-flex items-center gap-1 font-semibold rounded-md border w-fit",
        variant.as_str(),
        size.as_str(),
        class.as_deref().unwrap_or(""),
    ]);
    rsx! { span { class, {children} } }
}
