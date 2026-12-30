//! The server, for instance administrators (ADR-0063): its optional parts, its backups and its
//! updates, done by the manager when the installer set one up. The assistant has no tool that
//! reaches any of this.

use axum::{Json, extract::State};
use bragnan_core::Error;
use bragnan_core::error::ErrorKind;
use bragnan_db::{AuditEntry, audit, db_err, sqlx};
use bragnan_manager::backups::Block;
use bragnan_manager::{Action, Job, Keep, Status};
use serde::{Deserialize, Serialize};
use serde_json::json;
use time::OffsetDateTime;
use utoipa::ToSchema;

use crate::{
    auth::Authed,
    error::{ApiResult, Problem},
    state::AppState,
};

/// How long after signing in an administrator acts without typing their password again.
const RECENT_SIGN_IN: time::Duration = time::Duration::minutes(10);

fn rfc3339(t: OffsetDateTime) -> Option<String> {
    t.format(&time::format_description::well_known::Rfc3339).ok()
}

/// The last backups, as the backup scripts recorded them.
#[derive(Serialize, ToSchema)]
#[schema(as = BackupsInfo)]
pub struct Backups {
    #[schema(value_type = Option<String>, format = DateTime)]
    pub last_at: Option<String>,
    /// Size of the last good backup, in bytes.
    pub last_bytes: Option<i64>,
    pub last_encrypted: Option<bool>,
    /// The last attempt failed, after the last good one.
    #[schema(value_type = Option<String>, format = DateTime)]
    pub failed_at: Option<String>,
    /// Back up every night (needs the manager).
    pub nightly: bool,
    /// The host makes the backups with its own tools.
    pub by_host: bool,
}

/// The antivirus that checks uploaded files.
#[derive(Serialize, ToSchema)]
#[schema(as = AntivirusInfo)]
pub struct Antivirus {
    /// `host:port` of the ClamAV daemon in use, if any.
    pub address: Option<String>,
    /// The address was chosen here (else it is the environment's, or none).
    pub chosen: bool,
}

#[derive(Serialize, ToSchema)]
#[schema(as = ServerInfo)]
pub struct ServerDto {
    /// The installer set up the manager, so the buttons below can work.
    pub manager: bool,
    /// What the manager sees; `None` when it is not set up or does not answer.
    pub status: Option<Status>,
    /// Actions need the password typed again (the sign-in is not recent). Accounts without a
    /// password sign in again instead.
    pub needs_password: bool,
    pub has_password: bool,
    pub backups: Backups,
    pub antivirus: Antivirus,
}

async fn backups(state: &AppState) -> Result<Backups, Error> {
    let pool = state.db.system();
    let last: Option<(OffsetDateTime, i64, bool)> =
        sqlx::query_as("SELECT at, bytes, encrypted FROM backup_runs WHERE ok ORDER BY at DESC LIMIT 1")
            .fetch_optional(pool)
            .await
            .map_err(db_err)?;
    let failed: Option<OffsetDateTime> = sqlx::query_scalar(
        "SELECT at FROM backup_runs WHERE NOT ok AND at > coalesce((SELECT max(at) FROM backup_runs WHERE ok), '-infinity')
          ORDER BY at DESC LIMIT 1",
    )
    .fetch_optional(pool)
    .await
    .map_err(db_err)?;
    let (nightly, by_host): (bool, bool) =
        sqlx::query_as("SELECT backups_nightly, backups_by_host FROM instance_settings")
            .fetch_one(pool)
            .await
            .map_err(db_err)?;
    Ok(Backups {
        last_at: last.and_then(|l| rfc3339(l.0)),
        last_bytes: last.map(|l| l.1),
        last_encrypted: last.map(|l| l.2),
        failed_at: failed.and_then(rfc3339),
        nightly,
        by_host: by_host || state.cfg.backups_by_host,
    })
}

/// Whether the session's sign-in is recent, and whether the person has a password at all.
pub(crate) async fn sign_in(
    state: &AppState,
    ctx: &bragnan_identity::session::AuthContext,
) -> Result<(bool, bool), Error> {
    // An API token has no session: nobody just signed in.
    let (created, has_password): (Option<OffsetDateTime>, bool) = sqlx::query_as(
        "SELECT s.created_at, u.password_hash IS NOT NULL
           FROM users u LEFT JOIN sessions s ON s.id = $1 AND s.user_id = u.id
          WHERE u.id = $2",
    )
    .bind(ctx.session_id)
    .bind(ctx.user_id)
    .fetch_one(state.db.system())
    .await
    .map_err(db_err)?;
    let recent = created.is_some_and(|at| OffsetDateTime::now_utc() - at < RECENT_SIGN_IN);
    Ok((recent, has_password))
}

