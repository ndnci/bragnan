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

#[derive(Debug, Deserialize)]
pub struct Kind {
    pub id: String,
    pub w: i32,
    pub h: i32,
    /// The least columns and rows.
    pub least: [i32; 2],
    pub once: bool,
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

#[derive(Debug, Deserialize)]
struct Contract {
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
        // The others show what the person has: there is nothing to say.
        _ => {}
    }
    Ok(Value::Object(kept))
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
