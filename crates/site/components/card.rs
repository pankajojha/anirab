//! Card, adapted from rust-ui `ui/card.rs` (MIT).
//! Changes: Dioxus 0.6, `cn` instead of `tw_merge!`, simplified header
//! layout, `CardTitle` heading level is configurable (defaults to `h3`) so
//! cards keep a correct heading outline under a page `h1`/`h2`.

use dioxus::prelude::*;

use super::cn::cn;

#[derive(Clone, Copy, PartialEq, Eq, Default, Debug)]
pub enum CardSize {
    #[default]
    Default,
    Sm,
}

#[component]
pub fn Card(
    #[props(into, optional)] class: Option<String>,
    #[props(default)] size: CardSize,
    children: Element,
) -> Element {
    let (size_classes, data_size) = match size {
        CardSize::Default => ("py-6 gap-4", "default"),
        CardSize::Sm => ("py-4 gap-3", "sm"),
    };
    let class = cn(&[
        "bg-card text-card-foreground flex flex-col rounded-xl border border-border shadow-sm",
        size_classes,
        class.as_deref().unwrap_or(""),
    ]);
    rsx! {
        div { "data-name": "Card", "data-size": data_size, class, {children} }
    }
}

#[component]
pub fn CardHeader(#[props(into, optional)] class: Option<String>, children: Element) -> Element {
    let class = cn(&["flex flex-col items-start gap-1.5 px-6 in-data-[size=sm]:px-4", class.as_deref().unwrap_or("")]);
    rsx! { div { class, {children} } }
}

#[component]
pub fn CardTitle(
    #[props(into, optional)] class: Option<String>,
    /// Heading level 2..=4; defaults to 3.
    #[props(default = 3)]
    level: u8,
    children: Element,
) -> Element {
    let class = cn(&["leading-tight font-semibold", class.as_deref().unwrap_or("")]);
    match level {
        2 => rsx! { h2 { class, {children} } },
        4 => rsx! { h4 { class, {children} } },
        _ => rsx! { h3 { class, {children} } },
    }
}

#[component]
pub fn CardDescription(#[props(into, optional)] class: Option<String>, children: Element) -> Element {
    let class = cn(&["text-muted-foreground text-sm", class.as_deref().unwrap_or("")]);
    rsx! { p { class, {children} } }
}

#[component]
pub fn CardContent(#[props(into, optional)] class: Option<String>, children: Element) -> Element {
    let class = cn(&["px-6 in-data-[size=sm]:px-4", class.as_deref().unwrap_or("")]);
    rsx! { div { class, {children} } }
}

#[component]
pub fn CardFooter(#[props(into, optional)] class: Option<String>, children: Element) -> Element {
    let class = cn(&["flex flex-wrap items-center gap-2 px-6 in-data-[size=sm]:px-4", class.as_deref().unwrap_or("")]);
    rsx! { div { class, {children} } }
}
