//! A request that cannot wait (ADR-0172): while it works, the other requests of the same person stop
//! where they are, between two steps, and they go on by themselves once it is done. A request that
//! gives way was not paused by the person: every screen says which request it lets go first.
//!
//! Nothing is retried here. What was lost on the way (a server that stopped between two writes) is
//! found again by [`crate::runs::settle_lost`], with the rest.

use std::pin::Pin;

use bragnan_core::error::{Error, ErrorKind};
use bragnan_db::{Db, Scope, Tx, db_err};
use serde_json::json;
use uuid::Uuid;

use crate::RUN_PLACES_PER_PERSON;
use crate::events;
use crate::protocol::{EventType, RunStatus};
use crate::runs::{self, RUN_BY_JOB, Run};

/// Which of their requests give way, as the person chose.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Rule {
    /// All of them.
    All,
    /// As few as it takes for the urgent one to start at once.
    Needed,
    /// They mark no request as urgent.
    Off,
}

impl Rule {
    fn parse(s: &str) -> Self {
        match s {
            "needed" => Rule::Needed,
            "off" => Rule::Off,
            _ => Rule::All,
        }
    }
}

pub async fn rule(tx: &mut Tx) -> Result<Rule, Error> {
    let preferences = bragnan_identity::profile::preferences(tx).await?;
    Ok(Rule::parse(&preferences.urgent))
}

/// Refused with `urgent_off` when the person turned urgent requests off.
pub(crate) async fn allowed(tx: &mut Tx) -> Result<(), Error> {
    if rule(tx).await? == Rule::Off {
        return Err(Error::field("urgent", "urgent_off"));
    }
    Ok(())
}

/// What a request was asked; nothing for a private one, whose words are written nowhere else (ADR-0118).
async fn asked(tx: &mut Tx, id: Uuid) -> Result<String, Error> {
    let asked: Option<String> = sqlx::query_scalar(
        "SELECT m.content FROM runs r JOIN messages m ON m.id = r.input_message_id
         WHERE r.id = $1 AND NOT m.ephemeral",
    )
    .bind(id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(db_err)?;
    Ok(asked.unwrap_or_default())
}

/// What an event says of the request another one lets go first.
fn named(id: Uuid, asked: &str) -> serde_json::Value {
    json!({ "id": id, "request": asked.chars().take(120).collect::<String>() })
}

/// The person's other requests in progress make room for `id`: the automations first, then those that
/// did the least. One that waits for an answer, that the person paused or made go on, or that is urgent
/// too is left as it is.
pub(crate) async fn others_give_way(tx: &mut Tx, scope: Scope, id: Uuid) -> Result<(), Error> {
    let rule = rule(tx).await?;
    if rule == Rule::Off {
        return Ok(());
    }
    let others: Vec<(Uuid, String)> = sqlx::query_as(
        "SELECT id, status::text FROM runs
         WHERE user_id = $1 AND id <> $2 AND parent_run_id IS NULL AND trigger = ANY ($3)
           AND status IN ('queued', 'running') AND NOT urgent AND NOT keeps_going AND gives_way_to IS NULL
           AND NOT cancel_requested AND NOT pause_requested
         ORDER BY trigger <> 'automation', worked_ms, created_at DESC FOR UPDATE",
    )
    .bind(scope.user_id)
    .bind(id)
    .bind(RUN_BY_JOB.map(str::to_owned).to_vec())
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)?;
    let leaving = match rule {
        Rule::Off => 0,
        Rule::All => others.len(),
        Rule::Needed => {
            let (active, at_once) = runs::in_progress(tx, scope, id).await?;
            usize::try_from(active + 1 - at_once.min(RUN_PLACES_PER_PERSON)).unwrap_or(0)
        }
    };
    if leaving == 0 || others.is_empty() {
        return Ok(());
    }
    let to = named(id, &asked(tx, id).await?);
    for (other, status) in others.into_iter().take(leaving) {
        sqlx::query("UPDATE runs SET gives_way_to = $2, pause_requested = true WHERE id = $1")
            .bind(other)
            .bind(id)
            .execute(&mut **tx)
            .await
            .map_err(db_err)?;
        if status == RunStatus::Queued.as_str() {
            runs::set_status(tx, scope, other, RunStatus::Paused, json!({ "gives_way_to": to })).await?;
        } else {
            // It stops at its next step, never in the middle of an action.
            events::append(
                tx,
                scope.tenant_id,
                other,
                None,
                EventType::RunStatus,
                json!({ "status": "running", "pause_requested": true, "gives_way_to": to }),
            )
            .await?;
        }
    }
    Ok(())
}

