//! What the server works on now, and what it uses (ADR-0124), for the people who run it: one list of
//! the jobs, the requests, the browsers and what the manager does, whoever it is for, with a stop for
//! each. It says what kind of work it is and for whom, never what is in it.

use axum::{
    Json,
    extract::{Path, State},
};
use bragnan_core::Error;
use bragnan_core::access::Capability;
use bragnan_core::error::ErrorKind;
use bragnan_db::{AuditEntry, Scope, audit, db_err, sqlx};
use bragnan_manager::{Action, Use};
use bragnan_notify::{New, Priority, notify_system, text};
use serde::{Deserialize, Serialize};
use serde_json::json;
use time::OffsetDateTime;
use utoipa::ToSchema;
use uuid::Uuid;

use crate::{
    auth::Authed,
    error::{ApiResult, Problem},
    state::AppState,
};

/// Listed at once: a queue that long is a problem of its own, and `total` says it.
const LISTED: i64 = 500;

/// Where something the server works on comes from: what stops it depends on that.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
#[schema(as = WorkSource)]
pub enum Source {
    /// A request of a person or an automation; `id` is the request's.
    Request,
    Job,
    Browser,
    /// The manager's: an update, a backup, a part being installed. Never cut halfway.
    Manager,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, ToSchema)]
#[serde(rename_all = "snake_case")]
#[schema(as = WorkState)]
pub enum WorkState {
    Running,
    /// Ready, without a place to run yet.
    Waiting,
    /// For later: its time has not come, or it failed and is tried again.
    Planned,
    /// Given up in the last day.
    Failed,
}

#[derive(Debug, Clone, Serialize, ToSchema)]
#[schema(as = ServerWork)]
pub struct Work {
    pub source: Source,
    pub id: Uuid,
    /// What kind of work (`contracts/server-work.json`).
    pub kind: String,
    /// Whose, when it is somebody's.
    pub person_id: Option<Uuid>,
    pub person: Option<String>,
    pub state: WorkState,
    /// Asked to stop, and ending.
    pub stopping: bool,
    /// Since it is in that state; for what is planned, when it starts.
    #[serde(with = "time::serde::rfc3339")]
    pub since: OffsetDateTime,
    /// How long it usually takes at most, in seconds.
    pub expected_secs: Option<u32>,
    /// Longer than expected: twice the usual, or ready for ten minutes without a place to run.
    pub late: bool,
    pub attempts: i32,
    pub max_attempts: i32,
    pub can_stop: bool,
}

#[derive(Debug, Serialize, ToSchema)]
#[schema(as = ServerWorkList)]
pub struct WorkList {
    /// What runs first, then what waits, the longest on top.
    pub work: Vec<Work>,
    /// How many there are, listed or not.
    pub total: i64,
    pub running: i64,
    pub late: i64,
}

#[derive(sqlx::FromRow)]
struct Row {
    id: Uuid,
    kind: String,
    status: String,
    attempts: i32,
    max_attempts: i32,
    created_at: OffsetDateTime,
    started_at: Option<OffsetDateTime>,
    finished_at: Option<OffsetDateTime>,
    run_at: OffsetDateTime,
    person_id: Option<Uuid>,
    person: Option<String>,
    run_id: Option<Uuid>,
    research: bool,
    cancel_requested: bool,
}

impl Row {
    fn work(self, now: OffsetDateTime) -> Work {
        let (state, since) = match self.status.as_str() {
            "running" => (WorkState::Running, self.started_at.unwrap_or(self.created_at)),
            "queued" if self.run_at > now => (WorkState::Planned, self.run_at),
            "queued" => (WorkState::Waiting, self.run_at),
            _ => (WorkState::Failed, self.finished_at.unwrap_or(self.created_at)),
        };
        let kind = if self.research {
            "agent.research".to_owned()
        } else {
            self.kind
        };
        let expected_secs = bragnan_queue::expected_secs(&kind);
        Work {
            source: if self.run_id.is_some() {
                Source::Request
            } else {
                Source::Job
            },
            id: self.run_id.unwrap_or(self.id),
            late: is_late(state, now - since, expected_secs),
            kind,
            person_id: self.person_id,
            person: self.person,
            stopping: self.cancel_requested,
            can_stop: state != WorkState::Failed && !self.cancel_requested,
            state,
            since,
            expected_secs,
            attempts: self.attempts,
            max_attempts: self.max_attempts,
        }
    }
}

