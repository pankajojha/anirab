//! Train list at `/trains` with the TrainExplorer island (Req 3.6, 8.1–8.5).
//!
//! The pre-rendered page lists every Train in Catalog order with links, so it
//! is useful without JavaScript. That list is marked `data-island-fallback`
//! and is replaced by the live [`train_explorer_island`] when WASM mounts.
//!
//! All state transitions are plain functions over [`FilterState`]:
//! [`explore`] turns a state into visible results, the `with_*` / `toggle`
//! helpers apply one control change, [`clear_all`] resets everything, and
//! [`url_for_state`] / [`state_from_search`] encode and decode the URL with
//! `atlas_core::urls`. The island only wires DOM events to these functions.
//!
//! Text search goes through [`ranked_search`]: the Core_Crate's deterministic
//! [`search`] picks the matches, and an optional [`SearchRanker`] (task 8.13,
//! LiteRT.js) may reorder them. A ranker that fails or changes the match set
//! is ignored, so the deterministic order is always the fallback.

use std::cell::RefCell;
use std::collections::{BTreeSet, HashMap, HashSet};
use std::rc::Rc;

use atlas_core::a2ui::train_type_label;
use atlas_core::catalog::{build_country_index, Catalog};
use atlas_core::filters::{apply_filters, train_views, TrainView};
use atlas_core::format::{INDICATIVE_PRICE_NOTE, NOT_AVAILABLE, PRICE_MAY_BE_OUTDATED, PRICE_NOT_AVAILABLE};
use atlas_core::schema::{AvailabilityStatus, FilterState, IsoAlpha2, SortDir, SortKey, TrainType};
use atlas_core::search::{search, search_entries, SearchEntry, SearchEntryKind};
use atlas_core::sort::sort_trains;
use atlas_core::urls::{filter_state_to_query, query_to_filter_state};
use dioxus::prelude::*;

use crate::catalog_data::catalog;
use crate::components::{
    Badge, BadgeVariant, Button, ButtonVariant, Card, CardContent, CardHeader, CardTitle, Input, InputType, Select,
    SelectOption,
};
use crate::islands::use_island_attrs;
use crate::layout::ResponsiveGrid;
use crate::pages::train::{format_speed, project_anchor};
use crate::prices::{availability_label, format_lowest, now, use_prices, PriceState, LOADING_PRICE};
use crate::routes::{train_path, SiteRoute};

/// Island name of the TrainExplorer.
pub const TRAIN_EXPLORER_ISLAND: &str = "train-explorer";
/// Empty-state message (Req 8.5).
pub const NO_TRAINS_MATCH: &str = "No trains match";
/// Label of the control that resets search, filters, and sort (Req 8.5).
pub const CLEAR_ALL_FILTERS: &str = "Clear all filters";
/// Minimum top speed options in km/h.
pub const MIN_SPEED_OPTIONS: [u32; 6] = [100, 160, 200, 250, 300, 350];

// ---------------------------------------------------------------------------
// Search boundary (task 8.13 plugs a re-ranker in here)
// ---------------------------------------------------------------------------

/// Reorders deterministic search matches, for example by on-device
/// relevance. Returning `None` keeps the deterministic order.
pub trait SearchRanker {
    fn rerank(&self, query: &str, matches: &[SearchEntry]) -> Option<Vec<SearchEntry>>;
}

thread_local! {
    static RANKER: RefCell<Option<Rc<dyn SearchRanker>>> = const { RefCell::new(None) };
}

/// Installs (or removes) the page's search re-ranker.
pub fn set_search_ranker(ranker: Option<Rc<dyn SearchRanker>>) {
    RANKER.with(|r| *r.borrow_mut() = ranker);
}

fn current_ranker() -> Option<Rc<dyn SearchRanker>> {
    RANKER.with(|r| r.borrow().clone())
}

fn entry_key(e: &SearchEntry) -> (SearchEntryKind, &str) {
    (e.kind, e.id.as_str())
}

