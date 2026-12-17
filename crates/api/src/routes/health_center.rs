//! Health center (H-001) and the redacted diagnostics export.

use axum::{Json, extract::State, http::header, response::IntoResponse};
use bragnan_core::Error;
use serde::Serialize;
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
    let checks = health_center::run(&state, ctx.scope(), ctx.is_instance_admin).await;
    Json(ReportDto {
        version: env!("CARGO_PKG_VERSION"),
        checked_at: now(),
        instance: ctx.is_instance_admin,
        checks,
    })
}

/// What an administrator can attach to a bug report: versions, checks and which settings are set.
/// Secrets, addresses, names and personal data are left out; a setting only says whether it is set.
#[utoipa::path(get, operation_id = "diagnostics", path = "/api/v1/admin/diagnostics", tag = "health",
    responses((status = 200, description = "Redacted diagnostics (JSON download)", body = Object),
              (status = 403, body = Problem)))]
pub async fn diagnostics(State(state): State<AppState>, Authed(ctx): Authed) -> ApiResult<impl IntoResponse> {
    if !ctx.is_instance_admin {
        return Err(Error::forbidden().into());
    }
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
    let checks = health_center::run(&state, ctx.scope(), true).await;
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
