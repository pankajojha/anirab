//! MCP server handler and tool router.
//!
//! Tools: `search_trains`, `get_country`, `get_train`, `list_deals`,
//! `list_in_development`. Each calls the same Core_Crate logic as the site
//! over [`TrainAtlas`] (Req 14.7) and maps results with `atlas_core::a2ui`
//! into a result built by [`crate::a2ui_map`] (Req 15.1). The `ui://`
//! renderer resource is served from [`crate::resources`], and every tool's
//! `_meta` references it (`ui.resourceUri`, `openai/outputTemplate`; Req 14.10).

use std::collections::HashSet;
use std::sync::Arc;

use atlas_core::a2ui::{
    availability_label, country_to_a2ui, deals_to_a2ui, projects_to_a2ui, train_detail_to_a2ui, train_type_label,
    trains_to_a2ui, A2uiError,
};
use atlas_core::deals::select_deals_page;
use atlas_core::filters::{apply_filters, train_views, TrainView};
use atlas_core::schema::{
    AvailabilityStatus, DevelopmentProject, FilterState, IsoAlpha2, PriceDataset, SortDir, SortKey, TrainType,
};
use atlas_core::search::{search, search_entries, SearchEntryKind};
use atlas_core::sort::{sort_projects_by_completion, sort_trains};
use chrono::{DateTime, Utc};
use rmcp::handler::server::router::tool::ToolRouter;
use rmcp::handler::server::wrapper::Parameters;
use rmcp::model::{
    CallToolResult, Implementation, ListResourceTemplatesResult, ListResourcesResult, PaginatedRequestParams,
    ReadResourceRequestParams, ReadResourceResponse, ServerCapabilities, ServerConfig,
};
use rmcp::service::RequestContext;
use rmcp::schemars::JsonSchema;
use rmcp::{tool, tool_handler, tool_router, ErrorData, RoleServer, ServerHandler};
use serde::Deserialize;

use crate::a2ui_map::{a2ui_result, extend_list, tool_error};
use crate::resources;
use crate::state::TrainAtlas;

pub const SERVER_NAME: &str = "train-atlas";

/// Names of every tool, in registration order.
pub const TOOL_NAMES: [&str; 5] = ["search_trains", "get_country", "get_train", "list_deals", "list_in_development"];

const INSTRUCTIONS: &str = "World Train Atlas: passenger trains by country with type, top speed, \
features, service classes, indicative prices, deals, and trains in development. Prices are \
indicative; the final fare is set on the operator website.";

/// Maximum number of items named in a plain-text summary.
const SUMMARY_ITEMS: usize = 10;

// ---------------------------------------------------------------------------
// Arguments
// ---------------------------------------------------------------------------

/// Train_Type filter values.
#[derive(Debug, Clone, Copy, Deserialize, JsonSchema)]
#[schemars(crate = "rmcp::schemars")]
#[serde(rename_all = "snake_case")]
pub enum TrainTypeArg {
    HighSpeed,
    Intercity,
    Regional,
    Sleeper,
    Luxury,
    Maglev,
    Commuter,
    Heritage,
}

impl From<TrainTypeArg> for TrainType {
    fn from(t: TrainTypeArg) -> Self {
        match t {
            TrainTypeArg::HighSpeed => TrainType::HighSpeed,
            TrainTypeArg::Intercity => TrainType::Intercity,
            TrainTypeArg::Regional => TrainType::Regional,
            TrainTypeArg::Sleeper => TrainType::Sleeper,
            TrainTypeArg::Luxury => TrainType::Luxury,
            TrainTypeArg::Maglev => TrainType::Maglev,
            TrainTypeArg::Commuter => TrainType::Commuter,
            TrainTypeArg::Heritage => TrainType::Heritage,
        }
    }
}

/// Availability_Status filter values.
#[derive(Debug, Clone, Copy, Deserialize, JsonSchema)]
#[schemars(crate = "rmcp::schemars")]
#[serde(rename_all = "snake_case")]
pub enum AvailabilityArg {
    Available,
    Limited,
    SoldOut,
    Unknown,
}

