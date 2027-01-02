//! Data that widgets share (ADR-0285): a number of people, a date, a place. One is typed, or worked out from a formula or a table;
//! what uses it names it, `{{travellers}}`, and follows it.
//!
//! A value belongs to one person. Somebody else sees it when a page they see uses it, and changes what it is worth when they may
//! change that page: never what it is, nor where it comes from.

use std::collections::{BTreeMap, BTreeSet};

use bragnan_core::error::{Error, ErrorKind};
use bragnan_db::{Tx, db_err, sqlx};
use bragnan_tables::query::{self, Condition, Filter, Measure, MeasureOf, Op, SummaryRequest};
use bragnan_views::formula::{self, Scope};
use serde::{Deserialize, Serialize};
use serde_json::{Value as Json, json};
use time::{Date, Duration, OffsetDateTime, macros::format_description};
use utoipa::ToSchema;
use uuid::Uuid;

/// The most one person has: a page reads them all at once.
pub const MAX_VALUES: i64 = 200;
const MAX_LABEL: usize = 80;
/// Characters of a text.
pub const MAX_TEXT: usize = 2_000;
const MAX_CHOICES: usize = 50;
const MAX_CHOICE: usize = 80;
/// Places of one list: a map stays readable.
pub const MAX_PLACES: usize = 200;
const MAX_FORMULA: usize = 500;
/// Formulas that need one another.
const MAX_CHAIN: usize = 20;
/// Of an address of an API, and of the way to a value in its answer.
const MAX_PATH: usize = 2_000;
const MAX_POINTER: usize = 300;
/// Minutes between two readings of an API: the least, the most (a week), and what it is when nobody says.
pub const LEAST_EVERY: i32 = 5;
pub const MOST_EVERY: i32 = 10_080;
const EVERY: i32 = 60;
/// Readings that fail in a row before only its owner asks again.
const MOST_FAILURES: i32 = 3;
/// Two readings of the same thing are at least this far apart, whoever asks.
const APART: Duration = Duration::seconds(5);
/// Its owner wants to be asked before an API is read, and somebody else than them wrote the address.
const WAITS: &str = "ask";
/// The words of formulas, which no value takes. `today` is the day it is, as formulas count days.
const TAKEN: &[&str] = &["e", "pi", "if", "today"];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
#[schema(as = PageValueKind)]
pub enum Kind {
    Number,
    Text,
    /// A day, `2027-05-01`.
    Date,
    Choice,
    Switch,
    /// `{ "name", "lat", "lon" }`
    Place,
    /// A list of places, each with a `note` and a `day` when there are some.
    Places,
}

/// How a value is written and chosen.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, ToSchema)]
#[schema(as = PageValueShape)]
#[serde(default, deny_unknown_fields)]
pub struct Shape {
    /// Of a number: `€`, `km`, `people`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub unit: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub min: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub step: Option<f64>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub choices: Vec<String>,
}

/// Where a value that nobody types comes from.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case", tag = "from")]
#[schema(as = PageValueSource)]
pub enum Source {
    /// With the names of other values: `price * travellers`. A switch is 1 or 0, a date a number of days, `today` too.
    Formula { formula: String },
    /// Of the rows of a table: how many there are, or what a column comes to.
    Table {
        table_id: Uuid,
        /// One of its views: only the rows it shows.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        view_id: Option<Uuid>,
        /// The key or the name of a column; without it, the rows are counted.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        field: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        measure: Option<Measure>,
    },
    /// Read in an API that its owner connected (ADR-0289), while a screen of theirs shows it.
    Api {
        connection_id: Uuid,
        /// What is asked there, by GET: `/v1/stations/12?units=metric`.
        path: String,
        /// Where the value is in the answer, as a JSON pointer: `/current/level`. Empty: it is the whole answer.
        #[serde(default)]
        pointer: String,
        /// Minutes between two readings.
        #[serde(default = "every")]
        every: i32,
    },
}

fn every() -> i32 {
    EVERY
}

/// What is known of the readings of a value that comes from an API.
#[derive(Debug, Clone, PartialEq, Serialize, ToSchema)]
#[schema(as = PageValueReading)]
pub struct Reading {
    #[serde(with = "time::serde::rfc3339::option")]
    #[schema(value_type = Option<String>, format = DateTime)]
    pub read_at: Option<OffsetDateTime>,
    /// Why the last reading failed: the codes of `LiveView`, `nothing_there` when the answer has nothing at that place, or `ask`
    /// when its owner has to agree first.
    pub problem: Option<String>,
    /// When a screen of its owner reads it again; nothing once it failed too often, until its owner asks.
    #[serde(with = "time::serde::rfc3339::option")]
    #[schema(value_type = Option<String>, format = DateTime)]
    pub next_at: Option<OffsetDateTime>,
}

#[derive(Debug, Clone, Default, sqlx::FromRow)]
pub struct Asked {
    read_at: Option<OffsetDateTime>,
    asked_at: Option<OffsetDateTime>,
    failures: i32,
    failed_with: Option<String>,
    approved_at: Option<OffsetDateTime>,
}

impl Asked {
    fn reading(&self, every: i32, since: OffsetDateTime) -> Reading {
        let next_at = match (self.failures, self.asked_at, self.read_at) {
            (n, _, _) if n >= MOST_FAILURES || self.failed_with.as_deref() == Some(WAITS) => None,
            // Longer each time.
            (n @ 1.., Some(at), _) => Some(at + Duration::minutes(1i64 << (2 * (n - 1)))),
            (_, _, Some(at)) => Some(at + Duration::minutes(every.into())),
            _ => Some(since),
        };
        Reading {
            read_at: self.read_at,
            problem: self.failed_with.clone(),
            next_at,
        }
    }
}

/// Why a value is worth nothing now.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, ToSchema)]
#[serde(rename_all = "snake_case")]
#[schema(as = PageValueProblem)]
pub enum Problem {
    /// The formula cannot be read, or divides by zero.
    Formula,
    /// It names something that is worth nothing, or that is not there any more.
    Missing,
    /// Its table, its view or its column is gone, or the caller cannot see it.
    Table,
}

#[derive(Debug, Clone, Serialize, sqlx::FromRow, ToSchema)]
#[schema(as = PageValue)]
pub struct Value {
    pub id: Uuid,
    /// What texts and formulas call it. It never changes.
    pub name: String,
    pub label: String,
    #[sqlx(try_from = "String")]
    pub kind: Kind,
    /// What it is worth now; nothing when nothing was said, or when it cannot be worked out.
    #[schema(value_type = Option<serde_json::Value>)]
    pub value: Option<Json>,
    #[sqlx(json)]
    pub shape: Shape,
    /// Nothing when it is typed.
    #[sqlx(json(nullable))]
    pub source: Option<Source>,
    /// On every page of its owner; otherwise on `pages` only.
    pub everywhere: bool,
    pub pages: Vec<Uuid>,
    /// The pages with a widget that uses it.
    pub used_on: Vec<Uuid>,
    /// What the caller may do with it: `own`, `change` what it is worth, or only `see` it.
    pub access: String,
    #[sqlx(skip)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub problem: Option<Problem>,
    /// Of one that is read in an API.
    #[sqlx(skip)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reading: Option<Reading>,
    #[sqlx(flatten)]
    #[serde(skip)]
    #[schema(ignore)]
    pub asked: Asked,
    #[serde(with = "time::serde::rfc3339")]
    pub updated_at: OffsetDateTime,
}

