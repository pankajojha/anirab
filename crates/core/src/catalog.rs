//! Catalog validation and lookups.
//!
//! `validate_catalog` turns a [`RawCatalog`] (already field-checked by serde)
//! into a [`Catalog`] whose cross-entry references all resolve. Every
//! violation is collected, not just the first, and each formats as
//! `collection/id: field -> problem` (Req 11.2, 11.3).

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use crate::schema::{
    is_valid_latitude, is_valid_longitude, Country, DevelopmentProject, IsoAlpha2, Operator, RawCatalog,
    Route, Station, Train,
};

// ---------------------------------------------------------------------------
// Errors
// ---------------------------------------------------------------------------

/// What is wrong with one field of one catalog entry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CatalogErrorKind {
    /// The field names an id that does not exist in `target` (a collection name).
    MissingReference { target: &'static str, id: String },
    /// Another entry in the same collection already uses this id or slug.
    Duplicate { value: String },
    /// A route lists fewer than two stations.
    TooFewStations { count: usize },
    /// `route.train_id` names a train that does not list the route in `route_ids`,
    /// or a train lists a route that belongs to another train.
    NotBackReferenced { other: String },
    /// A development project and a train do not link to each other (Req 4.7).
    LinkMismatch { other: String },
    /// A field value is outside its allowed form.
    InvalidValue { message: String },
}

/// One catalog violation, naming the entry, the field, and the problem.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CatalogError {
    /// Collection name as in `data/catalog/` (for example `trains`, `development-projects`).
    pub collection: &'static str,
    /// Id (or code) of the offending entry.
    pub id: String,
    /// Field holding the bad value; array fields include the index, e.g. `route_ids[1]`.
    pub field: String,
    pub kind: CatalogErrorKind,
}

impl fmt::Display for CatalogError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}/{}: {} -> ", self.collection, self.id, self.field)?;
        match &self.kind {
            CatalogErrorKind::MissingReference { target, id } => {
                write!(f, "missing reference `{id}` in {target}")
            }
            CatalogErrorKind::Duplicate { value } => write!(f, "duplicate value `{value}`"),
            CatalogErrorKind::TooFewStations { count } => {
                write!(f, "route needs at least 2 stations, found {count}")
            }
            CatalogErrorKind::NotBackReferenced { other } => {
                write!(f, "not back-referenced by `{other}`")
            }
            CatalogErrorKind::LinkMismatch { other } => write!(f, "`{other}` does not link back"),
            CatalogErrorKind::InvalidValue { message } => write!(f, "{message}"),
        }
    }
}

impl std::error::Error for CatalogError {}

// ---------------------------------------------------------------------------
// Index and validated catalog
// ---------------------------------------------------------------------------

/// Owned id lookups over a validated catalog. Positions refer to the
/// collections of the [`Catalog`] it was built from. Self-contained, so the
/// Refresh_Job can hold it without the full catalog.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CatalogIndex {
    countries: BTreeMap<String, usize>,
    operators: BTreeMap<String, usize>,
    stations: BTreeMap<String, usize>,
    trains: BTreeMap<String, usize>,
    train_slugs: BTreeMap<String, usize>,
    routes: BTreeMap<String, usize>,
    projects: BTreeMap<String, usize>,
    project_slugs: BTreeMap<String, usize>,
    /// route id -> train id.
    route_train: BTreeMap<String, String>,
    /// train id -> service class ids.
    service_classes: BTreeMap<String, BTreeSet<String>>,
}

impl CatalogIndex {
    /// Builds lookups keeping the first occurrence of each id.
    fn build(raw: &RawCatalog) -> Self {
        fn positions<T>(items: &[T], key: impl Fn(&T) -> &str) -> BTreeMap<String, usize> {
            let mut m = BTreeMap::new();
            for (i, item) in items.iter().enumerate() {
                m.entry(key(item).to_owned()).or_insert(i);
            }
            m
        }
        let mut service_classes: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
        for t in &raw.trains {
            service_classes
                .entry(t.id.clone())
                .or_default()
                .extend(t.service_classes.iter().map(|c| c.id.clone()));
        }
        CatalogIndex {
            countries: positions(&raw.countries, |c| c.code.as_str()),
            operators: positions(&raw.operators, |o| &o.id),
            stations: positions(&raw.stations, |s| &s.id),
            trains: positions(&raw.trains, |t| &t.id),
            train_slugs: positions(&raw.trains, |t| &t.slug),
            routes: positions(&raw.routes, |r| &r.id),
            projects: positions(&raw.development_projects, |p| &p.id),
            project_slugs: positions(&raw.development_projects, |p| &p.slug),
            route_train: raw
                .routes
                .iter()
                .map(|r| (r.id.clone(), r.train_id.clone()))
                .collect(),
            service_classes,
        }
    }

