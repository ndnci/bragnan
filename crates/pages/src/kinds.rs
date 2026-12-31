//! What a page can hold: `contracts/page-tiles.json`, which the web app and the phone app read too.

use std::sync::LazyLock;

use bragnan_core::error::Error;
use bragnan_db::{Tx, db_err, sqlx};
use serde::Deserialize;
use serde_json::{Map, Value, json};
use uuid::Uuid;

/// Columns of a page on a wide screen.
pub const COLUMNS: i32 = 12;
/// The words of an answer that is kept, and of a note.
const MAX_ANSWER: usize = 60_000;
const MAX_NOTE: usize = 10_000;
/// Shortcuts of one tile, and the minutes of a timer (`packages/client/src/pages.ts`).
const MAX_LINKS: usize = 24;
const MAX_MINUTES: i64 = 1440;
/// Data that one widget names, and conditions of a table that follow some (ADR-0285).
const MAX_NAMES: usize = 40;
const MAX_WHERE: usize = 10;
/// Those the caller can see.
const FILE: &str = "SELECT EXISTS (SELECT 1 FROM files WHERE id = $1 AND deleted_at IS NULL)";
const FOLDER: &str = "SELECT EXISTS (SELECT 1 FROM folders WHERE id = $1 AND deleted_at IS NULL)";

#[derive(Debug, Deserialize)]
pub struct Kind {
    pub id: String,
    pub w: i32,
    pub h: i32,
    /// The least columns and rows.
    pub least: [i32; 2],
    pub once: bool,
    /// Visitors of a page on the web may see it: it says something by itself, and nothing of what the person has.
    #[serde(default)]
    pub public: bool,
}

#[derive(Debug, Deserialize)]
pub struct StartTile {
    pub kind: String,
    pub at: [i32; 4],
}

#[derive(Debug, Deserialize)]
pub struct Start {
    pub id: String,
    /// The symbol of the page, when none is chosen.
    pub icon: Option<String>,
    pub tiles: Vec<StartTile>,
}

/// What of a table is on a page: the rest is on its own screen.
#[derive(Debug, Clone, Copy, Deserialize)]
pub struct Part {
    pub columns: usize,
    pub rows: i64,
}

#[derive(Debug, Deserialize)]
struct Contract {
    table: Part,
    tiles: Vec<Kind>,
    starts: Vec<Start>,
}

static CONTRACT: LazyLock<Contract> = LazyLock::new(|| {
    #[allow(clippy::expect_used)] // Part of the program: a test reads it.
    serde_json::from_str(include_str!("../../../contracts/page-tiles.json"))
        .expect("contracts/page-tiles.json")
});

pub fn kinds() -> &'static [Kind] {
    &CONTRACT.tiles
}
pub fn kind(id: &str) -> Option<&'static Kind> {
    kinds().iter().find(|k| k.id == id)
}
pub fn table_part() -> Part {
    CONTRACT.table
}
pub fn starts() -> &'static [Start] {
    &CONTRACT.starts
}
pub fn start(id: &str) -> Option<&'static Start> {
    starts().iter().find(|s| s.id == id)
}