impl TryFrom<String> for Kind {
    type Error = String;
    fn try_from(said: String) -> Result<Self, String> {
        serde_json::from_value(Json::String(said)).map_err(|e| e.to_string())
    }
}

impl Kind {
    fn name(self) -> &'static str {
        match self {
            Kind::Number => "number",
            Kind::Text => "text",
            Kind::Date => "date",
            Kind::Choice => "choice",
            Kind::Switch => "switch",
            Kind::Place => "place",
            Kind::Places => "places",
        }
    }
}

/// What is left out stays as it is.
#[derive(Debug, Clone, Default, Deserialize, ToSchema)]
#[schema(as = PageValueRequest)]
pub struct Request {
    pub label: Option<String>,
    /// Of a new one; it never changes.
    pub kind: Option<Kind>,
    /// `null` empties it.
    #[serde(default, deserialize_with = "said")]
    #[schema(value_type = Option<serde_json::Value>)]
    pub value: Option<Option<Json>>,
    pub shape: Option<Shape>,
    /// `null`: it is typed from now on, and begins with what it was worth.
    #[serde(default, deserialize_with = "said")]
    pub source: Option<Option<Source>>,
    pub everywhere: Option<bool>,
    /// Where it is, when it is not everywhere: pages of the caller.
    pub pages: Option<Vec<Uuid>>,
}

/// Tells `null` from what was left out.
fn said<'de, D: serde::Deserializer<'de>, T: Deserialize<'de>>(d: D) -> Result<Option<Option<T>>, D::Error> {
    Option::<T>::deserialize(d).map(Some)
}

const VALUE: &str = "SELECT v.id, v.name, v.label, v.kind, v.value, v.shape, v.source, v.everywhere, v.updated_at,
        v.read_at, v.asked_at, v.failures, v.failed_with, v.approved_at,
        app_value_access(v.id) AS access,
        ARRAY(SELECT w.page_id FROM page_value_pages w WHERE w.value_id = v.id ORDER BY 1) AS pages,
        ARRAY(SELECT DISTINCT u.page_id FROM page_tile_values u WHERE u.value_id = v.id AND u.direct ORDER BY 1) AS used_on
    FROM page_values v";

async fn read(tx: &mut Tx, rest: &str, id: Option<Uuid>) -> Result<Vec<Value>, Error> {
    let mut all: Vec<Value> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "{VALUE} {rest} ORDER BY v.position, v.id"
    )))
    .bind(id)
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)?;
    for v in &mut all {
        let Some(Source::Api {
            connection_id,
            path,
            pointer,
            every,
        }) = &mut v.source
        else {
            continue;
        };
        v.reading = Some(v.asked.reading(*every, v.updated_at));
        // Whoever else sees the page sees what was read, never what is asked, nor where.
        if v.access != "own" {
            *connection_id = Uuid::nil();
            path.clear();
            pointer.clear();
        }
    }
    Ok(all)
}

/// Every value of the caller, with what each is worth.
pub async fn list(tx: &mut Tx) -> Result<Vec<Value>, Error> {
    let mut all = read(tx, "WHERE v.user_id = app_user() AND $1::uuid IS NULL", None).await?;
    work_out(tx, &mut all).await?;
    Ok(all)
}

/// The ones a page can use: those of its owner that are there. For somebody else, the ones it uses.
pub async fn on_page(tx: &mut Tx, page: Uuid) -> Result<Vec<Value>, Error> {
    if !seen(tx, page).await? {
        return Err(Error::not_found());
    }
    // A formula may need one that is not on this page: it is read with them, then left out.
    let mut all = read(
        tx,
        "WHERE v.user_id = (SELECT p.user_id FROM pages p WHERE p.id = $1)",
        Some(page),
    )
    .await?;
    work_out(tx, &mut all).await?;
    all.retain(|v| v.everywhere || v.pages.contains(&page) || v.used_on.contains(&page));
    Ok(all)
}

async fn seen(tx: &mut Tx, page: Uuid) -> Result<bool, Error> {
    sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM pages WHERE id = $1)")
        .bind(page)
        .fetch_one(&mut **tx)
        .await
        .map_err(db_err)
}

pub async fn get(tx: &mut Tx, id: Uuid) -> Result<Value, Error> {
    let mut all = read(
        tx,
        "WHERE v.user_id = (SELECT o.user_id FROM page_values o WHERE o.id = $1)",
        Some(id),
    )
    .await?;
    work_out(tx, &mut all).await?;
    all.into_iter().find(|v| v.id == id).ok_or_else(Error::not_found)
}

// ── What they are worth ────────────────────────────────────────────────────

/// Days since the first of January 1970: what a date is in a formula, so that two of them are subtracted.
fn days(day: Date) -> f64 {
    f64::from(day.to_julian_day() - time::macros::date!(1970 - 01 - 01).to_julian_day())
}

fn day(said: &str) -> Option<Date> {
    Date::parse(said, format_description!("[year]-[month]-[day]")).ok()
}

/// What a value is in a formula; nothing for a text or a place.
fn counted(kind: Kind, value: &Json) -> Option<f64> {
    match kind {
        Kind::Number => value.as_f64(),
        Kind::Switch => value.as_bool().map(|on| f64::from(u8::from(on))),
        Kind::Date => value.as_str().and_then(day).map(days),
        // How many of them.
        Kind::Places => value.as_array().map(|l| l.len() as f64),
        Kind::Text | Kind::Choice | Kind::Place => None,
    }
}

/// What a formula gives, as a value of this kind.
fn given(kind: Kind, n: f64) -> Option<Json> {
    match kind {
        Kind::Switch => Some(json!(n != 0.0)),
        Kind::Date => {
            let days = n.floor();
            (days.abs() < 1_000_000.0)
                .then(|| time::macros::date!(1970 - 01 - 01).checked_add(time::Duration::days(days as i64)))
                .flatten()
                .map(|d| json!(d.to_string()))
        }
        Kind::Number => serde_json::Number::from_f64(n).map(Json::Number),
        _ => None,
    }
}

/// The names a formula says, functions left out.
fn named(formula: &str) -> BTreeSet<String> {
    let bytes = formula.as_bytes();
    let mut out = BTreeSet::new();
    let mut at = 0;
    while at < bytes.len() {
        let c = bytes[at];
        if c.is_ascii_alphabetic() || c == b'_' {
            let end = bytes[at..]
                .iter()
                .position(|b| !(b.is_ascii_alphanumeric() || *b == b'_'))
                .map_or(bytes.len(), |n| at + n);
            let call = formula[end..].trim_start().starts_with('(');
            let name = &formula[at..end];
            if !call && !TAKEN.contains(&name) {
                out.insert(name.to_owned());
            }
            at = end;
        } else if c.is_ascii_digit() {
            // `1e3` is a number, not a name.
            at += bytes[at..]
                .iter()
                .position(|b| !(b.is_ascii_alphanumeric() || *b == b'.'))
                .unwrap_or(bytes.len() - at);
        } else {
            at += 1;
        }
    }
    out
}