fn is_late(state: WorkState, for_how_long: time::Duration, expected: Option<u32>) -> bool {
    match state {
        WorkState::Running => {
            expected.is_some_and(|s| for_how_long > time::Duration::seconds(2 * i64::from(s)))
        }
        WorkState::Waiting => {
            for_how_long > time::Duration::seconds(i64::from(bragnan_queue::waiting_secs()))
        }
        WorkState::Planned | WorkState::Failed => false,
    }
}

/// The name of what the manager does, as the contract has it.
fn manager_kind(action: &Action) -> &'static str {
    match action {
        Action::Backup => "manager.backup",
        Action::Restore { .. } => "manager.restore",
        Action::Update { .. } => "manager.update",
        Action::Install { .. } => "manager.install",
        Action::Uninstall { .. } => "manager.uninstall",
        Action::MainDomain { .. } => "manager.main_domain",
        Action::Memory { .. } => "manager.memory",
        Action::Restart => "manager.restart",
        Action::Reboot => "manager.reboot",
    }
}

/// `payload` is the server's own, but nothing says a job has a person: only what reads as an id is one.
const JOBS: &str = "
    SELECT j.id, j.kind, j.status::text AS status, j.attempts, j.max_attempts, j.created_at, j.started_at,
           j.finished_at, j.run_at, u.id AS person_id, u.display_name AS person, r.id AS run_id,
           coalesce(r.research IN ('person', 'agent'), false) AS research,
           coalesce(r.cancel_requested, false) AS cancel_requested
    FROM jobs j
    LEFT JOIN users u ON u.id::text = j.payload->>'user_id'
    LEFT JOIN runs r ON j.kind = 'agent.run' AND r.id::text = j.payload->>'run_id'
    WHERE j.status IN ('queued', 'running') OR (j.status = 'dead' AND j.finished_at > now() - interval '1 day')
    ORDER BY j.status = 'running' DESC, j.status = 'queued' DESC, coalesce(j.started_at, j.run_at)
    LIMIT $1";

async fn list(state: &AppState) -> Result<WorkList, Error> {
    let pool = state.db.system();
    let now = OffsetDateTime::now_utc();
    let rows: Vec<Row> = sqlx::query_as(JOBS)
        .bind(LISTED)
        .fetch_all(pool)
        .await
        .map_err(db_err)?;
    let jobs: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM jobs
          WHERE status IN ('queued', 'running') OR (status = 'dead' AND finished_at > now() - interval '1 day')",
    )
    .fetch_one(pool)
    .await
    .map_err(db_err)?;
    let mut work: Vec<Work> = rows.into_iter().map(|r| r.work(now)).collect();

    let browsers: Vec<(Uuid, Uuid, String, OffsetDateTime)> = sqlx::query_as(
        "SELECT b.run_id, u.id, u.display_name, b.created_at FROM browser_sessions b JOIN users u ON u.id = b.user_id
          WHERE b.used_at > now() - make_interval(secs => $1) AND b.created_at > now() - make_interval(secs => $2)",
    )
    .bind(bragnan_agent::browser_sessions::IDLE.as_secs_f64())
    .bind(bragnan_agent::browser_sessions::MAX_LIFE.as_secs_f64())
    .fetch_all(pool)
    .await
    .map_err(db_err)?;
    let others = browsers.len() as i64;
    work.extend(browsers.into_iter().map(|(run, person_id, person, since)| Work {
        source: Source::Browser,
        id: run,
        kind: "browser".into(),
        person_id: Some(person_id),
        person: Some(person),
        state: WorkState::Running,
        stopping: false,
        since,
        expected_secs: bragnan_queue::expected_secs("browser"),
        late: false, // The controller closes it at its longest life.
        attempts: 1,
        max_attempts: 1,
        can_stop: state.sandbox.is_some(),
    }));

    let managed = match &state.manager {
        Some(m) => m.status().await.ok().and_then(|s| s.job),
        None => None,
    };
    let managed = managed.filter(|j| j.state == bragnan_manager::State::Running);
    let total = jobs + others + i64::from(managed.is_some());
    work.extend(managed.map(|j| {
        let kind = manager_kind(&j.action);
        let expected_secs = bragnan_queue::expected_secs(kind);
        Work {
            source: Source::Manager,
            id: j.id,
            kind: kind.into(),
            person_id: None,
            person: None,
            state: WorkState::Running,
            stopping: false,
            since: j.started_at,
            expected_secs,
            late: is_late(WorkState::Running, now - j.started_at, expected_secs),
            attempts: 1,
            max_attempts: 1,
            can_stop: false,
        }
    }));

    work.sort_by_key(|w| (w.state, w.since));
    Ok(WorkList {
        total,
        running: work.iter().filter(|w| w.state == WorkState::Running).count() as i64,
        late: work.iter().filter(|w| w.late).count() as i64,
        work,
    })
}

