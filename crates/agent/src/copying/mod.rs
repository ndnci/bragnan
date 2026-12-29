//! What another service holds, copied once into a table (ADR-0243).
//!
//! 1. The assistant reads an answer of the service, makes the table, and writes a [`recipe::Recipe`]: which call, where the
//!    things are, what goes in which column. [`run::sample`] shows what it gives, and nothing is written.
//! 2. [`start`] keeps it and queues a job.
//! 3. [`run`]: the worker reads one page after the other, slowly, and writes some rows at a time. Each row is written with
//!    its name in the other service, in the same transaction: a copy that is stopped anywhere goes on from the last row, and
//!    nothing is written twice.
//!
//! A service that asks to wait is waited for. What cannot go on by itself is `stuck`, with the reason: the person makes it go
//! on, or asks the assistant to look. Nothing is ever written to the other service, and this is no synchronization.

pub mod recipe;
pub mod run;

use bragnan_core::error::{Error, ErrorKind};
use bragnan_db::{Db, Scope, Tx, db_err, sqlx, tries};
use bragnan_queue::{NewJob, Queue};
use serde::Serialize;
use serde_json::{Value, json};
use time::OffsetDateTime;
use uuid::Uuid;

use recipe::Recipe;

pub const KIND: &str = "data.copy";
const QUEUE: &str = "default";
/// Copies of one person that run at the same time.
pub const MAX_RUNNING: i64 = 5;
/// What was copied is told this long.
const KEPT_DAYS: i32 = 90;

#[derive(Debug, Clone, Serialize, sqlx::FromRow, utoipa::ToSchema)]
#[schema(as = DataCopy)]
pub struct Copy {
    pub id: Uuid,
    /// The other service, as the person named it.
    pub service: String,
    pub table_id: Option<Uuid>,
    pub table_name: Option<String>,
    pub conversation_id: Option<Uuid>,
    pub import_id: Option<Uuid>,
    /// The card of the import it is for.
    pub card: Option<String>,
    /// `running`, `stuck`, `done` or `stopped`.
    pub status: String,
    /// Pages of the service read to their end.
    pub pages: i32,
    /// How many there are, when the service says so.
    pub total: Option<i32>,
    pub copied: i32,
    /// Left out: empty, or refused by the table.
    pub skipped: i32,
    /// Cells left empty because the column cannot hold what the service says.
    pub emptied: i32,
    #[schema(value_type = Vec<bragnan_tables::import::Note>)]
    pub notes: Value,
    /// It waits until then, because the service asked for it or did not answer.
    #[serde(with = "time::serde::rfc3339::option")]
    pub resume_at: Option<OffsetDateTime>,
    /// Why it waits or is stuck: `rate_limited`, `unreachable`, `key_refused`, `not_connected`, `refused`,
    /// `unexpected_answer`, `another_address`, `goes_round`, `table_full`, `table_gone` or `failed`.
    pub error_code: Option<String>,
    /// What the service answered.
    pub error_said: Option<String>,
    #[serde(with = "time::serde::rfc3339")]
    pub created_at: OffsetDateTime,
    #[serde(with = "time::serde::rfc3339")]
    pub updated_at: OffsetDateTime,
}

const COLUMNS: &str = "c.id, c.service, c.table_id, t.name AS table_name, c.conversation_id, c.import_id, c.card, c.status,
    c.pages, c.total, c.copied, c.skipped, c.emptied, c.notes, c.resume_at, c.error_code, c.error_said, c.created_at,
    c.updated_at FROM data_copies c LEFT JOIN data_tables t ON t.id = c.table_id";

fn key(id: Uuid) -> String {
    format!("data_copy:{id}")
}

/// The caller's copies, the newest first.
pub async fn list(tx: &mut Tx) -> Result<Vec<Copy>, Error> {
    sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {COLUMNS} WHERE c.user_id = app_user() ORDER BY c.created_at DESC, c.id DESC LIMIT 50"
    )))
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)
}

pub async fn one(tx: &mut Tx, id: Uuid) -> Result<Copy, Error> {
    sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {COLUMNS} WHERE c.id = $1 AND c.user_id = app_user()"
    )))
    .bind(id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(db_err)?
    .ok_or_else(Error::not_found)
}

/// What a copy is of, and what it is for.
pub struct New {
    pub connection: Uuid,
    pub service: String,
    pub table: Uuid,
    pub conversation: Option<Uuid>,
    /// The import, and the card the person ticked.
    pub card: Option<(Uuid, String)>,
    pub recipe: Recipe,
}

/// Keeps a copy and queues it.
pub async fn start(tx: &mut Tx, scope: Scope, new: New) -> Result<Copy, Error> {
    let (running, same): (i64, bool) = sqlx::query_as(
        "SELECT count(*), coalesce(bool_or(table_id = $1), false) FROM data_copies
         WHERE user_id = app_user() AND status = 'running'",
    )
    .bind(new.table)
    .fetch_one(&mut **tx)
    .await
    .map_err(db_err)?;
    if same {
        return Err(Error::new(
            ErrorKind::Conflict,
            "Something is being copied into this table already.",
        ));
    }
    if running >= MAX_RUNNING {
        return Err(Error::new(
            ErrorKind::Conflict,
            "Too many copies are running: wait for one to end.",
        ));
    }
    let id = Uuid::now_v7();
    let place = new.recipe.next.as_ref().and_then(recipe::Next::start);
    let (import, card) = new.card.unzip();
    sqlx::query(
        "INSERT INTO data_copies
            (id, tenant_id, user_id, connection_id, service, table_id, conversation_id, import_id, card, recipe, place)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11)",
    )
    .bind(id)
    .bind(scope.tenant_id)
    .bind(scope.user_id)
    .bind(new.connection)
    .bind(new.service.chars().take(120).collect::<String>())
    .bind(new.table)
    .bind(new.conversation)
    .bind(import)
    .bind(card)
    .bind(serde_json::to_value(&new.recipe).map_err(Error::internal)?)
    .bind(place.map(serde_json::to_value).transpose().map_err(Error::internal)?)
    .execute(&mut **tx)
    .await
    .map_err(db_err)?;
    queue(tx, scope.tenant_id, id, 1, None).await?;
    one(tx, id).await
}

