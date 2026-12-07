# rust-ui components

Copied from the rust-ui registry (<https://rust-ui.com>, source
<https://github.com/rust-ui/ui>, `app_crates/registry/src/ui/`, MIT License,
Copyright (c) 2026 Max Wells) and adapted for this site.

| Component | Upstream file | Adaptations |
|---|---|---|
| Button | `button.rs` | Dioxus 0.6 (upstream targets 0.7); `href` renders `<a>` instead of router `Link`; only `onclick` kept |
| Badge | `badge.rs` | Dioxus 0.6; variants trimmed; destructive uses light/dark tokens for AA contrast |
| Card | `card.rs` | Dioxus 0.6; header simplified; `CardTitle` heading level configurable |
| Input | `input.rs` | Dioxus 0.6; no `strum`; `aria_label` and `autocomplete` props |
| Select | `select.rs` | Native `<select>` with upstream trigger styling instead of the JS popover listbox |

All components use `cn` (plain class joining) instead of the `tw_merge` crate.
Theme tokens (`--primary`, `--muted-foreground`, ...) come from upstream
`tailwind.css` and live in `../tailwind.css`.