/// Works out those of `all` that come from somewhere, each after the ones it needs.
async fn work_out(tx: &mut Tx, all: &mut [Value]) -> Result<(), Error> {
    if all.iter().all(|v| v.source.is_none()) {
        return Ok(());
    }
    for v in all.iter_mut() {
        if let Some(Source::Table {
            table_id,
            view_id,
            field,
            measure,
        }) = &v.source
        {
            match of_table(tx, *table_id, *view_id, field.as_deref(), *measure).await? {
                Some(n) => v.value = n.and_then(|n| given(v.kind, n)),
                None => v.problem = Some(Problem::Table),
            }
        }
    }
    let today: Date = sqlx::query_scalar(
        "SELECT (now() AT TIME ZONE coalesce((SELECT timezone FROM users WHERE id = app_user()), 'UTC'))::date",
    )
    .fetch_one(&mut **tx)
    .await
    .map_err(db_err)?;
    let mut scope: Scope = BTreeMap::from([("today".into(), days(today))]);
    for v in all.iter() {
        if !matches!(v.source, Some(Source::Formula { .. }))
            && let Some(n) = v.value.as_ref().and_then(|x| counted(v.kind, x))
        {
            scope.insert(v.name.clone(), n);
        }
    }
    let mut left: Vec<usize> = (0..all.len())
        .filter(|i| matches!(all[*i].source, Some(Source::Formula { .. })))
        .collect();
    while !left.is_empty() {
        let waiting: BTreeSet<String> = left.iter().map(|i| all[*i].name.clone()).collect();
        let (ready, later): (Vec<usize>, Vec<usize>) = left.iter().partition(|i| {
            let Some(Source::Formula { formula }) = &all[**i].source else {
                return true;
            };
            named(formula).is_disjoint(&waiting)
        });
        // They go round in circles: refused when they are saved, so never here but after a restored backup.
        if ready.is_empty() {
            for i in later {
                all[i].problem = Some(Problem::Formula);
            }
            break;
        }
        for i in ready {
            let v = &mut all[i];
            let Some(Source::Formula { formula }) = &v.source else {
                continue;
            };
            match formula::compute(formula, &scope) {
                Some(n) => {
                    v.value = given(v.kind, n);
                    if let Some(n) = v.value.as_ref().and_then(|x| counted(v.kind, x)) {
                        scope.insert(v.name.clone(), n);
                    }
                }
                None => {
                    let missing = named(formula).iter().any(|n| !scope.contains_key(n));
                    v.problem = Some(if missing {
                        Problem::Missing
                    } else {
                        Problem::Formula
                    });
                }
            }
        }
        left = later;
    }
    Ok(())
}

/// What the rows of a table come to; `None` when the table, the view or the column is not there for the caller.
async fn of_table(
    tx: &mut Tx,
    table: Uuid,
    view: Option<Uuid>,
    field: Option<&str>,
    measure: Option<Measure>,
) -> Result<Option<Option<f64>>, Error> {
    let columns = match bragnan_tables::get(tx, table).await {
        Ok(_) => bragnan_tables::fields(tx, table).await?,
        Err(e) if e.kind == ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e),
    };
    let mut filter = Filter::default();
    if let Some(id) = view {
        let Some(v) = bragnan_tables::views::list(tx, table)
            .await?
            .into_iter()
            .find(|v| v.id == id)
        else {
            return Ok(None);
        };
        filter = v.config.filter;
        // The conditions on a column that is gone since are left out, as the screen does.
        filter
            .conditions
            .retain(|c| bragnan_tables::find(&columns, &c.field).is_some());
    }
    let measures = match field {
        None => vec![],
        Some(said) => match bragnan_tables::find(&columns, said) {
            Some(f) => vec![MeasureOf {
                field: f.key.clone(),
                measure: measure.unwrap_or(Measure::Sum),
            }],
            None => return Ok(None),
        },
    };
    let counts = measures.is_empty();
    let asked = SummaryRequest {
        filter,
        measures,
        ..Default::default()
    };
    match query::summary(tx, table, &asked).await {
        Ok(s) if counts => Ok(Some(Some(s.total.count as f64))),
        Ok(s) => Ok(Some(s.total.measures.first().copied().flatten())),
        // The column holds something else than numbers now.
        Err(e) if e.kind == ErrorKind::Validation => Ok(None),
        Err(e) => Err(e),
    }
}

// ── Changing them ──────────────────────────────────────────────────────────

fn plain(field: &str, text: &str, most: usize) -> Result<String, Error> {
    super::words(field, text, most)
}

fn checked_shape(kind: Kind, shape: Shape) -> Result<Shape, Error> {
    let wrong = |field: &str| Error::field(field, "invalid");
    if kind != Kind::Number
        && (shape.unit.is_some() || shape.min.is_some() || shape.max.is_some() || shape.step.is_some())
    {
        return Err(wrong("shape"));
    }
    if (kind == Kind::Choice) == shape.choices.is_empty() {
        return Err(Error::field(
            "choices",
            if kind == Kind::Choice {
                "required"
            } else {
                "invalid"
            },
        ));
    }
    if shape.choices.len() > MAX_CHOICES {
        return Err(Error::field("choices", "too_many"));
    }
    let mut choices = Vec::with_capacity(shape.choices.len());
    for c in &shape.choices {
        let c = plain("choices", c, MAX_CHOICE)?;
        if c.is_empty() || choices.contains(&c) {
            return Err(wrong("choices"));
        }
        choices.push(c);
    }
    if [shape.min, shape.max, shape.step]
        .iter()
        .flatten()
        .any(|n| !n.is_finite())
    {
        return Err(wrong("shape"));
    }
    if shape.step.is_some_and(|s| s <= 0.0) {
        return Err(wrong("step"));
    }
    if let (Some(min), Some(max)) = (shape.min, shape.max)
        && min >= max
    {
        return Err(wrong("max"));
    }
    let unit = shape
        .unit
        .as_deref()
        .map(|u| plain("unit", u, 20))
        .transpose()?
        .filter(|u| !u.is_empty());
    Ok(Shape {
        unit,
        choices,
        ..shape
    })
}

/// A place somebody can be sent to: its name, and where it is.
pub(crate) fn place(said: &Json, more: bool) -> Option<Json> {
    let text = |key: &str, most: usize| {
        said.get(key)
            .and_then(Json::as_str)
            .map(str::trim)
            .filter(|t| !t.is_empty() && t.chars().count() <= most && !t.chars().any(char::is_control))
    };
    let at = |key: &str, most: f64| said.get(key).and_then(Json::as_f64).filter(|n| n.abs() <= most);
    let mut out = json!({ "name": text("name", 120)?, "lat": at("lat", 90.0)?, "lon": at("lon", 180.0)? });
    if more {
        if let Some(note) = text("note", 300) {
            out["note"] = json!(note);
        }
        if let Some(d) = text("day", 10).and_then(day) {
            out["day"] = json!(d.to_string());
        }
    }
    Some(out)
}

