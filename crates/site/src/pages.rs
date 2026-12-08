//! Page components, one per [`SiteRoute`]. These are stubs filled in by
//! tasks 8.5 (home), 8.6 (country), 8.8 (train), 8.9 (in development),
//! 8.10 (trains explorer), 8.11 (deals), and 8.12 (404).

use dioxus::prelude::*;

use crate::layout::{Layout, Section};
use crate::routes::SiteRoute;

/// Root component rendered for every static route.
#[component]
pub fn Page(route: SiteRoute) -> Element {
    let section = Section::of(&route);
    let body = match route {
        SiteRoute::Home => rsx! { HomePage {} },
        SiteRoute::Trains => rsx! { TrainsPage {} },
        SiteRoute::Country { code } => rsx! { CountryPage { code } },
        SiteRoute::Train { slug } => rsx! { TrainPage { slug } },
        SiteRoute::InDevelopment => rsx! { InDevelopmentPage {} },
        SiteRoute::Deals => rsx! { DealsPage {} },
        SiteRoute::Credits => rsx! { CreditsPage {} },
        SiteRoute::Support => rsx! { SupportPage {} },
        SiteRoute::SupportSent => rsx! { SupportSentPage {} },
        SiteRoute::SupportError => rsx! { SupportErrorPage {} },
        SiteRoute::Docs => rsx! { DocsPage {} },
        SiteRoute::NotFound => rsx! { NotFoundPage {} },
    };
    rsx! {
        Layout { current: section, {body} }
    }
}

pub mod lookup;
pub mod home;
pub use home::HomePage;

pub mod trains;
pub use trains::TrainsPage;

pub mod country;
pub use country::CountryPage;

pub mod train;
pub use train::TrainPage;

pub mod in_development;
pub use in_development::InDevelopmentPage;

pub mod deals;
pub use deals::DealsPage;

pub mod not_found;
pub use not_found::NotFoundPage;
pub mod credits;
pub use credits::CreditsPage;
pub mod support;
pub use support::{SupportErrorPage, SupportPage, SupportSentPage};
pub mod docs;
pub use docs::DocsPage;
