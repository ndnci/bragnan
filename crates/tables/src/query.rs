//! Finding rows: conditions, a search, an order, and what the rows found add up to.
//!
//! What a condition compares is decided by the kind of its column, and every key and every value is a parameter of the
//! query, never a part of its text.

use std::collections::{BTreeMap, btree_map::Entry};

use bragnan_core::error::Error;
use bragnan_db::{Tx, db_err, sqlx};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sqlx::{Postgres, QueryBuilder};
use uuid::Uuid;

use crate::rows::{self, Row};
use crate::value::{self, Shape};
use crate::{Field, fields, find, get};

pub const MAX_CONDITIONS: usize = 30;
/// Rows given at once.
pub const MAX_PAGE: i64 = 500;
const PAGE: i64 = 100;
/// Groups of a summary.
const MAX_GROUPS: i64 = 200;
/// What those are made of, by a second column.
const MAX_PARTS: i64 = 2_000;
/// Points of a chart: beyond, they hide one another.
const MAX_POINTS: i64 = 500;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
#[schema(as = TableConditionOp)]
pub enum Op {
    /// The same; for a column that holds several values, one of them.
    Is,
    IsNot,
    Contains,
    DoesNotContain,
    Less,
    AtMost,
    More,
    AtLeast,
    Empty,
    NotEmpty,
}

#[derive(Debug, Clone, Serialize, Deserialize, utoipa::ToSchema)]
#[schema(as = TableCondition)]
pub struct Condition {
    /// The key or the name of a column.
    pub field: String,
    pub op: Op,
    /// What it is compared with, or a list of which one is enough. A date may be said from today: `today`, `today-7`,
    /// `today+30`. A person may be `me`.
    #[serde(default)]
    #[schema(value_type = Object)]
    pub value: Value,
}

#[derive(Debug, Clone, Serialize, Deserialize, utoipa::ToSchema)]
#[schema(as = TableSort)]
pub struct Sort {
    pub field: String,
    #[serde(default)]
    pub descending: bool,
}

/// Which rows.
#[derive(Debug, Clone, Default, Serialize, Deserialize, utoipa::ToSchema)]
#[schema(as = TableFilter)]
pub struct Filter {
    #[serde(default)]
    pub conditions: Vec<Condition>,
    /// One condition is enough, instead of all of them.
    #[serde(default)]
    pub any: bool,
    /// Words that the row has, in any of its texts and choices.
    #[serde(default)]
    pub search: Option<String>,
    /// Only what happens in these days, besides the conditions: a month of a calendar.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub days: Option<Days>,
    /// Besides everything above, all of these: what a widget of a page is filtered by (ADR-0285).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub also: Vec<Condition>,
}

#[derive(Debug, Clone, Serialize, Deserialize, utoipa::ToSchema)]
#[schema(as = TableDays)]
pub struct Days {
    /// A date, or a date and time: the day it was for whoever asks.
    pub field: String,
    /// The first day, `2026-12-01`.
    pub from: String,
    /// The last one.
    pub to: String,
}

#[derive(Debug, Clone, Default, Deserialize, utoipa::ToSchema)]
#[schema(as = TableQuery)]
pub struct Query {
    #[serde(flatten)]
    pub filter: Filter,
    /// Without any, the order people gave the rows.
    #[serde(default)]
    pub sort: Vec<Sort>,
    pub limit: Option<i64>,
    #[serde(default)]
    pub offset: i64,
}