/// What was typed, as this kind keeps it.
pub fn fit(kind: Kind, shape: &Shape, said: &Json) -> Result<Json, Error> {
    let wrong = || Error::field("value", "invalid");
    match kind {
        Kind::Number => {
            let n = said.as_f64().filter(|n| n.is_finite()).ok_or_else(wrong)?;
            if shape.min.is_some_and(|m| n < m) {
                return Err(Error::field("value", "out_of_range"));
            }
            if shape.max.is_some_and(|m| n > m) {
                return Err(Error::field("value", "out_of_range"));
            }
            Ok(said.clone())
        }
        Kind::Text => {
            let text = said.as_str().ok_or_else(wrong)?.trim();
            if text.chars().count() > MAX_TEXT {
                return Err(Error::field("value", "too_long"));
            }
            Ok(json!(text))
        }
        Kind::Date => said
            .as_str()
            .and_then(day)
            .map(|d| json!(d.to_string()))
            .ok_or_else(wrong),
        Kind::Choice => said
            .as_str()
            .filter(|c| shape.choices.iter().any(|x| x == c))
            .map(|c| json!(c))
            .ok_or_else(wrong),
        Kind::Switch => said.as_bool().map(|b| json!(b)).ok_or_else(wrong),
        Kind::Place => place(said, false).ok_or_else(wrong),
        Kind::Places => {
            let all = said.as_array().ok_or_else(wrong)?;
            if all.len() > MAX_PLACES {
                return Err(Error::field("value", "too_many"));
            }
            all.iter()
                .map(|p| place(p, true).ok_or_else(wrong))
                .collect::<Result<Vec<_>, _>>()
                .map(Json::Array)
        }
    }
}

/// Where it comes from: the table is there, and the formula can be read and does not need itself.
async fn checked_source(tx: &mut Tx, kind: Kind, name: &str, source: Source) -> Result<Source, Error> {
    match source {
        Source::Table {
            table_id,
            view_id,
            field,
            measure,
        } => {
            if kind != Kind::Number {
                return Err(Error::field("source", "invalid"));
            }
            if of_table(tx, table_id, view_id, field.as_deref(), measure)
                .await?
                .is_none()
            {
                return Err(Error::field("table_id", "invalid"));
            }
            let columns = bragnan_tables::fields(tx, table_id).await?;
            let field = field.and_then(|f| bragnan_tables::find(&columns, &f).map(|f| f.key.clone()));
            Ok(Source::Table {
                table_id,
                view_id,
                measure: field.is_some().then(|| measure.unwrap_or(Measure::Sum)),
                field,
            })
        }
        Source::Formula { formula } => {
            if !matches!(kind, Kind::Number | Kind::Date | Kind::Switch) {
                return Err(Error::field("source", "invalid"));
            }
            let formula = formula.trim().trim_start_matches('=').trim().to_owned();
            if formula.is_empty() {
                return Err(Error::field("formula", "required"));
            }
            if formula.len() > MAX_FORMULA {
                return Err(Error::field("formula", "too_long"));
            }
            let all = read(tx, "WHERE v.user_id = app_user() AND $1::uuid IS NULL", None).await?;
            let needs = named(&formula);
            if needs
                .iter()
                .any(|n| n != name && !all.iter().any(|v| v.name == *n))
            {
                return Err(Error::field("formula", "value_unknown"));
            }
            if reaches(&all, &formula, name) {
                return Err(Error::field("formula", "value_circle"));
            }
            // Read with a number for each name: 1 divides, and is seldom what makes a formula fail.
            let scope: Scope = needs
                .iter()
                .map(|n| (n.clone(), 1.0))
                .chain([("today".into(), 1.0)])
                .collect();
            let other: Scope = scope.keys().map(|k| (k.clone(), 7.0)).collect();
            if formula::compute(&formula, &scope).is_none() && formula::compute(&formula, &other).is_none() {
                return Err(Error::field("formula", "invalid"));
            }
            Ok(Source::Formula { formula })
        }
        Source::Api {
            connection_id,
            path,
            pointer,
            every,
        } => {
            if matches!(kind, Kind::Place | Kind::Places) {
                return Err(Error::field("source", "invalid"));
            }
            let there: bool =
                sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM api_connections WHERE id = $1)")
                    .bind(connection_id)
                    .fetch_one(&mut **tx)
                    .await
                    .map_err(db_err)?;
            if !there {
                return Err(Error::field("connection_id", "invalid"));
            }
            let (path, pointer) = (path.trim().to_owned(), pointer.trim().to_owned());
            for (field, said, most) in [("path", &path, MAX_PATH), ("pointer", &pointer, MAX_POINTER)] {
                if said.len() > most {
                    return Err(Error::field(field, "too_long"));
                }
                if !(said.is_empty() || said.starts_with('/')) || said.chars().any(char::is_control) {
                    return Err(Error::field(field, "invalid"));
                }
            }
            if path.is_empty() {
                return Err(Error::field("path", "required"));
            }
            if !(LEAST_EVERY..=MOST_EVERY).contains(&every) {
                return Err(Error::field("every", "out_of_range"));
            }
            Ok(Source::Api {
                connection_id,
                path,
                pointer,
                every,
            })
        }
    }
}

// ── Those that are read in an API ──────────────────────────────────────────

/// What a value of this kind takes of the answer of an API: a number may be written as a text there, a day comes with its hour.
pub fn taken(kind: Kind, shape: &Shape, pointer: &str, answer: &Json) -> Result<Json, &'static str> {
    let found = answer
        .pointer(pointer)
        .filter(|v| !v.is_null())
        .ok_or("nothing_there")?;
    let misfit = "misfit";
    match kind {
        // Its limits are those of what a person types: what an API says is what it is.
        Kind::Number => match found {
            Json::Number(_) => Some(found.clone()),
            Json::String(s) => {
                let n = s.trim().parse::<f64>().ok().filter(|n| n.is_finite());
                n.and_then(serde_json::Number::from_f64).map(Json::Number)
            }
            _ => None,
        }
        .ok_or(misfit),
        Kind::Text => {
            let text = match found {
                Json::String(s) => s.trim().to_owned(),
                Json::Number(_) | Json::Bool(_) => found.to_string(),
                _ => return Err(misfit),
            };
            Ok(json!(text.chars().take(MAX_TEXT).collect::<String>()))
        }
        Kind::Date => found
            .as_str()
            .and_then(|s| s.get(..10))
            .and_then(day)
            .map(|d| json!(d.to_string()))
            .ok_or(misfit),
        Kind::Switch => match found {
            Json::Bool(_) => Some(found.clone()),
            Json::Number(n) => n.as_f64().map(|n| json!(n != 0.0)),
            _ => None,
        }
        .ok_or(misfit),
        Kind::Choice | Kind::Place | Kind::Places => fit(kind, shape, found).map_err(|_| misfit),
    }
}