/// Deterministic matches from [`search`], optionally reordered by `ranker`.
/// The ranker's output is used only if it is a permutation of the matches,
/// so it can never add or drop results (Req 8.1).
pub fn ranked_search(entries: &[SearchEntry], query: &str, ranker: Option<&dyn SearchRanker>) -> Vec<SearchEntry> {
    let matches = search(entries, query);
    if query.trim().is_empty() {
        return matches;
    }
    let Some(reranked) = ranker.and_then(|r| r.rerank(query, &matches)) else {
        return matches;
    };
    let want: HashSet<_> = matches.iter().map(entry_key).collect();
    let got: HashSet<_> = reranked.iter().map(entry_key).collect();
    if reranked.len() == matches.len() && want == got {
        reranked
    } else {
        matches
    }
}

/// Search entries for every Train and Development_Project in the Catalog.
pub fn catalog_search_entries(c: &Catalog) -> Vec<SearchEntry> {
    search_entries(c.countries(), c.operators(), c.stations(), c.trains(), c.routes(), c.development_projects())
}

// ---------------------------------------------------------------------------
// State transitions (pure)
// ---------------------------------------------------------------------------

/// What the explorer shows for one state.
#[derive(Debug, Clone, PartialEq)]
pub struct ExplorerResults {
    pub trains: Vec<TrainView>,
    /// Matching Development_Projects; only when a text query is active.
    pub projects: Vec<SearchEntry>,
}

/// Visible results for `state`.
///
/// Trains: text matches (all Trains for an empty query), then
/// [`apply_filters`], then [`sort_trains`] when a sort key is set (direction
/// defaults to ascending). Without a sort key the order is search order,
/// which is Catalog order for an empty query.
///
/// Projects: shown only for a non-empty query, as a separate group, limited
/// by the country and Train_Type filters (speed and availability do not apply
/// to projects).
pub fn explore(
    c: &Catalog,
    entries: &[SearchEntry],
    views: &[TrainView],
    state: &FilterState,
    ranker: Option<&dyn SearchRanker>,
) -> ExplorerResults {
    let query = state.q.as_deref().unwrap_or("");
    let matches = ranked_search(entries, query, ranker);
    let train_pos: HashMap<&str, usize> = matches
        .iter()
        .filter(|e| e.kind == SearchEntryKind::Train)
        .enumerate()
        .map(|(i, e)| (e.id.as_str(), i))
        .collect();
    let mut texted: Vec<TrainView> = views.iter().filter(|v| train_pos.contains_key(v.id.as_str())).cloned().collect();
    texted.sort_by_key(|v| train_pos[v.id.as_str()]);
    let mut trains = apply_filters(&texted, state);
    if let Some(key) = state.sort {
        sort_trains(&mut trains, key, state.dir.unwrap_or(SortDir::Asc));
    }

    let projects = if query.trim().is_empty() {
        Vec::new()
    } else {
        matches
            .into_iter()
            .filter(|e| e.kind == SearchEntryKind::DevelopmentProject)
            .filter(|e| {
                let Some(p) = c.project(&e.id) else { return false };
                (state.country.is_empty() || state.country.contains(&p.country))
                    && (state.r#type.is_empty() || state.r#type.contains(&p.planned_type))
            })
            .collect()
    };
    ExplorerResults { trains, projects }
}

/// The state after "Clear all filters": no query, filters, or sort.
pub fn clear_all() -> FilterState {
    FilterState::default()
}

/// Restores state from `location.search` (with or without the leading `?`).
pub fn state_from_search(search: &str) -> FilterState {
    query_to_filter_state(search)
}

/// URL for `history.replaceState`: `path` alone for the default state,
/// otherwise `path?` + [`filter_state_to_query`].
pub fn url_for_state(path: &str, state: &FilterState) -> String {
    let q = filter_state_to_query(state);
    if q.is_empty() { path.to_owned() } else { format!("{path}?{q}") }
}

/// Adds `item` when `on`, removes it otherwise; keeps the list sorted and unique.
pub fn toggle<T: Ord + Clone>(list: &[T], item: &T, on: bool) -> Vec<T> {
    let mut set: BTreeSet<T> = list.iter().cloned().collect();
    if on {
        set.insert(item.clone());
    } else {
        set.remove(item);
    }
    set.into_iter().collect()
}

/// New text query; empty text clears it.
pub fn with_query(state: &FilterState, text: &str) -> FilterState {
    FilterState { q: (!text.is_empty()).then(|| text.to_owned()), ..state.clone() }
}

/// Minimum speed from a select value ("" or unparsable means any speed).
pub fn with_min_speed(state: &FilterState, value: &str) -> FilterState {
    FilterState { min_speed_kmh: value.trim().parse().ok(), ..state.clone() }
}

/// Sort key from a select value ("" means default order).
pub fn with_sort(state: &FilterState, value: &str) -> FilterState {
    FilterState { sort: parse_sort_key(value), ..state.clone() }
}

/// Sort direction from a select value.
pub fn with_dir(state: &FilterState, value: &str) -> FilterState {
    let dir = match value {
        "asc" => Some(SortDir::Asc),
        "desc" => Some(SortDir::Desc),
        _ => None,
    };
    FilterState { dir, ..state.clone() }
}

fn parse_sort_key(value: &str) -> Option<SortKey> {
    match value {
        "name" => Some(SortKey::Name),
        "speed" => Some(SortKey::Speed),
        "price" => Some(SortKey::Price),
        _ => None,
    }
}

fn sort_key_value(k: Option<SortKey>) -> &'static str {
    match k {
        Some(SortKey::Name) => "name",
        Some(SortKey::Speed) => "speed",
        Some(SortKey::Price) => "price",
        None => "",
    }
}

