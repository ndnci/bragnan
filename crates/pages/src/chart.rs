//! The chart of a table on a page (ADR-0288): what its rows are put together by, and what is counted of them. On screen the apps
//! choose the columns the same way (`packages/client/src/tableChart.ts`); visitors of a page on the web are given what was counted.

use bragnan_core::error::Error;
use bragnan_tables::query::{Measure, MeasureOf, Period};
use bragnan_tables::views::{CHARTS, Config};
use bragnan_tables::{Field, Kind, find};
use serde::Deserialize;
use serde_json::{Map, Value, json};

/// Those that show a second column: stacked, side by side, or crossed with the first.
const SPLIT: [&str; 6] = ["bars", "stacked", "line", "area", "radar", "heatmap"];
/// What rows are counted by, in the order in which one is chosen when none is.
const PARTS: [Kind; 8] = [
    Kind::Choice,
    Kind::Tags,
    Kind::Date,
    Kind::DateTime,
    Kind::Checkbox,
    Kind::Person,
    Kind::Row,
    Kind::Text,
];

fn counts_by(f: &Field) -> bool {
    PARTS.contains(&f.kind)
}
fn measured(f: &Field) -> bool {
    matches!(f.kind, Kind::Number | Kind::Money | Kind::Formula)
}

/// What a chart is made of: what is chosen, or what suits when nothing is or when a column is gone.
#[derive(Default)]
pub(crate) struct Columns<'a> {
    pub by: Option<&'a Field>,
    pub split: Option<&'a Field>,
    pub measure: Option<(&'a Field, MeasureOf)>,
    /// The numbers across of a cloud of points; those up are what is measured.
    pub across: Option<&'a Field>,
}

pub(crate) fn columns<'a>(fields: &'a [Field], looks: &Config) -> Columns<'a> {
    let shape = looks.chart.as_deref().unwrap_or("bars");
    if shape == "scatter" {
        let mut numbers = [Kind::Number, Kind::Money, Kind::Formula]
            .iter()
            .flat_map(|k| fields.iter().filter(move |f| f.kind == *k));
        let named = |key: Option<&str>| fields.iter().find(|f| Some(f.key.as_str()) == key && measured(f));
        let up = named(looks.measure.as_ref().map(|m| m.field.as_str()));
        let across = named(looks.against.as_deref())
            .or_else(|| numbers.clone().find(|f| Some(&f.key) != up.map(|u| &u.key)));
        let up = up.or_else(|| numbers.find(|f| Some(&f.key) != across.map(|a| &a.key)));
        return Columns {
            across,
            measure: up.map(|f| {
                let measure = Measure::Sum;
                let field = f.key.clone();
                (f, MeasureOf { field, measure })
            }),
            ..Columns::default()
        };
    }
    let mut fitting = PARTS
        .iter()
        .flat_map(|k| fields.iter().filter(move |f| f.kind == *k));
    let by = fields
        .iter()
        .find(|f| looks.group_by.as_deref() == Some(&f.key) && counts_by(f))
        .or_else(|| fitting.next());
    let split = fields
        .iter()
        .find(|f| looks.split_by.as_deref() == Some(&f.key) && counts_by(f))
        .filter(|f| SPLIT.contains(&shape) && by.is_some_and(|b| b.key != f.key));
    let measure = looks.measure.as_ref().and_then(|m| {
        fields
            .iter()
            .find(|f| f.key == m.field && measured(f))
            .map(|f| (f, m.clone()))
    });
    Columns {
        by,
        split,
        measure,
        across: None,
    }
}

/// What somebody chose of a chart, its columns by their key or their name.
pub(crate) fn checked(given: &Map<String, Value>, fields: &[Field]) -> Result<Map<String, Value>, Error> {
    let there = |key: &str| given.get(key).filter(|v| !v.is_null());
    let mut kept = Map::new();
    if let Some(shape) = there("chart") {
        if !shape.as_str().is_some_and(|s| CHARTS.contains(&s)) {
            return Err(Error::field("chart", "invalid"));
        }
        kept.insert("chart".into(), shape.clone());
    }
    let points = kept.get("chart") == Some(&json!("scatter"));
    match there("group_by") {
        Some(by) => {
            let by = by
                .as_str()
                .and_then(|k| find(fields, k))
                .filter(|f| counts_by(f))
                .ok_or_else(|| Error::field("group_by", "invalid"))?;
            kept.insert("group_by".into(), json!(by.key));
        }
        // It would have nothing to count by; points are drawn from numbers alone.
        None if !points && !fields.iter().any(counts_by) => {
            return Err(Error::field("group_by", "required"));
        }
        None => {}
    }
    if let Some(split) = there("split_by") {
        let split = split
            .as_str()
            .and_then(|k| find(fields, k))
            .filter(|f| counts_by(f) && kept.get("group_by") != Some(&json!(f.key)))
            .ok_or_else(|| Error::field("split_by", "invalid"))?;
        kept.insert("split_by".into(), json!(split.key));
    }
    if points && fields.iter().filter(|f| measured(f)).count() < 2 {
        return Err(Error::field("against", "required"));
    }
    if let Some(across) = there("against") {
        let across = across
            .as_str()
            .and_then(|k| find(fields, k))
            .filter(|f| measured(f))
            .ok_or_else(|| Error::field("against", "invalid"))?;
        kept.insert("against".into(), json!(across.key));
    }
    if let Some(period) = there("period") {
        let period = Period::deserialize(period).map_err(|_| Error::field("period", "invalid"))?;
        kept.insert("period".into(), json!(period));
    }
    if let Some(measure) = there("measure") {
        let wrong = || Error::field("measure", "invalid");
        let mut measure = MeasureOf::deserialize(measure).map_err(|_| wrong())?;
        measure.field = find(fields, &measure.field)
            .filter(|f| measured(f))
            .map(|f| f.key.clone())
            .ok_or_else(wrong)?;
        kept.insert("measure".into(), json!(measure));
    }
    Ok(kept)
}

/// How the chart of a widget is drawn, in the place of what the view of the table says.
pub(crate) fn drawn(looks: Config, config: &Value) -> Config {
    let of = |key: &str| config.get(key);
    Config {
        chart: of("chart").and_then(Value::as_str).map(str::to_owned),
        group_by: of("group_by").and_then(Value::as_str).map(str::to_owned),
        split_by: of("split_by").and_then(Value::as_str).map(str::to_owned),
        against: of("against").and_then(Value::as_str).map(str::to_owned),
        period: of("period").and_then(|p| Period::deserialize(p).ok()),
        measure: of("measure").and_then(|m| MeasureOf::deserialize(m).ok()),
        ..looks
    }
}