/// One to read now: what is asked, and whether its owner agreed to it.
#[derive(Debug, Clone)]
pub struct ToRead {
    pub connection_id: Uuid,
    pub path: String,
    pub approved: bool,
}

/// What has to be read for this value of the caller; nothing when it is not time yet. `pressed`: its owner asks for it.
pub async fn to_read(tx: &mut Tx, id: Uuid, pressed: bool) -> Result<Option<ToRead>, Error> {
    let v = read(tx, "WHERE v.id = $1", Some(id))
        .await?
        .pop()
        .ok_or_else(Error::not_found)?;
    let (
        Some(Source::Api {
            connection_id, path, ..
        }),
        Some(reading),
    ) = (v.source, v.reading)
    else {
        return Err(Error::field("source", "invalid"));
    };
    if v.access != "own" {
        return Err(Error::new(
            ErrorKind::Forbidden,
            "Only the person this belongs to reads it again.",
        ));
    }
    let due = reading.next_at.is_some_and(|at| at <= OffsetDateTime::now_utc());
    Ok((pressed || due).then_some(ToRead {
        connection_id,
        path,
        approved: v.asked.approved_at.is_some(),
    }))
}

/// It is not read before its owner agrees.
pub async fn wait(tx: &mut Tx, id: Uuid) -> Result<(), Error> {
    sqlx::query("UPDATE page_values SET failed_with = $2 WHERE id = $1 AND user_id = app_user()")
        .bind(id)
        .bind(WAITS)
        .execute(&mut **tx)
        .await
        .map_err(db_err)?;
    Ok(())
}

/// Its owner agrees that this address is read, or chose it.
pub async fn approve(tx: &mut Tx, id: Uuid) -> Result<(), Error> {
    sqlx::query(
        "UPDATE page_values SET approved_at = now()
         WHERE id = $1 AND user_id = app_user() AND source ->> 'from' = 'api'",
    )
    .bind(id)
    .execute(&mut **tx)
    .await
    .map_err(db_err)?;
    Ok(())
}

/// All the values of the caller that the same question answers: they are asked together, once.
const SAME: &str =
    "user_id = app_user() AND source ->> 'from' = 'api' AND source ->> 'connection_id' = $1::text
    AND source ->> 'path' = $2";

/// Says that it is being asked; `false` when it was a moment ago, by another screen.
pub async fn ask(tx: &mut Tx, what: &ToRead) -> Result<bool, Error> {
    let done = sqlx::query(sqlx::AssertSqlSafe(format!(
        "UPDATE page_values SET asked_at = now()
         WHERE {SAME} AND NOT EXISTS (SELECT 1 FROM page_values o WHERE o.user_id = app_user()
             AND o.source ->> 'connection_id' = $1::text AND o.source ->> 'path' = $2
             AND o.asked_at > now() - make_interval(secs => $3))"
    )))
    .bind(what.connection_id)
    .bind(&what.path)
    .bind(APART.as_seconds_f64())
    .execute(&mut **tx)
    .await
    .map_err(db_err)?;
    Ok(done.rows_affected() > 0)
}

/// A value that asks the same: its id, its kind, its shape, its source and what it is worth.
type Waiting = (
    Uuid,
    String,
    sqlx::types::Json<Shape>,
    sqlx::types::Json<Source>,
    Option<Json>,
);

/// Keeps what came of it, for every value that asks the same.
pub async fn answered(tx: &mut Tx, what: &ToRead, answer: Result<&Json, &str>) -> Result<(), Error> {
    let all: Vec<Waiting> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT id, kind, shape, source, value FROM page_values WHERE {SAME} FOR UPDATE"
    )))
    .bind(what.connection_id)
    .bind(&what.path)
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)?;
    for (id, kind, shape, source, was) in all {
        let (Ok(kind), Source::Api { pointer, .. }) = (Kind::try_from(kind), &source.0) else {
            continue;
        };
        let now = answer.and_then(|a| taken(kind, &shape.0, pointer, a));
        let changed = now.as_ref().is_ok_and(|v| Some(v) != was.as_ref());
        let (value, failed) = match now {
            Ok(v) => (Some(v), None),
            Err(code) => (None, Some(code)),
        };
        sqlx::query(
            "UPDATE page_values SET value = coalesce($2, value), failed_with = $3,
                 read_at = CASE WHEN $3::text IS NULL THEN now() ELSE read_at END,
                 failures = CASE WHEN $3::text IS NULL THEN 0 ELSE least(failures + 1, 100) END
             WHERE id = $1",
        )
        .bind(id)
        .bind(value)
        .bind(failed)
        .execute(&mut **tx)
        .await
        .map_err(db_err)?;
        if changed {
            shown_anew(tx, id).await?;
        }
    }
    Ok(())
}

/// What visitors of the web were given of a page that uses it is no longer what it shows.
async fn shown_anew(tx: &mut Tx, id: Uuid) -> Result<(), Error> {
    sqlx::query(
        "UPDATE pages p SET updated_at = now()
         WHERE EXISTS (SELECT 1 FROM page_tile_values u WHERE u.page_id = p.id AND u.value_id = $1)
           AND app_page_access(p.id) IN ('own', 'change')",
    )
    .bind(id)
    .execute(&mut **tx)
    .await
    .map_err(db_err)?;
    Ok(())
}

/// Whether a formula needs `name`, through others too. A chain that is too long counts as a circle.
fn reaches(all: &[Value], formula: &str, name: &str) -> bool {
    let mut next = named(formula);
    for _ in 0..MAX_CHAIN {
        if next.contains(name) {
            return true;
        }
        next = all
            .iter()
            .filter(|v| next.contains(&v.name))
            .filter_map(|v| match &v.source {
                Some(Source::Formula { formula }) => Some(named(formula)),
                _ => None,
            })
            .flatten()
            .collect();
        if next.is_empty() {
            return false;
        }
    }
    true
}

