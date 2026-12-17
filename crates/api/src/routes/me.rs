//! The caller's profile, agent and workspaces.

use axum::{Json, extract::State, http::StatusCode};
use bragnan_agent::policy;
use bragnan_core::{Error, ErrorKind};
use bragnan_identity::profile::{self, Me, ProfileUpdate};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;
use uuid::Uuid;

use crate::{
    auth::{Authed, ClientMeta},
    error::{ApiResult, Problem},
    state::AppState,
};

#[derive(Serialize, ToSchema)]
pub struct MeDto {
    pub user: UserDto,
    pub agent: Option<AgentDto>,
    pub workspaces: Vec<WorkspaceDto>,
    /// An administrator paused every agent on this instance.
    pub instance_halted: bool,
}

#[derive(Serialize, ToSchema)]
pub struct UserDto {
    pub id: Uuid,
    pub email: String,
    pub display_name: String,
    pub locale: String,
    pub theme: String,
    pub timezone: String,
    pub is_instance_admin: bool,
    pub mfa_enabled: bool,
    /// `false` for an account made by the sign-in provider that has not chosen a password yet:
    /// the changes that ask for the password need one first (`PUT /me/password`).
    pub has_password: bool,
    pub onboarding_done: bool,
}

#[derive(Serialize, ToSchema)]
pub struct AgentDto {
    pub id: Uuid,
    /// The user's kill switch is on (My Bragnan → Permissions).
    pub halted: bool,
}

#[derive(Serialize, ToSchema)]
pub struct WorkspaceDto {
    pub id: Uuid,
    /// `personal`, `family` or `team`.
    pub kind: String,
    pub name: String,
    /// `owner`, `admin`, `member` or `viewer`.
    pub role: String,
}

impl From<Me> for MeDto {
    fn from(m: Me) -> Self {
        MeDto {
            user: UserDto {
                id: m.user.id,
                email: m.user.email,
                display_name: m.user.display_name,
                locale: m.user.locale,
                theme: m.user.theme,
                timezone: m.user.timezone,
                is_instance_admin: m.user.is_instance_admin,
                mfa_enabled: m.user.mfa_enabled,
                has_password: m.user.has_password,
                onboarding_done: m.user.onboarding_done,
            },
            agent: m.agent.map(|a| AgentDto {
                id: a.id,
                halted: false,
            }),
            workspaces: m
                .workspaces
                .into_iter()
                .map(|w| WorkspaceDto {
                    id: w.id,
                    kind: w.kind,
                    name: w.name,
                    role: w.role,
                })
                .collect(),
            instance_halted: false,
        }
    }
}

/// Adds the kill-switch state, which lives with the agent runtime rather than the profile.
async fn with_halt_state(
    state: &AppState,
    scope: bragnan_db::Scope,
    mut dto: MeDto,
) -> Result<MeDto, bragnan_core::Error> {
    let mut tx = state.db.scoped(scope).await?;
    dto.instance_halted = policy::instance_halted(&mut tx).await?;
    if let Some(agent) = dto.agent.as_mut() {
        agent.halted = policy::agent_halted(&mut tx, scope).await?;
    }
    tx.commit().await.map_err(bragnan_db::db_err)?;
    Ok(dto)
}

#[utoipa::path(get, path = "/api/v1/me", tag = "profile",
    responses((status = 200, body = MeDto), (status = 401, body = Problem)))]
pub async fn get_me(State(state): State<AppState>, Authed(ctx): Authed) -> ApiResult<Json<MeDto>> {
    let me = profile::me(&state.db, ctx.scope()).await?;
    Ok(Json(with_halt_state(&state, ctx.scope(), me.into()).await?))
}

#[derive(Deserialize, ToSchema, Default)]
pub struct UpdateMeRequest {
    pub display_name: Option<String>,
    pub locale: Option<String>,
    pub theme: Option<String>,
    pub timezone: Option<String>,
    pub onboarding_done: Option<bool>,
}

#[utoipa::path(patch, path = "/api/v1/me", tag = "profile", request_body = UpdateMeRequest,
    responses((status = 200, body = MeDto), (status = 422, body = Problem)))]
pub async fn update_me(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Json(req): Json<UpdateMeRequest>,
) -> ApiResult<Json<MeDto>> {
    let me = profile::update(
        &state.db,
        ctx.scope(),
        ProfileUpdate {
            display_name: req.display_name,
            locale: req.locale,
            theme: req.theme,
            timezone: req.timezone,
            onboarding_done: req.onboarding_done,
        },
    )
    .await?;
    Ok(Json(with_halt_state(&state, ctx.scope(), me.into()).await?))
}

#[derive(Deserialize, ToSchema)]
pub struct SetPasswordRequest {
    /// The password in use. Left out by an account that has none yet (made by the sign-in
    /// provider), which may choose its first one in the ten minutes after signing in.
    pub current_password: Option<String>,
    pub new_password: String,
}

/// Changes the caller's password, or chooses the first one. Their other sessions are signed out.
#[utoipa::path(put, operation_id = "setPassword", path = "/api/v1/me/password", tag = "auth",
    request_body = SetPasswordRequest,
    responses((status = 204), (status = 403, body = Problem), (status = 422, body = Problem),
              (status = 429, body = Problem)))]
pub async fn set_password(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    ClientMeta(meta): ClientMeta,
    Json(req): Json<SetPasswordRequest>,
) -> ApiResult<StatusCode> {
    if !state.auth_limiter.check(&format!("reauth|{}", ctx.user_id)) {
        return Err(Error::new(ErrorKind::RateLimited, "Too many attempts. Try again later.").into());
    }
    bragnan_identity::password::set(
        &state.db,
        &ctx,
        req.current_password.filter(|p| !p.is_empty()),
        req.new_password,
        &meta,
    )
    .await?;
    Ok(StatusCode::NO_CONTENT)
}