/// Before something that changes what Bragnan runs or trusts: a recent sign-in, or the password.
pub(crate) async fn confirm(
    state: &AppState,
    ctx: &bragnan_identity::session::AuthContext,
    password: Option<String>,
) -> Result<(), Error> {
    let (recent, _) = sign_in(state, ctx).await?;
    if recent {
        return Ok(());
    }
    with_password(state, ctx, password).await
}

/// The password, however recent the sign-in. An account without one has to have just signed in.
async fn with_password(
    state: &AppState,
    ctx: &bragnan_identity::session::AuthContext,
    password: Option<String>,
) -> Result<(), Error> {
    let (recent, has_password) = sign_in(state, ctx).await?;
    if recent && !has_password {
        return Ok(());
    }
    if !state.auth_limiter.check(&format!("reauth|{}", ctx.user_id)) {
        return Err(Error::new(
            ErrorKind::RateLimited,
            "Too many attempts. Try again later.",
        ));
    }
    let password = password
        .filter(|p| !p.is_empty())
        .ok_or_else(|| Error::field("password", "required"))?;
    if !bragnan_identity::password::verify_user(&state.db, ctx.user_id, password).await? {
        return Err(Error::field("password", "incorrect"));
    }
    Ok(())
}

async fn view(state: &AppState, ctx: &bragnan_identity::session::AuthContext) -> Result<ServerDto, Error> {
    let status = match &state.manager {
        Some(m) => m.status().await.ok(),
        None => None,
    };
    let (recent, has_password) = sign_in(state, ctx).await?;
    let chosen: Option<String> = sqlx::query_scalar("SELECT clamav_addr FROM instance_settings")
        .fetch_one(state.db.system())
        .await
        .map_err(db_err)?;
    let address =
        bragnan_files::scan::address(state.db.system(), state.cfg.files.clamav_addr.as_deref()).await?;
    Ok(ServerDto {
        manager: state.manager.is_some(),
        status,
        needs_password: !recent,
        has_password,
        backups: backups(state).await?,
        antivirus: Antivirus {
            address,
            chosen: chosen.is_some(),
        },
    })
}

#[utoipa::path(get, operation_id = "getServer", path = "/api/v1/admin/server", tag = "health",
    responses((status = 200, body = ServerDto), (status = 403, body = Problem)))]
pub async fn get_server(State(state): State<AppState>, Authed(ctx): Authed) -> ApiResult<Json<ServerDto>> {
    Ok(Json(view(&state, &ctx).await?))
}

#[derive(Deserialize, ToSchema)]
#[schema(as = ServerJobRequest)]
pub struct JobRequest {
    pub action: Action,
    /// The administrator's password, when their sign-in is not recent (`needs_password`).
    pub password: Option<String>,
}

#[utoipa::path(post, operation_id = "startServerJob", path = "/api/v1/admin/server/jobs", tag = "health",
    request_body = JobRequest,
    responses((status = 202, body = Job), (status = 403, body = Problem), (status = 409, body = Problem),
              (status = 422, body = Problem), (status = 429, body = Problem), (status = 503, body = Problem)))]
pub async fn start_job(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Json(req): Json<JobRequest>,
) -> ApiResult<(axum::http::StatusCode, Json<Job>)> {
    let job = start(&state, &ctx, req).await?;
    Ok((axum::http::StatusCode::ACCEPTED, Json(job)))
}

/// Has the manager do it, once the person confirmed who they are.
pub(super) async fn start(
    state: &AppState,
    ctx: &bragnan_identity::session::AuthContext,
    req: JobRequest,
) -> Result<Job, Error> {
    let manager = state.manager.as_ref().ok_or_else(|| {
        Error::new(
            ErrorKind::Conflict,
            "This install has no manager: run install.sh on the server instead.",
        )
    })?;
    // A main domain is chosen among verified domains, in Administration → Domains (ADR-0075).
    if matches!(req.action, Action::MainDomain { .. }) {
        return Err(Error::field("action", "use_domains"));
    }
    // A backup changes nothing that runs; everything else needs a recent sign-in or the password.
    match req.action {
        Action::Backup => {}
        // The machine may do more than run Bragnan: signing in ten minutes ago is not enough.
        // A restore replaces what everyone has.
        Action::Reboot | Action::Restore { .. } => with_password(state, ctx, req.password).await?,
        _ => confirm(state, ctx, req.password).await?,
    }
    if let Action::Memory {
        service,
        mb: Some(mb),
    } = req.action
    {
        if !service.accepts(mb) {
            return Err(Error::field("mb", "out_of_range"));
        }
        // The installer checks it too: here it is said before anything starts.
        let machine = manager.status().await.map_or(u64::MAX, |s| s.memory_bytes);
        if u64::from(mb) << 20 > machine {
            return Err(Error::field("mb", "memory_low"));
        }
    }
    if let Action::Update { version } = &req.action {
        let offered = super::updates::offered(state).await?;
        if !offered
            .iter()
            .any(|r| r.version == *version && r.bundle.is_some())
        {
            return Err(Error::field("version", "not_offered"));
        }
    }
    if let Action::Restore { file, with_version } = &req.action {
        let listed = manager.status().await?.backups;
        let backup = listed.iter().find(|b| b.file == *file);
        let refused = match backup.map(|b| b.blocked) {
            Some(None) => None,
            None => Some("backup_gone"),
            Some(Some(Block::Encrypted)) => Some("backup_encrypted"),
            Some(Some(Block::NoChecksum)) => Some("backup_no_checksum"),
            Some(Some(Block::NoRoom)) => Some("backup_no_room"),
        };
        if let Some(code) = refused {
            return Err(Error::conflict(
                "file",
                code,
                "This backup cannot be restored from here.",
            ));
        }
        if *with_version && backup.is_none_or(|b| b.version.is_none()) {
            return Err(Error::field("with_version", "not_offered"));
        }
    }
    let job = manager.start(&req.action, Keep::from_config(&state.cfg)).await?;
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let entry = AuditEntry {
        tenant_id: Some(ctx.tenant_id),
        actor_type: "user",
        actor_id: Some(ctx.user_id),
        target_type: Some("instance"),
        target_id: Some(job.id.to_string()),
        metadata: json!({ "action": req.action }),
        ..AuditEntry::new("admin.server.job", "success")
    };
    audit(&mut tx, entry).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(job)
}

