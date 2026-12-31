//! What a timeline holds (ADR-0288): steps of its own, and what of a table its rows are read by. On screen the apps read the rows
//! themselves, as for a table (`packages/client/src/timeline.ts`); visitors of a page on the web are given the steps, never the
//! table. The calendar it can show is that of whoever looks at it, read by their app: nothing of it is ever here.

use bragnan_core::error::{Error, ErrorKind};
use bragnan_db::Tx;
use bragnan_tables::query::{Condition, Op, Page, Query, Sort};
use bragnan_tables::value::Shape;
use bragnan_tables::{Field, Kind};
use serde_json::{Map, Value, json};
use uuid::Uuid;

use crate::values;

/// Steps of its own, and the words of one (`packages/client/src/timeline.ts`).
const MAX_STEPS: usize = 60;
const MAX_WORDS: usize = 200;
const MAX_NOTE: usize = 500;

/// The steps somebody wrote, with only what a step has.
pub(crate) fn steps(given: &Map<String, Value>) -> Result<Vec<Value>, Error> {
    let said: Vec<&Value> = given
        .get("steps")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .collect();
    if said.len() > MAX_STEPS {
        return Err(Error::field("steps", "too_many"));
    }
    said.into_iter().map(step).collect()
}

fn step(given: &Value) -> Result<Value, Error> {
    let text = |key: &str| {
        given
            .get(key)
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|t| !t.is_empty())
    };
    let what = text("text").ok_or_else(|| Error::field("steps", "required"))?;
    if what.chars().count() > MAX_WORDS {
        return Err(Error::field("steps", "too_long"));
    }
    let mut kept = Map::from_iter([("text".to_owned(), json!(what))]);
    if let Some(day) = text("day") {
        let day = time::Date::parse(day, time::macros::format_description!("[year]-[month]-[day]"))
            .map_err(|_| Error::field("steps", "invalid"))?;
        kept.insert("day".into(), json!(day.to_string()));
        // A time without its day says nothing.
        if let Some(at) = text("time") {
            let at = time::Time::parse(
                at,
                time::macros::format_description!("[hour padding:none]:[minute]"),
            )
            .map_err(|_| Error::field("steps", "invalid"))?;
            kept.insert(
                "time".into(),
                json!(format!("{:02}:{:02}", at.hour(), at.minute())),
            );
        }
    }
    if let Some(note) = text("note") {
        if note.chars().count() > MAX_NOTE {
            return Err(Error::field("steps", "too_long"));
        }
        kept.insert("note".into(), json!(note));
    }
    Ok(Value::Object(kept))
}

/// The columns it reads: the day, what happens and a word about it, by the key or the name of each.
pub(crate) fn columns(given: &Map<String, Value>, fields: &[Field]) -> Result<Map<String, Value>, Error> {
    let mut kept = Map::new();
    for key in ["day_field", "what_field", "note_field"] {
        let said = given.get(key).and_then(Value::as_str).filter(|t| !t.is_empty());
        let Some(said) = said else {
            if key == "day_field" {
                return Err(Error::field(key, "required"));
            }
            continue;
        };
        let field = bragnan_tables::find(fields, said)
            .filter(|f| if key == "day_field" { dated(f) } else { worded(f) })
            .ok_or_else(|| Error::field(key, "invalid"))?;
        kept.insert(key.into(), json!(field.key));
    }
    Ok(kept)
}

fn dated(field: &Field) -> bool {
    matches!(field.kind, Kind::Date | Kind::DateTime)
}

/// It is read as words, without what says how a number or a day is written.
fn worded(field: &Field) -> bool {
    matches!(field.kind.shape(), Shape::Text | Shape::One | Shape::Many)
}

/// It only shows the calendar of whoever looks at it: a visitor has none here.
pub(crate) fn theirs(config: &Value) -> bool {
    config.get("calendar") == Some(&Value::Bool(true))
        && ["steps", "values", "table_id"]
            .iter()
            .all(|key| config.get(key).is_none())
}

/// Puts the rows of the table in the steps, for who cannot read the table; `false` when there is nothing left to show.
pub(crate) async fn settle(
    tx: &mut Tx,
    config: &mut Map<String, Value>,
    worth: &[values::Value],
) -> Result<bool, Error> {
    let whole = Value::Object(config.clone());
    let table = config
        .remove("table_id")
        .and_then(|t| Uuid::parse_str(t.as_str()?).ok());
    for key in [
        "view_id",
        "where",
        "day_field",
        "what_field",
        "note_field",
        "calendar",
    ] {
        config.remove(key);
    }
    if let Some(table) = table {
        let read = match rows(tx, table, &whole, worth).await {
            Ok(read) => read,
            // The table is gone, or its view filters by a column that is: nothing is shown, rather than everything.
            Err(e) if matches!(e.kind, ErrorKind::NotFound | ErrorKind::Validation) => vec![],
            Err(e) => return Err(e),
        };
        if !read.is_empty() {
            let own = config.entry("steps").or_insert_with(|| json!([]));
            if let Some(own) = own.as_array_mut() {
                own.extend(read);
            }
        }
    }
    Ok(config.contains_key("steps") || config.contains_key("values"))
}

async fn rows(
    tx: &mut Tx,
    table: Uuid,
    config: &Value,
    worth: &[values::Value],
) -> Result<Vec<Value>, Error> {
    let Some(more) = values::conditions(config, worth) else {
        return Ok(vec![]);
    };
    let text = |key: &str| config.get(key).and_then(Value::as_str);
    let detail = bragnan_tables::detail(tx, table).await?;
    let of = |key: &str| text(key).and_then(|k| detail.fields.iter().find(|f| f.key == k));
    let Some(day) = of("day_field").filter(|f| dated(f)) else {
        return Ok(vec![]);
    };
    let what = of("what_field").or_else(|| bragnan_tables::title(&detail.fields));
    let note = of("note_field");
    let view = text("view_id").and_then(|id| detail.views.iter().find(|v| v.id.to_string() == id));
    let filter = view.map(|v| v.config.filter.clone()).unwrap_or_default();
    let part = crate::kinds::timeline_part();
    let coming = config.get("coming") == Some(&Value::Bool(true));
    let mut out = Vec::new();
    for (op, limit) in [(Op::AtLeast, part.ahead), (Op::Less, part.behind)] {
        let behind = op == Op::Less;
        if behind && coming {
            continue;
        }
        let mut filter = filter.clone();
        filter.also.extend(more.iter().cloned());
        filter.also.push(Condition {
            field: day.key.clone(),
            op,
            value: json!("today"),
        });
        let query = Query {
            filter,
            sort: vec![Sort {
                field: day.key.clone(),
                descending: behind,
            }],
            limit: Some(limit),
            offset: 0,
        };
        let Page { rows, labels, .. } = bragnan_tables::query::find_rows(tx, table, &query).await?;
        let said = |field: Option<&Field>, cells: &Value| {
            field
                .and_then(|f| Some(bragnan_tables::value::shown(f, cells.get(&f.key)?, &labels)))
                .filter(|t| !t.is_empty())
        };
        for row in &rows {
            // The instant is written as it is: each visitor reads it in their own zone.
            let Some(at) = row.cells.get(&day.key).and_then(Value::as_str) else {
                continue;
            };
            let mut step = json!({ "at": at, "text": said(what, &row.cells).unwrap_or_default() });
            if let Some(note) = said(note, &row.cells) {
                step["note"] = json!(note);
            }
            out.push(step);
        }
    }
    Ok(out)
}
