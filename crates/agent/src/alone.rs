//! Tasks the assistant does by itself (ADR-0163). Every minute, the tasks people left to it are looked at: one
//! for each person starts when its time has come, when what it waits for is done and when nothing else of theirs
//! is being done; what ended is told to them. The assistant never marks such a task done: they read it first.
//!
//! What is written down is in [`bragnan_tasks::alone`]. Nothing here goes on for ever (ADR-0127): a request that
//! began is never begun again by itself, since it may have acted; one that cannot be started is tried
//! [`TRIES`] times; a person has [`PER_DAY`] a day at most.

use bragnan_core::access::Capability;
use bragnan_core::error::{Error, ErrorKind};
use bragnan_db::{Db, Scope, Tx, db_err, sqlx};
use bragnan_notify::text::{TaskTexts, texts};
use bragnan_notify::{New, Priority};
use bragnan_tasks::alone::Start;
use bragnan_tasks::{self as tasks, Actor, LinkKind, NewLink, Status, TaskDetail};
use bragnan_views::Shows;
use serde_json::json;
use sqlx::PgPool;
use time::{Duration, OffsetDateTime};
use uuid::Uuid;

use crate::protocol::RunStatus;
use crate::runs::{self, StartRun};

/// What starts such a request (`runs.trigger`).
pub const TRIGGER: &str = "task";

/// Tasks begun by themselves for one person in 24 hours, at most.
pub const PER_DAY: i64 = 20;

/// The hour, for the person, at which a task due that day starts when it has no time.
pub const MORNING: i32 = 8;

/// How many times a task that cannot be started is tried.
pub const TRIES: i16 = 3;

/// Looked at in one pass.
const BATCH: i64 = 100;

/// What the assistant is told about working alone.
pub const GUIDE: &str = "\nYou are doing, by yourself, a task the user left to you. They are not there: nobody \
    answers a question now. Do it for real, with your tools, as far as it can go. What needs their agreement asks \
    them by itself. When something is open, choose what suits them best and say what you chose. When something \
    you cannot do without is missing, do the rest, then say exactly what you need. Put what is long, or to be kept, \
    in a file. Do not mark the task done: they read your work first, and say so themselves.\n\
    End with what you did and where it is, then what is left or what they should check, in a few lines.\n";

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Stats {
    pub started: u64,
    pub ended: u64,
    pub stopped: u64,
}

/// Leaves a task to the assistant, when this instance does such tasks. `on`: its switch.
pub async fn leave(tx: &mut Tx, actor: Actor, id: Uuid, start: Start, on: bool) -> Result<(), Error> {
    if !on {
        return Err(Error {
            kind: ErrorKind::Forbidden,
            ..Error::field("start", "feature_off")
        });
    }
    bragnan_db::capabilities(tx)
        .await?
        .require(Capability::Automations)?;
    tasks::alone::leave(tx, actor, id, start).await.map(|_| ())
}

/// Whether the person lets their assistant start the tasks they leave to it.
pub async fn wanted(tx: &mut Tx) -> Result<bool, Error> {
    sqlx::query_scalar(
        "SELECT coalesce((SELECT (preferences ->> 'tasks_alone')::boolean FROM users WHERE id = app_user()), true)",
    )
    .fetch_one(&mut **tx)
    .await
    .map_err(db_err)
}

/// One pass. `on`: the switch of the instance; off, what was begun still ends, and nothing starts.
pub async fn tick(db: &Db, on: bool, now: OffsetDateTime) -> Result<Stats, Error> {
    let mut stats = Stats {
        stopped: stop(db).await?,
        ended: settle(db.system()).await?,
        started: 0,
    };
    if on {
        stats.started = start(db, now).await?;
    }
    Ok(stats)
}

// ── What was taken back ─────────────────────────────────────────────────────

async fn stop(db: &Db) -> Result<u64, Error> {
    let going: Vec<(Uuid, Uuid, Uuid)> = sqlx::query_as(
        "SELECT r.id, r.tenant_id, r.user_id FROM task_works w JOIN runs r ON r.id = w.run_id
         WHERE w.state = 'stopped' AND NOT r.cancel_requested AND r.trigger = $2
           AND r.status NOT IN ('succeeded', 'failed', 'cancelled') LIMIT $1",
    )
    .bind(BATCH)
    .bind(TRIGGER)
    .fetch_all(db.system())
    .await
    .map_err(db_err)?;
    let mut stopped = 0;
    for (run, tenant_id, user_id) in going {
        match runs::cancel(db, Scope { tenant_id, user_id }, run).await {
            Ok(_) => stopped += 1,
            // It ended meanwhile.
            Err(e) if matches!(e.kind, ErrorKind::Conflict | ErrorKind::NotFound) => {}
            Err(e) => return Err(e),
        }
    }
    Ok(stopped)
}