impl From<AvailabilityArg> for AvailabilityStatus {
    fn from(a: AvailabilityArg) -> Self {
        match a {
            AvailabilityArg::Available => AvailabilityStatus::Available,
            AvailabilityArg::Limited => AvailabilityStatus::Limited,
            AvailabilityArg::SoldOut => AvailabilityStatus::SoldOut,
            AvailabilityArg::Unknown => AvailabilityStatus::Unknown,
        }
    }
}

#[derive(Debug, Clone, Copy, Deserialize, JsonSchema)]
#[schemars(crate = "rmcp::schemars")]
#[serde(rename_all = "snake_case")]
pub enum SortKeyArg {
    Name,
    Speed,
    Price,
}

#[derive(Debug, Clone, Copy, Deserialize, JsonSchema)]
#[schemars(crate = "rmcp::schemars")]
#[serde(rename_all = "snake_case")]
pub enum SortDirArg {
    Asc,
    Desc,
}

#[derive(Debug, Clone, Default, Deserialize, JsonSchema)]
#[schemars(crate = "rmcp::schemars")]
#[serde(default, deny_unknown_fields)]
pub struct SearchArgs {
    /// Free text matched against train or project name, operator, country,
    /// and station names, ignoring case and accents. Omit to list all.
    pub q: Option<String>,
    /// ISO 3166-1 alpha-2 country codes, e.g. ["JP", "FR"]. Matches any.
    pub country: Vec<String>,
    /// Train types. Matches any.
    #[serde(rename = "type")]
    pub r#type: Vec<TrainTypeArg>,
    /// Minimum top speed in km/h.
    pub min_speed_kmh: Option<u32>,
    /// Availability statuses. Matches any. Excludes trains in development.
    pub availability: Vec<AvailabilityArg>,
    /// Sort key for operating trains. Default: catalog order.
    pub sort: Option<SortKeyArg>,
    /// Sort direction. Default: asc for name and price, desc for speed.
    pub dir: Option<SortDirArg>,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[schemars(crate = "rmcp::schemars")]
#[serde(deny_unknown_fields)]
pub struct CountryArgs {
    /// ISO 3166-1 alpha-2 country code, e.g. "JP" (case-insensitive).
    pub code: String,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[schemars(crate = "rmcp::schemars")]
#[serde(deny_unknown_fields)]
pub struct TrainArgs {
    /// Train slug, e.g. "shinkansen-n700s", as returned by search_trains.
    pub slug: String,
}

// ---------------------------------------------------------------------------
// Server
// ---------------------------------------------------------------------------

/// One handler instance per request (stateless); the state is shared.
#[derive(Clone)]
pub struct AtlasServer {
    state: Arc<TrainAtlas>,
    tool_router: ToolRouter<Self>,
}

impl AtlasServer {
    pub fn new(state: Arc<TrainAtlas>) -> Self {
        Self { state, tool_router: Self::tool_router() }
    }

    pub fn state(&self) -> &TrainAtlas {
        &self.state
    }