pub async fn create(tx: &mut Tx, req: &Request) -> Result<Value, Error> {
    let label = plain("label", req.label.as_deref().unwrap_or_default(), MAX_LABEL)?;
    if label.is_empty() {
        return Err(Error::field("label", "required"));
    }
    let kind = req.kind.ok_or_else(|| Error::field("kind", "required"))?;
    let names: Vec<String> = sqlx::query_scalar("SELECT name FROM page_values WHERE user_id = app_user()")
        .fetch_all(&mut **tx)
        .await
        .map_err(db_err)?;
    if names.len() as i64 >= MAX_VALUES {
        return Err(Error::field("label", "too_many"));
    }
    let mut taken = names;
    taken.extend(TAKEN.iter().map(|t| (*t).to_owned()));
    let name = bragnan_tables::key_for(&label, &taken, "value");
    let shape = checked_shape(kind, req.shape.clone().unwrap_or_default())?;
    let source = match req.source.clone().flatten() {
        Some(s) => Some(checked_source(tx, kind, &name, s).await?),
        None => None,
    };
    let value = match (&source, req.value.as_ref().and_then(Option::as_ref)) {
        (None, Some(v)) => Some(fit(kind, &shape, v)?),
        _ => None,
    };
    let everywhere = req.everywhere.unwrap_or(true);
    let id: Uuid = sqlx::query_scalar(
        "INSERT INTO page_values (tenant_id, user_id, name, label, kind, value, shape, source, everywhere, position)
         VALUES (app_tenant(), app_user(), $1, $2, $3, $4, $5, $6, $7,
                 (SELECT coalesce(max(position), 0) + 1 FROM page_values WHERE user_id = app_user()))
         RETURNING id",
    )
    .bind(&name)
    .bind(&label)
    .bind(kind.name())
    .bind(&value)
    .bind(sqlx::types::Json(&shape))
    .bind(source.as_ref().map(sqlx::types::Json))
    .bind(everywhere)
    .fetch_one(&mut **tx)
    .await
    .map_err(db_err)?;
    if !everywhere {
        put_on(tx, id, req.pages.as_deref().unwrap_or_default()).await?;
    }
    // A note may name it already: the assistant writes a page before its data, or somebody deleted it and makes it again.
    link_again(tx, Some(&name)).await?;
    get(tx, id).await
}

pub async fn update(tx: &mut Tx, id: Uuid, req: &Request) -> Result<Value, Error> {
    let was = get(tx, id).await?;
    let only_worth = req.label.is_none()
        && req.shape.is_none()
        && req.source.is_none()
        && req.everywhere.is_none()
        && req.pages.is_none();
    if was.access == "see" || (was.access != "own" && !only_worth) {
        return Err(Error::new(
            ErrorKind::Forbidden,
            "This belongs to somebody else: you cannot change it.",
        ));
    }
    if req.kind.is_some_and(|k| k != was.kind) {
        return Err(Error::field("kind", "invalid"));
    }
    let label = match &req.label {
        None => was.label.clone(),
        Some(l) => plain("label", l, MAX_LABEL)?,
    };
    if label.is_empty() {
        return Err(Error::field("label", "required"));
    }
    let shape = match &req.shape {
        None => was.shape.clone(),
        Some(s) => checked_shape(was.kind, s.clone())?,
    };
    let source = match &req.source {
        None => was.source.clone(),
        Some(None) => None,
        Some(Some(s)) => Some(checked_source(tx, was.kind, &was.name, s.clone()).await?),
    };
    let value = match (&source, &req.value) {
        (Some(_), Some(said)) if req.source.is_none() && (said.is_some() || was.access != "own") => {
            return Err(Error::field("value", "value_computed"));
        }
        // What was read stays until it is read again, unless it is asked elsewhere now.
        (Some(Source::Api { .. }), _) if source == was.source => was.value.clone(),
        (Some(_), _) => None,
        (None, Some(None)) => None,
        (None, Some(Some(v))) => Some(fit(was.kind, &shape, v)?),
        // What it was worth stays, unless the new limits or choices leave it out.
        (None, None) => was.value.as_ref().and_then(|v| fit(was.kind, &shape, v).ok()),
    };
    let everywhere = req.everywhere.unwrap_or(was.everywhere);
    let done = sqlx::query(
        "UPDATE page_values SET label = $2, shape = $3, source = $4, value = $5, everywhere = $6, updated_at = now(),
             read_at = CASE WHEN $7 THEN read_at END, approved_at = CASE WHEN $7 THEN approved_at END,
             failures = CASE WHEN $7 THEN failures ELSE 0 END, failed_with = CASE WHEN $7 THEN failed_with END
         WHERE id = $1",
    )
    .bind(id)
    .bind(&label)
    .bind(sqlx::types::Json(&shape))
    .bind(source.as_ref().map(sqlx::types::Json))
    .bind(&value)
    .bind(everywhere)
    // Nothing of these for one that is typed or computed.
    .bind(source == was.source)
    .execute(&mut **tx)
    .await
    .map_err(db_err)?;
    if done.rows_affected() == 0 {
        return Err(Error::not_found());
    }
    if everywhere && !was.everywhere {
        put_on(tx, id, &[]).await?;
    } else if !everywhere && let Some(pages) = &req.pages {
        put_on(tx, id, pages).await?;
    }
    if source != was.source {
        link_again(tx, None).await?;
    } else if everywhere != was.everywhere || req.pages.is_some() {
        link_again(tx, Some(&was.name)).await?;
    }
    shown_anew(tx, id).await?;
    get(tx, id).await
}

/// The pages where it is; those of the caller only.
async fn put_on(tx: &mut Tx, id: Uuid, pages: &[Uuid]) -> Result<(), Error> {
    sqlx::query("DELETE FROM page_value_pages WHERE value_id = $1")
        .bind(id)
        .execute(&mut **tx)
        .await
        .map_err(db_err)?;
    let wanted: BTreeSet<Uuid> = pages.iter().copied().collect();
    let done = sqlx::query(
        "INSERT INTO page_value_pages (value_id, page_id, tenant_id, user_id)
         SELECT $1, p.id, p.tenant_id, p.user_id FROM pages p WHERE p.id = ANY ($2) AND p.user_id = app_user()",
    )
    .bind(id)
    .bind(wanted.iter().copied().collect::<Vec<_>>())
    .execute(&mut **tx)
    .await
    .map_err(db_err)?;
    if done.rows_affected() != wanted.len() as u64 {
        return Err(Error::field("pages", "invalid"));
    }
    Ok(())
}

/// Takes it away. Refused while a formula needs it: what uses it on a page only shows that it is gone.
pub async fn delete(tx: &mut Tx, id: Uuid) -> Result<(), Error> {
    let was = get(tx, id).await?;
    if was.access != "own" {
        return Err(Error::new(
            ErrorKind::Forbidden,
            "This belongs to somebody else: you cannot delete it.",
        ));
    }
    let all = read(tx, "WHERE v.user_id = app_user() AND $1::uuid IS NULL", None).await?;
    if let Some(other) = all.iter().find(|v| match &v.source {
        Some(Source::Formula { formula }) => named(formula).contains(&was.name),
        _ => false,
    }) {
        return Err(Error::conflict(
            "value",
            "value_needed",
            format!("“{}” is worked out from it.", other.label),
        ));
    }
    sqlx::query("DELETE FROM page_values WHERE id = $1")
        .bind(id)
        .execute(&mut **tx)
        .await
        .map_err(db_err)?;
    Ok(())
}

// ── What uses them ─────────────────────────────────────────────────────────

/// The names in a text: `Hotel for {{travellers}} people`.
pub fn in_text(text: &str) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    let mut rest = text;
    while let Some(at) = rest.find("{{") {
        rest = &rest[at + 2..];
        let Some(end) = rest.find("}}") else { break };
        let name = rest[..end].trim();
        if is_name(name) {
            out.insert(name.to_owned());
        }
        rest = &rest[end + 2..];
    }
    out
}

/// Whether it may be the name of a value.
pub fn is_name(said: &str) -> bool {
    said.len() <= 60
        && said.starts_with(|c: char| c.is_ascii_lowercase())
        && said
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
}

