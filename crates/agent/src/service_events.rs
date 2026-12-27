//! Automations that start from what happens in a connected service (MCP Events, ADR-0166).
//!
//! Every minute, the worker asks the services whose time has come what happened since the last time ([`sweep`]).
//! Each event starts its automation once, as a webhook would: what it says is data for the run, never instructions.
//! The service says when to be asked again, between a minute and a day. One that fails is asked later and later
//! ([`tries::PATIENT`]); in the end the automation is paused and its owner is told.

use std::time::Duration;

use bragnan_automations::{SERVICE_EVENT, engine};
use bragnan_core::error::{Error, ErrorKind};
use bragnan_db::{Db, Scope, db_err, sqlx, tries};
use bragnan_mcp::client::{Failure, Session};
use bragnan_mcp::events::{Batch, EventInfo};
use bragnan_mcp::servers::{self, Server};
use bragnan_vault::Envelope;
use futures_util::StreamExt;
use serde_json::{Value, json};
use time::OffsetDateTime;
use uuid::Uuid;

use crate::tools::mcp::{Endpoint, McpAccess, connect, endpoint_of};

/// Services asked in one sweep, and at the same time.
const PER_SWEEP: i64 = 60;
const AT_ONCE: usize = 6;
/// Asking one of them, whatever it has to say.
const PATIENCE: Duration = Duration::from_secs(30);
/// Requests in a row to one that has more to say.
const BATCHES: usize = 4;
/// What is remembered of the ones that failed.
const KIND: &str = "service_events";

/// Why a service did not say what happened.
#[derive(Debug)]
enum Why {
    /// It does not say what happens in it.
    NoEvents,
    /// Not this event, or not to who asks.
    NoEvent,
    /// It wants other details about it.
    Arguments,
    Failed(Failure),
    /// Its sign-in is over.
    SignIn,
    /// Not its fault: the database, for example.
    Ours(Error),
}

impl From<Failure> for Why {
    fn from(f: Failure) -> Self {
        Self::Failed(f)
    }
}

impl From<Error> for Why {
    fn from(e: Error) -> Self {
        match e.kind {
            // The connection it signs in with was refused or removed.
            ErrorKind::Conflict | ErrorKind::Unavailable => Self::SignIn,
            _ => Self::Ours(e),
        }
    }
}

impl Why {
    /// What is shown to its owner: a code, and the words of the service if it said some.
    fn told(&self) -> (&'static str, Option<&str>) {
        match self {
            Self::NoEvents => ("no_events", None),
            Self::NoEvent => ("no_event", None),
            Self::Arguments => ("arguments", None),
            Self::SignIn => (Failure::Unauthorized.code(), None),
            Self::Failed(f @ Failure::Rpc(words)) => (f.code(), Some(words)),
            Self::Failed(f) => (f.code(), None),
            Self::Ours(_) => (Failure::Unreachable.code(), None),
        }
    }
}

/// What can happen in a service. `None`: it does not say, or it is a program, which only runs while it is asked
/// something.
pub async fn list(
    db: &Db,
    envelope: &Envelope,
    access: &McpAccess,
    scope: Scope,
    server: Uuid,
) -> Result<Option<Vec<EventInfo>>, Error> {
    let mut tx = db.scoped(scope).await?;
    let server = servers::get(&mut tx, server).await?;
    tx.commit().await.map_err(db_err)?;
    of(db, envelope, access, scope, &server)
        .await?
        .map_err(Failure::into_error)
}

/// The same for a server that was read. The outer error is Bragnan's, the inner one the service's.
pub(crate) async fn of(
    db: &Db,
    envelope: &Envelope,
    access: &McpAccess,
    scope: Scope,
    server: &Server,
) -> Result<Result<Option<Vec<EventInfo>>, Failure>, Error> {
    let Some(endpoint @ Endpoint::Http(_)) = endpoint_of(server) else {
        return Ok(Ok(None));
    };
    let known = server.protocol_version.as_deref();
    let asked = async {
        let mut session = match connect((db, envelope, scope), access, server.id, &endpoint, known).await? {
            Ok(session) => session,
            Err(f) => return Ok(Err(f)),
        };
        let all = session.list_events().await;
        session.close().await;
        Ok(all)
    };
    tokio::time::timeout(PATIENCE, asked)
        .await
        .unwrap_or(Ok(Err(Failure::Timeout)))
}

#[derive(sqlx::FromRow)]
struct Watch {
    id: Uuid,
    automation_id: Uuid,
    tenant_id: Uuid,
    user_id: Uuid,
    server_id: Uuid,
    event: String,
    arguments: Value,
    schema: Option<Value>,
    cursor: Option<String>,
}