#[utoipa::path(get, operation_id = "listServerWork", path = "/api/v1/admin/work", tag = "health",
    responses((status = 200, body = WorkList), (status = 403, body = Problem)))]
pub async fn list_work(State(state): State<AppState>, _: Authed) -> ApiResult<Json<WorkList>> {
    Ok(Json(list(&state).await?))
}

#[utoipa::path(post, operation_id = "stopServerWork", path = "/api/v1/admin/work/{source}/{id}/stop", tag = "health",
    params(("source" = Source, Path), ("id" = Uuid, Path)),
    responses((status = 200, body = WorkList), (status = 403, body = Problem), (status = 404, body = Problem),
              (status = 409, body = Problem)))]
pub async fn stop_work(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path((source, id)): Path<(Source, Uuid)>,
) -> ApiResult<Json<WorkList>> {
    match source {
        Source::Manager => {
            return Err(Error::new(
                ErrorKind::Conflict,
                "The manager finishes what it started: stopping it halfway would leave the server broken.",
            )
            .into());
        }
        Source::Request => stop_request(&state, &ctx, id).await?,
        Source::Browser => close_browser(&state, id).await?,
        Source::Job => {
            if !bragnan_queue::Queue::new(state.db.clone()).stop(id).await? {
                return Err(Error::not_found().into());
            }
        }
    }
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let entry = AuditEntry {
        tenant_id: Some(ctx.tenant_id),
        actor_type: "user",
        actor_id: Some(ctx.user_id),
        target_type: Some("work"),
        target_id: Some(id.to_string()),
        metadata: json!({ "source": source }),
        ..AuditEntry::new("admin.work.stop", "success")
    };
    audit(&mut tx, entry).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(Json(list(&state).await?))
}

/// Whose request it is; the queue and the browsers are read the same way, past row-level security.
async fn owner(state: &AppState, run: Uuid) -> Result<Scope, Error> {
    let found: Option<(Uuid, Uuid)> = sqlx::query_as("SELECT tenant_id, user_id FROM runs WHERE id = $1")
        .bind(run)
        .fetch_optional(state.db.system())
        .await
        .map_err(db_err)?;
    let (tenant_id, user_id) = found.ok_or_else(Error::not_found)?;
    Ok(Scope { tenant_id, user_id })
}

/// Stops it as its owner would, and tells them who did.
async fn stop_request(
    state: &AppState,
    ctx: &bragnan_identity::session::AuthContext,
    id: Uuid,
) -> Result<(), Error> {
    let scope = owner(state, id).await?;
    bragnan_agent::runs::cancel(&state.db, scope, id).await?;
    if scope.user_id == ctx.user_id {
        return Ok(());
    }
    let locale: String = sqlx::query_scalar("SELECT locale FROM users WHERE id = $1")
        .bind(scope.user_id)
        .fetch_one(state.db.system())
        .await
        .map_err(db_err)?;
    let t = text::texts(&locale);
    let told = New {
        user_id: scope.user_id,
        kind: "run.stopped_by_admin",
        title: t.request_stopped_title.to_owned(),
        body: Some(t.request_stopped_body.to_owned()),
        subject: json!({ "kind": "run", "id": id }),
        priority: Priority::Normal,
        group_key: None,
        dedup_key: Some(format!("run.stopped_by_admin:{id}")),
    };
    notify_system(state.db.system(), told).await?;
    Ok(())
}

