//! Writing in the same file at the same time (ADR-0219). A room holds what is being written in a file and is not saved yet.
//! The editors merge the changes themselves (Yjs): here they are bytes, kept in order and passed on. Saving stays what it is, a
//! new version of the file.
//!
//! Only those who may change the file enter its room; the database checks it too.

use bragnan_core::error::{Error, ErrorKind};
use bragnan_db::{Tx, db_err, sqlx};
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::Uuid;

/// The feature of `contracts/features.json`.
pub const FEATURE: &str = "write_together";
/// Where the API servers hear that something happened in a room.
pub const CHANNEL: &str = "bragnan_rooms";
/// The largest file written together: a note or a page of code, not a table of data.
pub const MAX_FILE: i64 = 256 * 1024;
/// The largest change, and all those of a room. An editor puts them together long before.
pub const MAX_CHANGE: usize = 1024 * 1024;
const MAX_ROOM: i64 = 4 * 1024 * 1024;
/// Changes given at once to who comes back.
const AT_ONCE: i64 = 500;

/// A room, as it is found when one enters.
#[derive(Debug, Clone, PartialEq, Eq, sqlx::FromRow)]
pub struct Room {
    pub id: Uuid,
    pub file_id: Uuid,
    /// The version it was written from, or last saved as.
    pub version: i32,
    pub seq: i64,
    /// The last change that is in this version.
    pub saved_seq: i64,
}

const COLUMNS: &str = "id, file_id, version, seq, saved_seq";

/// Enters the room of a file. There is one after this, whoever comes first: `seed` is the text of `version`, for a new room.
/// The room there is gives its place to a new one when all it holds is in an older version, or when it is `replaces`.
pub async fn enter(
    tx: &mut Tx,
    file: Uuid,
    version: i32,
    seed: &[u8],
    replaces: Option<Uuid>,
) -> Result<Room, Error> {
    let f = crate::get(tx, file).await?;
    if !f.can_edit || f.deleted_at.is_some() {
        return Err(Error::forbidden());
    }
    if f.size > MAX_FILE {
        return Err(Error::field("file", "too_large"));
    }
    if f.current_version != version {
        return Err(Error::new(
            ErrorKind::Conflict,
            "This file has changed since it was opened.",
        ));
    }
    check(seed)?;
    // Two people who enter at once: one after the other.
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended('file_room:' || $1::text, 0))")
        .bind(file)
        .execute(&mut **tx)
        .await
        .map_err(db_err)?;
    let there: Option<Room> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {COLUMNS} FROM file_rooms WHERE file_id = $1 FOR UPDATE"
    )))
    .bind(file)
    .fetch_optional(&mut **tx)
    .await
    .map_err(db_err)?;
    if let Some(room) = there {
        let all_saved = room.saved_seq == room.seq;
        if replaces != Some(room.id) && !(all_saved && room.version < version) {
            return Ok(room);
        }
        sqlx::query("DELETE FROM file_rooms WHERE id = $1")
            .bind(room.id)
            .execute(&mut **tx)
            .await
            .map_err(db_err)?;
        tell(tx, room.id, json!({ "over": true })).await?;
    }
    let room: Room = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "INSERT INTO file_rooms (id, tenant_id, file_id, version) VALUES ($1, app_tenant(), $2, $3) RETURNING {COLUMNS}"
    )))
    .bind(Uuid::now_v7())
    .bind(file)
    .bind(version)
    .fetch_one(&mut **tx)
    .await
    .map_err(db_err)?;
    keep(tx, room.id, room.seq, seed).await?;
    Ok(room)
}

fn check(data: &[u8]) -> Result<(), Error> {
    if data.is_empty() {
        return Err(Error::field("data", "required"));
    }
    if data.len() > MAX_CHANGE {
        return Err(Error::field("data", "too_large"));
    }
    Ok(())
}

async fn keep(tx: &mut Tx, room: Uuid, seq: i64, data: &[u8]) -> Result<(), Error> {
    sqlx::query(
        "INSERT INTO file_room_changes (tenant_id, room_id, seq, data) VALUES (app_tenant(), $1, $2, $3)",
    )
    .bind(room)
    .bind(seq)
    .bind(data)
    .execute(&mut **tx)
    .await
    .map_err(db_err)?;
    Ok(())
}

/// Says it to those in the room, on every server.
async fn tell(tx: &mut Tx, room: Uuid, mut what: Value) -> Result<(), Error> {
    what["room"] = json!(room);
    sqlx::query("SELECT pg_notify($1, $2)")
        .bind(CHANNEL)
        .bind(what.to_string())
        .execute(&mut **tx)
        .await
        .map_err(db_err)?;
    Ok(())
}