/// What a widget uses: the names in its title and its texts, and those it lists (`values`, `follows`, the `where` of a table).
pub(crate) fn used(title: Option<&str>, config: &Json) -> BTreeSet<String> {
    let mut out = title.map(in_text).unwrap_or_default();
    if let Some(text) = config.get("text").and_then(Json::as_str) {
        out.extend(in_text(text));
    }
    // The steps of a timeline are texts too. One that comes from a row has an instant, and says only what is written there.
    let steps = config.get("steps").and_then(Json::as_array).into_iter().flatten();
    for step in steps.filter(|s| s.get("at").is_none()) {
        let said = ["text", "note"]
            .into_iter()
            .filter_map(|key| step.get(key)?.as_str());
        out.extend(said.flat_map(in_text));
    }
    for key in ["values", "follows"] {
        let names = config.get(key).and_then(Json::as_array).into_iter().flatten();
        out.extend(names.filter_map(Json::as_str).map(str::to_owned));
    }
    let conditions = config.get("where").and_then(Json::as_array).into_iter().flatten();
    out.extend(
        conditions
            .filter_map(|c| c.get("value").and_then(Json::as_str))
            .map(str::to_owned),
    );
    for key in ["place_value", "day_value", "amount_value"] {
        out.extend(config.get(key).and_then(Json::as_str).map(str::to_owned));
    }
    // What a number should reach may be other data.
    let gauges = config
        .get("gauges")
        .and_then(Json::as_array)
        .into_iter()
        .flatten();
    out.extend(
        gauges
            .filter_map(|g| g.get("most_value").and_then(Json::as_str))
            .map(str::to_owned),
    );
    let buttons = config
        .get("buttons")
        .and_then(Json::as_array)
        .into_iter()
        .flatten();
    out.extend(
        buttons
            .filter_map(|b| b.get("value").and_then(Json::as_str))
            .map(str::to_owned),
    );
    out
}

/// The names that the texts and the formulas of a widget say, for visitors of a page: not those a table is filtered by.
pub(crate) fn said_by(title: Option<&str>, config: &serde_json::Map<String, Json>) -> BTreeSet<String> {
    let mut said = config.clone();
    said.remove("where");
    used(title, &Json::Object(said))
}

/// What a table widget is filtered by, with what each value is worth; `None` when one is worth nothing, or is gone.
pub(crate) fn conditions(config: &Json, worth: &[Value]) -> Option<Vec<Condition>> {
    let said = config.get("where").and_then(Json::as_array).into_iter().flatten();
    said.map(|c| {
        let text = |key: &str| c.get(key).and_then(Json::as_str);
        let name = text("value")?;
        let value = worth.iter().find(|v| v.name == name)?.value.clone()?;
        Some(Condition {
            field: text("field")?.to_owned(),
            op: Op::Is,
            value,
        })
    })
    .collect()
}

/// Puts the place, the day and the amount that a widget follows in what it holds; `false` when one is worth nothing now.
pub(crate) fn settle(config: &mut serde_json::Map<String, Json>, worth: &[Value]) -> bool {
    for key in ["place_value", "day_value", "amount_value"] {
        let Some(name) = config.remove(key) else { continue };
        let value = worth
            .iter()
            .find(|v| name.as_str() == Some(v.name.as_str()))
            .and_then(|v| v.value.clone());
        match (key, value) {
            ("day_value", Some(day @ Json::String(_))) => {
                config.insert("day".into(), day);
            }
            ("amount_value", Some(amount @ Json::Number(_))) => {
                config.insert("amount".into(), amount);
            }
            // Rates are told for the usual amount then.
            ("amount_value", _) => {}
            ("place_value", Some(Json::Object(place))) => {
                let part = |key: &str| place.get(key).cloned().unwrap_or_default();
                config.insert("place".into(), part("name"));
                config.insert("lat".into(), part("lat"));
                config.insert("lon".into(), part("lon"));
            }
            _ => return false,
        }
    }
    true
}

/// Writes what a widget uses, with what its formulas need. A name that is not there is left out: the widget says so.
pub(crate) async fn link(tx: &mut Tx, page: Uuid, tile: Uuid, names: &BTreeSet<String>) -> Result<(), Error> {
    let all: Vec<(Uuid, String, Option<sqlx::types::Json<Source>>)> = if names.is_empty() {
        vec![]
    } else {
        sqlx::query_as(
            "SELECT v.id, v.name, v.source FROM page_values v
             WHERE v.user_id = (SELECT p.user_id FROM pages p WHERE p.id = $1)
               AND (v.everywhere OR EXISTS (SELECT 1 FROM page_value_pages w WHERE w.value_id = v.id AND w.page_id = $1)
                    OR EXISTS (SELECT 1 FROM page_tile_values u WHERE u.value_id = v.id AND u.page_id = $1))",
        )
        .bind(page)
        .fetch_all(&mut **tx)
        .await
        .map_err(db_err)?
    };
    let mut wanted: BTreeMap<Uuid, bool> = BTreeMap::new();
    let mut next = names.clone();
    for depth in 0..=MAX_CHAIN {
        let mut needed = BTreeSet::new();
        for (id, name, source) in &all {
            if !next.contains(name) || wanted.contains_key(id) {
                continue;
            }
            wanted.insert(*id, depth == 0);
            if let Some(sqlx::types::Json(Source::Formula { formula })) = source {
                needed.extend(named(formula));
            }
        }
        if needed.is_empty() {
            break;
        }
        next = needed;
    }
    sqlx::query("DELETE FROM page_tile_values WHERE tile_id = $1")
        .bind(tile)
        .execute(&mut **tx)
        .await
        .map_err(db_err)?;
    if !wanted.is_empty() {
        sqlx::query(
            "INSERT INTO page_tile_values (tile_id, value_id, page_id, tenant_id, direct)
             SELECT $1, w.id, $2, app_tenant(), w.direct FROM unnest($3::uuid[], $4::boolean[]) w (id, direct)",
        )
        .bind(tile)
        .bind(page)
        .bind(wanted.keys().copied().collect::<Vec<_>>())
        .bind(wanted.values().copied().collect::<Vec<_>>())
        .execute(&mut **tx)
        .await
        .map_err(db_err)?;
    }
    Ok(())
}

/// Writes again what the widgets of the caller reach: those that name `name`, or all when a formula needs others than before.
async fn link_again(tx: &mut Tx, name: Option<&str>) -> Result<(), Error> {
    let tiles: Vec<(Uuid, Uuid, Option<String>, Json)> = sqlx::query_as(
        "SELECT t.page_id, t.id, t.title, t.config FROM page_tiles t
         WHERE t.user_id = app_user()
           AND CASE WHEN $1::text IS NULL THEN EXISTS (SELECT 1 FROM page_tile_values u WHERE u.tile_id = t.id)
                    ELSE strpos(coalesce(t.title, '') || t.config::text, $1) > 0 END",
    )
    .bind(name)
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)?;
    for (page, tile, title, config) in tiles {
        let names = used(title.as_deref(), &config);
        if name.is_none_or(|n| names.contains(n)) {
            link(tx, page, tile, &names).await?;
        }
    }
    Ok(())
}