// ── What ended ──────────────────────────────────────────────────────────────

#[derive(sqlx::FromRow)]
struct Ended {
    task_id: Uuid,
    user_id: Uuid,
    title: String,
    locale: String,
    run_id: Option<Uuid>,
    status: Option<String>,
    error_code: Option<String>,
}

async fn settle(pool: &PgPool) -> Result<u64, Error> {
    let ended: Vec<Ended> = sqlx::query_as(
        "SELECT w.task_id, w.user_id, t.title, u.locale, r.id AS run_id, r.status::text AS status, r.error_code
         FROM task_works w JOIN tasks t ON t.id = w.task_id JOIN users u ON u.id = w.user_id
              LEFT JOIN runs r ON r.id = w.run_id
         WHERE w.state = 'working' AND (r.id IS NULL OR r.status IN ('succeeded', 'failed', 'cancelled'))
         LIMIT $1",
    )
    .bind(BATCH)
    .fetch_all(pool)
    .await
    .map_err(db_err)?;
    let mut n = 0;
    for e in ended {
        let (state, reason) = match e.status.as_deref().and_then(RunStatus::parse) {
            Some(RunStatus::Succeeded) => ("review", None),
            Some(RunStatus::Failed) => (
                "failed",
                Some(e.error_code.clone().unwrap_or_else(|| "failed".into())),
            ),
            // Stopped by the person, or deleted with its conversation.
            _ => ("stopped", None),
        };
        let moved = sqlx::query(
            "UPDATE task_works SET state = $2, reason = left($3, 60), finished_at = now()
             WHERE task_id = $1 AND state = 'working' AND run_id IS NOT DISTINCT FROM $4",
        )
        .bind(e.task_id)
        .bind(state)
        .bind(&reason)
        .bind(e.run_id)
        .execute(pool)
        .await
        .map_err(db_err)?;
        if moved.rows_affected() == 0 {
            continue;
        }
        n += 1;
        let words = &texts(&e.locale).task;
        match (state, e.run_id) {
            ("review", Some(run)) => {
                let title = words.worked.replace("{title}", &e.title);
                let body = answer(pool, run, &e.locale).await?;
                tell(pool, e.user_id, e.task_id, "task.worked", title, body, run).await?;
            }
            ("failed", Some(run)) => {
                let title = words.unfinished.replace("{title}", &e.title);
                let body = Some(words.unfinished_body.to_owned());
                tell(pool, e.user_id, e.task_id, "task.unfinished", title, body, run).await?;
            }
            _ => {}
        }
    }
    Ok(n)
}

/// What the assistant answered, as it is read in a notification, an email or a chat.
async fn answer(pool: &PgPool, run: Uuid, locale: &str) -> Result<Option<String>, Error> {
    let answer: Option<String> = sqlx::query_scalar(
        "SELECT content FROM messages WHERE run_id = $1 AND role = 'agent' ORDER BY created_at DESC LIMIT 1",
    )
    .bind(run)
    .fetch_optional(pool)
    .await
    .map_err(db_err)?;
    let Some(answer) = answer.filter(|a| !a.trim().is_empty()) else {
        return Ok(None);
    };
    let answer = bragnan_notify::readings::with_last_reading(pool, run, &answer).await?;
    Ok(Some(
        bragnan_views::plain(&answer, &texts(locale).views, locale, Shows::default()).markdown,
    ))
}

/// `once`: what it is told of, so that it is told once.
async fn tell(
    pool: &PgPool,
    user_id: Uuid,
    task: Uuid,
    kind: &'static str,
    title: String,
    body: Option<String>,
    once: Uuid,
) -> Result<(), Error> {
    bragnan_notify::notify_system(
        pool,
        New {
            user_id,
            kind,
            title,
            body,
            subject: json!({ "kind": "task", "id": task }),
            priority: Priority::Normal,
            group_key: None,
            dedup_key: Some(format!("{kind}:{once}")),
        },
    )
    .await
    .map(|_| ())
}

// ── What starts ─────────────────────────────────────────────────────────────