/// The requests that let `id` go first go on. While another urgent request works, all of them wait for
/// that one instead.
pub(crate) async fn others_go_on(tx: &mut Tx, scope: Scope, id: Uuid) -> Result<(), Error> {
    let waiting: Vec<(Uuid, String, Option<String>)> = sqlx::query_as(
        "SELECT id, status::text, stop_reason FROM runs
         WHERE gives_way_to = $1 AND status NOT IN ('succeeded', 'failed', 'cancelled')
         ORDER BY created_at FOR UPDATE",
    )
    .bind(id)
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)?;
    if waiting.is_empty() {
        return Ok(());
    }
    if rule(tx).await? == Rule::All
        && let Some(following) = another_urgent(tx, scope, id).await?
    {
        let to = named(following, &asked(tx, following).await?);
        for (other, status, _) in waiting {
            sqlx::query("UPDATE runs SET gives_way_to = $2 WHERE id = $1")
                .bind(other)
                .bind(following)
                .execute(&mut **tx)
                .await
                .map_err(db_err)?;
            events::append(
                tx,
                scope.tenant_id,
                other,
                None,
                EventType::RunStatus,
                json!({ "status": status, "pause_requested": true, "gives_way_to": to }),
            )
            .await?;
        }
        return Ok(());
    }
    for (other, status, stop_reason) in waiting {
        sqlx::query("UPDATE runs SET gives_way_to = NULL, pause_requested = false WHERE id = $1")
            .bind(other)
            .execute(&mut **tx)
            .await
            .map_err(db_err)?;
        let at_a_limit = stop_reason.as_deref().is_some_and(runs::is_limit);
        if status == RunStatus::Paused.as_str() && !at_a_limit {
            runs::go_on(tx, scope, other).await?;
        } else {
            events::append(
                tx,
                scope.tenant_id,
                other,
                None,
                EventType::RunStatus,
                json!({ "status": status, "pause_requested": false }),
            )
            .await?;
        }
    }
    Ok(())
}

/// A paused request about to go on by itself lets an urgent one at work go first, as the others did.
pub(crate) async fn lets_another_first(tx: &mut Tx, scope: Scope, id: Uuid) -> Result<bool, Error> {
    let run = runs::get(tx, id).await?;
    if run.urgent || rule(tx).await? != Rule::All {
        return Ok(false);
    }
    let Some(first) = another_urgent(tx, scope, id).await? else {
        return Ok(false);
    };
    let moved = sqlx::query(
        "UPDATE runs SET gives_way_to = $2, waits_for = NULL, pause_requested = true
         WHERE id = $1 AND NOT keeps_going",
    )
    .bind(id)
    .bind(first)
    .execute(&mut **tx)
    .await
    .map_err(db_err)?
    .rows_affected();
    if moved == 0 {
        return Ok(false);
    }
    let to = named(first, &asked(tx, first).await?);
    runs::set_status(tx, scope, id, RunStatus::Paused, json!({ "gives_way_to": to })).await?;
    Ok(true)
}

