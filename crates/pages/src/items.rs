//! The lines of a checklist and the choices of a poll (ADR-0288): what they are is in the widget, who ticked them or voted is in
//! `page_marks`. One line is ticked, added or taken away by itself: two people who do it at once both have what they did.

use bragnan_core::error::{Error, ErrorKind};
use bragnan_db::{Tx, db_err, sqlx};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use time::{Date, OffsetDateTime};
use utoipa::ToSchema;
use uuid::Uuid;

use crate::{Page, Tile, get, habits, history, hold, tiles, turns};

/// Lines of a checklist, choices of a poll, and the words of one (`packages/client/src/pages.ts`).
pub const MAX_ITEMS: usize = 100;
pub const MAX_CHOICES: usize = 20;
const MAX_WORDS: usize = 200;

/// One person's tick or vote.
#[derive(Debug, Clone, Serialize, Deserialize, sqlx::FromRow, ToSchema)]
#[schema(as = PageMark)]
pub struct Mark {
    #[serde(skip)]
    pub(crate) tile_id: Uuid,
    /// The line or the choice, as `config` calls it.
    pub item: String,
    /// Who did it, when it is not the caller.
    pub by: Option<String>,
}

/// One thing to do with one line: tick it (`on`), take it away (`remove`), or write a new one (`add`).
#[derive(Debug, Clone, Default, Deserialize, ToSchema)]
#[schema(as = PageItemRequest)]
pub struct ItemRequest {
    pub item: Option<String>,
    /// Ticked, or voted for; `false` takes it back.
    pub on: Option<bool>,
    #[serde(default)]
    pub remove: bool,
    /// The words of a new line, after the others.
    pub add: Option<String>,
    /// Of a habit, and of turns: the day it is for, as the caller's device has it. Without it, today where they live.
    pub day: Option<String>,
    /// Of turns: `done`, `skip` (the one after takes it) or `swap` (with somebody, who gives theirs). `item` is then whose turn
    /// the caller sees: it is refused when it is somebody else's by now.
    pub turn: Option<String>,
    /// With whom it is exchanged.
    pub with: Option<String>,
}

pub(crate) fn has_items(kind: &str) -> bool {
    matches!(kind, "checklist" | "poll")
}

fn is_id(said: &str) -> bool {
    (1..=12).contains(&said.len()) && said.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit())
}

fn line(said: &str) -> Result<String, Error> {
    let words = said.split_whitespace().collect::<Vec<_>>().join(" ");
    if words.is_empty() {
        return Err(Error::field("items", "required"));
    }
    if words.chars().count() > MAX_WORDS {
        return Err(Error::field("items", "too_long"));
    }
    Ok(words)
}

/// Another name for a line, that none of the others has.
fn new_id(taken: &[Value]) -> String {
    loop {
        let id: String = Uuid::new_v4().simple().to_string().chars().take(8).collect();
        if !taken.iter().any(|t| t["id"] == id) {
            return id;
        }
    }
}

/// The lines as they are kept: `[{ "id", "text" }]`. A line said without its name, or in words alone, is a new one.
pub(crate) fn checked(given: &Map<String, Value>, most: usize) -> Result<Vec<Value>, Error> {
    let said = given
        .get("items")
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or_default();
    if said.len() > most {
        return Err(Error::field("items", "too_many"));
    }
    let mut kept: Vec<Value> = Vec::with_capacity(said.len());
    for one in said {
        let words = line(one.as_str().or_else(|| one["text"].as_str()).unwrap_or_default())?;
        let id = one["id"]
            .as_str()
            .filter(|id| is_id(id) && !kept.iter().any(|k| k["id"] == *id))
            .map_or_else(|| new_id(&kept), str::to_owned);
        kept.push(json!({ "id": id, "text": words }));
    }
    Ok(kept)
}

pub(crate) fn has(tile: &Tile, item: &str) -> bool {
    tile.config["items"]
        .as_array()
        .is_some_and(|all| all.iter().any(|i| i["id"] == item))
}

/// The day something is done: the one the caller's device has, which is at most a day away from that of the server.
pub(crate) async fn day_of(tx: &mut Tx, said: Option<&str>) -> Result<Date, Error> {
    let Some(said) = said else {
        return crate::today(tx).await;
    };
    let now = OffsetDateTime::now_utc().date();
    bragnan_core::turns::day(said)
        .filter(|d| (*d - now).whole_days().abs() <= 1)
        .ok_or_else(|| Error::field("day", "invalid"))
}

fn items(tile: &Tile) -> Vec<Value> {
    tile.config["items"].as_array().cloned().unwrap_or_default()
}

/// What was ticked and voted on a page, the first first.
pub(crate) async fn marks(tx: &mut Tx, page: Uuid) -> Result<Vec<Mark>, Error> {
    sqlx::query_as(
        "SELECT m.tile_id, m.item,
                CASE WHEN m.user_id <> app_user()
                     THEN coalesce((SELECT u.display_name FROM users u WHERE u.id = m.user_id), '') END AS by
         FROM page_marks m WHERE m.page_id = $1 ORDER BY m.created_at, m.item, m.user_id",
    )
    .bind(page)
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)
}

/// The marks of the lines that are no longer there go with them.
pub(crate) async fn forget(tx: &mut Tx, tile: &Tile) -> Result<(), Error> {
    let left: Vec<String> = items(tile)
        .iter()
        .filter_map(|i| i["id"].as_str().map(str::to_owned))
        .collect();
    sqlx::query("DELETE FROM page_marks WHERE tile_id = $1 AND item <> ALL ($2)")
        .bind(tile.id)
        .bind(left)
        .execute(&mut **tx)
        .await
        .map_err(db_err)?;
    Ok(())
}