    pub fn has_country(&self, code: &str) -> bool {
        self.countries.contains_key(code)
    }
    pub fn has_operator(&self, id: &str) -> bool {
        self.operators.contains_key(id)
    }
    pub fn has_station(&self, id: &str) -> bool {
        self.stations.contains_key(id)
    }
    pub fn has_train(&self, id: &str) -> bool {
        self.trains.contains_key(id)
    }
    pub fn has_route(&self, id: &str) -> bool {
        self.routes.contains_key(id)
    }
    pub fn has_project(&self, id: &str) -> bool {
        self.projects.contains_key(id)
    }

    /// Train that runs `route_id`.
    pub fn train_for_route(&self, route_id: &str) -> Option<&str> {
        self.route_train.get(route_id).map(String::as_str)
    }

    /// Service class ids offered by `train_id`.
    pub fn service_classes_for_train(&self, train_id: &str) -> Option<&BTreeSet<String>> {
        self.service_classes.get(train_id)
    }

    /// True when the route exists and its train offers `service_class_id`.
    pub fn route_has_service_class(&self, route_id: &str, service_class_id: &str) -> bool {
        self.train_for_route(route_id)
            .and_then(|t| self.service_classes.get(t))
            .is_some_and(|classes| classes.contains(service_class_id))
    }

    /// All route ids, sorted.
    pub fn route_ids(&self) -> impl Iterator<Item = &str> {
        self.routes.keys().map(String::as_str)
    }
}

/// A catalog whose references all resolve and whose ids and slugs are unique.
/// Only [`validate_catalog`] builds one.
#[derive(Debug, Clone, PartialEq)]
pub struct Catalog {
    raw: RawCatalog,
    index: CatalogIndex,
}

impl Catalog {
    pub fn countries(&self) -> &[Country] {
        &self.raw.countries
    }
    pub fn operators(&self) -> &[Operator] {
        &self.raw.operators
    }
    pub fn stations(&self) -> &[Station] {
        &self.raw.stations
    }
    pub fn trains(&self) -> &[Train] {
        &self.raw.trains
    }
    pub fn routes(&self) -> &[Route] {
        &self.raw.routes
    }
    pub fn development_projects(&self) -> &[DevelopmentProject] {
        &self.raw.development_projects
    }
    pub fn index(&self) -> &CatalogIndex {
        &self.index
    }
    pub fn raw(&self) -> &RawCatalog {
        &self.raw
    }
    pub fn into_raw(self) -> RawCatalog {
        self.raw
    }

    pub fn country(&self, code: &str) -> Option<&Country> {
        self.index.countries.get(code).map(|&i| &self.raw.countries[i])
    }
    pub fn operator(&self, id: &str) -> Option<&Operator> {
        self.index.operators.get(id).map(|&i| &self.raw.operators[i])
    }
    pub fn station(&self, id: &str) -> Option<&Station> {
        self.index.stations.get(id).map(|&i| &self.raw.stations[i])
    }
    pub fn train(&self, id: &str) -> Option<&Train> {
        self.index.trains.get(id).map(|&i| &self.raw.trains[i])
    }
    pub fn train_by_slug(&self, slug: &str) -> Option<&Train> {
        self.index.train_slugs.get(slug).map(|&i| &self.raw.trains[i])
    }
    pub fn route(&self, id: &str) -> Option<&Route> {
        self.index.routes.get(id).map(|&i| &self.raw.routes[i])
    }
    pub fn project(&self, id: &str) -> Option<&DevelopmentProject> {
        self.index.projects.get(id).map(|&i| &self.raw.development_projects[i])
    }
    pub fn project_by_slug(&self, slug: &str) -> Option<&DevelopmentProject> {
        self.index
            .project_slugs
            .get(slug)
            .map(|&i| &self.raw.development_projects[i])
    }
}

// ---------------------------------------------------------------------------
// Validation
// ---------------------------------------------------------------------------

const COUNTRIES: &str = "countries";
const OPERATORS: &str = "operators";
const STATIONS: &str = "stations";
const TRAINS: &str = "trains";
const ROUTES: &str = "routes";
const PROJECTS: &str = "development-projects";

fn is_slug(s: &str) -> bool {
    !s.is_empty()
        && s.split('-')
            .all(|part| !part.is_empty() && part.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit()))
}

struct Errors(Vec<CatalogError>);

impl Errors {
    fn push(&mut self, collection: &'static str, id: &str, field: impl Into<String>, kind: CatalogErrorKind) {
        self.0.push(CatalogError { collection, id: id.to_owned(), field: field.into(), kind });
    }

    fn missing(&mut self, collection: &'static str, id: &str, field: impl Into<String>, target: &'static str, missing: &str) {
        self.push(
            collection,
            id,
            field,
            CatalogErrorKind::MissingReference { target, id: missing.to_owned() },
        );
    }

    fn invalid(&mut self, collection: &'static str, id: &str, field: &str, message: String) {
        self.push(collection, id, field, CatalogErrorKind::InvalidValue { message });
    }