/// What a tile shows, with only what its kind knows. What it names is there and can be seen by the caller.
pub(crate) async fn checked(tx: &mut Tx, kind: &str, config: &Value) -> Result<Value, Error> {
    let given = config
        .as_object()
        .ok_or_else(|| Error::field("config", "invalid"))?;
    let text = |name: &str| {
        given
            .get(name)
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|t| !t.is_empty())
    };
    let id = |name: &str| match text(name) {
        None => Ok(None),
        Some(t) => Uuid::parse_str(t)
            .map(Some)
            .map_err(|_| Error::field(name, "invalid")),
    };
    let long = |most: usize| match text("text") {
        Some(t) if t.len() > most => Err(Error::field("text", "too_long")),
        said => Ok(said.unwrap_or_default().to_owned()),
    };
    let mut kept = Map::new();
    match kind {
        "answer" => {
            let words = long(MAX_ANSWER)?;
            if words.is_empty() {
                return Err(Error::field("text", "required"));
            }
            kept.insert("text".into(), json!(words));
            if let Some(run) = id("run_id")? {
                there(
                    tx,
                    "SELECT EXISTS (SELECT 1 FROM runs WHERE id = $1 AND user_id = app_user())",
                    run,
                    "run_id",
                )
                .await?;
                kept.insert("run_id".into(), json!(run));
            }
            // Its controls and its formulas follow the data of the same name.
            let follows = names(given, "follows")?;
            if !follows.is_empty() {
                kept.insert("follows".into(), json!(follows));
            }
        }
        "values" => {
            let shown = names(given, "values")?;
            if shown.is_empty() {
                return Err(Error::field("values", "required"));
            }
            kept.insert("values".into(), json!(shown));
        }
        "note" => {
            kept.insert("text".into(), json!(long(MAX_NOTE)?));
        }
        "table" => {
            let table = id("table_id")?.ok_or_else(|| Error::field("table_id", "required"))?;
            there(
                tx,
                "SELECT EXISTS (SELECT 1 FROM data_tables WHERE id = $1)",
                table,
                "table_id",
            )
            .await?;
            kept.insert("table_id".into(), json!(table));
            if let Some(view) = id("view_id")? {
                let of_table: bool = sqlx::query_scalar(
                    "SELECT EXISTS (SELECT 1 FROM data_views WHERE id = $1 AND table_id = $2)",
                )
                .bind(view)
                .bind(table)
                .fetch_one(&mut **tx)
                .await
                .map_err(db_err)?;
                if !of_table {
                    return Err(Error::field("view_id", "invalid"));
                }
                kept.insert("view_id".into(), json!(view));
            }
            let conditions = follows_in(given, &bragnan_tables::fields(tx, table).await?)?;
            if !conditions.is_empty() {
                kept.insert("where".into(), json!(conditions));
            }
        }
        "app" => {
            let app = text("app").ok_or_else(|| Error::field("app", "required"))?;
            let named = app.len() <= 200
                && app.contains('.')
                && app
                    .chars()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '.' || c == '-');
            if !named {
                return Err(Error::field("app", "invalid"));
            }
            kept.insert("app".into(), json!(app));
        }
        "clock" => {
            if let Some(zone) = text("zone") {
                let known: bool =
                    sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM pg_timezone_names WHERE name = $1)")
                        .bind(zone)
                        .fetch_one(&mut **tx)
                        .await
                        .map_err(db_err)?;
                if !known {
                    return Err(Error::field("zone", "invalid"));
                }
                kept.insert("zone".into(), json!(zone));
            }
        }
        // The place or the day of a value that others follow too (ADR-0285).
        "weather" if given.contains_key("place_value") => {
            kept.insert("place_value".into(), json!(name(given, "place_value")?));
            if text("unit") == Some("fahrenheit") {
                kept.insert("unit".into(), json!("fahrenheit"));
            }
        }
        "countdown" if given.contains_key("day_value") => {
            kept.insert("day_value".into(), json!(name(given, "day_value")?));
        }
        "weather" => {
            let place = text("place").ok_or_else(|| Error::field("place", "required"))?;
            if place.chars().count() > 120 {
                return Err(Error::field("place", "too_long"));
            }
            let at = |name: &str, most: f64| {
                given
                    .get(name)
                    .and_then(Value::as_f64)
                    .filter(|n| n.abs() <= most)
                    .ok_or_else(|| Error::field("place", "invalid"))
            };
            let (lat, lon) = (at("lat", 90.0)?, at("lon", 180.0)?);
            kept.insert("place".into(), json!(place));
            kept.insert("lat".into(), json!(lat));
            kept.insert("lon".into(), json!(lon));
            // Celsius when nothing is said.
            if text("unit") == Some("fahrenheit") {
                kept.insert("unit".into(), json!("fahrenheit"));
            }
        }
        "links" => {
            let all = given
                .get("links")
                .and_then(Value::as_array)
                .filter(|l| !l.is_empty())
                .ok_or_else(|| Error::field("links", "required"))?;
            if all.len() > MAX_LINKS {
                return Err(Error::field("links", "too_many"));
            }
            let links = all.iter().map(link).collect::<Result<Vec<_>, _>>()?;
            kept.insert("links".into(), json!(links));
        }
        "countdown" => {
            let day = text("day").ok_or_else(|| Error::field("day", "required"))?;
            let read = time::Date::parse(day, time::macros::format_description!("[year]-[month]-[day]"))
                .map_err(|_| Error::field("day", "invalid"))?;
            kept.insert("day".into(), json!(read.to_string()));
        }
        "timer" => {
            let minutes = given.get("minutes").and_then(Value::as_i64).unwrap_or(25);
            if !(1..=MAX_MINUTES).contains(&minutes) {
                return Err(Error::field("minutes", "invalid"));
            }
            kept.insert("minutes".into(), json!(minutes));
        }
        "image" => {
            let file = id("file_id")?.ok_or_else(|| Error::field("file_id", "required"))?;
            there(tx, FILE, file, "file_id").await?;
            kept.insert("file_id".into(), json!(file));
        }
        // One file or one folder, that a press opens.
        "file" => {
            if let Some(file) = id("file_id")? {
                there(tx, FILE, file, "file_id").await?;
                kept.insert("file_id".into(), json!(file));
            } else {
                let folder = id("folder_id")?.ok_or_else(|| Error::field("file_id", "required"))?;
                there(tx, FOLDER, folder, "folder_id").await?;
                kept.insert("folder_id".into(), json!(folder));
            }
        }
        // The explorer, on the folder it opens with: the root of the files without one.
        "folder" => {
            if let Some(folder) = id("folder_id")? {
                there(tx, FOLDER, folder, "folder_id").await?;
                kept.insert("folder_id".into(), json!(folder));
            }
            if given.get("last").and_then(Value::as_bool) == Some(true) {
                kept.insert("last".into(), json!(true));
            }
        }
        // The others show what the person has: there is nothing to say.
        _ => {}
    }
    Ok(Value::Object(kept))
}