#[derive(sqlx::FromRow)]
struct Ready {
    task_id: Uuid,
    tenant_id: Uuid,
    user_id: Uuid,
    title: String,
    locale: String,
    /// The role of the person still lets work go on without them.
    allowed: bool,
    /// Somebody else changed what is to be done since they left it.
    changed: bool,
    failures: i16,
}

/// The tasks whose time has come, the most urgent of each person first. Those of people who are already being
/// worked for are left where they are: one at a time.
const READY: &str = "SELECT DISTINCT ON (w.user_id) w.task_id, w.tenant_id, w.user_id, t.title, u.locale, w.failures,
        'automations' = ANY (ro.capabilities) AS allowed,
        EXISTS (SELECT 1 FROM task_events e JOIN tasks x ON x.id = e.task_id
                WHERE (x.id = t.id OR x.parent_id = t.id) AND e.created_at > w.left_at
                  AND e.actor_user_id IS DISTINCT FROM w.user_id
                  AND (e.kind IN ('created', 'link_added') OR e.data ?| ARRAY['title', 'notes'])) AS changed
     FROM task_works w JOIN tasks t ON t.id = w.task_id JOIN users u ON u.id = w.user_id
          JOIN roles ro ON ro.id = u.role_id
     WHERE w.state = 'waiting' AND w.next_at <= $1 AND t.status IN ('todo', 'in_progress') AND t.assignee_agent
       AND NOT t.needs_review AND (t.assignee_user_id IS NULL OR t.assignee_user_id = w.user_id)
       AND u.disabled_at IS NULL AND coalesce((u.preferences ->> 'tasks_alone')::boolean, true)
       AND EXISTS (SELECT 1 FROM memberships m WHERE m.workspace_id = w.workspace_id AND m.user_id = w.user_id)
       AND (w.start_on = 'soon' OR t.due_at IS NULL
            OR CASE WHEN t.due_has_time THEN t.due_at
                    ELSE (t.due_at AT TIME ZONE u.timezone + make_interval(hours => $2)) AT TIME ZONE u.timezone
               END <= $1)
       AND NOT EXISTS (SELECT 1 FROM task_dependencies d JOIN tasks o ON o.id = d.depends_on
                       WHERE d.task_id = t.id AND o.status IN ('todo', 'in_progress'))
       AND NOT EXISTS (SELECT 1 FROM runs r WHERE r.user_id = w.user_id AND r.trigger = $3
                       AND r.status IN ('queued', 'running'))
     ORDER BY w.user_id, t.priority DESC, t.due_at NULLS LAST, w.left_at LIMIT $4";

async fn start(db: &Db, now: OffsetDateTime) -> Result<u64, Error> {
    let pool = db.system();
    let ready: Vec<Ready> = sqlx::query_as(READY)
        .bind(now)
        .bind(MORNING)
        .bind(TRIGGER)
        .bind(BATCH)
        .fetch_all(pool)
        .await
        .map_err(db_err)?;
    let mut started = 0;
    for r in ready {
        if r.changed || !r.allowed {
            ended(
                pool,
                r.task_id,
                "stopped",
                if r.changed { "changed" } else { "role" },
            )
            .await?;
            continue;
        }
        let today: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM runs WHERE user_id = $1 AND trigger = $2 AND created_at > $3",
        )
        .bind(r.user_id)
        .bind(TRIGGER)
        .bind(now - Duration::hours(24))
        .fetch_one(pool)
        .await
        .map_err(db_err)?;
        if today >= PER_DAY {
            later(pool, r.task_id, "day_limit", now + Duration::hours(1)).await?;
            continue;
        }
        let scope = Scope {
            tenant_id: r.tenant_id,
            user_id: r.user_id,
        };
        match begin(db, scope, r.task_id).await {
            Ok(true) => started += 1,
            Ok(false) => later(pool, r.task_id, "budget", now + Duration::hours(1)).await?,
            // They have as many requests in progress as they may.
            Err(e) if e.kind == ErrorKind::RateLimited => {
                later(pool, r.task_id, "busy", now + Duration::minutes(1)).await?;
            }
            // Taken back, or begun by another worker, since it was read.
            Err(e) if e.kind == ErrorKind::Conflict => {}
            Err(e) => {
                let code = e.kind.code();
                tracing::warn!(task = %r.task_id, error = %e.message, "a task left to the assistant did not start");
                if r.failures + 1 < TRIES && !refused(e.kind) {
                    sqlx::query(
                        "UPDATE task_works SET failures = failures + 1, next_at = $2
                         WHERE task_id = $1 AND state = 'waiting'",
                    )
                    .bind(r.task_id)
                    .bind(now + Duration::minutes(10 * i64::from(r.failures + 1)))
                    .execute(pool)
                    .await
                    .map_err(db_err)?;
                    continue;
                }
                ended(pool, r.task_id, "failed", code).await?;
                let words = &texts(&r.locale).task;
                let title = words.unfinished.replace("{title}", &r.title);
                let body = Some(words.unfinished_body.to_owned());
                tell(
                    pool,
                    r.user_id,
                    r.task_id,
                    "task.unfinished",
                    title,
                    body,
                    Uuid::now_v7(),
                )
                .await?;
            }
        }
    }
    Ok(started)
}

