//! Catalog, price, filter, and A2UI data types.
//!
//! Every type derives `serde` and `schemars`, so the same definitions drive
//! runtime parsing, Rust code, and the published JSON Schema in `schema/`.
//!
//! Field-level invariants that a type can enforce on its own are checked
//! during deserialization: `https` URLs, ISO 3166-1 alpha-2 codes, WGS84
//! coordinate ranges, comfort ratings 1..=5, and partial dates. Cross-entry
//! checks (references, uniqueness) belong to `validate_catalog`.

use std::fmt;

use chrono::{DateTime, NaiveDate, Utc};
use schemars::gen::SchemaGenerator;
use schemars::schema::{InstanceType, Metadata, NumberValidation, Schema, SchemaObject, StringValidation};
use schemars::JsonSchema;
use serde::{Deserialize, Deserializer, Serialize};

/// Media type of A2UI payloads returned by MCP tools.
pub const A2UI_MEDIA_TYPE: &str = "application/a2ui+json";

// ---------------------------------------------------------------------------
// Validation errors
// ---------------------------------------------------------------------------

/// Reason a single field value failed validation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FieldError {
    NotHttpsUrl(String),
    NotIsoAlpha2(String),
    ComfortOutOfRange(u8),
    LatitudeOutOfRange(String),
    LongitudeOutOfRange(String),
    InvalidPartialDate(String),
}

impl fmt::Display for FieldError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            FieldError::NotHttpsUrl(v) => write!(f, "`{v}` is not an https URL"),
            FieldError::NotIsoAlpha2(v) => {
                write!(f, "`{v}` is not an ISO 3166-1 alpha-2 code (two uppercase letters)")
            }
            FieldError::ComfortOutOfRange(v) => write!(f, "comfort rating {v} is outside 1..=5"),
            FieldError::LatitudeOutOfRange(v) => write!(f, "latitude {v} is outside -90..=90"),
            FieldError::LongitudeOutOfRange(v) => write!(f, "longitude {v} is outside -180..=180"),
            FieldError::InvalidPartialDate(v) => {
                write!(f, "`{v}` is not a date of the form YYYY, YYYY-MM, or YYYY-MM-DD")
            }
        }
    }
}

impl std::error::Error for FieldError {}

fn string_schema(pattern: Option<&str>, format: Option<&str>, description: &str) -> Schema {
    SchemaObject {
        instance_type: Some(InstanceType::String.into()),
        format: format.map(str::to_owned),
        string: Some(Box::new(StringValidation {
            pattern: pattern.map(str::to_owned),
            ..Default::default()
        })),
        metadata: Some(Box::new(Metadata {
            description: Some(description.to_owned()),
            ..Default::default()
        })),
        ..Default::default()
    }
    .into()
}

// ---------------------------------------------------------------------------
// HttpsUrl
// ---------------------------------------------------------------------------

/// An absolute URL whose scheme is `https` (Req 5.4). Stored as given.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct HttpsUrl(String);