    /// Reports every value seen more than once.
    fn unique<'a, T: 'a>(
        &mut self,
        collection: &'static str,
        field: &str,
        items: impl IntoIterator<Item = &'a T>,
        id: impl Fn(&'a T) -> &'a str,
        value: impl Fn(&'a T) -> &'a str,
    ) {
        let mut seen = BTreeSet::new();
        for item in items {
            let v = value(item);
            if !seen.insert(v.to_owned()) {
                self.push(collection, id(item), field, CatalogErrorKind::Duplicate { value: v.to_owned() });
            }
        }
    }
}

/// Checks every cross-entry rule of the catalog and returns all violations.
///
/// Rules: ids unique per collection and slugs unique among trains and among
/// projects; every country, operator, station, route, train, and project
/// reference resolves; each route's train lists it and each train's routes
/// belong to it; routes have at least two stations; `former_project_id` and
/// `in_service_train_id` link back to each other when both sides are set;
/// station coordinates are WGS84; slugs, ISO numeric codes, and currency
/// codes have the documented form.
pub fn validate_catalog(raw: &RawCatalog) -> Result<Catalog, Vec<CatalogError>> {
    let idx = CatalogIndex::build(raw);
    let mut e = Errors(Vec::new());

    // Uniqueness.
    e.unique(COUNTRIES, "code", &raw.countries, |c| c.code.as_str(), |c| c.code.as_str());
    e.unique(OPERATORS, "id", &raw.operators, |o| &o.id, |o| &o.id);
    e.unique(STATIONS, "id", &raw.stations, |s| &s.id, |s| &s.id);
    e.unique(TRAINS, "id", &raw.trains, |t| &t.id, |t| &t.id);
    e.unique(TRAINS, "slug", &raw.trains, |t| &t.id, |t| &t.slug);
    e.unique(ROUTES, "id", &raw.routes, |r| &r.id, |r| &r.id);
    e.unique(PROJECTS, "id", &raw.development_projects, |p| &p.id, |p| &p.id);
    e.unique(PROJECTS, "slug", &raw.development_projects, |p| &p.id, |p| &p.slug);

    for c in &raw.countries {
        if !(c.iso_numeric.len() == 3 && c.iso_numeric.bytes().all(|b| b.is_ascii_digit())) {
            e.invalid(COUNTRIES, c.code.as_str(), "iso_numeric", format!("`{}` is not a 3-digit code", c.iso_numeric));
        }
    }

    for o in &raw.operators {
        for (i, c) in o.countries.iter().enumerate() {
            if !idx.has_country(c.as_str()) {
                e.missing(OPERATORS, &o.id, format!("countries[{i}]"), COUNTRIES, c.as_str());
            }
        }
    }

    for s in &raw.stations {
        if !idx.has_country(s.country.as_str()) {
            e.missing(STATIONS, &s.id, "country", COUNTRIES, s.country.as_str());
        }
        if !is_valid_latitude(s.lat) {
            e.invalid(STATIONS, &s.id, "lat", format!("latitude {} is outside -90..=90", s.lat));
        }
        if !is_valid_longitude(s.lon) {
            e.invalid(STATIONS, &s.id, "lon", format!("longitude {} is outside -180..=180", s.lon));
        }
    }

    for t in &raw.trains {
        if !is_slug(&t.slug) {
            e.invalid(TRAINS, &t.id, "slug", format!("`{}` is not a lowercase hyphenated slug", t.slug));
        }
        if !(t.primary_currency.len() == 3 && t.primary_currency.bytes().all(|b| b.is_ascii_uppercase())) {
            e.invalid(TRAINS, &t.id, "primary_currency", format!("`{}` is not a 3-letter currency code", t.primary_currency));
        }
        if !idx.has_operator(&t.operator_id) {
            e.missing(TRAINS, &t.id, "operator_id", OPERATORS, &t.operator_id);
        }
        for (i, c) in t.served_countries.iter().enumerate() {
            if !idx.has_country(c.as_str()) {
                e.missing(TRAINS, &t.id, format!("served_countries[{i}]"), COUNTRIES, c.as_str());
            }
        }
        for (i, r) in t.route_ids.iter().enumerate() {
            match idx.train_for_route(r) {
                None => e.missing(TRAINS, &t.id, format!("route_ids[{i}]"), ROUTES, r),
                Some(owner) if owner != t.id => e.push(
                    TRAINS,
                    &t.id,
                    format!("route_ids[{i}]"),
                    CatalogErrorKind::NotBackReferenced { other: format!("{ROUTES}/{r}") },
                ),
                Some(_) => {}
            }
        }
        e.unique(TRAINS, "service_classes.id", &t.service_classes, |_| &t.id, |c| &c.id);
        if let Some(p) = &t.former_project_id {
            match idx.projects.get(p).map(|&i| &raw.development_projects[i]) {
                None => e.missing(TRAINS, &t.id, "former_project_id", PROJECTS, p),
                Some(proj) => {
                    if proj.in_service_train_id.as_deref().is_some_and(|back| back != t.id) {
                        e.push(
                            TRAINS,
                            &t.id,
                            "former_project_id",
                            CatalogErrorKind::LinkMismatch { other: format!("{PROJECTS}/{p}") },
                        );
                    }
                }
            }
        }
    }

    for r in &raw.routes {
        match idx.trains.get(&r.train_id).map(|&i| &raw.trains[i]) {
            None => e.missing(ROUTES, &r.id, "train_id", TRAINS, &r.train_id),
            Some(t) if !t.route_ids.contains(&r.id) => e.push(
                ROUTES,
                &r.id,
                "train_id",
                CatalogErrorKind::NotBackReferenced { other: format!("{TRAINS}/{}", t.id) },
            ),
            Some(_) => {}
        }
        if r.station_ids.len() < 2 {
            e.push(ROUTES, &r.id, "station_ids", CatalogErrorKind::TooFewStations { count: r.station_ids.len() });
        }
        for (i, s) in r.station_ids.iter().enumerate() {
            if !idx.has_station(s) {
                e.missing(ROUTES, &r.id, format!("station_ids[{i}]"), STATIONS, s);
            }
        }
    }

    for p in &raw.development_projects {
        if !is_slug(&p.slug) {
            e.invalid(PROJECTS, &p.id, "slug", format!("`{}` is not a lowercase hyphenated slug", p.slug));
        }
        if !idx.has_country(p.country.as_str()) {
            e.missing(PROJECTS, &p.id, "country", COUNTRIES, p.country.as_str());
        }
        for (i, s) in p.station_ids.iter().flatten().enumerate() {
            if !idx.has_station(s) {
                e.missing(PROJECTS, &p.id, format!("station_ids[{i}]"), STATIONS, s);
            }
        }
        if let Some(t) = &p.in_service_train_id {
            match idx.trains.get(t).map(|&i| &raw.trains[i]) {
                None => e.missing(PROJECTS, &p.id, "in_service_train_id", TRAINS, t),
                Some(train) => {
                    if train.former_project_id.as_deref() != Some(p.id.as_str()) {
                        e.push(
                            PROJECTS,
                            &p.id,
                            "in_service_train_id",
                            CatalogErrorKind::LinkMismatch { other: format!("{TRAINS}/{t}") },
                        );
                    }
                }
            }
        }
    }

    if e.0.is_empty() {
        Ok(Catalog { raw: raw.clone(), index: idx })
    } else {
        Err(e.0)
    }
}

// ---------------------------------------------------------------------------
// Slugs
// ---------------------------------------------------------------------------

/// Slug returned for names that contain no ASCII letters or digits.
pub const FALLBACK_SLUG: &str = "item";

/// Turns a display name into a URL-safe slug matching
/// `^[a-z0-9]+(-[a-z0-9]+)*$`, the form `validate_catalog` accepts (Req 2.1).
///
/// The name is folded with [`crate::search::normalize_text`] (lowercase,
/// diacritics stripped), then every run of characters other than ASCII
/// letters and digits becomes one hyphen, with no leading or trailing
/// hyphen. Names with no ASCII alphanumerics yield [`FALLBACK_SLUG`].
pub fn slugify(name: &str) -> String {
    let folded = crate::search::normalize_text(name);
    let mut out = String::with_capacity(folded.len());
    let mut pending_hyphen = false;
    for c in folded.chars() {
        if c.is_ascii_lowercase() || c.is_ascii_digit() {
            if pending_hyphen && !out.is_empty() {
                out.push('-');
            }
            pending_hyphen = false;
            out.push(c);
        } else {
            pending_hyphen = true;
        }
    }
    if out.is_empty() {
        FALLBACK_SLUG.to_owned()
    } else {
        out
    }
}

/// Slugifies each name and makes the results unique within the list.
///
/// The first occurrence of a slug keeps it; later collisions get the
/// smallest suffix `-2`, `-3`, … that is not already taken. Output order
/// matches input order and every slug matches the [`slugify`] format.
pub fn unique_slugs<S: AsRef<str>>(names: &[S]) -> Vec<String> {
    let mut taken: BTreeSet<String> = BTreeSet::new();
    names
        .iter()
        .map(|n| {
            let base = slugify(n.as_ref());
            let mut slug = base.clone();
            let mut k = 2u32;
            while taken.contains(&slug) {
                slug = format!("{base}-{k}");
                k += 1;
            }
            taken.insert(slug.clone());
            slug
        })
        .collect()
}

// ---------------------------------------------------------------------------
// Country index and grouping
// ---------------------------------------------------------------------------

/// One row of the country index (Req 1.1, 1.2, 6.1).
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct CountryIndexEntry {
    pub code: IsoAlpha2,
    pub name: String,
    pub flag: String,
    /// Trains whose `served_countries` include this country.
    pub train_count: usize,
    /// Development_Projects whose `country` is this country.
    pub project_count: usize,
}

/// Every country referenced by at least one Train's `served_countries` or
/// one Development_Project's `country`, with counts of each, sorted by
/// country name and then code.
///
/// A Train listing the same country twice counts once. Countries in the
/// catalog with no Trains or projects are omitted.
pub fn build_country_index(catalog: &Catalog) -> Vec<CountryIndexEntry> {
    let mut counts: BTreeMap<&str, (usize, usize)> = BTreeMap::new();
    for t in catalog.trains() {
        let unique: BTreeSet<&str> = t.served_countries.iter().map(IsoAlpha2::as_str).collect();
        for c in unique {
            counts.entry(c).or_default().0 += 1;
        }
    }
    for p in catalog.development_projects() {
        counts.entry(p.country.as_str()).or_default().1 += 1;
    }
    let mut out: Vec<CountryIndexEntry> = counts
        .into_iter()
        .filter_map(|(code, (train_count, project_count))| {
            catalog.country(code).map(|c| CountryIndexEntry {
                code: c.code.clone(),
                name: c.name.clone(),
                flag: c.flag.clone(),
                train_count,
                project_count,
            })
        })
        .collect();
    out.sort_by(|a, b| a.name.cmp(&b.name).then_with(|| a.code.cmp(&b.code)));
    out
}

/// Trains and Development_Projects for one country, each in catalog order
/// (Req 1.4, 1.5).
///
/// Req 1.4 lists Trains "whose Operator runs service in that country". The
/// catalog records that per Train in `served_countries`, which is more
/// precise than `Operator.countries` (an operator such as SNCF runs many
/// services, not all of which reach every country it operates in), so a
/// Train is included iff its `served_countries` contains `code`. A
/// Development_Project is included iff its `country` equals `code`.
pub fn group_by_country<'a>(
    catalog: &'a Catalog,
    code: &IsoAlpha2,
) -> (Vec<&'a Train>, Vec<&'a DevelopmentProject>) {
    let trains = catalog
        .trains()
        .iter()
        .filter(|t| t.served_countries.contains(code))
        .collect();
    let projects = catalog
        .development_projects()
        .iter()
        .filter(|p| &p.country == code)
        .collect();
    (trains, projects)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::schema::{HttpsUrl, ProjectStatus, ServiceClass, TrainType};
    use chrono::NaiveDate;

    fn cc(s: &str) -> IsoAlpha2 {
        IsoAlpha2::parse(s).unwrap()
    }

    fn url() -> HttpsUrl {
        HttpsUrl::parse("https://example.com/").unwrap()
    }

    fn date() -> NaiveDate {
        NaiveDate::from_ymd_opt(2025, 1, 15).unwrap()
    }

    fn station(id: &str, country: &str) -> Station {
        Station { id: id.into(), name: id.to_uppercase(), country: cc(country), lat: 35.0, lon: 139.0 }
    }

    fn train(id: &str, routes: &[&str]) -> Train {
        Train {
            id: id.into(),
            slug: id.into(),
            name: id.into(),
            operator_id: "jrc".into(),
            r#type: TrainType::HighSpeed,
            served_countries: vec![cc("JP")],
            top_speed_kmh: Some(285),
            introduced_year: Some(2020),
            features: vec![],
            service_classes: vec![ServiceClass {
                id: "std".into(),
                name: "Standard".into(),
                description: "Standard car".into(),
                amenities: vec![],
            }],
            comfort: None,
            route_ids: routes.iter().map(|r| r.to_string()).collect(),
            booking_url: None,
            primary_currency: "JPY".into(),
            former_project_id: None,
            source_url: url(),
            last_verified: date(),
        }
    }

    fn route(id: &str, train_id: &str, stations: &[&str]) -> Route {
        Route {
            id: id.into(),
            train_id: train_id.into(),
            station_ids: stations.iter().map(|s| s.to_string()).collect(),
            typical_duration_min: Some(150),
        }
    }

    fn project(id: &str) -> DevelopmentProject {
        DevelopmentProject {
            id: id.into(),
            slug: id.into(),
            name: id.into(),
            country: cc("JP"),
            sponsor: "JR Central".into(),
            planned_type: TrainType::Maglev,
            planned_top_speed_kmh: Some(505),
            endpoints: ["Shinagawa".into(), "Nagoya".into()],
            station_ids: Some(vec!["tyo".into(), "ngo".into()]),
            status: ProjectStatus::UnderConstruction,
            construction_start: None,
            planned_completion: None,
            original_planned_completion: None,
            project_url: None,
            in_service_train_id: None,
            source_url: url(),
            last_verified: date(),
        }
    }

    fn valid() -> RawCatalog {
        RawCatalog {
            countries: vec![
                Country { code: cc("JP"), name: "Japan".into(), iso_numeric: "392".into(), flag: "🇯🇵".into() },
                Country { code: cc("FR"), name: "France".into(), iso_numeric: "250".into(), flag: "🇫🇷".into() },
            ],
            operators: vec![Operator {
                id: "jrc".into(),
                name: "JR Central".into(),
                homepage_url: url(),
                countries: vec![cc("JP")],
            }],
            stations: vec![station("tyo", "JP"), station("ngo", "JP"), station("osa", "JP")],
            trains: vec![train("n700s", &["tokaido"])],
            routes: vec![route("tokaido", "n700s", &["tyo", "ngo", "osa"])],
            development_projects: vec![project("chuo")],
        }
    }

    fn errors(raw: &RawCatalog) -> Vec<CatalogError> {
        validate_catalog(raw).expect_err("catalog should be rejected")
    }

    fn only(raw: &RawCatalog) -> CatalogError {
        let errs = errors(raw);
        assert_eq!(errs.len(), 1, "expected one error, got {errs:#?}");
        errs.into_iter().next().unwrap()
    }

    fn missing(target: &'static str, id: &str) -> CatalogErrorKind {
        CatalogErrorKind::MissingReference { target, id: id.into() }
    }

    #[test]
    fn valid_catalog_builds_index_and_lookups() {
        let cat = validate_catalog(&valid()).unwrap();
        let idx = cat.index();
        assert!(idx.has_country("JP") && idx.has_operator("jrc") && idx.has_station("osa"));
        assert!(idx.has_train("n700s") && idx.has_route("tokaido") && idx.has_project("chuo"));
        assert_eq!(idx.train_for_route("tokaido"), Some("n700s"));
        assert!(idx.route_has_service_class("tokaido", "std"));
        assert!(!idx.route_has_service_class("tokaido", "green"));
        assert!(!idx.route_has_service_class("nowhere", "std"));
        assert_eq!(cat.train_by_slug("n700s").unwrap().id, "n700s");
        assert_eq!(cat.project_by_slug("chuo").unwrap().id, "chuo");
        assert_eq!(cat.station("ngo").unwrap().name, "NGO");
        assert_eq!(cat.route("tokaido").unwrap().station_ids.len(), 3);
        assert_eq!(cat.country("FR").unwrap().name, "France");
        assert!(cat.train("missing").is_none());
    }

    #[test]
    fn empty_catalog_is_valid() {
        assert!(validate_catalog(&RawCatalog::default()).is_ok());
    }

    #[test]
    fn display_names_entry_field_and_missing_reference() {
        let mut raw = valid();
        raw.trains[0].operator_id = "sncf".into();
        let err = only(&raw);
        assert_eq!(err.to_string(), "trains/n700s: operator_id -> missing reference `sncf` in operators");
    }

    #[test]
    fn unknown_operator() {
        let mut raw = valid();
        raw.trains[0].operator_id = "ghost".into();
        let err = only(&raw);
        assert_eq!((err.collection, err.id.as_str(), err.field.as_str()), (TRAINS, "n700s", "operator_id"));
        assert_eq!(err.kind, missing(OPERATORS, "ghost"));
    }

    #[test]
    fn unknown_country_in_each_referencing_collection() {
        let mut raw = valid();
        raw.operators[0].countries.push(cc("XX"));
        raw.stations[0].country = cc("XX");
        raw.trains[0].served_countries.push(cc("XX"));
        raw.development_projects[0].country = cc("XX");
        let errs = errors(&raw);
        let got: Vec<_> = errs.iter().map(|e| (e.collection, e.id.as_str(), e.field.as_str())).collect();
        assert_eq!(
            got,
            vec![
                (OPERATORS, "jrc", "countries[1]"),
                (STATIONS, "tyo", "country"),
                (TRAINS, "n700s", "served_countries[1]"),
                (PROJECTS, "chuo", "country"),
            ]
        );
        assert!(errs.iter().all(|e| e.kind == missing(COUNTRIES, "XX")));
    }

    #[test]
    fn unknown_route_in_train() {
        let mut raw = valid();
        raw.trains[0].route_ids.push("ghost".into());
        let err = only(&raw);
        assert_eq!(err.field, "route_ids[1]");
        assert_eq!(err.kind, missing(ROUTES, "ghost"));
    }

    #[test]
    fn unknown_station_in_route_and_project() {
        let mut raw = valid();
        raw.routes[0].station_ids[1] = "ghost".into();
        raw.development_projects[0].station_ids = Some(vec!["tyo".into(), "nowhere".into()]);
        let errs = errors(&raw);
        assert_eq!(errs.len(), 2);
        assert_eq!((errs[0].collection, errs[0].field.as_str()), (ROUTES, "station_ids[1]"));
        assert_eq!(errs[0].kind, missing(STATIONS, "ghost"));
        assert_eq!((errs[1].collection, errs[1].field.as_str()), (PROJECTS, "station_ids[1]"));
        assert_eq!(errs[1].kind, missing(STATIONS, "nowhere"));
    }

    #[test]
    fn route_with_unknown_train() {
        let mut raw = valid();
        raw.routes.push(route("orphan", "ghost", &["tyo", "ngo"]));
        let err = only(&raw);
        assert_eq!((err.collection, err.id.as_str(), err.field.as_str()), (ROUTES, "orphan", "train_id"));
        assert_eq!(err.kind, missing(TRAINS, "ghost"));
    }

    #[test]
    fn route_not_listed_by_its_train() {
        let mut raw = valid();
        raw.routes.push(route("extra", "n700s", &["tyo", "osa"]));
        let err = only(&raw);
        assert_eq!((err.collection, err.id.as_str()), (ROUTES, "extra"));
        assert_eq!(err.kind, CatalogErrorKind::NotBackReferenced { other: "trains/n700s".into() });
    }

    #[test]
    fn train_listing_another_trains_route() {
        let mut raw = valid();
        raw.trains.push(train("hikari", &["tokaido"]));
        let err = only(&raw);
        assert_eq!((err.collection, err.id.as_str(), err.field.as_str()), (TRAINS, "hikari", "route_ids[0]"));
        assert_eq!(err.kind, CatalogErrorKind::NotBackReferenced { other: "routes/tokaido".into() });
    }

    #[test]
    fn route_with_fewer_than_two_stations() {
        let mut raw = valid();
        raw.routes[0].station_ids = vec!["tyo".into()];
        let err = only(&raw);
        assert_eq!(err.field, "station_ids");
        assert_eq!(err.kind, CatalogErrorKind::TooFewStations { count: 1 });
    }

    #[test]
    fn duplicate_ids_and_slugs() {
        let mut raw = valid();
        raw.countries.push(raw.countries[0].clone());
        raw.operators.push(raw.operators[0].clone());
        raw.stations.push(station("tyo", "JP"));
        let mut t2 = train("n700a", &[]);
        t2.slug = "n700s".into();
        raw.trains.push(t2);
        raw.routes.push(raw.routes[0].clone());
        let mut p2 = project("chuo");
        p2.slug = "chuo-2".into();
        raw.development_projects.push(p2);
        let mut p3 = project("chuo-3");
        p3.slug = "chuo".into();
        raw.development_projects.push(p3);

        let got: Vec<_> = errors(&raw)
            .into_iter()
            .filter(|e| matches!(e.kind, CatalogErrorKind::Duplicate { .. }))
            .map(|e| (e.collection, e.id, e.field))
            .collect();
        let want: Vec<(&str, String, String)> = vec![
            (COUNTRIES, "JP".into(), "code".into()),
            (OPERATORS, "jrc".into(), "id".into()),
            (STATIONS, "tyo".into(), "id".into()),
            (TRAINS, "n700a".into(), "slug".into()),
            (ROUTES, "tokaido".into(), "id".into()),
            (PROJECTS, "chuo".into(), "id".into()),
            (PROJECTS, "chuo-3".into(), "slug".into()),
        ];
        assert_eq!(got, want);
    }

    #[test]
    fn duplicate_service_class_within_train() {
        let mut raw = valid();
        let c = raw.trains[0].service_classes[0].clone();
        raw.trains[0].service_classes.push(c);
        let err = only(&raw);
        assert_eq!(err.field, "service_classes.id");
        assert_eq!(err.kind, CatalogErrorKind::Duplicate { value: "std".into() });
    }

    #[test]
    fn former_project_and_in_service_train_must_resolve() {
        let mut raw = valid();
        raw.trains[0].former_project_id = Some("ghost-project".into());
        raw.development_projects[0].in_service_train_id = Some("ghost-train".into());
        let errs = errors(&raw);
        assert_eq!(errs.len(), 2);
        assert_eq!(errs[0].field, "former_project_id");
        assert_eq!(errs[0].kind, missing(PROJECTS, "ghost-project"));
        assert_eq!(errs[1].field, "in_service_train_id");
        assert_eq!(errs[1].kind, missing(TRAINS, "ghost-train"));
    }

    #[test]
    fn project_in_service_links_back_to_train() {
        let mut raw = valid();
        raw.trains[0].former_project_id = Some("chuo".into());
        raw.development_projects[0].in_service_train_id = Some("n700s".into());
        assert!(validate_catalog(&raw).is_ok());

        // Train links to the project, project names a different train.
        let mut raw2 = raw.clone();
        raw2.trains.push(train("l0", &[]));
        raw2.development_projects[0].in_service_train_id = Some("l0".into());
        let errs = errors(&raw2);
        assert_eq!(errs.len(), 2, "{errs:#?}");
        assert_eq!(errs[0].kind, CatalogErrorKind::LinkMismatch { other: "development-projects/chuo".into() });
        assert_eq!(errs[1].kind, CatalogErrorKind::LinkMismatch { other: "trains/l0".into() });

        // Project names a train that does not link back.
        let mut raw3 = valid();
        raw3.development_projects[0].in_service_train_id = Some("n700s".into());
        let err = only(&raw3);
        assert_eq!((err.collection, err.field.as_str()), (PROJECTS, "in_service_train_id"));
    }

    #[test]
    fn invalid_field_values() {
        let mut raw = valid();
        raw.countries[0].iso_numeric = "39".into();
        raw.stations[0].lat = 91.0;
        raw.stations[1].lon = f64::NAN;
        raw.trains[0].slug = "N700S".into();
        raw.trains[0].primary_currency = "yen".into();
        raw.development_projects[0].slug = "chuo--x".into();
        let got: Vec<_> = errors(&raw)
            .into_iter()
            .inspect(|e| assert!(matches!(e.kind, CatalogErrorKind::InvalidValue { .. }), "{e}"))
            .map(|e| (e.collection, e.field))
            .collect();
        let want: Vec<(&str, String)> = vec![
            (COUNTRIES, "iso_numeric".into()),
            (STATIONS, "lat".into()),
            (STATIONS, "lon".into()),
            (TRAINS, "slug".into()),
            (TRAINS, "primary_currency".into()),
            (PROJECTS, "slug".into()),
        ];
        assert_eq!(got, want);
    }

    #[test]
    fn collects_all_errors() {
        let mut raw = valid();
        raw.trains[0].operator_id = "ghost".into();
        raw.routes[0].station_ids = vec!["nowhere".into()];
        raw.development_projects[0].country = cc("XX");
        // operator, too few stations, missing station, missing country.
        assert_eq!(errors(&raw).len(), 4);
    }

    #[test]
    fn slugify_examples() {
        assert_eq!(slugify("Shinkansen N700S"), "shinkansen-n700s");
        assert_eq!(slugify("  Vande Bharat Express!! "), "vande-bharat-express");
        assert_eq!(slugify("TGV Lyria — Genève/Zürich"), "tgv-lyria-geneve-zurich");
        assert_eq!(slugify("İstanbul–Ankara YHT"), "istanbul-ankara-yht");
        assert_eq!(slugify("a__b--c"), "a-b-c");
        assert_eq!(slugify("東京"), FALLBACK_SLUG);
        assert_eq!(slugify(""), FALLBACK_SLUG);
        assert_eq!(slugify("---"), FALLBACK_SLUG);
    }

    #[test]
    fn slugify_output_passes_validator_slug_check() {
        for n in ["Eurostar e320", "Al Boraq", "Ōsaka Loop", "", "!!!", "ICE 4 (BR 412)", "東京 Express"] {
            let s = slugify(n);
            assert!(is_slug(&s), "{n:?} -> {s:?}");
        }
    }

    #[test]
    fn unique_slugs_dedupes_with_suffixes() {
        let got = unique_slugs(&["ICE", "ice", "ICE 2", "Ice", "東京", "大阪"]);
        assert_eq!(got, ["ice", "ice-2", "ice-2-2", "ice-3", "item", "item-2"]);
        assert!(got.iter().all(|s| is_slug(s)));
        let set: BTreeSet<_> = got.iter().collect();
        assert_eq!(set.len(), got.len());
    }

    fn multi_country() -> Catalog {
        let mut raw = valid();
        raw.countries.push(Country { code: cc("CH"), name: "Switzerland".into(), iso_numeric: "756".into(), flag: "🇨🇭".into() });
        raw.countries.push(Country { code: cc("DE"), name: "Germany".into(), iso_numeric: "276".into(), flag: "🇩🇪".into() });
        let mut lyria = train("lyria", &[]);
        lyria.served_countries = vec![cc("FR"), cc("CH"), cc("FR")];
        raw.trains.push(lyria);
        let mut tgv = train("tgv", &[]);
        tgv.served_countries = vec![cc("FR")];
        raw.trains.push(tgv);
        let mut fr_proj = project("lgv-sud");
        fr_proj.country = cc("FR");
        fr_proj.station_ids = None;
        raw.development_projects.push(fr_proj);
        validate_catalog(&raw).unwrap()
    }

    #[test]
    fn country_index_counts_and_order() {
        let idx = build_country_index(&multi_country());
        let got: Vec<_> = idx
            .iter()
            .map(|e| (e.code.as_str(), e.name.as_str(), e.train_count, e.project_count))
            .collect();
        // Germany has no entries and is omitted; Lyria lists FR twice but counts once.
        assert_eq!(
            got,
            [("FR", "France", 2, 1), ("JP", "Japan", 1, 1), ("CH", "Switzerland", 1, 0)]
        );
        assert_eq!(idx[0].flag, "🇫🇷");
    }

    #[test]
    fn country_index_of_empty_catalog_is_empty() {
        let cat = validate_catalog(&RawCatalog::default()).unwrap();
        assert!(build_country_index(&cat).is_empty());
    }

    #[test]
    fn group_by_country_is_exact_and_ordered() {
        let cat = multi_country();
        let ids = |(t, p): (Vec<&Train>, Vec<&DevelopmentProject>)| {
            (
                t.iter().map(|t| t.id.clone()).collect::<Vec<_>>(),
                p.iter().map(|p| p.id.clone()).collect::<Vec<_>>(),
            )
        };
        assert_eq!(ids(group_by_country(&cat, &cc("FR"))), (vec!["lyria".into(), "tgv".into()], vec!["lgv-sud".into()]));
        assert_eq!(ids(group_by_country(&cat, &cc("CH"))), (vec!["lyria".into()], vec![]));
        assert_eq!(ids(group_by_country(&cat, &cc("JP"))), (vec!["n700s".into()], vec!["chuo".into()]));
        assert_eq!(ids(group_by_country(&cat, &cc("DE"))), (vec![], vec![]));
        assert_eq!(ids(group_by_country(&cat, &cc("XX"))), (vec![], vec![]));
    }

    #[test]
    fn repository_catalog_validates() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data/catalog");
        let raw = RawCatalog::from_json_files(|name| {
            std::fs::read_to_string(dir.join(name)).map_err(|e| e.to_string())
        })
        .unwrap();
        if let Err(errs) = validate_catalog(&raw) {
            panic!("catalog errors:\n{}", errs.iter().map(ToString::to_string).collect::<Vec<_>>().join("\n"));
        }
    }
}