/// The room, for those who may be in it.
pub async fn get(tx: &mut Tx, id: Uuid) -> Result<Room, Error> {
    sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {COLUMNS} FROM file_rooms WHERE id = $1"
    )))
    .bind(id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(db_err)?
    .ok_or_else(Error::not_found)
}

/// The changes after one, in order. An empty list: nothing more.
pub async fn changes(tx: &mut Tx, room: Uuid, after: i64) -> Result<Vec<(i64, Vec<u8>)>, Error> {
    sqlx::query_as(
        "SELECT seq, data FROM file_room_changes WHERE room_id = $1 AND seq > $2 ORDER BY seq LIMIT $3",
    )
    .bind(room)
    .bind(after)
    .bind(AT_ONCE)
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)
}

/// Adds a change, and gives its number. With `whole`, it holds everything up to that number, which is then forgotten.
pub async fn change(tx: &mut Tx, room: Uuid, data: &[u8], whole: Option<i64>) -> Result<i64, Error> {
    check(data)?;
    // The number is taken with the row locked: they are seen in their order.
    let seq: i64 = sqlx::query_scalar(
        "UPDATE file_rooms SET seq = seq + 1, touched_at = now(),
                saved_seq = CASE WHEN saved_seq = seq AND $2 THEN seq + 1 ELSE saved_seq END
         WHERE id = $1 RETURNING seq",
    )
    .bind(room)
    // It adds nothing: what was saved still is.
    .bind(whole.is_some())
    .fetch_optional(&mut **tx)
    .await
    .map_err(db_err)?
    .ok_or_else(Error::not_found)?;
    if let Some(upto) = whole {
        sqlx::query("DELETE FROM file_room_changes WHERE room_id = $1 AND seq <= $2")
            .bind(room)
            .bind(upto)
            .execute(&mut **tx)
            .await
            .map_err(db_err)?;
    }
    let there: i64 = sqlx::query_scalar(
        "SELECT coalesce(sum(octet_length(data)), 0)::bigint FROM file_room_changes WHERE room_id = $1",
    )
    .bind(room)
    .fetch_one(&mut **tx)
    .await
    .map_err(db_err)?;
    if there + data.len() as i64 > MAX_ROOM {
        return Err(Error::field("data", "too_large"));
    }
    keep(tx, room, seq, data).await?;
    tell(tx, room, json!({ "seq": seq })).await?;
    Ok(seq)
}

/// What the room held up to a change is now a version of the file.
pub async fn saved(tx: &mut Tx, room: Uuid, version: i32, seq: i64) -> Result<(), Error> {
    let r = get(tx, room).await?;
    let f = crate::get(tx, r.file_id).await?;
    if version > f.current_version || seq > r.seq {
        return Err(Error::field("version", "invalid"));
    }
    let done = sqlx::query(
        "UPDATE file_rooms SET version = $2, saved_seq = $3, touched_at = now() WHERE id = $1 AND version <= $2",
    )
    .bind(room)
    .bind(version)
    .bind(seq)
    .execute(&mut **tx)
    .await
    .map_err(db_err)?
    .rows_affected();
    if done > 0 {
        tell(tx, room, json!({ "saved": version, "upto": seq })).await?;
    }
    Ok(())
}

/// Where somebody is in the text, or that they left. Nothing of it is kept.
pub async fn here(tx: &mut Tx, room: Uuid, client: &str, at: Option<&str>, gone: bool) -> Result<(), Error> {
    if client.is_empty() || client.len() > 40 || at.is_some_and(|a| a.len() > 400) {
        return Err(Error::field("client", "invalid"));
    }
    get(tx, room).await?;
    let (user, name): (Uuid, String) =
        sqlx::query_as("SELECT id, display_name FROM users WHERE id = app_user()")
            .fetch_one(&mut **tx)
            .await
            .map_err(db_err)?;
    let here = json!({ "here": { "client": client, "user": user, "name": name, "at": at, "gone": gone } });
    tell(tx, room, here).await
}

/// Forgets the rooms nobody writes in any more: at once when all is saved, much later when something is not.
pub async fn clean(pool: &PgPool) -> Result<u64, Error> {
    Ok(sqlx::query(
        "DELETE FROM file_rooms WHERE touched_at < now() - interval '30 days'
            OR (saved_seq = seq AND touched_at < now() - interval '1 day')",
    )
    .execute(pool)
    .await
    .map_err(db_err)?
    .rows_affected())
}