/// The one value a widget follows.
fn name<'a>(given: &'a Map<String, Value>, key: &str) -> Result<&'a str, Error> {
    given
        .get(key)
        .and_then(Value::as_str)
        .filter(|n| crate::values::is_name(n))
        .ok_or_else(|| Error::field(key, "invalid"))
}

/// The names of the data a widget uses, each once.
fn names(given: &Map<String, Value>, key: &str) -> Result<Vec<String>, Error> {
    let mut out: Vec<String> = Vec::new();
    let said = given.get(key).and_then(Value::as_array).into_iter().flatten();
    for name in said {
        let name = name
            .as_str()
            .filter(|n| crate::values::is_name(n))
            .ok_or_else(|| Error::field(key, "invalid"))?;
        if !out.iter().any(|n| n == name) {
            out.push(name.to_owned());
        }
    }
    if out.len() > MAX_NAMES {
        return Err(Error::field(key, "too_many"));
    }
    Ok(out)
}

/// Only the rows whose column is what a value is worth: `[{ "field", "value" }]`.
fn follows_in(given: &Map<String, Value>, columns: &[bragnan_tables::Field]) -> Result<Vec<Value>, Error> {
    let said: Vec<&Value> = given
        .get("where")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .collect();
    if said.len() > MAX_WHERE {
        return Err(Error::field("where", "too_many"));
    }
    said.into_iter()
        .map(|c| {
            let text = |key: &str| c.get(key).and_then(Value::as_str);
            let field = text("field").and_then(|f| bragnan_tables::find(columns, f));
            let value = text("value").filter(|v| crate::values::is_name(v));
            match (field, value) {
                (Some(f), Some(v)) => Ok(json!({ "field": f.key, "value": v })),
                _ => Err(Error::field("where", "invalid")),
            }
        })
        .collect()
}

/// A shortcut: a site, never a script nor an address with a password in it.
fn link(given: &Value) -> Result<Value, Error> {
    let said = |name: &str| given.get(name).and_then(Value::as_str).map_or("", str::trim);
    let (name, address) = (said("name"), said("url"));
    if name.chars().count() > 80 || address.len() > 2000 {
        return Err(Error::field("links", "too_long"));
    }
    let url = url::Url::parse(address)
        .ok()
        .filter(|u| {
            matches!(u.scheme(), "http" | "https")
                && u.host_str().is_some_and(|h| !h.is_empty())
                && u.username().is_empty()
                && u.password().is_none()
        })
        .ok_or_else(|| Error::field("links", "invalid"))?;
    let name = if name.is_empty() {
        url.host_str().unwrap_or_default()
    } else {
        name
    };
    Ok(json!({ "name": name, "url": url.as_str() }))
}

async fn there(tx: &mut Tx, ask: &'static str, id: Uuid, field: &str) -> Result<(), Error> {
    let there: bool = sqlx::query_scalar(ask)
        .bind(id)
        .fetch_one(&mut **tx)
        .await
        .map_err(db_err)?;
    if there {
        Ok(())
    } else {
        Err(Error::field(field, "invalid"))
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    #[test]
    fn what_a_page_begins_with_fits_on_it() {
        let whole: Value = serde_json::from_str(include_str!("../../../contracts/page-tiles.json")).unwrap();
        assert_eq!(whole["columns"], COLUMNS);
        assert_eq!(
            whole["most"],
            json!({ "pages": crate::MAX_PAGES, "tiles": crate::MAX_TILES })
        );
        for k in kinds() {
            assert!(
                k.w >= k.least[0] && k.h >= k.least[1] && k.w <= COLUMNS,
                "{}",
                k.id
            );
        }
        for s in starts() {
            for (i, t) in s.tiles.iter().enumerate() {
                let k = kind(&t.kind).unwrap();
                let [x, y, w, h] = t.at;
                assert!(
                    x >= 0 && x + w <= COLUMNS && w >= k.least[0] && h >= k.least[1],
                    "{} {}",
                    s.id,
                    t.kind
                );
                let covered = s.tiles[..i].iter().any(|o| {
                    let [a, b, c, d] = o.at;
                    crate::overlap((a, b, c, d), (x, y, w, h))
                });
                assert!(!covered, "{} {}", s.id, t.kind);
            }
        }
        assert!(start("blank").unwrap().tiles.is_empty());
    }
}
