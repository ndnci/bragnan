//! Habits (ADR-0304): what they are is in the widget, the days somebody did them in `page_habits`. Each person who sees the page
//! has their own days, that nobody else ever sees: what they say about themselves is theirs.

use std::collections::BTreeMap;

use bragnan_core::error::{Error, ErrorKind};
use bragnan_db::{Db, Tx, db_err, sqlx};
use serde::Serialize;
use serde_json::{Map, Value, json};
use time::{Date, Duration};
use utoipa::ToSchema;
use uuid::Uuid;

use crate::items::{self, ItemRequest};
use crate::{Page, Tile, get, tiles};

/// Habits of one widget, and how many days back one can be corrected (`packages/client/src/habits.ts`).
pub(crate) const MAX_HABITS: usize = 30;
const DAYS_BACK: i64 = 31;
/// Days that are read for a widget, a year and the week it began in, and how long they are kept.
const DAYS_READ: i32 = 372;
const DAYS_KEPT: i32 = 400;

/// The days the caller did each habit of a widget, the first first.
#[derive(Debug, Clone, Default, Serialize, ToSchema)]
#[schema(as = PageHabits)]
pub struct Habits {
    /// By the name of the habit in `config`.
    pub days: BTreeMap<String, Vec<String>>,
}

/// The habits as they are kept: how many days of a week is said only when it is not every one.
pub(crate) fn checked(given: &Map<String, Value>) -> Result<Vec<Value>, Error> {
    let mut kept = items::checked(given, MAX_HABITS)?;
    if kept.is_empty() {
        return Err(Error::field("items", "required"));
    }
    let said = given.get("items").and_then(Value::as_array);
    for (habit, said) in kept.iter_mut().zip(said.into_iter().flatten()) {
        let Some(times) = said.get("times").filter(|t| !t.is_null()) else {
            continue;
        };
        match times.as_i64() {
            Some(7) => {}
            Some(n @ 1..=6) => habit["times"] = json!(n),
            _ => return Err(Error::field("items", "invalid")),
        }
    }
    Ok(kept)
}

async fn tile(tx: &mut Tx, page: Uuid, id: Uuid) -> Result<Tile, Error> {
    tiles(tx, page)
        .await?
        .into_iter()
        .find(|t| t.id == id && t.kind == "habits")
        .ok_or_else(Error::not_found)
}

pub async fn days(tx: &mut Tx, page: Uuid, id: Uuid) -> Result<Habits, Error> {
    let tile = tile(tx, page, id).await?;
    let rows: Vec<(String, Date)> = sqlx::query_as(
        "SELECT item, day FROM page_habits
         WHERE tile_id = $1 AND user_id = app_user() AND day > current_date - $2 ORDER BY item, day",
    )
    .bind(id)
    .bind(DAYS_READ)
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)?;
    let mut days: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for (item, day) in rows {
        // A habit that is no longer there keeps its days, in case it comes back.
        if items::has(&tile, &item) {
            days.entry(item).or_default().push(day.to_string());
        }
    }
    Ok(Habits { days })
}

/// Somebody did one that day, or takes it back. It changes nothing of the page, so whoever sees it may.
pub(crate) async fn act(tx: &mut Tx, page: Uuid, id: Uuid, req: &ItemRequest) -> Result<Page, Error> {
    let tile = tile(tx, page, id).await?;
    let item = req
        .item
        .as_deref()
        .filter(|i| items::has(&tile, i))
        .ok_or_else(|| Error::new(ErrorKind::NotFound, "This habit is no longer there."))?;
    let on = req.on.ok_or_else(|| Error::field("on", "required"))?;
    let day = match req.day.as_deref() {
        None => crate::today(tx).await?,
        Some(said) => {
            let day = bragnan_core::turns::day(said).ok_or_else(|| Error::field("day", "invalid"))?;
            let now = time::OffsetDateTime::now_utc().date();
            // Today somewhere on earth, at the latest.
            if day > now + Duration::days(1) || day < now - Duration::days(DAYS_BACK + 1) {
                return Err(Error::field("day", "invalid"));
            }
            day
        }
    };
    let sql = if on {
        "INSERT INTO page_habits (tile_id, page_id, tenant_id, item, user_id, day)
         VALUES ($1, $2, app_tenant(), $3, app_user(), $4) ON CONFLICT DO NOTHING"
    } else {
        "DELETE FROM page_habits WHERE tile_id = $1 AND page_id = $2 AND item = $3 AND user_id = app_user() AND day = $4"
    };
    sqlx::query(sql)
        .bind(id)
        .bind(page)
        .bind(item)
        .bind(day)
        .execute(&mut **tx)
        .await
        .map_err(db_err)?;
    get(tx, page).await
}

/// Forgets the days that no widget reads any more.
pub async fn sweep(db: &Db) -> Result<u64, Error> {
    sqlx::query("DELETE FROM page_habits WHERE day < current_date - $1")
        .bind(DAYS_KEPT)
        .execute(db.system())
        .await
        .map(|gone| gone.rows_affected())
        .map_err(db_err)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    #[test]
    fn how_often_is_said_when_it_is_not_each_day() {
        let given =
            json!({ "items": ["Read", { "text": "Run", "times": 3 }, { "text": "Walk", "times": 7 }] });
        let kept = checked(given.as_object().unwrap()).unwrap();
        let times: Vec<&Value> = kept.iter().map(|k| &k["times"]).collect();
        assert_eq!(times, [&Value::Null, &json!(3), &Value::Null]);
        let refused = |given: Value| {
            checked(given.as_object().unwrap()).unwrap_err().fields[0]
                .code
                .clone()
        };
        assert_eq!(refused(json!({ "items": [] })), "required");
        assert_eq!(
            refused(json!({ "items": [{ "text": "Run", "times": 8 }] })),
            "invalid"
        );
    }
}