/// The pages with a widget that shows it, through a formula too: where a change of it is seen.
pub async fn shown_on(tx: &mut Tx, id: Uuid) -> Result<Vec<Uuid>, Error> {
    sqlx::query_scalar("SELECT DISTINCT page_id FROM page_tile_values WHERE value_id = $1")
        .bind(id)
        .fetch_all(&mut **tx)
        .await
        .map_err(db_err)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    fn names(of: &[&str]) -> BTreeSet<String> {
        of.iter().map(|n| (*n).to_owned()).collect()
    }

    #[test]
    fn a_text_and_a_formula_say_what_they_use() {
        assert_eq!(
            in_text("For {{ travellers }} until {{trip_end}}, {{/a/pointer}} {{Not One}} {{left"),
            names(&["travellers", "trip_end"])
        );
        assert_eq!(
            named("max(price * travellers, 1e3) + if(sunny, 2, pi) - today"),
            names(&["price", "sunny", "travellers"])
        );
        let config = json!({ "text": "{{a}}", "follows": ["b"], "where": [{ "field": "x", "value": "c" }] });
        assert_eq!(used(Some("{{d}}"), &config), names(&["a", "b", "c", "d"]));
    }

    #[test]
    fn a_widget_takes_the_place_and_the_day_it_follows() {
        let of = |name: &str, kind: Kind, value: Json| Value {
            id: Uuid::nil(),
            name: name.into(),
            label: name.into(),
            kind,
            value: Some(value),
            shape: Shape::default(),
            source: None,
            everywhere: true,
            pages: vec![],
            used_on: vec![],
            access: "own".into(),
            problem: None,
            reading: None,
            asked: Asked::default(),
            updated_at: OffsetDateTime::UNIX_EPOCH,
        };
        let worth = [
            of(
                "garden",
                Kind::Place,
                json!({ "name": "Garden", "lat": 1.5, "lon": 2.0 }),
            ),
            of("opening", Kind::Date, json!("2027-05-01")),
        ];
        let settled = |said: Json| {
            let mut config = said.as_object().cloned().unwrap();
            settle(&mut config, &worth).then_some(Json::Object(config))
        };
        assert_eq!(
            settled(json!({ "place_value": "garden", "unit": "fahrenheit" })),
            Some(json!({ "place": "Garden", "lat": 1.5, "lon": 2.0, "unit": "fahrenheit" }))
        );
        assert_eq!(
            settled(json!({ "day_value": "opening" })),
            Some(json!({ "day": "2027-05-01" }))
        );
        assert_eq!(settled(json!({ "day_value": "gone" })), None);
        assert_eq!(
            settled(json!({ "day": "2027-01-02" })),
            Some(json!({ "day": "2027-01-02" }))
        );
    }

    #[test]
    fn an_answer_gives_what_its_kind_takes() {
        let answer = json!({ "level": "3.5", "open": 1, "at": "2027-05-01T08:00:00Z", "name": " Harbour ", "list": [7], "none": null });
        let of = |kind: Kind, pointer: &str| taken(kind, &Shape::default(), pointer, &answer);
        assert_eq!(of(Kind::Number, "/level"), Ok(json!(3.5)));
        assert_eq!(of(Kind::Number, "/list/0"), Ok(json!(7)));
        assert_eq!(of(Kind::Switch, "/open"), Ok(json!(true)));
        assert_eq!(of(Kind::Date, "/at"), Ok(json!("2027-05-01")));
        assert_eq!(of(Kind::Text, "/name"), Ok(json!("Harbour")));
        assert_eq!(of(Kind::Text, "/list/0"), Ok(json!("7")));
        assert_eq!(of(Kind::Number, "/name"), Err("misfit"));
        assert_eq!(of(Kind::Text, "/list"), Err("misfit"));
        assert_eq!(of(Kind::Number, "/none"), Err("nothing_there"));
        assert_eq!(of(Kind::Number, "/gone"), Err("nothing_there"));
    }

    #[test]
    fn an_api_that_fails_is_asked_later_and_later_then_no_more() {
        let start = OffsetDateTime::UNIX_EPOCH;
        let after = |failures: i32| {
            let asked = Asked {
                read_at: Some(start),
                asked_at: Some(start + Duration::hours(2)),
                failures,
                ..Asked::default()
            };
            asked
                .reading(60, start)
                .next_at
                .map(|at| (at - start).whole_minutes())
        };
        assert_eq!(
            [0, 1, 2, 3, 100].map(after),
            [Some(60), Some(121), Some(124), None, None]
        );
        // Never read yet: at once.
        assert_eq!(Asked::default().reading(60, start).next_at, Some(start));
    }

    #[test]
    fn a_date_is_a_number_of_days() {
        let start = counted(Kind::Date, &json!("2027-05-01")).unwrap();
        let end = counted(Kind::Date, &json!("2027-05-08")).unwrap();
        assert_eq!(end - start, 7.0);
        assert_eq!(given(Kind::Date, start + 7.0), Some(json!("2027-05-08")));
        assert_eq!(given(Kind::Date, 1e12), None);
        assert_eq!(given(Kind::Switch, 0.0), Some(json!(false)));
    }

    #[test]
    fn only_what_fits_is_kept() {
        let none = Shape::default();
        let few = Shape {
            min: Some(1.0),
            max: Some(8.0),
            ..Shape::default()
        };
        assert_eq!(fit(Kind::Number, &few, &json!(4)).unwrap(), json!(4));
        assert!(fit(Kind::Number, &few, &json!(9)).is_err());
        assert!(fit(Kind::Number, &none, &json!("4")).is_err());
        assert!(fit(Kind::Date, &none, &json!("2027-02-30")).is_err());
        let sizes = Shape {
            choices: vec!["S".into(), "M".into()],
            ..Shape::default()
        };
        assert_eq!(fit(Kind::Choice, &sizes, &json!("M")).unwrap(), json!("M"));
        assert!(fit(Kind::Choice, &sizes, &json!("L")).is_err());
        let garden =
            json!({ "name": " Garden ", "lat": 1.5, "lon": 2, "note": "Gate", "day": "2027-05-01", "x": 1 });
        assert_eq!(
            fit(Kind::Place, &none, &garden).unwrap(),
            json!({ "name": "Garden", "lat": 1.5, "lon": 2.0 })
        );
        assert_eq!(
            fit(Kind::Places, &none, &json!([garden])).unwrap(),
            json!([{ "name": "Garden", "lat": 1.5, "lon": 2.0, "note": "Gate", "day": "2027-05-01" }])
        );
        assert!(fit(Kind::Place, &none, &json!({ "name": "X", "lat": 91, "lon": 0 })).is_err());
        assert!(checked_shape(Kind::Choice, Shape::default()).is_err());
        assert!(
            checked_shape(
                Kind::Number,
                Shape {
                    min: Some(3.0),
                    max: Some(1.0),
                    ..Shape::default()
                }
            )
            .is_err()
        );
    }
}