async fn queue(
    tx: &mut Tx,
    tenant: Uuid,
    id: Uuid,
    turn: i32,
    at: Option<OffsetDateTime>,
) -> Result<(), Error> {
    let mut job = NewJob::new(QUEUE, KIND, json!({ "copy_id": id, "turn": turn }))
        .tenant(tenant)
        .max_attempts(3)
        .idempotency_key(format!("{KIND}:{id}:{turn}"));
    job.run_at = at;
    Queue::enqueue_in(tx, job).await.map(|_| ())
}

/// Stops it: what is copied stays.
pub async fn stop(tx: &mut Tx, id: Uuid) -> Result<Copy, Error> {
    let done = sqlx::query(
        "UPDATE data_copies SET status = 'stopped', turn = turn + 1, resume_at = NULL, updated_at = now()
         WHERE id = $1 AND user_id = app_user() AND status IN ('running', 'stuck')",
    )
    .bind(id)
    .execute(&mut **tx)
    .await
    .map_err(db_err)?;
    if done.rows_affected() == 0 {
        return Err(Error::not_found());
    }
    one(tx, id).await
}

/// Does not show one any more that is over. What it copied stays.
pub async fn forget(tx: &mut Tx, id: Uuid) -> Result<(), Error> {
    let gone = sqlx::query(
        "DELETE FROM data_copies WHERE id = $1 AND user_id = app_user() AND status IN ('done', 'stopped')",
    )
    .bind(id)
    .execute(&mut **tx)
    .await
    .map_err(db_err)?;
    if gone.rows_affected() == 0 {
        return Err(Error::not_found());
    }
    Ok(())
}

/// Goes on from the last row, now: one that is stuck, that was stopped, or that waits.
pub async fn go_on(db: &Db, scope: Scope, id: Uuid) -> Result<Copy, Error> {
    tries::forget(db.system(), &key(id)).await?;
    let mut tx = db.scoped(scope).await?;
    let turn: Option<i32> = sqlx::query_scalar(
        "UPDATE data_copies SET status = 'running', turn = turn + 1, restarts = 0, resume_at = NULL, error_code = NULL,
             error_said = NULL, updated_at = now()
         WHERE id = $1 AND user_id = app_user() AND status <> 'done' AND table_id IS NOT NULL
           AND (status <> 'running' OR resume_at IS NOT NULL)
         RETURNING turn",
    )
    .bind(id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(db_err)?;
    if let Some(turn) = turn {
        queue(&mut tx, scope.tenant_id, id, turn, None).await?;
    }
    let now = one(&mut tx, id).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(now)
}

/// Another recipe for one that is stuck or stopped: what was copied is known, so the list is read from its start.
pub async fn mend(tx: &mut Tx, scope: Scope, id: Uuid, recipe: &Recipe) -> Result<Copy, Error> {
    let place = recipe.next.as_ref().and_then(recipe::Next::start);
    let turn: Option<i32> = sqlx::query_scalar(
        "UPDATE data_copies SET recipe = $2, place = $3, pages = 0, status = 'running', turn = turn + 1, restarts = 0,
             resume_at = NULL, error_code = NULL, error_said = NULL, updated_at = now()
         WHERE id = $1 AND user_id = app_user() AND status IN ('stuck', 'stopped') AND table_id IS NOT NULL
         RETURNING turn",
    )
    .bind(id)
    .bind(serde_json::to_value(recipe).map_err(Error::internal)?)
    .bind(place.map(serde_json::to_value).transpose().map_err(Error::internal)?)
    .fetch_optional(&mut **tx)
    .await
    .map_err(db_err)?;
    let Some(turn) = turn else {
        return Err(Error::not_found());
    };
    queue(tx, scope.tenant_id, id, turn, None).await?;
    one(tx, id).await
}

/// Forgets those that ended long ago, and puts back those whose job is gone, a limited number of times.
pub async fn sweep(db: &Db) -> Result<(), Error> {
    sqlx::query(
        "DELETE FROM data_copies WHERE status IN ('done', 'stopped') AND updated_at < now() - make_interval(days => $1)",
    )
    .bind(KEPT_DAYS)
    .execute(db.system())
    .await
    .map_err(db_err)?;
    let lost: Vec<(Uuid, Uuid, Uuid)> = sqlx::query_as(
        "SELECT id, tenant_id, user_id FROM data_copies c WHERE status = 'running' AND updated_at < now() - interval '1 hour'
           AND (resume_at IS NULL OR resume_at < now() - interval '1 hour')
           AND NOT EXISTS (SELECT 1 FROM jobs j WHERE j.kind = $1 AND j.status IN ('queued', 'running')
                           AND j.payload->>'copy_id' = c.id::text)",
    )
    .bind(KIND)
    .fetch_all(db.system())
    .await
    .map_err(db_err)?;
    for (id, tenant_id, user_id) in lost {
        run::trouble(
            db,
            Scope { tenant_id, user_id },
            id,
            None,
            run::Trouble::later("failed", None),
        )
        .await?;
    }
    Ok(())
}