    /// Catalog country for a user-supplied code, case-insensitive.
    fn resolve_country(&self, code: &str) -> Result<IsoAlpha2, String> {
        let upper = code.trim().to_ascii_uppercase();
        IsoAlpha2::parse(&upper)
            .ok()
            .filter(|c| self.state.catalog().country(c.as_str()).is_some())
            .ok_or_else(|| format!("Unknown country code `{}`", code.trim()))
    }
}

fn a2ui_error_text(e: &A2uiError) -> String {
    match e {
        A2uiError::UnknownCountry(c) => format!("Unknown country code `{c}`"),
        A2uiError::UnknownTrain(s) => format!("Unknown train slug `{s}`"),
    }
}

fn price_suffix(t: &TrainView) -> String {
    match &t.lowest_price {
        Some(p) => format!(", from {} {:.2}", p.currency, p.amount),
        None => String::new(),
    }
}

fn train_line(t: &TrainView) -> String {
    let speed = t.top_speed_kmh.map(|s| format!(", {s} km/h")).unwrap_or_default();
    format!("- {} ({}, {}{speed}{}) [slug: {}]", t.name, t.operator_name, train_type_label(t.r#type), price_suffix(t), t.slug)
}

fn project_line(p: &DevelopmentProject) -> String {
    format!("- {} ({}, in development)", p.name, p.country)
}

fn summarize(head: String, lines: Vec<String>, priced: bool) -> String {
    let total = lines.len();
    let mut out = head;
    for l in lines.into_iter().take(SUMMARY_ITEMS) {
        out.push('\n');
        out.push_str(&l);
    }
    if total > SUMMARY_ITEMS {
        out.push_str(&format!("\n…and {} more.", total - SUMMARY_ITEMS));
    }
    out.push_str(if priced {
        "\nPrices are indicative; the final fare is set on the operator website."
    } else {
        "\nPrices are temporarily unavailable."
    });
    out
}

/// Default direction: speed sorts fastest first, others ascending.
fn default_dir(key: SortKey) -> SortDir {
    match key {
        SortKey::Speed => SortDir::Desc,
        SortKey::Name | SortKey::Price => SortDir::Asc,
    }
}

#[tool_router]
impl AtlasServer {
    #[tool(
        description = "Search operating trains and trains in development by free text (name, operator, \
country, station), country codes, train type, minimum top speed, and availability. Returns train cards \
with indicative lowest prices and deal badges.",
        annotations(title = "Search trains", read_only_hint = true, destructive_hint = false, idempotent_hint = true, open_world_hint = false),
        meta = resources::tool_meta("Searching trains…", "Trains found")
    )]
    async fn search_trains(&self, Parameters(args): Parameters<SearchArgs>) -> Result<CallToolResult, ErrorData> {
        let mut countries = Vec::with_capacity(args.country.len());
        for c in &args.country {
            match self.resolve_country(c) {
                Ok(code) => countries.push(code),
                Err(msg) => return Ok(tool_error(msg)),
            }
        }
        let filter = FilterState {
            q: args.q.clone(),
            country: countries,
            r#type: args.r#type.iter().map(|&t| t.into()).collect(),
            min_speed_kmh: args.min_speed_kmh,
            availability: args.availability.iter().map(|&a| a.into()).collect(),
            sort: None,
            dir: None,
        };
        let prices = self.state.prices();
        Ok(self.search_result(&filter, args.sort, args.dir, prices.as_ref().as_ref(), Utc::now()))
    }

    #[tool(
        description = "Get all operating trains and trains in development for one country by ISO 3166-1 \
alpha-2 code (e.g. JP, FR, IN).",
        annotations(title = "Get country", read_only_hint = true, destructive_hint = false, idempotent_hint = true, open_world_hint = false),
        meta = resources::tool_meta("Loading country…", "Country loaded")
    )]
    async fn get_country(&self, Parameters(args): Parameters<CountryArgs>) -> Result<CallToolResult, ErrorData> {
        let code = match self.resolve_country(&args.code) {
            Ok(c) => c,
            Err(msg) => return Ok(tool_error(msg)),
        };
        let catalog = self.state.catalog();
        let prices = self.state.prices();
        let ds = prices.as_ref().as_ref();
        let now = Utc::now();
        let payload = match country_to_a2ui(&code, catalog, ds, now) {
            Ok(p) => p,
            Err(e) => return Ok(tool_error(a2ui_error_text(&e))),
        };
        let country_name = catalog.country(code.as_str()).map(|c| c.name.clone()).unwrap_or_default();
        let views: Vec<TrainView> =
            train_views(catalog, ds, now).into_iter().filter(|t| t.served_countries.contains(&code)).collect();
        let projects: Vec<&DevelopmentProject> =
            catalog.development_projects().iter().filter(|p| p.country == code).collect();
        let head = format!(
            "{country_name} ({code}): {} trains, {} in development.",
            views.len(),
            projects.len()
        );
        let lines = views.iter().map(train_line).chain(projects.iter().map(|p| project_line(p))).collect();
        Ok(a2ui_result(&payload, summarize(head, lines, ds.is_some())))
    }