#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
#[schema(as = TablePage)]
pub struct Page {
    pub rows: Vec<Row>,
    /// How many there are in all.
    pub total: i64,
    /// The names of the people, files, rows and tasks they name, by their id. What the caller cannot see is absent.
    pub labels: BTreeMap<Uuid, String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
#[schema(as = TableMeasure)]
pub enum Measure {
    Sum,
    Average,
    Least,
    Most,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
#[schema(as = TablePeriod)]
pub enum Period {
    Day,
    Week,
    Month,
    Year,
}

#[derive(Debug, Clone, Serialize, Deserialize, utoipa::ToSchema)]
#[schema(as = TableMeasureOf)]
pub struct MeasureOf {
    /// A number, an amount or a formula.
    pub field: String,
    pub measure: Measure,
}

#[derive(Debug, Clone, Default, Deserialize, utoipa::ToSchema)]
#[schema(as = TableSummaryRequest)]
pub struct SummaryRequest {
    #[serde(flatten)]
    pub filter: Filter,
    /// One group per value of this column; a row with several values counts in each.
    pub group_by: Option<String>,
    /// For a date: one group per period (default: the month).
    pub period: Option<Period>,
    /// Each group again, one part per value of this second column: what is stacked, or compared side by side.
    pub split_by: Option<String>,
    #[serde(default)]
    pub measures: Vec<MeasureOf>,
    /// Two columns of numbers: each row is a point, the first across and the second up.
    pub points: Option<[String; 2]>,
}

#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
#[schema(as = TableGroup)]
pub struct Group {
    /// The value, the id of the choice, or the first day of the period; absent for the rows without any.
    pub value: Option<String>,
    pub count: i64,
    /// In the order they were asked; absent when no row has a number there.
    pub measures: Vec<Option<f64>>,
}

/// What is in a group and has one value of the second column.
#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
#[schema(as = TablePart)]
pub struct Part {
    /// The value of its group.
    pub value: Option<String>,
    /// Its value in the second column, as in a group.
    pub split: Option<String>,
    pub count: i64,
    pub measures: Vec<Option<f64>>,
}

#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
#[schema(as = TableSummary)]
pub struct Summary {
    /// All the rows found.
    pub total: Group,
    pub groups: Vec<Group>,
    /// Only when a second column was asked; a part without any row is not there.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub parts: Vec<Part>,
    /// Only when points were asked: the rows that have both numbers, the newest first when there are too many.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[schema(value_type = Vec<Vec<f64>>)]
    pub points: Vec<(f64, f64)>,
    /// The names of what the groups are about, as in a page of rows.
    pub labels: BTreeMap<Uuid, String>,
}

/// What a query needs to know of who asks.
struct Here {
    timezone: String,
    today: jiff::civil::Date,
    me: Uuid,
}

async fn here(tx: &mut Tx) -> Result<Here, Error> {
    let (me, timezone): (Uuid, String) =
        sqlx::query_as("SELECT id, timezone FROM users WHERE id = app_user()")
            .fetch_one(&mut **tx)
            .await
            .map_err(db_err)?;
    let zone = jiff::tz::TimeZone::get(&timezone).ok();
    let timezone = if zone.is_some() { timezone } else { "UTC".into() };
    let today = jiff::Timestamp::now()
        .to_zoned_datetime(zone.unwrap_or(jiff::tz::TimeZone::UTC))
        .date();
    Ok(Here { timezone, today, me })
}

/// `2026-12-26`, `today`, `today-7`.
fn day(said: &str, today: jiff::civil::Date) -> Option<String> {
    if let Some(by) = said.trim().strip_prefix("today") {
        let by: i64 = if by.is_empty() { 0 } else { by.parse().ok()? };
        if by.abs() > 36_600 {
            return None;
        }
        return today
            .checked_add(jiff::Span::new().days(by))
            .ok()
            .map(|d| d.to_string());
    }
    value::day(said)
}

type Sql = QueryBuilder<Postgres>;

/// The value of a cell as SQL compares it.
fn cell(q: &mut Sql, f: &Field, here: &Here) {
    match f.kind.shape() {
        Shape::Text => {
            q.push("lower(r.cells->>").push_bind(f.key.clone()).push(")");
        }
        Shape::Number => {
            q.push("(r.cells->>").push_bind(f.key.clone()).push(")::float8");
        }
        Shape::Bool => {
            q.push("coalesce((r.cells->>")
                .push_bind(f.key.clone())
                .push(")::boolean, false)");
        }
        Shape::Day | Shape::One | Shape::Many => {
            q.push("(r.cells->>").push_bind(f.key.clone()).push(")");
        }
        Shape::Instant => {
            q.push("to_char((r.cells->>")
                .push_bind(f.key.clone())
                .push(")::timestamptz AT TIME ZONE ")
                .push_bind(here.timezone.clone())
                .push(", 'YYYY-MM-DD')");
        }
    }
}

fn escaped(said: &str) -> String {
    format!(
        "%{}%",
        said.to_lowercase()
            .replace('\\', "\\\\")
            .replace('%', "\\%")
            .replace('_', "\\_")
    )
}

fn condition(q: &mut Sql, f: &Field, c: &Condition, here: &Here) -> Result<(), Error> {
    let wrong = || Error::field(&f.key, "invalid");
    let shape = f.kind.shape();
    // Several values: one of them is enough.
    let given: Vec<&Value> = match &c.value {
        Value::Array(a) => a.iter().collect(),
        Value::Null => vec![],
        one => vec![one],
    };
    if given.len() > value::MAX_CHOICES {
        return Err(Error::field(&f.key, "too_many"));
    }
    let not = matches!(c.op, Op::IsNot | Op::DoesNotContain);
    match c.op {
        Op::Empty | Op::NotEmpty => {
            // A box that was never ticked is not ticked.
            if shape == Shape::Bool {
                q.push(if c.op == Op::Empty { "NOT " } else { "" });
                cell(q, f, here);
            } else {
                q.push(if c.op == Op::Empty { "NOT " } else { "" })
                    .push("(r.cells ? ")
                    .push_bind(f.key.clone())
                    .push(")");
            }
            return Ok(());
        }
        _ if given.is_empty() => return Err(Error::field(&f.key, "required")),
        Op::Contains | Op::DoesNotContain => {
            let Shape::Text = shape else {
                // For a column of choices, the same as being one of them.
                if matches!(shape, Shape::One | Shape::Many) {
                    let same = Condition {
                        op: if not { Op::IsNot } else { Op::Is },
                        ..c.clone()
                    };
                    return condition(q, f, &same, here);
                }
                return Err(wrong());
            };
            let like: Vec<String> = given
                .iter()
                .map(|v| v.as_str().map(escaped).ok_or_else(wrong))
                .collect::<Result<_, _>>()?;
            q.push(if not { "NOT coalesce(" } else { "coalesce(" });
            cell(q, f, here);
            q.push(" LIKE ANY (").push_bind(like).push("), false)");
            return Ok(());
        }
        Op::Is | Op::IsNot => {}
        Op::Less | Op::AtMost | Op::More | Op::AtLeast => {
            let sign = match c.op {
                Op::Less => " < ",
                Op::AtMost => " <= ",
                Op::More => " > ",
                _ => " >= ",
            };
            let [one] = given.as_slice() else {
                return Err(wrong());
            };
            q.push("coalesce(");
            cell(q, f, here);
            q.push(sign);
            match shape {
                Shape::Number => {
                    q.push_bind(as_number(one).ok_or_else(wrong)?);
                }
                Shape::Day | Shape::Instant => {
                    q.push_bind(one.as_str().and_then(|s| day(s, here.today)).ok_or_else(wrong)?);
                }
                _ => return Err(wrong()),
            }
            q.push(", false)");
            return Ok(());
        }
    }
    q.push(if not { "NOT coalesce(" } else { "coalesce(" });
    match shape {
        Shape::Many => {
            q.push("jsonb_exists_any(r.cells->")
                .push_bind(f.key.clone())
                .push(", ");
            q.push_bind(named(f, &given, here).ok_or_else(wrong)?).push(")");
        }
        Shape::One => {
            cell(q, f, here);
            q.push(" = ANY (")
                .push_bind(named(f, &given, here).ok_or_else(wrong)?)
                .push(")");
        }
        Shape::Text => {
            let said: Option<Vec<String>> = given
                .iter()
                .map(|v| v.as_str().map(|s| s.trim().to_lowercase()))
                .collect();
            cell(q, f, here);
            q.push(" = ANY (").push_bind(said.ok_or_else(wrong)?).push(")");
        }
        Shape::Number => {
            let said: Option<Vec<f64>> = given.iter().map(|v| as_number(v)).collect();
            cell(q, f, here);
            q.push(" = ANY (").push_bind(said.ok_or_else(wrong)?).push(")");
        }
        Shape::Bool => {
            let said: Option<Vec<bool>> = given.iter().map(|v| v.as_bool()).collect();
            cell(q, f, here);
            q.push(" = ANY (").push_bind(said.ok_or_else(wrong)?).push(")");
        }
        Shape::Day | Shape::Instant => {
            let said: Option<Vec<String>> = given
                .iter()
                .map(|v| v.as_str().and_then(|s| day(s, here.today)))
                .collect();
            cell(q, f, here);
            q.push(" = ANY (").push_bind(said.ok_or_else(wrong)?).push(")");
        }
    }
    q.push(", false)");
    Ok(())
}

fn as_number(v: &Value) -> Option<f64> {
    v.as_f64().or_else(|| v.as_str().and_then(value::number))
}

/// The ids a condition names: a choice by its name too, and oneself as `me`.
fn named(f: &Field, given: &[&Value], here: &Here) -> Option<Vec<String>> {
    given
        .iter()
        .map(|v| {
            let said = v.as_str()?;
            if f.kind.names_another() {
                if f.kind == crate::Kind::Person && said == "me" {
                    return Some(here.me.to_string());
                }
                return Uuid::parse_str(said).ok().map(|id| id.to_string());
            }
            match value::read(f, v).ok()?? {
                Value::String(id) => Some(id),
                Value::Array(a) if a.len() == 1 => a[0].as_str().map(str::to_owned),
                _ => None,
            }
        })
        .collect()
}

fn wanted(q: &mut Sql, table: Uuid, columns: &[Field], filter: &Filter, here: &Here) -> Result<(), Error> {
    if filter.conditions.len() > MAX_CONDITIONS || filter.also.len() > MAX_CONDITIONS {
        return Err(Error::field("conditions", "too_many"));
    }
    q.push(" WHERE r.table_id = ").push_bind(table);
    if let Some(words) = filter.search.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        if words.chars().count() > 200 {
            return Err(Error::field("search", "too_long"));
        }
        for word in words.split_whitespace().take(12) {
            q.push(" AND r.words LIKE ").push_bind(escaped(word));
        }
    }
    if let Some(d) = &filter.days {
        let f = find(columns, &d.field).ok_or_else(|| Error::field(&d.field, "unknown_field"))?;
        if !matches!(f.kind.shape(), Shape::Day | Shape::Instant) {
            return Err(Error::field(&d.field, "invalid"));
        }
        for (op, said) in [(Op::AtLeast, &d.from), (Op::AtMost, &d.to)] {
            q.push(" AND ");
            let c = Condition {
                field: d.field.clone(),
                op,
                value: Value::String(said.clone()),
            };
            condition(q, f, &c, here)?;
        }
    }
    for c in &filter.also {
        q.push(" AND ");
        let f = find(columns, &c.field).ok_or_else(|| Error::field(&c.field, "unknown_field"))?;
        condition(q, f, c, here)?;
    }
    if filter.conditions.is_empty() {
        return Ok(());
    }
    q.push(" AND (");
    for (n, c) in filter.conditions.iter().enumerate() {
        if n > 0 {
            q.push(if filter.any { " OR " } else { " AND " });
        }
        let f = find(columns, &c.field).ok_or_else(|| Error::field(&c.field, "unknown_field"))?;
        condition(q, f, c, here)?;
    }
    q.push(")");
    Ok(())
}

fn order(q: &mut Sql, columns: &[Field], sort: &[Sort], here: &Here) -> Result<(), Error> {
    q.push(" ORDER BY ");
    for s in sort.iter().take(5) {
        let f = find(columns, &s.field).ok_or_else(|| Error::field(&s.field, "unknown_field"))?;
        match f.kind.shape() {
            // In the order of the choices, as the column shows them.
            Shape::One => {
                let ids: Vec<String> = f.options.choices.iter().map(|c| c.id.clone()).collect();
                q.push("array_position(").push_bind(ids).push(", ");
                cell(q, f, here);
                q.push(")");
            }
            // The instant itself, not its day.
            Shape::Instant => {
                q.push("(r.cells->>").push_bind(f.key.clone()).push(")");
            }
            _ => cell(q, f, here),
        }
        q.push(if s.descending {
            " DESC NULLS LAST, "
        } else {
            " ASC NULLS LAST, "
        });
    }
    q.push("r.position, r.id");
    Ok(())
}

pub async fn find_rows(tx: &mut Tx, table: Uuid, query: &Query) -> Result<Page, Error> {
    get(tx, table).await?;
    let columns = fields(tx, table).await?;
    let here = here(tx).await?;
    let mut q = QueryBuilder::new("SELECT count(*) FROM data_rows r");
    wanted(&mut q, table, &columns, &query.filter, &here)?;
    let total: i64 = q
        .build_query_scalar()
        .fetch_one(&mut **tx)
        .await
        .map_err(db_err)?;
    let mut q = QueryBuilder::new(format!("SELECT {} FROM data_rows r", rows::COLUMNS));
    wanted(&mut q, table, &columns, &query.filter, &here)?;
    order(&mut q, &columns, &query.sort, &here)?;
    q.push(" LIMIT ")
        .push_bind(query.limit.unwrap_or(PAGE).clamp(1, MAX_PAGE))
        .push(" OFFSET ")
        .push_bind(query.offset.max(0));
    let rows: Vec<Row> = q.build_query_as().fetch_all(&mut **tx).await.map_err(db_err)?;
    let labels = rows::labels(tx, &columns, rows.iter().map(|r| &r.cells)).await?;
    Ok(Page { rows, total, labels })
}

pub async fn summary(tx: &mut Tx, table: Uuid, req: &SummaryRequest) -> Result<Summary, Error> {
    get(tx, table).await?;
    let columns = fields(tx, table).await?;
    let here = here(tx).await?;
    if req.measures.len() > 10 {
        return Err(Error::field("measures", "too_many"));
    }
    let measured: Vec<(&Field, Measure)> = req
        .measures
        .iter()
        .map(|m| {
            find(&columns, &m.field)
                .filter(|f| f.kind.shape() == Shape::Number)
                .map(|f| (f, m.measure))
                .ok_or_else(|| Error::field(&m.field, "invalid"))
        })
        .collect::<Result<_, _>>()?;
    let named = |said: &Option<String>, field: &str| match said.as_deref() {
        None => Ok(None),
        Some(said) => find(&columns, said)
            .map(Some)
            .ok_or_else(|| Error::field(field, "invalid")),
    };
    let by = named(&req.group_by, "group_by")?;
    let split = named(&req.split_by, "split_by")?;
    if split.is_some() && (by.is_none() || split.map(|f| &f.key) == by.map(|f| &f.key)) {
        return Err(Error::field("split_by", "invalid"));
    }

    let total = groups(tx, table, &columns, req, None, &measured, &here)
        .await?
        .pop()
        .unwrap_or(Group {
            value: None,
            count: 0,
            measures: vec![None; measured.len()],
        });
    let mut found = match by {
        Some(_) => groups(tx, table, &columns, req, by, &measured, &here).await?,
        None => vec![],
    };
    let mut labels = BTreeMap::new();
    if let Some(f) = by {
        if !f.options.choices.is_empty() {
            // In the order of the choices, those without a row too: an empty one says something.
            let mut all: Vec<Group> = f
                .options
                .choices
                .iter()
                .map(|c| {
                    found
                        .iter()
                        .position(|g| g.value.as_deref() == Some(c.id.as_str()))
                        .map(|at| found.swap_remove(at))
                        .unwrap_or_else(|| Group {
                            value: Some(c.id.clone()),
                            count: 0,
                            measures: vec![None; measured.len()],
                        })
                })
                .collect();
            all.extend(found.into_iter().filter(|g| g.value.is_none()));
            found = all;
        } else if f.kind.names_another() {
            let ids: Vec<&str> = found.iter().filter_map(|g| g.value.as_deref()).collect();
            let cells = serde_json::json!({ f.key.as_str(): ids });
            labels = rows::labels(tx, &columns, std::iter::once(&cells)).await?;
        }
    }
    let mut crossed = vec![];
    if let (Some(by), Some(split)) = (by, split) {
        crossed = parts(tx, table, &columns, req, (by, split), &measured, &here).await?;
        if split.kind.names_another() {
            let mut ids: Vec<&str> = crossed.iter().filter_map(|p| p.split.as_deref()).collect();
            ids.sort_unstable();
            ids.dedup();
            let cells = serde_json::json!({ split.key.as_str(): ids });
            labels.extend(rows::labels(tx, &columns, std::iter::once(&cells)).await?);
        }
    }
    let points = match &req.points {
        None => vec![],
        Some(two) => points(tx, table, &columns, req, two, &here).await?,
    };
    Ok(Summary {
        total,
        groups: found,
        parts: crossed,
        points,
        labels,
    })
}

/// What the rows are told apart by, as one column of the answer. `each`: the name of the values of a column that has several.
fn told(q: &mut Sql, f: &Field, period: Option<Period>, each: &str, here: &Here) {
    match f.kind.shape() {
        shape if rows::many(shape) => {
            q.push(each).push(".v");
        }
        Shape::Day | Shape::Instant => {
            let period = match period.unwrap_or(Period::Month) {
                Period::Day => "day",
                Period::Week => "week",
                Period::Month => "month",
                Period::Year => "year",
            };
            q.push("to_char(date_trunc(").push_bind(period).push(", (");
            cell(q, f, here);
            q.push(")::date::timestamp), 'YYYY-MM-DD')");
        }
        Shape::Text => {
            // As it was written, whatever its capitals.
            q.push("min(trim(r.cells->>").push_bind(f.key.clone()).push("))");
        }
        _ => {
            q.push("(");
            cell(q, f, here);
            q.push(")::text");
        }
    }
}

/// How many rows, and what is measured of them.
fn measures(q: &mut Sql, measured: &[(&Field, Measure)], here: &Here) {
    q.push("count(*) AS count, ARRAY[");
    for (n, (f, m)) in measured.iter().enumerate() {
        if n > 0 {
            q.push(", ");
        }
        q.push(match m {
            Measure::Sum => "sum(",
            Measure::Average => "avg(",
            Measure::Least => "min(",
            Measure::Most => "max(",
        });
        cell(q, f, here);
        q.push(")");
    }
    q.push("]::float8[] AS measures");
}

/// Each value of a column that has several.
fn several(q: &mut Sql, f: &Field, each: &str) {
    if rows::many(f.kind.shape()) {
        q.push(" LEFT JOIN LATERAL jsonb_array_elements_text(coalesce(r.cells->")
            .push_bind(f.key.clone())
            .push(format!(", '[]'::jsonb)) AS {each}(v) ON true"));
    }
}

/// Both values, how many rows have them, and what was measured of those.
type Counted = (Option<String>, Option<String>, i64, Vec<Option<f64>>);

/// The rows counted by two columns at once.
async fn parts(
    tx: &mut Tx,
    table: Uuid,
    columns: &[Field],
    req: &SummaryRequest,
    (by, split): (&Field, &Field),
    measured: &[(&Field, Measure)],
    here: &Here,
) -> Result<Vec<Part>, Error> {
    let mut q = QueryBuilder::new("SELECT ");
    told(&mut q, by, req.period, "g", here);
    q.push(" AS value, ");
    told(&mut q, split, req.period, "s", here);
    q.push(" AS split, ");
    measures(&mut q, measured, here);
    q.push(" FROM data_rows r");
    several(&mut q, by, "g");
    several(&mut q, split, "s");
    wanted(&mut q, table, columns, &req.filter, here)?;
    for (f, before, at) in [(by, " GROUP BY ", "1"), (split, ", ", "2")] {
        q.push(before);
        if f.kind.shape() == Shape::Text {
            q.push("lower(trim(r.cells->>")
                .push_bind(f.key.clone())
                .push("))");
        } else {
            q.push(at);
        }
    }
    q.push(" ORDER BY count(*) DESC, 1, 2 LIMIT ")
        .push_bind(MAX_PARTS);
    let found: Vec<Counted> = q.build_query_as().fetch_all(&mut **tx).await.map_err(db_err)?;
    Ok(found
        .into_iter()
        .map(|(value, split, count, measures)| Part {
            value,
            split,
            count,
            measures,
        })
        .collect())
}

/// The rows that have both numbers, as points.
async fn points(
    tx: &mut Tx,
    table: Uuid,
    columns: &[Field],
    req: &SummaryRequest,
    two: &[String; 2],
    here: &Here,
) -> Result<Vec<(f64, f64)>, Error> {
    let number = |said: &str| {
        find(columns, said)
            .filter(|f| f.kind.shape() == Shape::Number)
            .ok_or_else(|| Error::field("points", "invalid"))
    };
    let (across, up) = (number(&two[0])?, number(&two[1])?);
    let mut q = QueryBuilder::new("SELECT x, y FROM (SELECT ");
    cell(&mut q, across, here);
    q.push(" AS x, ");
    cell(&mut q, up, here);
    q.push(" AS y, r.id FROM data_rows r");
    wanted(&mut q, table, columns, &req.filter, here)?;
    q.push(") AS p WHERE x IS NOT NULL AND y IS NOT NULL ORDER BY id DESC LIMIT ")
        .push_bind(MAX_POINTS);
    q.build_query_as().fetch_all(&mut **tx).await.map_err(db_err)
}

async fn groups(
    tx: &mut Tx,
    table: Uuid,
    columns: &[Field],
    req: &SummaryRequest,
    by: Option<&Field>,
    measured: &[(&Field, Measure)],
    here: &Here,
) -> Result<Vec<Group>, Error> {
    let mut q = QueryBuilder::new("SELECT ");
    match by {
        None => {
            q.push("NULL::text");
        }
        Some(f) => told(&mut q, f, req.period, "g", here),
    }
    q.push(" AS value, ");
    measures(&mut q, measured, here);
    q.push(" FROM data_rows r");
    if let Some(f) = by {
        several(&mut q, f, "g");
    }
    wanted(&mut q, table, columns, &req.filter, here)?;
    if let Some(f) = by {
        match f.kind.shape() {
            Shape::Text => {
                q.push(" GROUP BY lower(trim(r.cells->>")
                    .push_bind(f.key.clone())
                    .push(")) ORDER BY count(*) DESC, 1");
            }
            Shape::Day | Shape::Instant | Shape::Number | Shape::Bool => {
                q.push(" GROUP BY 1 ORDER BY 1 NULLS LAST");
            }
            Shape::One | Shape::Many => {
                q.push(" GROUP BY 1 ORDER BY count(*) DESC, 1");
            }
        }
    }
    q.push(" LIMIT ").push_bind(MAX_GROUPS);
    let found: Vec<(Option<String>, i64, Vec<Option<f64>>)> =
        q.build_query_as().fetch_all(&mut **tx).await.map_err(db_err)?;
    Ok(found
        .into_iter()
        .map(|(value, count, measures)| Group {
            value,
            count,
            measures,
        })
        .collect())
}

/// Rows of any table that have these words, for the search of the whole app: the newest first.
#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
#[schema(as = TableRowFound)]
pub struct Found {
    pub table_id: Uuid,
    pub table_name: String,
    pub row_id: Uuid,
    pub title: String,
}

pub async fn search(tx: &mut Tx, words: &str, limit: i64) -> Result<Vec<Found>, Error> {
    let words: Vec<String> = words.split_whitespace().take(12).map(escaped).collect();
    if words.is_empty() {
        return Ok(vec![]);
    }
    let there: Vec<(Uuid, String, Uuid, Value)> = sqlx::query_as(
        "SELECT t.id, t.name, r.id, r.cells FROM data_rows r JOIN data_tables t ON t.id = r.table_id
         WHERE t.archived_at IS NULL AND r.words LIKE ALL ($1) ORDER BY r.updated_at DESC LIMIT $2",
    )
    .bind(words)
    .bind(limit.clamp(1, 50))
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)?;
    let mut known: BTreeMap<Uuid, Vec<Field>> = BTreeMap::new();
    let mut out = Vec::with_capacity(there.len());
    for (table_id, table_name, row_id, cells) in there {
        let columns = match known.entry(table_id) {
            Entry::Occupied(e) => e.into_mut(),
            Entry::Vacant(e) => e.insert(fields(tx, table_id).await?),
        };
        out.push(Found {
            table_id,
            table_name,
            row_id,
            title: rows::named(columns, &cells),
        });
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_day_may_be_said_from_today() {
        let today = jiff::civil::date(2026, 12, 26);
        for (said, is) in [
            ("today", Some("2026-12-26")),
            ("today-7", Some("2026-12-19")),
            ("today+30", Some("2027-01-25")),
            ("2026-01-02", Some("2026-01-02")),
            ("today+999999999", None),
            ("today or so", None),
            ("tomorrow", None),
        ] {
            assert_eq!(day(said, today).as_deref(), is, "{said}");
        }
    }

    #[test]
    fn what_is_searched_is_never_a_pattern() {
        assert_eq!(escaped("50%_A\\"), "%50\\%\\_a\\\\%");
    }
}