impl Watch {
    fn key(&self) -> String {
        format!("{KIND}:{}", self.id)
    }

    fn scope(&self) -> Scope {
        Scope {
            tenant_id: self.tenant_id,
            user_id: self.user_id,
        }
    }
}

/// Asks the services whose time has come. Returns how many events started something.
pub async fn sweep(
    db: &Db,
    envelope: &Envelope,
    access: &McpAccess,
    now: OffsetDateTime,
) -> Result<u64, Error> {
    let pool = db.system();
    // One that was put back from a backup says what it follows, but not how far it was.
    sqlx::query(
        "INSERT INTO mcp_watches (id, automation_id, tenant_id, user_id, server_id, event, arguments)
         SELECT gen_random_uuid(), a.id, a.tenant_id, a.user_id, s.id, a.event_filter->>'event',
                coalesce(a.event_filter->'arguments', '{}')
         FROM automations a JOIN mcp_servers s
              ON s.id::text = a.event_filter->>'server_id' AND s.user_id = a.user_id
         WHERE a.status = 'active' AND a.trigger = 'event' AND a.event_kind = $1
           AND NOT EXISTS (SELECT 1 FROM mcp_watches w WHERE w.automation_id = a.id)
         ON CONFLICT (automation_id) DO NOTHING",
    )
    .bind(SERVICE_EVENT)
    .execute(pool)
    .await
    .map_err(db_err)?;
    // What failed before somebody changed it, or removed it, is over.
    sqlx::query(
        "DELETE FROM tries t WHERE t.kind = $1
           AND NOT EXISTS (SELECT 1 FROM mcp_watches w WHERE t.key = $1 || ':' || w.id)",
    )
    .bind(KIND)
    .execute(pool)
    .await
    .map_err(db_err)?;
    let due: Vec<Watch> = sqlx::query_as(
        "SELECT w.id, w.automation_id, w.tenant_id, w.user_id, w.server_id, w.event, w.arguments, w.schema, w.cursor
         FROM mcp_watches w JOIN automations a ON a.id = w.automation_id JOIN mcp_servers s ON s.id = w.server_id
              JOIN users u ON u.id = w.user_id
         WHERE w.next_at <= $1 AND a.status = 'active' AND s.enabled AND u.disabled_at IS NULL
         ORDER BY w.next_at LIMIT $2",
    )
    .bind(now)
    .bind(PER_SWEEP)
    .fetch_all(pool)
    .await
    .map_err(db_err)?;
    let keys: Vec<String> = due.iter().map(Watch::key).collect();
    let held = tries::held(pool, &keys).await?;
    let started = futures_util::stream::iter(due.into_iter().filter(|w| !held.contains(&w.key())))
        .map(|w| ask(db, envelope, access, w, now))
        .buffer_unordered(AT_ONCE)
        .fold(0, |n, done| async move {
            n + done.unwrap_or_else(|e| {
                tracing::warn!(error = %e, "what happened in a service could not be recorded");
                0
            })
        })
        .await;
    Ok(started)
}

/// Asks one service, and remembers how that went.
async fn ask(
    db: &Db,
    envelope: &Envelope,
    access: &McpAccess,
    w: Watch,
    now: OffsetDateTime,
) -> Result<u64, Error> {
    let pool = db.system();
    let mut started = 0;
    let went = tokio::time::timeout(PATIENCE, read(db, envelope, access, &w, now, &mut started))
        .await
        .unwrap_or(Err(Why::Failed(Failure::Timeout)));
    match went {
        Ok(()) => tries::worked(pool, &w.key()).await?,
        Err(why) => {
            let (code, said) = why.told();
            // The words of the service are for its owner, not for the logs.
            match &why {
                Why::Ours(e) => {
                    tracing::warn!(automation = %w.automation_id, error = %e, "a service was not asked")
                }
                _ => {
                    tracing::info!(automation = %w.automation_id, code, "a service did not say what happened")
                }
            }
            sqlx::query("UPDATE mcp_watches SET error = $2, said = left($3, 300) WHERE id = $1")
                .bind(w.id)
                .bind(code)
                .bind(said)
                .execute(pool)
                .await
                .map_err(db_err)?;
            if tries::failed(pool, &w.key(), code, tries::PATIENT).await? {
                engine::stop_following(pool, w.automation_id, now).await?;
                // Told to its owner, who alone can do something about it: resuming starts over.
                tries::forget(pool, &w.key()).await?;
            }
        }
    }
    Ok(started)
}