/// Trying again would be refused again.
fn refused(kind: ErrorKind) -> bool {
    matches!(
        kind,
        ErrorKind::Validation | ErrorKind::BadRequest | ErrorKind::Forbidden | ErrorKind::NotFound
    )
}

async fn ended(pool: &PgPool, task: Uuid, state: &str, reason: &str) -> Result<(), Error> {
    sqlx::query(
        "UPDATE task_works SET state = $2, reason = $3, finished_at = now()
         WHERE task_id = $1 AND state = 'waiting'",
    )
    .bind(task)
    .bind(state)
    .bind(reason)
    .execute(pool)
    .await
    .map(|_| ())
    .map_err(db_err)
}

/// It waits for something that comes back by itself: one light look at the database, and nothing else.
async fn later(pool: &PgPool, task: Uuid, reason: &str, at: OffsetDateTime) -> Result<(), Error> {
    sqlx::query("UPDATE task_works SET reason = $2, next_at = $3 WHERE task_id = $1 AND state = 'waiting'")
        .bind(task)
        .bind(reason)
        .bind(at)
        .execute(pool)
        .await
        .map(|_| ())
        .map_err(db_err)
}

/// Begins the task; `false` when a budget of theirs is spent.
async fn begin(db: &Db, scope: Scope, task: Uuid) -> Result<bool, Error> {
    let mut tx = db.scoped(scope).await?;
    if crate::budgets::spent(&mut tx).await? {
        return Ok(false);
    }
    let locale: String = sqlx::query_scalar("SELECT locale FROM users WHERE id = app_user()")
        .fetch_one(&mut *tx)
        .await
        .map_err(db_err)?;
    let detail = tasks::detail(&mut tx, task).await?;
    tx.commit().await.map_err(db_err)?;
    let text = asked(&detail, &texts(&locale).task);
    runs::start(
        db,
        scope,
        StartRun {
            text,
            new_topic: true,
            task: Some(task),
            ..Default::default()
        },
    )
    .await?;
    Ok(true)
}

/// In the transaction that makes the request: the task is begun by it, and links to it.
pub(crate) async fn begun(tx: &mut Tx, scope: Scope, task: Uuid, run: Uuid) -> Result<(), Error> {
    tasks::alone::begin(tx, task, run).await?;
    let title = tasks::get(tx, task).await?.title;
    tasks::add_link(
        tx,
        Actor::agent(scope.user_id, run),
        task,
        NewLink {
            kind: LinkKind::Run,
            target_id: Some(run),
            url: None,
            title: Some(title),
        },
    )
    .await
    .map(|_| ())
}

/// The request, in the language of the person, with what their task says.
fn asked(d: &TaskDetail, t: &TaskTexts) -> String {
    let mut text = t.ask.replace("{title}", &d.task.title);
    let mut part = |title: &str, lines: Vec<String>| {
        if !lines.is_empty() {
            text.push_str(&format!("\n\n{title}\n{}", lines.join("\n")));
        }
    };
    if let Some(notes) = &d.task.notes {
        part(t.notes, vec![notes.clone()]);
    }
    let open = |s: &Status| s.open();
    part(
        t.steps,
        d.subtasks
            .iter()
            .filter(|s| open(&s.status) && !s.needs_review)
            .map(|s| format!("- {}", s.title))
            .collect(),
    );
    part(
        t.links,
        d.link_list
            .iter()
            .filter(|l| l.kind != LinkKind::Run)
            .map(|l| match &l.url {
                Some(url) if *url != l.title => format!("- {}: {url}", l.title),
                _ => format!("- {}", l.title),
            })
            .collect(),
    );
    text.chars().take(runs::MAX_INPUT_CHARS).collect()
}
