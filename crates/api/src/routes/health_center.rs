//! Health center (H-001) and the redacted diagnostics export.

use axum::{
    Json,
    extract::{Path, State},
    http::header,
    response::IntoResponse,
};
use bragnan_agent::security_check;
use bragnan_core::Error;
use bragnan_core::access::Capability;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use utoipa::ToSchema;

use crate::{
    auth::Authed,
    error::{ApiResult, Problem},
    health_center::{self, Check},
    state::AppState,
};

#[derive(Serialize, ToSchema)]
#[schema(as = HealthReport)]
pub struct ReportDto {
    pub version: &'static str,
    #[schema(value_type = String, format = DateTime)]
    pub checked_at: String,
    /// Whether instance checks are included (administrators only).
    pub instance: bool,
    pub checks: Vec<Check>,
}

fn now() -> String {
    time::OffsetDateTime::now_utc()
        .format(&time::format_description::well_known::Rfc3339)
        .unwrap_or_default()
}

#[utoipa::path(get, operation_id = "healthReport", path = "/api/v1/health", tag = "health",
    responses((status = 200, body = ReportDto)))]
pub async fn report(State(state): State<AppState>, Authed(ctx): Authed) -> Json<ReportDto> {
    let checks = health_center::run(&state, ctx.scope(), ctx.can(Capability::Server)).await;
    Json(ReportDto {
        version: env!("CARGO_PKG_VERSION"),
        checked_at: now(),
        instance: ctx.can(Capability::Server),
        checks,
    })
}

/// What an administrator can attach to a bug report: versions, checks and which settings are set.
/// Secrets, addresses, names and personal data are left out; a setting only says whether it is set.
#[utoipa::path(get, operation_id = "diagnostics", path = "/api/v1/admin/diagnostics", tag = "health",
    responses((status = 200, description = "Redacted diagnostics (JSON download)", body = Object),
              (status = 403, body = Problem)))]
pub async fn diagnostics(State(state): State<AppState>, Authed(ctx): Authed) -> ApiResult<impl IntoResponse> {
    let cfg = &state.cfg;
    let set = |v: bool| if v { "set" } else { "unset" };
    let (applied, pending) = state.db.migration_status().await.unwrap_or_default();
    let workers: Vec<(String, String, i64)> = bragnan_db::sqlx::query_as(
        "SELECT array_to_string(queues, ','), version,
                extract(epoch FROM now() - last_seen_at)::bigint
         FROM worker_heartbeats ORDER BY last_seen_at DESC LIMIT 20",
    )
    .fetch_all(state.db.system())
    .await
    .unwrap_or_default();
    let mut checks = health_center::run(&state, ctx.scope(), true).await;
    // A service's own words may name an address or a person: they stay on the screen.
    for item in checks
        .iter_mut()
        .filter(|c| c.id == "given_up")
        .filter_map(|c| c.facts["items"].as_array_mut())
        .flatten()
    {
        item["error"] = Value::Null;
    }
    let smtp = state.outgoing.is_set(state.db.system()).await.unwrap_or_default();
    let doc: Value = json!({
        "generated_at": now(),
        "version": env!("CARGO_PKG_VERSION"),
        "mode": format!("{:?}", cfg.mode).to_lowercase(),
        "os": std::env::consts::OS,
        "arch": std::env::consts::ARCH,
        "public_url_https": cfg.public_url.starts_with("https://"),
        "settings": {
            "trust_proxy_headers": cfg.trust_proxy_headers,
            "api_rate_limit": cfg.api_rate_limit,
            "metrics": cfg.metrics_enabled,
            "smtp": set(smtp),
            "oidc": set(cfg.oidc.is_some()),
            "saml": set(cfg.saml.is_some()),
            "ldap": set(cfg.ldap.is_some()),
            "clamav": set(cfg.files.clamav_addr.is_some()),
            "max_upload_bytes": cfg.files.max_upload_bytes,
            "trash_days": cfg.files.trash_days,
            "session_ttl_hours": cfg.session_ttl.whole_hours(),
            "device_ttl_days": cfg.device_ttl.whole_days(),
        },
        "migrations": { "applied": applied.len(), "latest": applied.last(), "pending": pending.len() },
        "workers": workers.iter().map(|(q, v, age)| json!({ "queues": q, "version": v, "seen_seconds_ago": age })).collect::<Vec<_>>(),
        "checks": checks,
    });
    let name = format!(
        "attachment; filename=\"bragnan-diagnostics-{}.json\"",
        time::OffsetDateTime::now_utc().date()
    );
    Ok((
        [
            (header::CONTENT_TYPE, "application/json".to_owned()),
            (header::CONTENT_DISPOSITION, name),
        ],
        serde_json::to_string_pretty(&doc).unwrap_or_default(),
    ))
}