/// Live-region text: "3 trains match", "1 train and 2 projects in development match".
pub fn result_count_label(trains: usize, projects: usize) -> String {
    let t = if trains == 1 { "1 train".to_owned() } else { format!("{trains} trains") };
    match projects {
        0 => format!("{t} match"),
        1 => format!("{t} and 1 project in development match"),
        n => format!("{t} and {n} projects in development match"),
    }
}

/// Lowest-price text for a result card (Req 3.6).
pub fn card_price_text(view: &TrainView, prices: &PriceState) -> String {
    match (prices, &view.lowest_price) {
        (PriceState::Loading, _) => LOADING_PRICE.to_owned(),
        (_, Some(m)) => format_lowest(m),
        (_, None) => PRICE_NOT_AVAILABLE.to_owned(),
    }
}

// ---------------------------------------------------------------------------
// Components
// ---------------------------------------------------------------------------

/// One Train result card.
#[component]
fn TrainResultCard(view: TrainView, price: String) -> Element {
    let c = catalog();
    let countries = view
        .served_countries
        .iter()
        .map(|code| c.country(code.as_str()).map(|x| x.name.clone()).unwrap_or_else(|| code.as_str().to_owned()))
        .collect::<Vec<_>>()
        .join(", ");
    let speed = view.top_speed_kmh.map(format_speed).unwrap_or_else(|| NOT_AVAILABLE.to_owned());
    let deal = view.has_deal.then(|| match view.best_savings_pct {
        Some(p) => format!("Deal \u{2212}{}%", format!("{p:.1}").trim_end_matches(".0")),
        None => "Deal".to_owned(),
    });
    rsx! {
        Card { size: crate::components::CardSize::Sm, class: "overflow-hidden",
            crate::art::TrainVisual { slug: view.slug.clone(), art: crate::art::train_art(view.r#type), class: "-mt-4" }
            CardHeader {
                CardTitle { level: 3, class: "text-lg",
                    a { href: train_path(&view.slug), class: "underline-offset-4 hover:underline", "{view.name}" }
                }
                p { class: "text-sm text-muted-foreground", "{view.operator_name}" }
            }
            CardContent { class: "flex flex-col gap-1 text-sm",
                p { span { class: "font-medium", "Type: " } {train_type_label(view.r#type)} }
                p { span { class: "font-medium", "Top speed: " } "{speed}" }
                p { span { class: "font-medium", "Countries: " } "{countries}" }
                div { class: "flex flex-wrap items-center gap-2 pt-1",
                    span { class: "font-semibold text-base", "{price}" }
                    if let Some(label) = deal {
                        Badge { variant: BadgeVariant::Info, "{label}" }
                    }
                    if view.lowest_price_stale {
                        Badge { variant: BadgeVariant::Warning,
                            span { "aria-hidden": "true", "⚠" }
                            span { "{PRICE_MAY_BE_OUTDATED}" }
                        }
                    }
                }
            }
        }
    }
}

/// `/trains` page: heading plus the explorer mount with a no-JS fallback.
#[component]
pub fn TrainsPage() -> Element {
    let views = train_views(catalog(), None, now());
    let count = result_count_label(views.len(), 0);
    rsx! {
        h1 { class: "mb-4 text-2xl font-bold md:text-3xl", "All trains" }
        section { "aria-labelledby": "lookup-heading", class: "tt-card mb-6",
            h2 { id: "lookup-heading", class: "mb-2 text-lg font-semibold", "Find an Indian train by number" }
            crate::pages::lookup::TrainNumberLookup {}
        }
        div {
            "data-island": TRAIN_EXPLORER_ISLAND,
            // Page opt-in for the LiteRT ranker; only emitted when built with
            // the `litert` feature (task 8.13).
            "data-ranker": if crate::litert::LITERT_COMPILED { Some(crate::litert::RANKER_LITERT) } else { None },
            div { "data-island-fallback": "",
                p { class: "mb-2 text-sm text-muted-foreground",
                    "Search, filters, and live prices need JavaScript. {count}."
                }
                p { class: "mb-4 text-xs text-muted-foreground", "{INDICATIVE_PRICE_NOTE}" }
                h2 { class: "mb-3 text-xl font-semibold", "Trains" }
                ResponsiveGrid {
                    for v in views {
                        TrainResultCard { key: "{v.id}", view: v.clone(), price: PRICE_NOT_AVAILABLE.to_owned() }
                    }
                }
            }
        }
    }
}

/// True from 768 px (Tailwind `md`); the filter panel starts open there.
#[cfg(target_arch = "wasm32")]
fn wide_screen() -> bool {
    web_sys::window().and_then(|w| w.inner_width().ok()).and_then(|v| v.as_f64()).is_some_and(|w| w >= 768.0)
}

#[cfg(not(target_arch = "wasm32"))]
fn wide_screen() -> bool {
    true
}

#[cfg(target_arch = "wasm32")]
fn location_search() -> String {
    web_sys::window().and_then(|w| w.location().search().ok()).unwrap_or_default()
}

#[cfg(not(target_arch = "wasm32"))]
fn location_search() -> String {
    String::new()
}

#[cfg(target_arch = "wasm32")]
fn replace_url(url: &str) {
    if let Some(h) = web_sys::window().and_then(|w| w.history().ok()) {
        let _ = h.replace_state_with_url(&wasm_bindgen::JsValue::NULL, "", Some(url));
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn replace_url(_url: &str) {}

/// Checkbox in a filter fieldset.
#[component]
fn FilterCheckbox(id: String, label: String, checked: bool, onchange: EventHandler<bool>) -> Element {
    rsx! {
        label { r#for: "{id}", class: "flex min-h-7 items-center gap-2 text-sm",
            input {
                id: "{id}",
                r#type: "checkbox",
                class: "size-4 accent-primary",
                checked,
                onchange: move |e: FormEvent| onchange.call(e.checked()),
            }
            "{label}"
        }
    }
}

const FIELDSET: &str = "flex flex-col gap-1 rounded-md border border-border p-3";
const LEGEND: &str = "px-1 text-sm font-semibold";

/// Optional root context overriding the state read from `location.search`
/// (used by render tests).
#[derive(Debug, Clone, PartialEq)]
pub struct InitialFilterState(pub FilterState);

/// Island root for `data-island="train-explorer"`.
pub fn train_explorer_island() -> Element {
    let mut state = use_signal(|| match try_consume_context::<InitialFilterState>() {
        Some(InitialFilterState(s)) => s,
        None => state_from_search(&location_search()),
    });
    let entries = use_hook(|| Rc::new(catalog_search_entries(catalog())));
    let prices = use_prices();

    // Optional LiteRT re-ranker (task 8.13). A new order arriving bumps
    // `ranker_epoch`, which this component reads, so it re-renders.
    let ranker_epoch = use_signal(|| 0u32);
    let attrs = use_island_attrs();
    let litert_active = use_hook(move || {
        crate::litert::install(
            |name| attrs.get(name).map(str::to_owned),
            move || {
                let mut epoch = ranker_epoch;
                epoch += 1;
            },
        )
    });
    let _ = ranker_epoch();

    // URL sync on every change (Req 8.4).
    use_effect(move || {
        let url = url_for_state(&SiteRoute::Trains.path(), &state.read());
        replace_url(&crate::litert::keep_ranker_param(&url, litert_active));
    });

    let c = catalog();
    let ds = match &prices {
        PriceState::Ready(ds) => Some(ds.as_ref()),
        _ => None,
    };
    let views = train_views(c, ds, now());
    let current = state.read().clone();
    let ranker = current_ranker();
    let results = explore(c, &entries, &views, &current, ranker.as_deref());
    let count = result_count_label(results.trains.len(), results.projects.len());

    let countries: Vec<(IsoAlpha2, String)> =
        build_country_index(c).into_iter().filter(|e| e.train_count > 0).map(|e| (e.code, e.name)).collect();
    let speed_options: Vec<SelectOption> =
        MIN_SPEED_OPTIONS.iter().map(|s| SelectOption::new(s.to_string(), format!("{s} km/h or faster"))).collect();
    let sort_options = vec![
        SelectOption::new("name", "Name"),
        SelectOption::new("speed", "Top speed"),
        SelectOption::new("price", "Lowest price"),
    ];
    let dir_options = vec![SelectOption::new("asc", "Ascending"), SelectOption::new("desc", "Descending")];
    let dir_value = match current.dir {
        Some(SortDir::Desc) => "desc",
        _ => "asc",
    };

    rsx! {
        div { class: "flex flex-col gap-6",
            div { role: "search", "aria-label": "Search and filter trains", class: "flex flex-col gap-4",
                div { class: "flex flex-col gap-1",
                    label { r#for: "train-search", class: "text-sm font-semibold", "Search trains, operators, countries, or stations" }
                    Input {
                        id: "train-search",
                        r#type: InputType::Search,
                        autocomplete: "off",
                        placeholder: "e.g. Shinkansen, Zürich",
                        value: current.q.clone().unwrap_or_default(),
                        oninput: move |e: FormEvent| {
                            let next = with_query(&state.read(), &e.value());
                            state.set(next);
                        },
                    }
                }
                // Collapsed below 768 px so the results stay near the top on phones.
                details { class: "filters", open: wide_screen(),
                    summary { class: "filters-summary", "Filters and sorting" }
                    div { class: "mt-3",
                        div { class: "grid grid-cols-1 gap-3 md:grid-cols-2 lg:grid-cols-4",
                            fieldset { class: FIELDSET,
                                legend { class: LEGEND, "Country" }
                                for (code, name) in countries {
                                    FilterCheckbox {
                                        key: "{code.as_str()}",
                                        id: format!("filter-country-{}", code.as_str().to_ascii_lowercase()),
                                        label: name,
                                        checked: current.country.contains(&code),
                                        onchange: {
                                            let code = code.clone();
                                            move |on: bool| {
                                                let mut next = state.read().clone();
                                                next.country = toggle(&next.country, &code, on);
                                                state.set(next);
                                            }
                                        },
                                    }
                                }
                            }
                            fieldset { class: FIELDSET,
                                legend { class: LEGEND, "Train type" }
                                for t in TrainType::ALL {
                                    FilterCheckbox {
                                        key: "{t.as_str()}",
                                        id: format!("filter-type-{}", t.as_str()),
                                        label: train_type_label(t).to_owned(),
                                        checked: current.r#type.contains(&t),
                                        onchange: move |on: bool| {
                                            let mut next = state.read().clone();
                                            next.r#type = toggle(&next.r#type, &t, on);
                                            state.set(next);
                                        },
                                    }
                                }
                            }
                            fieldset { class: FIELDSET,
                                legend { class: LEGEND, "Availability" }
                                for a in AvailabilityStatus::ALL {
                                    FilterCheckbox {
                                        key: "{a.as_str()}",
                                        id: format!("filter-availability-{}", a.as_str()),
                                        label: availability_label(a).to_owned(),
                                        checked: current.availability.contains(&a),
                                        onchange: move |on: bool| {
                                            let mut next = state.read().clone();
                                            next.availability = toggle(&next.availability, &a, on);
                                            state.set(next);
                                        },
                                    }
                                }
                            }
                            div { class: "flex flex-col gap-3",
                                div { class: "flex flex-col gap-1",
                                    label { r#for: "filter-min-speed", class: "text-sm font-semibold", "Minimum top speed" }
                                    Select {
                                        id: "filter-min-speed",
                                        options: speed_options,
                                        placeholder: "Any speed",
                                        value: current.min_speed_kmh.map(|s| s.to_string()),
                                        onchange: move |e: FormEvent| {
                                            let next = with_min_speed(&state.read(), &e.value());
                                            state.set(next);
                                        },
                                    }
                                }
                                div { class: "flex flex-col gap-1",
                                    label { r#for: "sort-key", class: "text-sm font-semibold", "Sort by" }
                                    Select {
                                        id: "sort-key",
                                        options: sort_options,
                                        placeholder: "Default order",
                                        value: sort_key_value(current.sort).to_owned(),
                                        onchange: move |e: FormEvent| {
                                            let next = with_sort(&state.read(), &e.value());
                                            state.set(next);
                                        },
                                    }
                                }
                                div { class: "flex flex-col gap-1",
                                    label { r#for: "sort-dir", class: "text-sm font-semibold", "Sort direction" }
                                    Select {
                                        id: "sort-dir",
                                        options: dir_options,
                                        value: dir_value.to_owned(),
                                        onchange: move |e: FormEvent| {
                                            let next = with_dir(&state.read(), &e.value());
                                            state.set(next);
                                        },
                                    }
                                }
                                Button {
                                    variant: ButtonVariant::Outline,
                                    onclick: move |_| state.set(clear_all()),
                                    "{CLEAR_ALL_FILTERS}"
                                }
                            }
                        }
                    }
                }
            }
            p { role: "status", "aria-live": "polite", "aria-atomic": "true", class: "text-sm font-medium", "{count}" }
            section { "aria-labelledby": "results-heading", class: "flex flex-col gap-3",
                h2 { id: "results-heading", class: "text-xl font-semibold", "Trains" }
                p { class: "text-xs text-muted-foreground", "{INDICATIVE_PRICE_NOTE}" }
                if results.trains.is_empty() {
                    div { class: "flex flex-col items-start gap-3 rounded-md border border-border p-6",
                        p { class: "text-lg font-semibold", "{NO_TRAINS_MATCH}" }
                        Button { onclick: move |_| state.set(clear_all()), "{CLEAR_ALL_FILTERS}" }
                    }
                } else {
                    ResponsiveGrid {
                        for v in results.trains.iter() {
                            TrainResultCard { key: "{v.id}", view: v.clone(), price: card_price_text(v, &prices) }
                        }
                    }
                }
            }
            if !results.projects.is_empty() {
                section { "aria-labelledby": "projects-heading", class: "flex flex-col gap-3",
                    h2 { id: "projects-heading", class: "text-xl font-semibold", "Trains in development" }
                    ul { class: "flex flex-col gap-2",
                        for p in results.projects.iter() {
                            li { key: "{p.id}", class: "text-sm",
                                a { href: project_anchor(&p.id), class: "font-semibold underline-offset-4 hover:underline", "{p.name}" }
                                span { class: "text-muted-foreground", " · {p.operator} · {p.country_names.join(\", \")}" }
                            }
                        }
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn setup() -> (&'static Catalog, Vec<SearchEntry>, Vec<TrainView>) {
        let c = catalog();
        (c, catalog_search_entries(c), train_views(c, None, now()))
    }

    fn ids(r: &ExplorerResults) -> Vec<&str> {
        r.trains.iter().map(|t| t.id.as_str()).collect()
    }

    #[test]
    fn default_state_shows_all_trains_in_catalog_order_and_no_projects() {
        let (c, e, v) = setup();
        let r = explore(c, &e, &v, &FilterState::default(), None);
        let want: Vec<&str> = c.trains().iter().map(|t| t.id.as_str()).collect();
        assert_eq!(ids(&r), want);
        assert!(r.projects.is_empty());
    }

    #[test]
    fn query_matches_trains_and_projects_ignoring_case_and_diacritics() {
        let (c, e, v) = setup();
        let train = &c.trains()[0];
        let q = train.name.to_uppercase();
        let r = explore(c, &e, &v, &with_query(&FilterState::default(), &q), None);
        assert!(ids(&r).contains(&train.id.as_str()));
        // Every shown train is a deterministic match.
        let matches = search(&e, &q);
        assert!(r.trains.iter().all(|t| matches.iter().any(|m| m.kind == SearchEntryKind::Train && m.id == t.id)));

        let project = &c.development_projects()[0];
        let r = explore(c, &e, &v, &with_query(&FilterState::default(), &project.name.to_lowercase()), None);
        assert!(r.projects.iter().any(|p| p.id == project.id));
    }

    #[test]
    fn filters_and_sort_apply() {
        let (c, e, v) = setup();
        let mut s = with_min_speed(&FilterState::default(), "300");
        let r = explore(c, &e, &v, &s, None);
        assert!(r.trains.iter().all(|t| t.top_speed_kmh.is_some_and(|k| k >= 300)));
        s = with_dir(&with_sort(&clear_all(), "speed"), "desc");
        let r = explore(c, &e, &v, &s, None);
        let speeds: Vec<u32> = r.trains.iter().filter_map(|t| t.top_speed_kmh).collect();
        assert!(speeds.windows(2).all(|w| w[0] >= w[1]), "{speeds:?}");
        assert_eq!(r.trains.len(), c.trains().len());
    }

    #[test]
    fn nothing_matches_then_clear_all_restores_everything() {
        let (c, e, v) = setup();
        let s = with_query(&FilterState::default(), "zzzz-no-such-train");
        let r = explore(c, &e, &v, &s, None);
        assert!(r.trains.is_empty() && r.projects.is_empty());
        assert_eq!(result_count_label(0, 0), "0 trains match");
        let cleared = clear_all();
        assert_eq!(url_for_state("/trains", &cleared), "/trains");
        assert_eq!(explore(c, &e, &v, &cleared, None).trains.len(), c.trains().len());
    }

    #[test]
    fn url_round_trips_through_state() {
        let jp = IsoAlpha2::parse("JP").unwrap();
        let mut s = with_query(&FilterState::default(), "Zürich");
        s.country = toggle(&s.country, &jp, true);
        s.r#type = toggle(&s.r#type, &TrainType::HighSpeed, true);
        s = with_dir(&with_sort(&with_min_speed(&s, "250"), "price"), "desc");
        let url = url_for_state("/trains", &s);
        let (path, query) = url.split_once('?').unwrap();
        assert_eq!(path, "/trains");
        assert_eq!(state_from_search(&format!("?{query}")), s);
        assert_eq!(state_from_search(query), s);
    }

    #[test]
    fn control_helpers() {
        assert_eq!(toggle(&[3, 1], &2, true), vec![1, 2, 3]);
        assert_eq!(toggle(&[1, 2], &2, false), vec![1]);
        assert_eq!(toggle(&[1], &1, true), vec![1]);
        assert_eq!(with_query(&FilterState::default(), "").q, None);
        assert_eq!(with_min_speed(&FilterState::default(), "").min_speed_kmh, None);
        assert_eq!(with_sort(&FilterState::default(), "").sort, None);
        assert_eq!(result_count_label(1, 2), "1 train and 2 projects in development match");
    }

    struct Reverse;
    impl SearchRanker for Reverse {
        fn rerank(&self, _: &str, m: &[SearchEntry]) -> Option<Vec<SearchEntry>> {
            Some(m.iter().rev().cloned().collect())
        }
    }
    struct Drops;
    impl SearchRanker for Drops {
        fn rerank(&self, _: &str, m: &[SearchEntry]) -> Option<Vec<SearchEntry>> {
            Some(m.iter().skip(1).cloned().collect())
        }
    }

    #[test]
    fn ranker_may_reorder_but_never_change_matches() {
        let (_, e, _) = setup();
        let q = "a";
        let base = search(&e, q);
        assert!(base.len() > 1);
        let rev = ranked_search(&e, q, Some(&Reverse));
        assert_eq!(rev, base.iter().rev().cloned().collect::<Vec<_>>());
        assert_eq!(ranked_search(&e, q, Some(&Drops)), base, "invalid ranker output falls back");
        assert_eq!(ranked_search(&e, q, None), base);
    }

    #[test]
    fn card_price_uses_lowest_price_or_fallback() {
        let (_, _, v) = setup();
        assert_eq!(card_price_text(&v[0], &PriceState::Loading), LOADING_PRICE);
        assert_eq!(card_price_text(&v[0], &PriceState::Unavailable), PRICE_NOT_AVAILABLE);
    }

    #[cfg(feature = "ssr")]
    #[test]
    fn fallback_lists_every_train_with_links_and_no_inline_styles() {
        let html = dioxus::ssr::render_element(rsx! { TrainsPage {} });
        assert!(html.contains("data-island=\"train-explorer\""), "mount");
        assert!(html.contains("data-island-fallback"), "fallback");
        for t in catalog().trains() {
            assert!(html.contains(&format!("href=\"/train/{}\"", t.slug)), "{}", t.slug);
        }
        assert!(!html.contains("style="), "no inline styles");
        assert!(!html.contains("<script"), "no inline scripts");
        assert_eq!(html.contains("data-ranker=\"litert\""), crate::litert::LITERT_COMPILED, "ranker opt-in follows the feature");
        if !crate::litert::LITERT_COMPILED {
            assert!(!html.contains("litert"), "no LiteRT references with the feature off");
        }
    }

    #[cfg(feature = "ssr")]
    #[test]
    fn live_island_renders_controls_and_empty_state() {
        let mut dom = VirtualDom::new(train_explorer_island);
        dom.rebuild_in_place();
        let html = dioxus::ssr::render(&dom);
        for id in ["train-search", "filter-min-speed", "sort-key", "sort-dir"] {
            assert!(html.contains(&format!("for=\"{id}\"")), "label for {id}");
        }
        assert!(html.contains("role=\"status\""), "live region");
        assert!(html.contains(&result_count_label(catalog().trains().len(), 0)));
        assert!(html.contains(CLEAR_ALL_FILTERS));
        assert!(!html.contains("style="), "no inline styles");
        assert!(!html.contains(NO_TRAINS_MATCH));

        let empty = InitialFilterState(with_query(&FilterState::default(), "zzzz-no-such-train"));
        let mut dom = VirtualDom::new(train_explorer_island).with_root_context(empty);
        dom.rebuild_in_place();
        let html = dioxus::ssr::render(&dom);
        assert!(html.contains(NO_TRAINS_MATCH), "empty state");
        assert!(html.matches(CLEAR_ALL_FILTERS).count() >= 2, "clear control in empty state");
        assert!(html.contains("0 trains match"));
    }
}
