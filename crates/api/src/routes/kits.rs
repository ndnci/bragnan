//! Science kits for administrators (ADR-0100): the catalog, what is installed, how well each kit
//! would fit on this server, and installing, updating or uninstalling one.

use std::time::Duration;

use axum::{
    Json,
    extract::{Path, State},
    http::StatusCode,
};
use bragnan_agent::kits::{self, Fit, FitReason, Kit, Room};
use bragnan_core::Error;
use bragnan_core::error::ErrorKind;
use bragnan_db::{AuditEntry, audit, db_err};
use serde::Serialize;
use serde_json::json;
use utoipa::ToSchema;

use bragnan_identity::session::AuthContext;

use crate::{
    auth::Authed,
    error::{ApiResult, Problem},
    state::AppState,
};

/// The free space under which the controller stops workshops, by default.
const KEEP_FREE: u64 = 5 << 30;

/// How long the screen waits for the free space: the controller measures it in a container, which can
/// take minutes to start while an installation keeps the disk busy, and the web app's proxy gives up
/// after 30 seconds.
const DISK_WAIT: Duration = Duration::from_secs(4);

/// A kit of the catalog, and where it stands here.
#[derive(Serialize, ToSchema)]
#[schema(as = ScienceKit)]
pub struct KitView {
    #[serde(flatten)]
    pub kit: Kit,
    /// Absent when it is not installed.
    pub state: Option<KitState>,
    /// The version workshops have now.
    pub installed_version: Option<String>,
    /// Why the last installation failed.
    pub error: Option<String>,
    /// What its installation has written so far, or wrote before it failed: its last lines.
    pub said: Option<String>,
    /// What it takes on the disk, once installed.
    pub bytes: Option<i64>,
    /// The catalog has a newer version than the one installed.
    pub update: bool,
    /// How well it fits on this server, and why.
    pub fit: Fit,
    pub reasons: Vec<FitReason>,
}

/// Where a kit stands on this instance.
#[derive(Serialize, ToSchema, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum KitState {
    /// Asked for: the worker installs kits one at a time.
    Waiting,
    Installing,
    /// Workshops have it.
    Ready,
    /// The last installation failed; an older version, if any, is kept.
    Failed,
    /// Being uninstalled.
    Removing,
}

impl KitState {
    fn parse(s: &str) -> Option<Self> {
        Some(match s {
            "waiting" => Self::Waiting,
            "installing" => Self::Installing,
            "ready" => Self::Ready,
            "failed" => Self::Failed,
            "removing" => Self::Removing,
            _ => return None,
        })
    }
}

/// The workshop that kits need.
#[derive(Serialize, ToSchema)]
#[schema(as = KitsWorkshop)]
pub struct WorkshopView {
    /// The code sandbox is set up.
    pub configured: bool,
    /// The workshop feature is on (Administration → Code sandbox).
    pub on: bool,
    /// Its image is on this server: kits can be installed.
    pub ready: bool,
    /// The memory of one workshop, in megabytes.
    pub memory_mb: Option<i64>,
}

#[derive(Serialize, ToSchema)]
#[schema(as = ScienceKits)]
pub struct KitsView {
    pub workshop: WorkshopView,
    /// Free space on the disk that holds the kits, when the controller said.
    pub free_bytes: Option<u64>,
    /// The processor of this server.
    pub processor: String,
    pub kits: Vec<KitView>,
}

