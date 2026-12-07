//! UI components copied from the rust-ui registry (https://rust-ui.com,
//! https://github.com/rust-ui/ui, `app_crates/registry/src/ui/`, MIT) and
//! adapted to Dioxus 0.6 and this site's constraints. See `README.md` in this
//! directory for what changed from upstream.

pub mod badge;
pub mod button;
pub mod card;
pub mod cn;
pub mod input;
pub mod select;

pub use badge::{Badge, BadgeSize, BadgeVariant};
pub use button::{Button, ButtonSize, ButtonVariant};
pub use card::{Card, CardContent, CardDescription, CardFooter, CardHeader, CardSize, CardTitle};
pub use cn::cn;
pub use input::{Input, InputType};
pub use select::{Select, SelectOption};