async fn another_urgent(tx: &mut Tx, scope: Scope, than: Uuid) -> Result<Option<Uuid>, Error> {
    sqlx::query_scalar(
        "SELECT id FROM runs WHERE user_id = $1 AND id <> $2 AND urgent AND parent_run_id IS NULL
           AND status IN ('queued', 'running') AND NOT cancel_requested AND NOT pause_requested
         ORDER BY created_at LIMIT 1",
    )
    .bind(scope.user_id)
    .bind(than)
    .fetch_optional(&mut **tx)
    .await
    .map_err(db_err)
}

/// An urgent request changed its state. Queued, the others make room; waiting for the person, or
/// paused, it lets them go on meanwhile.
pub(crate) fn moved<'a>(
    tx: &'a mut Tx,
    scope: Scope,
    id: Uuid,
    status: RunStatus,
) -> Pin<Box<dyn Future<Output = Result<(), Error>> + Send + 'a>> {
    // In a box: `runs::set_status` calls this, and the others change state through it.
    Box::pin(async move {
        match status {
            RunStatus::Running => Ok(()),
            RunStatus::Queued => others_give_way(tx, scope, id).await,
            _ => others_go_on(tx, scope, id).await,
        }
    })
}

/// Marks a request in progress as urgent, or not any more. One that gave way to another goes on.
pub async fn set(db: &Db, scope: Scope, id: Uuid, urgent: bool) -> Result<Run, Error> {
    let mut tx = db.scoped(scope).await?;
    let status = runs::status_for_update(&mut tx, id).await?;
    let run = runs::get(&mut tx, id).await?;
    if status.is_terminal() || run.parent_run_id.is_some() || !RUN_BY_JOB.contains(&run.trigger.as_str()) {
        return Err(Error::new(
            ErrorKind::Conflict,
            "Only a request in progress can be urgent.",
        ));
    }
    if urgent {
        allowed(&mut tx).await?;
    }
    if urgent != run.urgent {
        sqlx::query("UPDATE runs SET urgent = $2 WHERE id = $1")
            .bind(id)
            .bind(urgent)
            .execute(&mut *tx)
            .await
            .map_err(db_err)?;
        events::append(
            &mut tx,
            scope.tenant_id,
            id,
            None,
            EventType::RunStatus,
            json!({ "status": status.as_str(), "urgent": urgent }),
        )
        .await?;
        if !urgent {
            others_go_on(&mut tx, scope, id).await?;
        } else if status == RunStatus::Paused && !run.at_a_limit() && run.waits_for.is_none() {
            runs::go_on(&mut tx, scope, id).await?;
        } else if matches!(status, RunStatus::Queued | RunStatus::Running) {
            sqlx::query("UPDATE runs SET gives_way_to = NULL, pause_requested = false WHERE id = $1")
                .bind(id)
                .execute(&mut *tx)
                .await
                .map_err(db_err)?;
            others_give_way(&mut tx, scope, id).await?;
        }
    }
    let run = runs::get(&mut tx, id).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(run)
}

/// Worker: the requests that let one go first that is not at work any more go on. Returns how many
/// urgent requests they waited for in vain.
pub(crate) async fn settle(db: &Db) -> Result<usize, Error> {
    let gone: Vec<(Uuid, Uuid, Uuid)> = sqlx::query_as(
        "SELECT DISTINCT r.gives_way_to, r.tenant_id, r.user_id FROM runs r
         WHERE r.gives_way_to IS NOT NULL AND r.status NOT IN ('succeeded', 'failed', 'cancelled')
           AND NOT EXISTS (SELECT 1 FROM runs u WHERE u.id = r.gives_way_to AND u.urgent
                             AND u.status IN ('queued', 'running'))
         LIMIT 200",
    )
    .fetch_all(db.system())
    .await
    .map_err(db_err)?;
    for &(id, tenant_id, user_id) in &gone {
        let scope = Scope { tenant_id, user_id };
        let mut tx = db.scoped(scope).await?;
        others_go_on(&mut tx, scope, id).await?;
        tx.commit().await.map_err(db_err)?;
    }
    Ok(gone.len())
}