    #[tool(
        description = "Get full details of one train by slug: operator, type, top speed, features, service \
classes, routes with stations, current indicative prices and availability, and the official booking link.",
        annotations(title = "Get train", read_only_hint = true, destructive_hint = false, idempotent_hint = true, open_world_hint = false),
        meta = resources::tool_meta("Loading train details…", "Train details loaded")
    )]
    async fn get_train(&self, Parameters(args): Parameters<TrainArgs>) -> Result<CallToolResult, ErrorData> {
        let slug = args.slug.trim().to_ascii_lowercase();
        if slug.is_empty() {
            return Err(ErrorData::invalid_params("slug must be non-empty", None));
        }
        let catalog = self.state.catalog();
        let prices = self.state.prices();
        let ds = prices.as_ref().as_ref();
        let now = Utc::now();
        let payload = match train_detail_to_a2ui(&slug, catalog, ds, now) {
            Ok(p) => p,
            Err(_) => return Ok(tool_error(format!("Unknown train slug `{}`", args.slug.trim()))),
        };
        let view = train_views(catalog, ds, now).into_iter().find(|t| t.slug == slug);
        let summary = match view {
            Some(t) => {
                let avail: Vec<&str> = t.availability.iter().map(|&a| availability_label(a)).collect();
                let deal = if t.has_deal { " Deal available." } else { "" };
                summarize(
                    format!("{}\nAvailability: {}.{deal}", train_line(&t).trim_start_matches("- "), avail.join(", ")),
                    vec![],
                    ds.is_some(),
                )
            }
            None => String::new(),
        };
        Ok(a2ui_result(&payload, summary))
    }

    #[tool(
        description = "List current fare deals (fresh prices well below the 30-day median, or operator \
promotions), highest savings first.",
        annotations(title = "List deals", read_only_hint = true, destructive_hint = false, idempotent_hint = true, open_world_hint = false),
        meta = resources::tool_meta("Finding deals…", "Deals found")
    )]
    async fn list_deals(&self) -> Result<CallToolResult, ErrorData> {
        let catalog = self.state.catalog();
        let prices = self.state.prices();
        let ds = prices.as_ref().as_ref();
        let now = Utc::now();
        let deals = ds.map(|ds| select_deals_page(ds, now)).unwrap_or_default();
        let payload = deals_to_a2ui(&deals, Some(catalog), now);
        let lines = deals
            .iter()
            .map(|p| {
                let r = &p.record;
                let train = catalog
                    .index()
                    .train_for_route(&r.route_id)
                    .and_then(|id| catalog.train(id))
                    .map(|t| t.name.clone())
                    .unwrap_or_else(|| r.route_id.clone());
                let savings = p.savings_pct.map(|s| format!(" (−{s:.0}%)")).unwrap_or_else(|| " (promotion)".into());
                format!("- {train}, {}: {} {:.2}{savings}", r.service_class_id, r.currency, r.min)
            })
            .collect();
        let head = format!("{} current deals.", deals.len());
        Ok(a2ui_result(&payload, summarize(head, lines, ds.is_some())))
    }

    #[tool(
        description = "List trains and rail lines in development (announced, under construction, testing, \
delayed) with construction start and planned completion dates, earliest completion first.",
        annotations(title = "List trains in development", read_only_hint = true, destructive_hint = false, idempotent_hint = true, open_world_hint = false),
        meta = resources::tool_meta("Loading trains in development…", "Trains in development loaded")
    )]
    async fn list_in_development(&self) -> Result<CallToolResult, ErrorData> {
        let catalog = self.state.catalog();
        let mut projects = catalog.development_projects().to_vec();
        sort_projects_by_completion(&mut projects);
        let payload = projects_to_a2ui(&projects, catalog);
        let mut summary = format!("{} trains in development, earliest planned completion first.", projects.len());
        for p in projects.iter().take(SUMMARY_ITEMS) {
            let done = atlas_core::format::format_project_date(p.planned_completion.as_ref());
            summary.push_str(&format!("\n- {} ({}): planned completion {done}", p.name, p.country));
        }
        if projects.len() > SUMMARY_ITEMS {
            summary.push_str(&format!("\n…and {} more.", projects.len() - SUMMARY_ITEMS));
        }
        Ok(a2ui_result(&payload, summary))
    }
}