#[derive(Serialize, ToSchema)]
pub struct HealthRecheckDto {
    /// Whether programs start in the code sandbox now; absent without a sandbox, or when its
    /// controller does not answer.
    pub sandbox_starts: Option<bool>,
}

/// Tries again, now, what Bragnan stopped trying by itself (ADR-0127): the code sandbox, for one
/// program, and everything the check `given_up` lists, at its next turn (administrators).
#[utoipa::path(post, operation_id = "recheckHealth", path = "/api/v1/admin/health/recheck", tag = "health",
    responses((status = 200, body = HealthRecheckDto), (status = 403, body = Problem)))]
pub async fn recheck(
    State(state): State<AppState>,
    Authed(ctx): Authed,
) -> ApiResult<Json<HealthRecheckDto>> {
    bragnan_db::tries::forget_all(state.db.system()).await?;
    let sandbox_starts = match &state.sandbox {
        Some(client) => client.recheck().await.ok().map(|r| r.starts),
        None => None,
    };
    let mut tx = state.db.scoped(ctx.scope()).await?;
    bragnan_db::audit(
        &mut tx,
        bragnan_db::AuditEntry {
            tenant_id: Some(ctx.tenant_id),
            actor_type: "user",
            actor_id: Some(ctx.user_id),
            ..bragnan_db::AuditEntry::new("health.recheck", "success")
        },
    )
    .await?;
    tx.commit().await.map_err(Error::internal)?;
    Ok(Json(HealthRecheckDto { sandbox_starts }))
}

#[derive(Serialize, ToSchema)]
pub struct VaultRotationDto {
    /// A new re-encryption was queued; false when one was already queued or running.
    pub queued: bool,
}

/// Re-encrypts, in the background, the secrets that still use an older master key (administrators).
/// The health center shows it running; asking again meanwhile changes nothing.
#[utoipa::path(post, operation_id = "rotateVaultKeys", path = "/api/v1/admin/vault/rotate", tag = "health",
    responses((status = 202, body = VaultRotationDto), (status = 403, body = Problem)))]
pub async fn rotate_vault_keys(
    State(state): State<AppState>,
    Authed(ctx): Authed,
) -> ApiResult<(axum::http::StatusCode, Json<VaultRotationDto>)> {
    let queued = bragnan_vault::rewrap::start(&state.db, &state.envelope).await?;
    if queued.created {
        let mut tx = state.db.scoped(ctx.scope()).await?;
        bragnan_db::audit(
            &mut tx,
            bragnan_db::AuditEntry {
                tenant_id: Some(ctx.tenant_id),
                actor_type: "user",
                actor_id: Some(ctx.user_id),
                target_type: Some("vault_keys"),
                target_id: Some(state.envelope.keyring().current_version().to_string()),
                ..bragnan_db::AuditEntry::new("vault.rotate", "success")
            },
        )
        .await?;
        tx.commit().await.map_err(Error::internal)?;
    }
    Ok((
        axum::http::StatusCode::ACCEPTED,
        Json(VaultRotationDto {
            queued: queued.created,
        }),
    ))
}

/// What a check that needs care becomes.
#[derive(Deserialize, ToSchema)]
pub struct AcceptCheckRequest {
    /// Left as it is, on purpose; false takes it back.
    pub accepted: bool,
}

/// Leaves a security check of the instance as it is, or takes that back (ADR-0198; administrators). It is shown again
/// when what it finds changes. `409` when there is nothing to accept.
#[utoipa::path(put, operation_id = "acceptHealthCheck", path = "/api/v1/admin/health/checks/{id}", tag = "health",
    params(("id" = String, Path, description = "The check, one that has `can_accept`")),
    request_body = AcceptCheckRequest,
    responses((status = 204), (status = 403, body = Problem), (status = 404, body = Problem), (status = 409, body = Problem)))]
pub async fn accept(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<String>,
    Json(req): Json<AcceptCheckRequest>,
) -> ApiResult<axum::http::StatusCode> {
    security_check::accept(&state.db, &state.cfg, ctx.scope(), &id, req.accepted).await?;
    Ok(axum::http::StatusCode::NO_CONTENT)
}

/// How many were closed.
#[derive(Serialize, ToSchema)]
pub struct ClosedAccessDto {
    pub tokens: u64,
    pub devices: u64,
}

/// Closes the caller's own API tokens and devices that nothing used for 90 days: what the check `own_access` counts.
#[utoipa::path(post, operation_id = "closeIdleAccess", path = "/api/v1/health/own-access/close", tag = "health",
    responses((status = 200, body = ClosedAccessDto)))]
pub async fn close_idle_access(
    State(state): State<AppState>,
    Authed(ctx): Authed,
) -> ApiResult<Json<ClosedAccessDto>> {
    let (tokens, devices) = security_check::close_idle_access(&state.db, ctx.scope()).await?;
    Ok(Json(ClosedAccessDto { tokens, devices }))
}