#[utoipa::path(get, operation_id = "getServerJobLog", path = "/api/v1/admin/server/jobs/log", tag = "health",
    responses((status = 200, body = String, content_type = "text/plain"), (status = 403, body = Problem),
              (status = 503, body = Problem)))]
pub async fn job_log(State(state): State<AppState>, _: Authed) -> ApiResult<String> {
    let manager = state
        .manager
        .as_ref()
        .ok_or_else(|| Error::new(ErrorKind::Conflict, "This install has no manager."))?;
    Ok(manager.log().await?)
}

#[derive(Deserialize, ToSchema)]
#[schema(as = BackupSettings)]
pub struct BackupSettings {
    pub nightly: bool,
    pub by_host: bool,
}

#[utoipa::path(put, operation_id = "setBackupSettings", path = "/api/v1/admin/server/backups", tag = "health",
    request_body = BackupSettings,
    responses((status = 200, body = ServerDto), (status = 403, body = Problem), (status = 422, body = Problem)))]
pub async fn set_backups(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Json(req): Json<BackupSettings>,
) -> ApiResult<Json<ServerDto>> {
    if req.nightly && state.manager.is_none() {
        return Err(Error::field("nightly", "no_manager").into());
    }
    let mut tx = state.db.scoped(ctx.scope()).await?;
    sqlx::query("SELECT set_backup_settings($1, $2)")
        .bind(req.nightly)
        .bind(req.by_host)
        .execute(&mut *tx)
        .await
        .map_err(db_err)?;
    let entry = AuditEntry {
        tenant_id: Some(ctx.tenant_id),
        actor_type: "user",
        actor_id: Some(ctx.user_id),
        target_type: Some("instance"),
        metadata: json!({ "nightly": req.nightly, "by_host": req.by_host }),
        ..AuditEntry::new("admin.server.backups", "success")
    };
    audit(&mut tx, entry).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(Json(view(&state, &ctx).await?))
}

#[derive(Deserialize, ToSchema)]
#[schema(as = AntivirusChoice)]
pub struct AntivirusChoice {
    /// `host:port` of an existing ClamAV daemon; `null` to scan nothing.
    pub address: Option<String>,
}

#[utoipa::path(put, operation_id = "setAntivirus", path = "/api/v1/admin/server/antivirus", tag = "health",
    request_body = AntivirusChoice,
    responses((status = 200, body = ServerDto), (status = 403, body = Problem), (status = 422, body = Problem)))]
pub async fn set_antivirus(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Json(req): Json<AntivirusChoice>,
) -> ApiResult<Json<ServerDto>> {
    let address = match req.address.as_deref().map(str::trim).filter(|a| !a.is_empty()) {
        Some(a) => {
            // Only kept if a ClamAV daemon answers there.
            bragnan_files::scan::probe(a).await?;
            a.to_owned()
        }
        None => bragnan_files::scan::OFF.to_owned(),
    };
    let mut tx = state.db.scoped(ctx.scope()).await?;
    sqlx::query("SELECT set_clamav_addr($1)")
        .bind(&address)
        .execute(&mut *tx)
        .await
        .map_err(db_err)?;
    let entry = AuditEntry {
        tenant_id: Some(ctx.tenant_id),
        actor_type: "user",
        actor_id: Some(ctx.user_id),
        target_type: Some("instance"),
        metadata: json!({ "address": address }),
        ..AuditEntry::new("admin.server.antivirus", "success")
    };
    audit(&mut tx, entry).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(Json(view(&state, &ctx).await?))
}
