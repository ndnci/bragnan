//! First-run setup: status and bootstrap with the one-time token.

use axum::{Json, extract::State, http::StatusCode};
use axum_extra::extract::cookie::CookieJar;
use bragnan_core::{Error, ErrorKind};
use bragnan_identity::bootstrap::{self, BootstrapInput};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

use crate::{
    auth::{ClientMeta, limit_key, session_cookies},
    error::{ApiResult, Problem},
    routes::me::MeDto,
    state::AppState,
};

#[derive(Serialize, ToSchema)]
pub struct SetupStatus {
    /// `false` until the first administrator has been created.
    pub initialized: bool,
}

#[utoipa::path(get, path = "/api/v1/setup/status", tag = "setup", responses((status = 200, body = SetupStatus)))]
pub async fn status(State(state): State<AppState>) -> ApiResult<Json<SetupStatus>> {
    Ok(Json(SetupStatus {
        initialized: bootstrap::is_initialized(&state.db).await?,
    }))
}

#[derive(Deserialize, ToSchema)]
pub struct BootstrapRequest {
    /// One-time setup token printed by the server or issued by `bragnan admin bootstrap-token`.
    pub token: String,
    pub email: String,
    pub password: String,
    pub display_name: String,
    /// The name the user gives to their personal agent.
    pub agent_name: String,
    #[serde(default = "default_locale")]
    pub locale: String,
    #[serde(default = "default_tz")]
    pub timezone: String,
}

fn default_locale() -> String {
    "en".into()
}
fn default_tz() -> String {
    "UTC".into()
}

#[utoipa::path(post, path = "/api/v1/setup/bootstrap", tag = "setup", request_body = BootstrapRequest,
    responses((status = 201, body = MeDto), (status = 401, body = Problem), (status = 409, body = Problem),
              (status = 422, body = Problem), (status = 429, body = Problem)))]
pub async fn bootstrap(
    State(state): State<AppState>,
    ClientMeta(meta): ClientMeta,
    jar: CookieJar,
    Json(req): Json<BootstrapRequest>,
) -> ApiResult<(StatusCode, CookieJar, Json<MeDto>)> {
    if !state.auth_limiter.check(&limit_key(&meta, "bootstrap")) {
        return Err(Error::new(ErrorKind::RateLimited, "Too many attempts. Try again later.").into());
    }
    let out = bootstrap::complete(
        &state.db,
        BootstrapInput {
            token: req.token,
            email: req.email,
            password: req.password,
            display_name: req.display_name,
            agent_name: req.agent_name,
            locale: req.locale,
            timezone: req.timezone,
        },
        state.cfg.session_ttl,
        &meta,
    )
    .await?;
    let jar = session_cookies(jar, &out.session, state.cfg.secure_cookies());
    let me = bragnan_identity::profile::me(
        &state.db,
        bragnan_db::Scope {
            tenant_id: out.tenant_id,
            user_id: out.user_id,
        },
    )
    .await?;
    tracing::info!(user = %out.user_id, "instance bootstrapped");
    Ok((StatusCode::CREATED, jar, Json(me.into())))
}