/// Does one thing with one line of a checklist, or votes in a poll.
pub async fn act(tx: &mut Tx, page: Uuid, id: Uuid, req: &ItemRequest) -> Result<Page, Error> {
    if req.turn.is_some() {
        return turns::act(tx, page, id, req).await;
    }
    let kind: Option<String> =
        sqlx::query_scalar("SELECT kind FROM page_tiles WHERE id = $1 AND page_id = $2")
            .bind(id)
            .bind(page)
            .fetch_optional(&mut **tx)
            .await
            .map_err(db_err)?;
    if kind.as_deref() == Some("habits") {
        return habits::act(tx, page, id, req).await;
    }
    // Who only sees a page votes in its polls: that changes nothing of the page itself.
    let voting = req.on.is_some() && kind.as_deref() == Some("poll");
    if req.on.is_none() {
        history::begin(tx, page).await?;
    } else if !voting {
        // A tick is not a change of the page: going back to an earlier version leaves it.
        hold(tx, page).await?;
    }
    let mut tile = tiles(tx, page)
        .await?
        .into_iter()
        .find(|t| t.id == id)
        .ok_or_else(Error::not_found)?;
    if !has_items(&tile.kind) {
        return Err(Error::field("item", "invalid"));
    }
    let mut lines = items(&tile);
    if let Some(words) = &req.add {
        if tile.kind != "checklist" {
            return Err(Error::field("add", "invalid"));
        }
        if lines.len() >= MAX_ITEMS {
            return Err(Error::field("items", "too_many"));
        }
        lines.push(json!({ "id": new_id(&lines), "text": line(words)? }));
        write(tx, &mut tile, lines).await?;
        return get(tx, page).await;
    }
    let item = req
        .item
        .as_deref()
        .filter(|i| lines.iter().any(|l| l["id"] == **i))
        .ok_or_else(|| Error::new(ErrorKind::NotFound, "This line is no longer there."))?;
    if req.remove {
        if tile.kind != "checklist" {
            return Err(Error::field("remove", "invalid"));
        }
        lines.retain(|l| l["id"] != item);
        write(tx, &mut tile, lines).await?;
        forget(tx, &tile).await?;
        return get(tx, page).await;
    }
    let on = req.on.ok_or_else(|| Error::field("on", "required"))?;
    let poll = tile.kind == "poll";
    if poll {
        // Nobody holds the page to vote: two presses of one person wait for each other here, or both choices would stay.
        sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1::text || app_user()::text, 0))")
            .bind(id)
            .execute(&mut **tx)
            .await
            .map_err(db_err)?;
    }
    // A line is ticked or not, whoever did it; a vote is one person's, and one alone unless the poll takes several.
    let gone = match (poll, on, tile.config["many"] == true) {
        (false, true, _) | (true, true, true) => None,
        (false, false, _) => Some("DELETE FROM page_marks WHERE tile_id = $1 AND item = $2"),
        (true, false, _) => {
            Some("DELETE FROM page_marks WHERE tile_id = $1 AND item = $2 AND user_id = app_user()")
        }
        (true, true, false) => {
            Some("DELETE FROM page_marks WHERE tile_id = $1 AND item <> $2 AND user_id = app_user()")
        }
    };
    if let Some(gone) = gone {
        sqlx::query(gone)
            .bind(id)
            .bind(item)
            .execute(&mut **tx)
            .await
            .map_err(db_err)?;
    }
    if on {
        sqlx::query(
            "INSERT INTO page_marks (tile_id, page_id, tenant_id, item, user_id)
             SELECT $1, $2, app_tenant(), $3, app_user()
             WHERE $4 OR NOT EXISTS (SELECT 1 FROM page_marks WHERE tile_id = $1 AND item = $3)
             ON CONFLICT DO NOTHING",
        )
        .bind(id)
        .bind(page)
        .bind(item)
        .bind(poll)
        .execute(&mut **tx)
        .await
        .map_err(db_err)?;
    }
    get(tx, page).await
}

async fn write(tx: &mut Tx, tile: &mut Tile, lines: Vec<Value>) -> Result<(), Error> {
    tile.config["items"] = Value::Array(lines);
    sqlx::query("UPDATE page_tiles SET config = $2, updated_at = now() WHERE id = $1")
        .bind(tile.id)
        .bind(&tile.config)
        .execute(&mut **tx)
        .await
        .map_err(db_err)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    #[test]
    fn a_line_keeps_its_name_and_a_new_one_gets_its_own() {
        let given = json!({ "items": ["Milk", { "id": "a1", "text": " Dark   bread " }, { "id": "a1", "text": "Eggs" }] });
        let kept = checked(given.as_object().unwrap(), 3).unwrap();
        assert_eq!(kept[1], json!({ "id": "a1", "text": "Dark bread" }));
        let ids: Vec<&str> = kept.iter().map(|k| k["id"].as_str().unwrap()).collect();
        assert!(ids.iter().all(|i| is_id(i)) && ids[0] != ids[1] && ids[2] != "a1");
        let refused = |given: Value, most| {
            checked(given.as_object().unwrap(), most).unwrap_err().fields[0]
                .code
                .clone()
        };
        assert_eq!(refused(json!({ "items": ["a", "b"] }), 1), "too_many");
        assert_eq!(refused(json!({ "items": ["  "] }), 1), "required");
        assert_eq!(
            refused(json!({ "items": ["x".repeat(MAX_WORDS + 1)] }), 1),
            "too_long"
        );
    }
}