impl HttpsUrl {
    /// Accepts `s` iff it parses as a URL whose scheme is `https`.
    pub fn parse(s: &str) -> Result<Self, FieldError> {
        match url::Url::parse(s) {
            Ok(u) if u.scheme() == "https" => Ok(HttpsUrl(s.to_owned())),
            _ => Err(FieldError::NotHttpsUrl(s.to_owned())),
        }
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl TryFrom<String> for HttpsUrl {
    type Error = FieldError;
    fn try_from(s: String) -> Result<Self, Self::Error> {
        HttpsUrl::parse(&s)
    }
}

impl From<HttpsUrl> for String {
    fn from(u: HttpsUrl) -> Self {
        u.0
    }
}

impl fmt::Display for HttpsUrl {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl JsonSchema for HttpsUrl {
    fn schema_name() -> String {
        "HttpsUrl".to_owned()
    }
    fn json_schema(_: &mut SchemaGenerator) -> Schema {
        string_schema(Some("^https://"), Some("uri"), "Absolute URL with the https scheme")
    }
}

// ---------------------------------------------------------------------------
// IsoAlpha2
// ---------------------------------------------------------------------------

/// ISO 3166-1 alpha-2 country code, `^[A-Z]{2}$`. Existence in
/// `countries.json` is checked by `validate_catalog`.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct IsoAlpha2(String);

impl IsoAlpha2 {
    pub fn parse(s: &str) -> Result<Self, FieldError> {
        if s.len() == 2 && s.bytes().all(|b| b.is_ascii_uppercase()) {
            Ok(IsoAlpha2(s.to_owned()))
        } else {
            Err(FieldError::NotIsoAlpha2(s.to_owned()))
        }
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl TryFrom<String> for IsoAlpha2 {
    type Error = FieldError;
    fn try_from(s: String) -> Result<Self, Self::Error> {
        IsoAlpha2::parse(&s)
    }
}

impl From<IsoAlpha2> for String {
    fn from(c: IsoAlpha2) -> Self {
        c.0
    }
}

impl fmt::Display for IsoAlpha2 {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl JsonSchema for IsoAlpha2 {
    fn schema_name() -> String {
        "IsoAlpha2".to_owned()
    }
    fn json_schema(_: &mut SchemaGenerator) -> Schema {
        string_schema(Some("^[A-Z]{2}$"), None, "ISO 3166-1 alpha-2 country code")
    }
}

// ---------------------------------------------------------------------------
// WGS84 coordinates
// ---------------------------------------------------------------------------

pub fn is_valid_latitude(lat: f64) -> bool {
    lat.is_finite() && (-90.0..=90.0).contains(&lat)
}

pub fn is_valid_longitude(lon: f64) -> bool {
    lon.is_finite() && (-180.0..=180.0).contains(&lon)
}

fn de_latitude<'de, D: Deserializer<'de>>(d: D) -> Result<f64, D::Error> {
    let v = f64::deserialize(d)?;
    if is_valid_latitude(v) {
        Ok(v)
    } else {
        Err(serde::de::Error::custom(FieldError::LatitudeOutOfRange(v.to_string())))
    }
}

fn de_longitude<'de, D: Deserializer<'de>>(d: D) -> Result<f64, D::Error> {
    let v = f64::deserialize(d)?;
    if is_valid_longitude(v) {
        Ok(v)
    } else {
        Err(serde::de::Error::custom(FieldError::LongitudeOutOfRange(v.to_string())))
    }
}

fn number_range_schema(min: f64, max: f64, description: &str) -> Schema {
    SchemaObject {
        instance_type: Some(InstanceType::Number.into()),
        number: Some(Box::new(NumberValidation {
            minimum: Some(min),
            maximum: Some(max),
            ..Default::default()
        })),
        metadata: Some(Box::new(Metadata {
            description: Some(description.to_owned()),
            ..Default::default()
        })),
        ..Default::default()
    }
    .into()
}

fn latitude_schema(_: &mut SchemaGenerator) -> Schema {
    number_range_schema(-90.0, 90.0, "WGS84 latitude in degrees")
}

fn longitude_schema(_: &mut SchemaGenerator) -> Schema {
    number_range_schema(-180.0, 180.0, "WGS84 longitude in degrees")
}

// ---------------------------------------------------------------------------
// Comfort rating
// ---------------------------------------------------------------------------

/// Comfort rating from 1 to 5 inclusive (Req 2.5).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "u8", into = "u8")]
pub struct ComfortRating(u8);

impl ComfortRating {
    pub fn new(v: u8) -> Result<Self, FieldError> {
        if (1..=5).contains(&v) {
            Ok(ComfortRating(v))
        } else {
            Err(FieldError::ComfortOutOfRange(v))
        }
    }

    pub fn get(self) -> u8 {
        self.0
    }
}

impl TryFrom<u8> for ComfortRating {
    type Error = FieldError;
    fn try_from(v: u8) -> Result<Self, Self::Error> {
        ComfortRating::new(v)
    }
}

impl From<ComfortRating> for u8 {
    fn from(r: ComfortRating) -> Self {
        r.0
    }
}

impl JsonSchema for ComfortRating {
    fn schema_name() -> String {
        "ComfortRating".to_owned()
    }
    fn json_schema(_: &mut SchemaGenerator) -> Schema {
        SchemaObject {
            instance_type: Some(InstanceType::Integer.into()),
            number: Some(Box::new(NumberValidation {
                minimum: Some(1.0),
                maximum: Some(5.0),
                ..Default::default()
            })),
            metadata: Some(Box::new(Metadata {
                description: Some("Comfort rating from 1 to 5".to_owned()),
                ..Default::default()
            })),
            ..Default::default()
        }
        .into()
    }
}

/// Quality summary: a 1..=5 comfort rating and where it came from (Req 2.5).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Comfort {
    pub rating: ComfortRating,
    pub source: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_url: Option<HttpsUrl>,
}

// ---------------------------------------------------------------------------
// PartialDate
// ---------------------------------------------------------------------------

/// A date known to year, month, or day precision: `"YYYY"`, `"YYYY-MM"`, or
/// `"YYYY-MM-DD"`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub enum PartialDate {
    Year(i32),
    YearMonth(i32, u8),
    Full(NaiveDate),
}

impl PartialDate {
    pub fn parse(s: &str) -> Result<Self, FieldError> {
        let err = || FieldError::InvalidPartialDate(s.to_owned());
        let digits = |p: &str, n: usize| p.len() == n && p.bytes().all(|b| b.is_ascii_digit());
        let parts: Vec<&str> = s.split('-').collect();
        match parts.as_slice() {
            [y] if digits(y, 4) => Ok(PartialDate::Year(y.parse().map_err(|_| err())?)),
            [y, m] if digits(y, 4) && digits(m, 2) => {
                let month: u8 = m.parse().map_err(|_| err())?;
                if (1..=12).contains(&month) {
                    Ok(PartialDate::YearMonth(y.parse().map_err(|_| err())?, month))
                } else {
                    Err(err())
                }
            }
            [y, m, d] if digits(y, 4) && digits(m, 2) && digits(d, 2) => {
                NaiveDate::parse_from_str(s, "%Y-%m-%d")
                    .map(PartialDate::Full)
                    .map_err(|_| err())
            }
            _ => Err(err()),
        }
    }

    pub fn year(&self) -> i32 {
        match *self {
            PartialDate::Year(y) | PartialDate::YearMonth(y, _) => y,
            PartialDate::Full(d) => chrono::Datelike::year(&d),
        }
    }
}

impl fmt::Display for PartialDate {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            PartialDate::Year(y) => write!(f, "{y:04}"),
            PartialDate::YearMonth(y, m) => write!(f, "{y:04}-{m:02}"),
            PartialDate::Full(d) => write!(f, "{}", d.format("%Y-%m-%d")),
        }
    }
}

impl TryFrom<String> for PartialDate {
    type Error = FieldError;
    fn try_from(s: String) -> Result<Self, Self::Error> {
        PartialDate::parse(&s)
    }
}

impl From<PartialDate> for String {
    fn from(d: PartialDate) -> Self {
        d.to_string()
    }
}

impl JsonSchema for PartialDate {
    fn schema_name() -> String {
        "PartialDate".to_owned()
    }
    fn json_schema(_: &mut SchemaGenerator) -> Schema {
        string_schema(
            Some(r"^[0-9]{4}(-(0[1-9]|1[0-2])(-(0[1-9]|[12][0-9]|3[01]))?)?$"),
            None,
            "Date as YYYY, YYYY-MM, or YYYY-MM-DD",
        )
    }
}

// ---------------------------------------------------------------------------
// Catalog entries
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Country {
    pub code: IsoAlpha2,
    pub name: String,
    /// ISO 3166-1 numeric code, used to match map geometry.
    #[schemars(regex(pattern = r"^[0-9]{3}$"))]
    pub iso_numeric: String,
    /// Flag asset path or emoji.
    pub flag: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Operator {
    pub id: String,
    pub name: String,
    pub homepage_url: HttpsUrl,
    pub countries: Vec<IsoAlpha2>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Station {
    pub id: String,
    pub name: String,
    pub country: IsoAlpha2,
    /// WGS84 latitude, -90..=90 (Req 11.4).
    #[serde(deserialize_with = "de_latitude")]
    #[schemars(schema_with = "latitude_schema")]
    pub lat: f64,
    /// WGS84 longitude, -180..=180 (Req 11.4).
    #[serde(deserialize_with = "de_longitude")]
    #[schemars(schema_with = "longitude_schema")]
    pub lon: f64,
}

impl Station {
    /// True when both coordinates are inside WGS84 ranges.
    pub fn has_valid_coordinates(&self) -> bool {
        is_valid_latitude(self.lat) && is_valid_longitude(self.lon)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum TrainType {
    HighSpeed,
    Intercity,
    Regional,
    /// Sleeper / overnight.
    Sleeper,
    /// Luxury / tourist.
    Luxury,
    Maglev,
    Commuter,
    Heritage,
}

impl TrainType {
    pub const ALL: [TrainType; 8] = [
        TrainType::HighSpeed,
        TrainType::Intercity,
        TrainType::Regional,
        TrainType::Sleeper,
        TrainType::Luxury,
        TrainType::Maglev,
        TrainType::Commuter,
        TrainType::Heritage,
    ];

    /// Wire name, as used in JSON and URL query strings.
    pub fn as_str(self) -> &'static str {
        match self {
            TrainType::HighSpeed => "high_speed",
            TrainType::Intercity => "intercity",
            TrainType::Regional => "regional",
            TrainType::Sleeper => "sleeper",
            TrainType::Luxury => "luxury",
            TrainType::Maglev => "maglev",
            TrainType::Commuter => "commuter",
            TrainType::Heritage => "heritage",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ServiceClass {
    pub id: String,
    pub name: String,
    pub description: String,
    #[serde(default)]
    pub amenities: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Train {
    pub id: String,
    #[schemars(regex(pattern = r"^[a-z0-9]+(-[a-z0-9]+)*$"))]
    pub slug: String,
    pub name: String,
    pub operator_id: String,
    #[serde(rename = "type")]
    pub r#type: TrainType,
    pub served_countries: Vec<IsoAlpha2>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub top_speed_kmh: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub introduced_year: Option<i32>,
    #[serde(default)]
    pub features: Vec<String>,
    #[serde(default)]
    pub service_classes: Vec<ServiceClass>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub comfort: Option<Comfort>,
    #[serde(default)]
    pub route_ids: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub booking_url: Option<HttpsUrl>,
    /// ISO 4217 currency code used to compare this train's prices.
    #[schemars(regex(pattern = r"^[A-Z]{3}$"))]
    pub primary_currency: String,
    /// Development_Project this Train came from (Req 4.7).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub former_project_id: Option<String>,
    pub source_url: HttpsUrl,
    pub last_verified: NaiveDate,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Route {
    pub id: String,
    pub train_id: String,
    /// Ordered station ids, at least two.
    #[schemars(length(min = 2))]
    pub station_ids: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub typical_duration_min: Option<u32>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ProjectStatus {
    Announced,
    UnderConstruction,
    Testing,
    Delayed,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DevelopmentProject {
    pub id: String,
    #[schemars(regex(pattern = r"^[a-z0-9]+(-[a-z0-9]+)*$"))]
    pub slug: String,
    pub name: String,
    pub country: IsoAlpha2,
    /// Operator or sponsoring authority.
    pub sponsor: String,
    pub planned_type: TrainType,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub planned_top_speed_kmh: Option<u32>,
    /// Planned route endpoints (origin, destination).
    pub endpoints: [String; 2],
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub station_ids: Option<Vec<String>>,
    pub status: ProjectStatus,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub construction_start: Option<PartialDate>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub planned_completion: Option<PartialDate>,
    /// Set when the planned completion date has been revised (Req 4.4).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub original_planned_completion: Option<PartialDate>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project_url: Option<HttpsUrl>,
    /// Train that this project became once in service (Req 4.7).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub in_service_train_id: Option<String>,
    pub source_url: HttpsUrl,
    pub last_verified: NaiveDate,
}

/// The catalog as read from `data/catalog/*.json`, before reference checks.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RawCatalog {
    pub countries: Vec<Country>,
    pub operators: Vec<Operator>,
    pub stations: Vec<Station>,
    pub trains: Vec<Train>,
    pub routes: Vec<Route>,
    pub development_projects: Vec<DevelopmentProject>,
}

/// Catalog file names under `data/catalog/`, in `RawCatalog` field order.
pub const CATALOG_FILES: [&str; 6] = [
    "countries.json",
    "operators.json",
    "stations.json",
    "trains.json",
    "routes.json",
    "development-projects.json",
];

impl RawCatalog {
    /// Parses the six catalog files from their JSON text, keyed by file name.
    /// Errors name the file that failed.
    pub fn from_json_files(read: impl Fn(&str) -> Result<String, String>) -> Result<Self, String> {
        fn parse<T: serde::de::DeserializeOwned>(
            name: &str,
            read: &impl Fn(&str) -> Result<String, String>,
        ) -> Result<Vec<T>, String> {
            let text = read(name).map_err(|e| format!("{name}: {e}"))?;
            serde_json::from_str(&text).map_err(|e| format!("{name}: {e}"))
        }
        Ok(RawCatalog {
            countries: parse("countries.json", &read)?,
            operators: parse("operators.json", &read)?,
            stations: parse("stations.json", &read)?,
            trains: parse("trains.json", &read)?,
            routes: parse("routes.json", &read)?,
            development_projects: parse("development-projects.json", &read)?,
        })
    }
}

// ---------------------------------------------------------------------------
// Prices
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum AvailabilityStatus {
    Available,
    Limited,
    SoldOut,
    #[default]
    Unknown,
}

impl AvailabilityStatus {
    pub const ALL: [AvailabilityStatus; 4] = [
        AvailabilityStatus::Available,
        AvailabilityStatus::Limited,
        AvailabilityStatus::SoldOut,
        AvailabilityStatus::Unknown,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            AvailabilityStatus::Available => "available",
            AvailabilityStatus::Limited => "limited",
            AvailabilityStatus::SoldOut => "sold_out",
            AvailabilityStatus::Unknown => "unknown",
        }
    }
}

/// An amount in a single currency. No currency conversion is done anywhere.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Money {
    pub amount: f64,
    /// ISO 4217 code.
    pub currency: String,
}

/// A fare observation as returned by a Provider, before validation.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct RawPriceRecord {
    pub route_id: String,
    pub service_class_id: String,
    pub currency: String,
    pub min: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max: Option<f64>,
    #[serde(default)]
    pub availability: AvailabilityStatus,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub promotion: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub retrieved_at: Option<DateTime<Utc>>,
}

/// A validated fare observation (Req 9.4).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct PriceRecord {
    pub route_id: String,
    pub service_class_id: String,
    /// ISO 4217 code.
    pub currency: String,
    pub min: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max: Option<f64>,
    pub availability: AvailabilityStatus,
    pub promotion: bool,
    pub provider_id: String,
    pub retrieved_at: DateTime<Utc>,
}

impl PriceRecord {
    /// Record key `"{route_id}|{service_class_id}"`.
    pub fn key(&self) -> String {
        record_key(&self.route_id, &self.service_class_id)
    }
}

/// Key identifying one Route and Service_Class.
pub fn record_key(route_id: &str, service_class_id: &str) -> String {
    format!("{route_id}|{service_class_id}")
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum DealReason {
    /// The Provider marked the record as a promotion.
    Promotion,
    /// The minimum price is at least the threshold below the 30-day median.
    PriceDrop,
}

/// A validated record as published in `data/prices.json`, with deal fields.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct PublishedPrice {
    #[serde(flatten)]
    pub record: PriceRecord,
    pub is_deal: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub deal_reason: Option<DealReason>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub savings_pct: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub median_min_30d: Option<f64>,
}

/// Contents of `data/prices.json`: one record per route|class.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct PriceDataset {
    /// Always `crate::PRICE_DATASET_SCHEMA_VERSION`.
    pub schema_version: u8,
    pub generated_at: DateTime<Utc>,
    pub deal_threshold_pct: f64,
    pub records: Vec<PublishedPrice>,
}

/// One day of Price_History, stored as `history/YYYY-MM-DD.json`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct HistorySnapshot {
    pub date: NaiveDate,
    pub records: Vec<PriceRecord>,
}

// ---------------------------------------------------------------------------
// Filters
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum SortKey {
    Name,
    Speed,
    Price,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum SortDir {
    Asc,
    Desc,
}

/// Search, filter, and sort state of the train list (Req 8.2–8.4).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(default)]
pub struct FilterState {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub q: Option<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub country: Vec<IsoAlpha2>,
    #[serde(rename = "type", skip_serializing_if = "Vec::is_empty")]
    pub r#type: Vec<TrainType>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub min_speed_kmh: Option<u32>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub availability: Vec<AvailabilityStatus>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sort: Option<SortKey>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub dir: Option<SortDir>,
}

// ---------------------------------------------------------------------------
// A2UI contract
// ---------------------------------------------------------------------------

/// The fixed A2UI_Catalog of components the renderer registers (Req 15.1).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
pub enum A2uiComponent {
    TrainCard,
    CountrySummary,
    DealBadge,
    RouteList,
    ProjectCard,
    PriceCell,
    Text,
}

impl A2uiComponent {
    pub const ALL: [A2uiComponent; 7] = [
        A2uiComponent::TrainCard,
        A2uiComponent::CountrySummary,
        A2uiComponent::DealBadge,
        A2uiComponent::RouteList,
        A2uiComponent::ProjectCard,
        A2uiComponent::PriceCell,
        A2uiComponent::Text,
    ];
}

/// One component instance with data-only props.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct A2uiNode {
    pub component: A2uiComponent,
    #[serde(default)]
    pub props: serde_json::Value,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub children: Vec<A2uiNode>,
}

/// A2UI document served as `application/a2ui+json`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct A2uiPayload {
    pub root: A2uiNode,
}

// ---------------------------------------------------------------------------
// Schema export
// ---------------------------------------------------------------------------

/// JSON Schemas published under `schema/`, as `(file name, schema)`.
pub fn json_schemas() -> Vec<(&'static str, schemars::schema::RootSchema)> {
    use schemars::schema_for;
    vec![
        ("countries.schema.json", schema_for!(Vec<Country>)),
        ("operators.schema.json", schema_for!(Vec<Operator>)),
        ("stations.schema.json", schema_for!(Vec<Station>)),
        ("trains.schema.json", schema_for!(Vec<Train>)),
        ("routes.schema.json", schema_for!(Vec<Route>)),
        ("development-projects.schema.json", schema_for!(Vec<DevelopmentProject>)),
        ("catalog.schema.json", schema_for!(RawCatalog)),
        ("curated-prices.schema.json", schema_for!(Vec<RawPriceRecord>)),
        ("prices.schema.json", schema_for!(PriceDataset)),
        ("history-snapshot.schema.json", schema_for!(HistorySnapshot)),
        ("filter-state.schema.json", schema_for!(FilterState)),
        ("a2ui-payload.schema.json", schema_for!(A2uiPayload)),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn train_json() -> serde_json::Value {
        json!({
            "id": "n700s",
            "slug": "shinkansen-n700s",
            "name": "Shinkansen N700S",
            "operator_id": "jr-central",
            "type": "high_speed",
            "served_countries": ["JP"],
            "top_speed_kmh": 285,
            "comfort": { "rating": 5, "source": "Editorial" },
            "route_ids": ["tokaido"],
            "primary_currency": "JPY",
            "source_url": "https://global.jr-central.co.jp/en/",
            "last_verified": "2025-01-15"
        })
    }

    #[test]
    fn https_url_accepts_only_https() {
        assert!(HttpsUrl::parse("https://example.com/path?q=1").is_ok());
        assert!(HttpsUrl::parse("http://example.com").is_err());
        assert!(HttpsUrl::parse("ftp://example.com").is_err());
        assert!(HttpsUrl::parse("javascript:alert(1)").is_err());
        assert!(HttpsUrl::parse("example.com").is_err());
        assert!(HttpsUrl::parse("").is_err());
    }

    #[test]
    fn iso_alpha2_pattern() {
        assert!(IsoAlpha2::parse("JP").is_ok());
        for bad in ["jp", "J", "JPN", "J1", ""] {
            assert!(IsoAlpha2::parse(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn comfort_rating_range() {
        assert!(ComfortRating::new(0).is_err());
        assert!(ComfortRating::new(6).is_err());
        assert!((1..=5).all(|v| ComfortRating::new(v).is_ok()));
    }

    #[test]
    fn partial_date_forms_round_trip() {
        for s in ["2030", "2030-07", "2030-07-15"] {
            let d = PartialDate::parse(s).unwrap();
            assert_eq!(d.to_string(), s);
            let v: PartialDate = serde_json::from_value(json!(s)).unwrap();
            assert_eq!(serde_json::to_value(v).unwrap(), json!(s));
        }
        assert_eq!(PartialDate::parse("2030-07").unwrap(), PartialDate::YearMonth(2030, 7));
        for bad in ["30", "2030-13", "2030-7", "2030-02-30", "2030-07-15T00:00", "TBA"] {
            assert!(PartialDate::parse(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn station_coordinates_are_range_checked() {
        let ok = json!({"id":"tyo","name":"Tokyo","country":"JP","lat":35.68,"lon":139.77});
        assert!(serde_json::from_value::<Station>(ok).is_ok());
        let bad_lat = json!({"id":"x","name":"x","country":"JP","lat":90.5,"lon":0.0});
        assert!(serde_json::from_value::<Station>(bad_lat).is_err());
        let bad_lon = json!({"id":"x","name":"x","country":"JP","lat":0.0,"lon":-180.1});
        assert!(serde_json::from_value::<Station>(bad_lon).is_err());
    }

    #[test]
    fn train_parses_and_requires_source_fields() {
        let t: Train = serde_json::from_value(train_json()).unwrap();
        assert_eq!(t.r#type, TrainType::HighSpeed);
        assert_eq!(t.comfort.as_ref().unwrap().rating.get(), 5);
        assert!(t.booking_url.is_none());

        for field in ["source_url", "last_verified"] {
            let mut v = train_json();
            v.as_object_mut().unwrap().remove(field);
            assert!(serde_json::from_value::<Train>(v).is_err(), "missing {field}");
        }

        let mut v = train_json();
        v["source_url"] = json!("http://insecure.example");
        assert!(serde_json::from_value::<Train>(v).is_err());

        let mut v = train_json();
        v["comfort"]["rating"] = json!(6);
        assert!(serde_json::from_value::<Train>(v).is_err());

        let mut v = train_json();
        v["unexpected"] = json!(1);
        assert!(serde_json::from_value::<Train>(v).is_err());
    }

    #[test]
    fn development_project_status_and_dates() {
        let v = json!({
            "id": "chuo", "slug": "chuo-shinkansen", "name": "Chuo Shinkansen",
            "country": "JP", "sponsor": "JR Central", "planned_type": "maglev",
            "endpoints": ["Shinagawa", "Nagoya"], "status": "under_construction",
            "construction_start": "2014-12", "planned_completion": "2034",
            "original_planned_completion": "2027",
            "source_url": "https://example.com/chuo", "last_verified": "2025-01-15"
        });
        let p: DevelopmentProject = serde_json::from_value(v.clone()).unwrap();
        assert_eq!(p.status, ProjectStatus::UnderConstruction);
        assert_eq!(p.planned_completion, Some(PartialDate::Year(2034)));
        let mut bad = v;
        bad["status"] = json!("opened");
        assert!(serde_json::from_value::<DevelopmentProject>(bad).is_err());
    }

    #[test]
    fn published_price_flattens_record() {
        let p = PublishedPrice {
            record: PriceRecord {
                route_id: "r".into(),
                service_class_id: "c".into(),
                currency: "EUR".into(),
                min: 10.0,
                max: None,
                availability: AvailabilityStatus::SoldOut,
                promotion: false,
                provider_id: "curated".into(),
                retrieved_at: "2025-01-01T00:00:00Z".parse().unwrap(),
            },
            is_deal: false,
            deal_reason: None,
            savings_pct: None,
            median_min_30d: None,
        };
        let v = serde_json::to_value(&p).unwrap();
        assert_eq!(v["route_id"], "r");
        assert_eq!(v["availability"], "sold_out");
        assert_eq!(serde_json::from_value::<PublishedPrice>(v).unwrap(), p);
        assert_eq!(p.record.key(), "r|c");
    }

    #[test]
    fn a2ui_component_names_are_pascal_case() {
        assert_eq!(serde_json::to_value(A2uiComponent::TrainCard).unwrap(), json!("TrainCard"));
        assert!(serde_json::from_value::<A2uiComponent>(json!("Script")).is_err());
    }

    #[test]
    fn repository_catalog_files_parse() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data/catalog");
        RawCatalog::from_json_files(|name| {
            std::fs::read_to_string(dir.join(name)).map_err(|e| e.to_string())
        })
        .unwrap();
    }

    #[test]
    fn exported_schemas_carry_constraints() {
        let schemas = json_schemas();
        assert_eq!(schemas.len(), 12);
        let catalog = serde_json::to_string(
            &schemas.iter().find(|(n, _)| *n == "catalog.schema.json").unwrap().1,
        )
        .unwrap();
        for needle in ["^[A-Z]{2}$", "^https://", "\"minimum\":-90.0", "\"maximum\":180.0", "under_construction"] {
            assert!(catalog.contains(needle), "catalog schema missing {needle}");
        }
    }
}