async fn close_browser(state: &AppState, run: Uuid) -> Result<(), Error> {
    let session: Option<String> =
        sqlx::query_scalar("DELETE FROM browser_sessions WHERE run_id = $1 RETURNING session_id")
            .bind(run)
            .fetch_optional(state.db.system())
            .await
            .map_err(db_err)?;
    let session = session.ok_or_else(Error::not_found)?;
    if let Some(open) = state.sandbox.as_ref().and_then(|s| s.session(&session)) {
        open.close().await;
    }
    Ok(())
}

/// What the machine uses now.
#[derive(Debug, Serialize, ToSchema)]
#[schema(as = ServerUse)]
pub struct UseDto {
    #[serde(flatten)]
    pub used: Use,
    /// Read by the manager, which also sees each container; else only the machine is known.
    pub by_manager: bool,
}

#[utoipa::path(get, operation_id = "getServerUse", path = "/api/v1/admin/server/use", tag = "health",
    responses((status = 200, body = UseDto), (status = 403, body = Problem)))]
pub async fn get_use(State(state): State<AppState>, _: Authed) -> ApiResult<Json<UseDto>> {
    if let Some(manager) = &state.manager
        && let Ok(used) = manager.usage().await
    {
        return Ok(Json(UseDto {
            used,
            by_manager: true,
        }));
    }
    let folder = state.cfg.storage_dir.clone();
    let used = state.usage.machine(&folder).await;
    Ok(Json(UseDto {
        used,
        by_manager: false,
    }))
}

#[utoipa::path(post, operation_id = "reportSlowRun", path = "/api/v1/runs/{id}/slow", tag = "runs",
    params(("id" = Uuid, Path)),
    responses((status = 204), (status = 404, body = Problem), (status = 409, body = Problem)))]
pub async fn report_slow(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
) -> ApiResult<axum::http::StatusCode> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let found: Option<(String, String)> = sqlx::query_as(
        "SELECT r.status::text, u.display_name FROM runs r JOIN users u ON u.id = r.user_id
          WHERE r.id = $1 AND r.user_id = app_user()",
    )
    .bind(id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(db_err)?;
    tx.commit().await.map_err(db_err)?;
    let (status, name) = found.ok_or_else(Error::not_found)?;
    if !matches!(status.as_str(), "queued" | "running") {
        return Err(Error::new(ErrorKind::Conflict, "This request is not under way.").into());
    }
    for (admin, locale) in
        bragnan_db::who_can(state.db.system(), Capability::Server, Some(ctx.tenant_id)).await?
    {
        let t = text::texts(&locale);
        let n = New {
            user_id: admin,
            kind: "instance.slow_request",
            title: text::fill(t.slow_request_title, &[("name", name.as_str())]),
            body: Some(t.slow_request_body.to_owned()),
            subject: json!({ "kind": "settings", "id": "work" }),
            priority: Priority::Normal,
            group_key: Some("instance.slow_request".into()),
            // Once for each request, however often its button is pressed.
            dedup_key: Some(format!("instance.slow_request:{id}")),
        };
        notify_system(state.db.system(), n).await?;
    }
    Ok(axum::http::StatusCode::NO_CONTENT)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn late_is_twice_the_usual_or_long_without_a_place() {
        let s = time::Duration::seconds;
        assert!(!is_late(WorkState::Running, s(100), Some(60)));
        assert!(is_late(WorkState::Running, s(121), Some(60)));
        assert!(!is_late(WorkState::Running, s(9_999), None));
        assert!(!is_late(WorkState::Waiting, s(599), Some(1)));
        assert!(is_late(WorkState::Waiting, s(601), None));
        assert!(!is_late(WorkState::Planned, s(9_999), Some(1)));
    }

    #[test]
    fn whatever_the_manager_does_has_its_line() {
        use bragnan_manager::Component;
        for action in [
            Action::Backup,
            Action::Restore {
                file: "bragnan-20270110T031500Z.tar".into(),
                with_version: false,
            },
            Action::Restart,
            Action::Reboot,
            Action::Update {
                version: "1.0.0".into(),
            },
            Action::Install {
                component: Component::Voice,
            },
            Action::Uninstall {
                component: Component::Voice,
                delete_models: false,
            },
            Action::MainDomain {
                domain: "a.example".into(),
            },
            Action::Memory {
                service: bragnan_manager::Service::Worker,
                mb: None,
            },
        ] {
            assert!(bragnan_queue::expected_secs(manager_kind(&action)).is_some());
        }
    }
}
