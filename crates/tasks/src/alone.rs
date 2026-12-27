//! Tasks the assistant does by itself (ADR-0163): what somebody left to it, and where that stands.
//!
//! This is what is written down. Starting them, and noticing that they ended, is `bragnan_agent::alone`.
//! A task that only carries the mark `assignee_agent` has nothing here, and nothing starts it.

use bragnan_core::error::{Error, ErrorKind};
use bragnan_db::{Tx, db_err, sqlx};
use serde::{Deserialize, Serialize};
use serde_json::json;
use time::OffsetDateTime;
use uuid::Uuid;

use crate::{Actor, Status, TaskRow, event, get};

/// Its switch in `contracts/features.json`.
pub const FEATURE: &str = "tasks_alone";

/// When it starts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, sqlx::Type, utoipa::ToSchema)]
#[sqlx(type_name = "text", rename_all = "snake_case")]
#[serde(rename_all = "snake_case")]
#[schema(as = TaskStart)]
pub enum Start {
    /// As soon as it can.
    Soon,
    /// On the day the task is due.
    Due,
}

impl Start {
    pub fn parse(s: &str) -> Option<Self> {
        Some(match s {
            "soon" => Self::Soon,
            "due" => Self::Due,
            _ => return None,
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, sqlx::Type, utoipa::ToSchema)]
#[sqlx(type_name = "text", rename_all = "snake_case")]
#[serde(rename_all = "snake_case")]
#[schema(as = TaskWorkState)]
pub enum State {
    /// It starts when its time has come.
    Waiting,
    Working,
    /// It has finished: the person reads it, and marks the task done.
    Review,
    Failed,
    /// Somebody stopped it, or it was changed by somebody else.
    Stopped,
}

/// Where the work of the assistant on a task stands.
#[derive(Debug, Clone, Serialize, sqlx::FromRow, utoipa::ToSchema)]
#[schema(as = TaskWork)]
pub struct Work {
    /// Who left it to their assistant.
    pub user_id: Uuid,
    pub start_on: Start,
    pub state: State,
    /// Why it still waits (`day_limit`, `budget`, `busy`), was stopped (`changed`), or the code of its error.
    pub reason: Option<String>,
    /// Its request, and the conversation that has it: only for the person it works for.
    pub run_id: Option<Uuid>,
    pub conversation_id: Option<Uuid>,
    /// How the request stands, when it is theirs: it may wait for an answer.
    pub run_status: Option<String>,
    #[serde(with = "time::serde::rfc3339::option")]
    pub started_at: Option<OffsetDateTime>,
    #[serde(with = "time::serde::rfc3339::option")]
    pub finished_at: Option<OffsetDateTime>,
}

pub async fn of(tx: &mut Tx, task: Uuid) -> Result<Option<Work>, Error> {
    // The request of somebody else is not visible here (row-level security): the join is empty.
    sqlx::query_as(
        "SELECT w.user_id, w.start_on, w.state, w.reason, r.id AS run_id, r.conversation_id,
                r.status::text AS run_status, w.started_at, w.finished_at
         FROM task_works w LEFT JOIN runs r ON r.id = w.run_id WHERE w.task_id = $1",
    )
    .bind(task)
    .fetch_optional(&mut **tx)
    .await
    .map_err(db_err)
}

/// The caller leaves the task to their assistant, which starts it by itself; or asks it to do it again.
pub async fn leave(tx: &mut Tx, actor: Actor, id: Uuid, start: Start) -> Result<TaskRow, Error> {
    let task = get(tx, id).await?;
    if !task.can_edit {
        return Err(Error::forbidden());
    }
    if !task.status.open() {
        return Err(Error::new(ErrorKind::Conflict, "This task is finished."));
    }
    if task.assignee_user_id.is_some_and(|u| u != actor.user_id) {
        return Err(Error::field("assignee_user_id", "someone_else"));
    }
    if start == Start::Due && task.due_at.is_none() {
        return Err(Error::field("due", "required"));
    }
    let left = sqlx::query(
        "INSERT INTO task_works (task_id, tenant_id, workspace_id, user_id, start_on)
         VALUES ($1, app_tenant(), $2, app_user(), $3)
         ON CONFLICT (task_id) DO UPDATE SET user_id = EXCLUDED.user_id, start_on = EXCLUDED.start_on,
             state = 'waiting', reason = NULL, next_at = now(), failures = 0, run_id = NULL, left_at = now(),
             started_at = NULL, finished_at = NULL
         WHERE task_works.state <> 'working'",
    )
    .bind(id)
    .bind(task.workspace_id)
    .bind(start)
    .execute(&mut **tx)
    .await
    .map_err(db_err)?;
    if left.rows_affected() == 0 {
        return Err(Error::new(
            ErrorKind::Conflict,
            "The assistant is already working on this task.",
        ));
    }
    if !task.assignee_agent {
        sqlx::query("UPDATE tasks SET assignee_agent = true, updated_at = now() WHERE id = $1")
            .bind(id)
            .execute(&mut **tx)
            .await
            .map_err(db_err)?;
    }
    event(tx, &task, actor, "left", json!({ "start": start })).await?;
    get(tx, id).await
}

/// The assistant no longer does it: what it was doing is stopped within a minute.
pub async fn stop(tx: &mut Tx, actor: Actor, id: Uuid) -> Result<TaskRow, Error> {
    let task = get(tx, id).await?;
    if !task.can_edit {
        return Err(Error::forbidden());
    }
    if close(tx, id).await? {
        event(tx, &task, actor, "stopped", json!({})).await?;
    }
    get(tx, id).await
}

/// Whatever waits or works stops. A result to read stays.
async fn close(tx: &mut Tx, id: Uuid) -> Result<bool, Error> {
    sqlx::query(
        "UPDATE task_works SET state = 'stopped', reason = NULL, finished_at = now()
         WHERE task_id = $1 AND state IN ('waiting', 'working')",
    )
    .bind(id)
    .execute(&mut **tx)
    .await
    .map(|r| r.rows_affected() > 0)
    .map_err(db_err)
}

/// What a change of the task means for the work. The request that does the task changes it as well (its
/// progress, its notes): that stops nothing.
pub(crate) async fn changed(
    tx: &mut Tx,
    actor: Actor,
    before: &TaskRow,
    task: &TaskRow,
) -> Result<(), Error> {
    if before.assignee_agent && !task.assignee_agent || before.status.open() && !task.status.open() {
        close(tx, task.id).await?;
    }
    if task.due_at.is_none() && before.due_at.is_some() {
        // Without its day there is nothing to wait for: the screen shows "as soon as possible" as well.
        sqlx::query("UPDATE task_works SET start_on = 'soon' WHERE task_id = $1 AND user_id = $2")
            .bind(task.id)
            .bind(actor.user_id)
            .execute(&mut **tx)
            .await
            .map_err(db_err)?;
    }
    Ok(())
}

/// Whether the request that acts is the one that does this task by itself: only the person says that it is done.
pub(crate) async fn is_its_own(tx: &mut Tx, actor: Actor, id: Uuid) -> Result<bool, Error> {
    let Some(run) = actor.run_id else {
        return Ok(false);
    };
    sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM task_works WHERE task_id = $1 AND run_id = $2)")
        .bind(id)
        .bind(run)
        .fetch_one(&mut **tx)
        .await
        .map_err(db_err)
}

/// The next one of a task that repeats is left to the assistant as well, on its day, when it is done by the
/// person who left it.
pub(crate) async fn repeat(tx: &mut Tx, old: Uuid, new: Uuid) -> Result<(), Error> {
    sqlx::query(
        "INSERT INTO task_works (task_id, tenant_id, workspace_id, user_id, start_on)
         SELECT t.id, t.tenant_id, t.workspace_id, w.user_id, 'due' FROM task_works w, tasks t
         WHERE w.task_id = $1 AND w.user_id = app_user() AND t.id = $2 AND t.assignee_agent",
    )
    .bind(old)
    .bind(new)
    .execute(&mut **tx)
    .await
    .map(|_| ())
    .map_err(db_err)
}

/// The request `run` begins the task: in the transaction that makes it, so that a task is never begun twice.
pub async fn begin(tx: &mut Tx, id: Uuid, run: Uuid) -> Result<(), Error> {
    let begun = sqlx::query(
        "UPDATE task_works SET state = 'working', run_id = $2, reason = NULL, started_at = now(), finished_at = NULL
         WHERE task_id = $1 AND user_id = app_user() AND state = 'waiting'",
    )
    .bind(id)
    .bind(run)
    .execute(&mut **tx)
    .await
    .map_err(db_err)?;
    if begun.rows_affected() == 0 {
        return Err(Error::new(
            ErrorKind::Conflict,
            "This task does not wait for the assistant any more.",
        ));
    }
    let task = get(tx, id).await?;
    if task.status == Status::Todo {
        sqlx::query("UPDATE tasks SET status = 'in_progress', updated_at = now() WHERE id = $1")
            .bind(id)
            .execute(&mut **tx)
            .await
            .map_err(db_err)?;
        let user: Uuid = sqlx::query_scalar("SELECT app_user()")
            .fetch_one(&mut **tx)
            .await
            .map_err(db_err)?;
        event(
            tx,
            &task,
            Actor::agent(user, run),
            "status",
            json!({ "status": { "from": Status::Todo, "to": Status::InProgress } }),
        )
        .await?;
    }
    Ok(())
}
