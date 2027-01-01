//! The chart of a table on a page (ADR-0288): what its rows are put together by, and what is counted of them. On screen the apps
//! choose the columns the same way (`packages/client/src/tableChart.ts`); visitors of a page on the web are given what was counted.

use bragnan_core::error::Error;
use bragnan_tables::query::{MeasureOf, Period};
use bragnan_tables::views::Config;
use bragnan_tables::{Field, Kind, find};
use serde::Deserialize;
use serde_json::{Map, Value, json};

const SHAPES: [&str; 3] = ["bars", "line", "pie"];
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

/// What a chart counts by, and what it measures: what is chosen, or what suits when nothing is or when a column is gone.
pub(crate) fn columns<'a>(
    fields: &'a [Field],
    looks: &Config,
) -> (Option<&'a Field>, Option<(&'a Field, MeasureOf)>) {
    let mut fitting = PARTS
        .iter()
        .flat_map(|k| fields.iter().filter(move |f| f.kind == *k));
    let by = fields
        .iter()
        .find(|f| looks.group_by.as_deref() == Some(&f.key) && counts_by(f))
        .or_else(|| fitting.next());
    let measure = looks.measure.as_ref().and_then(|m| {
        fields
            .iter()
            .find(|f| f.key == m.field && measured(f))
            .map(|f| (f, m.clone()))
    });
    (by, measure)
}

/// What somebody chose of a chart, its columns by their key or their name.
pub(crate) fn checked(given: &Map<String, Value>, fields: &[Field]) -> Result<Map<String, Value>, Error> {
    let there = |key: &str| given.get(key).filter(|v| !v.is_null());
    let mut kept = Map::new();
    if let Some(shape) = there("chart") {
        if !shape.as_str().is_some_and(|s| SHAPES.contains(&s)) {
            return Err(Error::field("chart", "invalid"));
        }
        kept.insert("chart".into(), shape.clone());
    }
    match there("group_by") {
        Some(by) => {
            let by = by
                .as_str()
                .and_then(|k| find(fields, k))
                .filter(|f| counts_by(f))
                .ok_or_else(|| Error::field("group_by", "invalid"))?;
            kept.insert("group_by".into(), json!(by.key));
        }
        // It would have nothing to count by.
        None if !fields.iter().any(counts_by) => return Err(Error::field("group_by", "required")),
        None => {}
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
        period: of("period").and_then(|p| Period::deserialize(p).ok()),
        measure: of("measure").and_then(|m| MeasureOf::deserialize(m).ok()),
        ..looks
    }
}