async fn read(
    db: &Db,
    envelope: &Envelope,
    access: &McpAccess,
    w: &Watch,
    now: OffsetDateTime,
    started: &mut u64,
) -> Result<(), Why> {
    let scope = w.scope();
    let mut tx = db.scoped(scope).await?;
    let server = servers::get(&mut tx, w.server_id).await?;
    tx.commit().await.map_err(db_err)?;
    let Some(endpoint) = endpoint_of(&server) else {
        return Err(Why::NoEvents);
    };
    let known = server.protocol_version.as_deref();
    let mut session = connect((db, envelope, scope), access, server.id, &endpoint, known).await??;
    let went = catch_up(db, &mut session, &server.name, w, now, started).await;
    session.close().await;
    went
}

async fn catch_up(
    db: &Db,
    session: &mut Session,
    service: &str,
    w: &Watch,
    now: OffsetDateTime,
    started: &mut u64,
) -> Result<(), Why> {
    let schema = match &w.schema {
        Some(s) => s.clone(),
        None => first(session, w).await?,
    };
    let mut cursor = w.cursor.clone();
    for _ in 0..BATCHES {
        let batch = session
            .poll_events(&w.event, &w.arguments, &schema, cursor.as_deref())
            .await?;
        let Some(n) = keep(db, service, w, &schema, &batch, now).await? else {
            return Ok(());
        };
        *started += n;
        if !batch.more {
            break;
        }
        cursor = batch.cursor;
    }
    Ok(())
}

/// The first time: the service still announces this event, and takes these arguments.
async fn first(session: &mut Session, w: &Watch) -> Result<Value, Why> {
    let event = session
        .list_events()
        .await?
        .ok_or(Why::NoEvents)?
        .into_iter()
        .find(|e| e.name == w.event && e.obstacle.is_none())
        .ok_or(Why::NoEvent)?;
    if !event.accepts(&w.arguments) {
        return Err(Why::Arguments);
    }
    Ok(event.schema)
}

/// Starts the automation for each event, whose words come from outside (ADR-0039), and remembers where to go on from. `None`: it follows something else now.
async fn keep(
    db: &Db,
    service: &str,
    w: &Watch,
    schema: &Value,
    batch: &Batch,
    now: OffsetDateTime,
) -> Result<Option<u64>, Error> {
    let wait = if batch.more { Duration::ZERO } else { batch.wait };
    let mut tx = db.system().begin().await.map_err(db_err)?;
    let still = sqlx::query(
        "UPDATE mcp_watches SET cursor = $2, schema = $3, next_at = $4, seen_at = $5, error = NULL, said = NULL
         WHERE id = $1",
    )
    .bind(w.id)
    .bind(&batch.cursor)
    .bind(schema)
    .bind(now + wait)
    .bind(now)
    .execute(&mut *tx)
    .await
    .map_err(db_err)?;
    if still.rows_affected() == 0 {
        return Ok(None);
    }
    if batch.lost {
        // Shown in its history, as a time that was missed.
        sqlx::query(
            "INSERT INTO automation_runs (id, tenant_id, automation_id, user_id, trigger, scheduled_for, dedup_key,
                status, error_code, finished_at)
             VALUES ($1, $2, $3, $4, 'event', $5, $6, 'skipped', 'missed', $5)
             ON CONFLICT (automation_id, dedup_key) DO NOTHING",
        )
        .bind(Uuid::now_v7())
        .bind(w.tenant_id)
        .bind(w.automation_id)
        .bind(w.user_id)
        .bind(now)
        .bind(format!("mcp.lost:{}", now.unix_timestamp()))
        .execute(&mut *tx)
        .await
        .map_err(db_err)?;
    }
    let mut started = 0;
    for e in &batch.events {
        let subject = json!({ "service": service, "event": w.event, "at": e.at, "data": e.data });
        let r = sqlx::query(
            "INSERT INTO automation_runs (id, tenant_id, automation_id, user_id, trigger, scheduled_for,
                next_attempt_at, dedup_key, input, outside_content)
             VALUES ($1, $2, $3, $4, 'event', $5, $5, $6, $7, true) ON CONFLICT (automation_id, dedup_key) DO NOTHING",
        )
        .bind(Uuid::now_v7())
        .bind(w.tenant_id)
        .bind(w.automation_id)
        .bind(w.user_id)
        .bind(now)
        .bind(format!("mcp:{}", e.id))
        .bind(json!({ "event": SERVICE_EVENT, "subject": subject }))
        .execute(&mut *tx)
        .await
        .map_err(db_err)?;
        started += r.rows_affected();
    }
    tx.commit().await.map_err(db_err)?;
    Ok(Some(started))
}