impl AtlasServer {
    /// `search_trains` logic: text search over Trains and
    /// Development_Projects, structured filters, optional sort.
    pub fn search_result(
        &self,
        filter: &FilterState,
        sort: Option<SortKeyArg>,
        dir: Option<SortDirArg>,
        ds: Option<&PriceDataset>,
        now: DateTime<Utc>,
    ) -> CallToolResult {
        let catalog = self.state.catalog();
        let entries = search_entries(
            catalog.countries(),
            catalog.operators(),
            catalog.stations(),
            catalog.trains(),
            catalog.routes(),
            catalog.development_projects(),
        );
        let hits = search(&entries, filter.q.as_deref().unwrap_or(""));
        let ids = |kind: SearchEntryKind| -> HashSet<String> {
            hits.iter().filter(|e| e.kind == kind).map(|e| e.id.clone()).collect()
        };
        let (train_ids, project_ids) = (ids(SearchEntryKind::Train), ids(SearchEntryKind::DevelopmentProject));

        let views: Vec<TrainView> =
            train_views(catalog, ds, now).into_iter().filter(|t| train_ids.contains(&t.id)).collect();
        let mut trains = apply_filters(&views, filter);
        if let Some(key) = sort {
            let key = match key {
                SortKeyArg::Name => SortKey::Name,
                SortKeyArg::Speed => SortKey::Speed,
                SortKeyArg::Price => SortKey::Price,
            };
            let dir = match dir {
                Some(SortDirArg::Asc) => SortDir::Asc,
                Some(SortDirArg::Desc) => SortDir::Desc,
                None => default_dir(key),
            };
            sort_trains(&mut trains, key, dir);
        }

        // Projects have no prices, so an availability filter excludes them.
        let mut projects: Vec<DevelopmentProject> = catalog
            .development_projects()
            .iter()
            .filter(|p| project_ids.contains(&p.id))
            .filter(|p| filter.country.is_empty() || filter.country.contains(&p.country))
            .filter(|p| filter.r#type.is_empty() || filter.r#type.contains(&p.planned_type))
            .filter(|p| filter.min_speed_kmh.is_none_or(|m| p.planned_top_speed_kmh.is_some_and(|s| s >= m)))
            .filter(|_| filter.availability.is_empty())
            .cloned()
            .collect();
        sort_projects_by_completion(&mut projects);

        let mut payload = trains_to_a2ui(&trains, ds, now);
        if !projects.is_empty() {
            let cards = projects_to_a2ui(&projects, catalog).root.children;
            let heading = format!("{} · {} in development", count_text(trains.len()), projects.len());
            payload = extend_list(payload, cards, heading);
        }

        let head = if trains.is_empty() && projects.is_empty() {
            "No trains match.".to_owned()
        } else {
            format!("{}, {} in development.", count_text(trains.len()), projects.len())
        };
        let lines = trains.iter().map(train_line).chain(projects.iter().map(project_line)).collect();
        a2ui_result(&payload, summarize(head, lines, ds.is_some()))
    }
}

fn count_text(n: usize) -> String {
    match n {
        1 => "1 train".to_owned(),
        n => format!("{n} trains"),
    }
}

#[tool_handler(router = self.tool_router)]
impl ServerHandler for AtlasServer {
    fn get_info(&self) -> ServerConfig {
        let capabilities = ServerCapabilities::builder()
            .enable_extensions_with(resources::ui_extension_capability())
            .enable_resources()
            .enable_tools()
            .build();
        ServerConfig::new(capabilities)
            .with_server_info(
                Implementation::new(SERVER_NAME, env!("CARGO_PKG_VERSION")).with_title("World Train Atlas"),
            )
            .with_instructions(INSTRUCTIONS)
    }

    async fn list_resources(
        &self,
        _request: Option<PaginatedRequestParams>,
        _context: RequestContext<RoleServer>,
    ) -> Result<ListResourcesResult, ErrorData> {
        Ok(ListResourcesResult::with_all_items(resources::list()))
    }

    async fn list_resource_templates(
        &self,
        _request: Option<PaginatedRequestParams>,
        _context: RequestContext<RoleServer>,
    ) -> Result<ListResourceTemplatesResult, ErrorData> {
        Ok(ListResourceTemplatesResult::with_all_items(vec![]))
    }

    async fn read_resource(
        &self,
        request: ReadResourceRequestParams,
        _context: RequestContext<RoleServer>,
    ) -> Result<ReadResourceResponse, ErrorData> {
        resources::read(&request.uri).map(Into::into).ok_or_else(|| {
            ErrorData::resource_not_found(
                format!("Unknown resource `{}`", request.uri),
                Some(serde_json::json!({ "uri": request.uri })),
            )
        })
    }
}