async fn view(state: &AppState, ctx: &AuthContext) -> Result<KitsView, Error> {
    let on = super::sandbox::features_on(state, ctx.scope()).await?.workshop;
    let health = match &state.sandbox {
        Some(c) => c.health().await.ok(),
        None => None,
    };
    let ready = health.as_ref().is_some_and(|h| {
        h.workshop
            && h.workshop_image
                .as_ref()
                .is_some_and(|i| i.state == bragnan_sandbox::images::ImageState::Ready)
    });
    let memory_mb = health
        .as_ref()
        .and_then(|h| h.capacity.as_ref())
        .map(|c| c.workshop_memory_mb)
        .filter(|m| *m > 0);
    let free_bytes = match (&state.sandbox, ready) {
        (Some(c), true) => tokio::time::timeout(DISK_WAIT, c.kits_space())
            .await
            .ok()
            .and_then(Result::ok)
            .map(|s| s.free_bytes),
        _ => None,
    };
    let rows = kits::rows(&state.db).await?;
    // Asked only when there is something to follow. A controller of an older version has no such words.
    let tells = rows
        .iter()
        .any(|r| matches!(r.state.as_str(), "installing" | "failed"));
    let said = match (&state.sandbox, tells) {
        (Some(c), true) => tokio::time::timeout(DISK_WAIT, c.kits_said())
            .await
            .ok()
            .and_then(Result::ok)
            .filter(|s| !s.lines.is_empty()),
        _ => None,
    };
    let room = Room {
        free_bytes,
        workshop_memory_mb: memory_mb.and_then(|m| u64::try_from(m).ok()),
        keep_free_bytes: KEEP_FREE,
    };
    let kits = kits::catalog()
        .iter()
        .map(|kit| {
            let row = rows.iter().find(|r| r.kit == kit.id);
            let installed_version = row
                .and_then(|r| r.folder.as_deref())
                .and_then(|f| f.split_once('-'))
                .map(|(_, v)| v.to_owned());
            let (fit, reasons) = kits::fit(kit, room, installed_version.is_some());
            KitView {
                kit: kit.clone(),
                state: row.and_then(|r| KitState::parse(&r.state)),
                update: installed_version.as_ref().is_some_and(|v| *v != kit.version)
                    && row.is_some_and(|r| r.state == "ready"),
                installed_version,
                error: row.and_then(|r| r.error.clone()),
                said: said
                    .as_ref()
                    .filter(|s| {
                        s.folder == kit.folder()
                            && row.is_some_and(|r| matches!(r.state.as_str(), "installing" | "failed"))
                    })
                    .map(|s| s.lines.join("\n")),
                bytes: row.and_then(|r| r.bytes),
                fit,
                reasons,
            }
        })
        .collect();
    Ok(KitsView {
        workshop: WorkshopView {
            configured: state.sandbox.is_some(),
            on,
            ready,
            memory_mb,
        },
        free_bytes,
        processor: std::env::consts::ARCH.to_owned(),
        kits,
    })
}

fn record<'a>(action: &'a str, ctx: &AuthContext, kit: &str) -> AuditEntry<'a> {
    AuditEntry {
        tenant_id: Some(ctx.scope().tenant_id),
        actor_type: "user",
        actor_id: Some(ctx.scope().user_id),
        target_type: Some("kit"),
        target_id: Some(kit.to_owned()),
        metadata: json!({}),
        ..AuditEntry::new(action, "success")
    }
}

#[utoipa::path(get, operation_id = "getScienceKits", path = "/api/v1/admin/kits", tag = "agent",
    responses((status = 200, body = KitsView), (status = 403, body = Problem)))]
pub async fn get_kits(State(state): State<AppState>, Authed(ctx): Authed) -> ApiResult<Json<KitsView>> {
    Ok(Json(view(&state, &ctx).await?))
}

/// Installs a kit, or updates it to the catalog's version: the worker does it, one kit at a time.
#[utoipa::path(post, operation_id = "installScienceKit", path = "/api/v1/admin/kits/{id}", tag = "agent",
    params(("id" = String, Path)),
    responses((status = 200, body = KitsView), (status = 404, body = Problem), (status = 409, body = Problem),
        (status = 422, body = Problem), (status = 403, body = Problem)))]
pub async fn install(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<String>,
) -> ApiResult<Json<KitsView>> {
    if state.sandbox.is_none() || !super::sandbox::features_on(&state, ctx.scope()).await?.workshop {
        return Err(Error::new(
            ErrorKind::Conflict,
            "Kits go in the workshop: turn it on first, in Administration, Code sandbox.",
        )
        .into());
    }
    kits::want(&state.db, &id, ctx.scope().user_id).await?;
    let mut tx = state.db.scoped(ctx.scope()).await?;
    audit(&mut tx, record("admin.kits.install", &ctx, &id)).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(Json(view(&state, &ctx).await?))
}

/// Uninstalls a kit: workshops opened from now on no longer have it, and its folder is deleted.
#[utoipa::path(delete, operation_id = "removeScienceKit", path = "/api/v1/admin/kits/{id}", tag = "agent",
    params(("id" = String, Path)),
    responses((status = 204), (status = 404, body = Problem), (status = 403, body = Problem)))]
pub async fn remove(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<String>,
) -> ApiResult<StatusCode> {
    if !kits::remove(&state.db, &id, ctx.scope().user_id).await? {
        return Err(Error::not_found().into());
    }
    let mut tx = state.db.scoped(ctx.scope()).await?;
    audit(&mut tx, record("admin.kits.remove", &ctx, &id)).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(StatusCode::NO_CONTENT)
}
