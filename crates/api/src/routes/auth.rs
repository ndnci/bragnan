//! Login, logout and session management.

use axum::{
    Json,
    extract::{Path, State},
    http::StatusCode,
};
use axum_extra::extract::cookie::CookieJar;
use bragnan_core::{Error, ErrorKind};
use bragnan_identity::{
    IssuedSession, SessionKind,
    auth::LoginOutcome,
    mfa::{self, Factor},
    session,
};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;
use uuid::Uuid;

use crate::{
    auth::{Authed, ClientMeta, clear_cookies, limit_key, session_cookies},
    error::{ApiResult, Problem},
    routes::sign_in_protection as protection,
    sign_in_guard::Who,
    state::AppState,
};

#[derive(Deserialize, ToSchema)]
pub struct LoginRequest {
    pub email: String,
    pub password: String,
    /// `web` (cookie session) or `mobile`/`extension`/`cli` (bearer token returned in the body).
    #[serde(default)]
    pub client: Option<String>,
    /// The answer to the check against robots (`/auth/robot-check`), when one is asked for.
    #[serde(default)]
    pub check: Option<String>,
}

#[derive(Serialize, ToSchema)]
pub struct LoginResponse {
    /// `authenticated` or `second_factor_required`.
    pub status: String,
    /// Bearer token, only for non-web clients. Web clients receive HttpOnly cookies instead.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub token: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(value_type = Option<String>, format = DateTime)]
    pub expires_at: Option<String>,
    /// With `second_factor_required`: send it back to `/auth/login/second-factor` within 5 minutes.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub challenge: Option<String>,
    /// Non-web clients: single-use token for `/auth/refresh` once the access token (`token`, valid
    /// until `expires_at`, 15 minutes) ends. Keep it in the platform's secure storage.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub refresh_token: Option<String>,
}

pub(crate) fn ttls(state: &AppState) -> session::SessionTtls {
    session::SessionTtls {
        web: state.cfg.session_ttl,
        device: state.cfg.device_ttl,
    }
}

pub(crate) fn parse_kind(client: Option<&str>) -> Result<SessionKind, Error> {
    Ok(match client.unwrap_or("web") {
        "web" => SessionKind::Web,
        "mobile" => SessionKind::Mobile,
        "extension" => SessionKind::Extension,
        "cli" => SessionKind::Cli,
        _ => return Err(Error::field("client", "unsupported")),
    })
}

/// Cookies for the web, a bearer token in the body for other clients.
pub(crate) fn signed_in(
    state: &AppState,
    jar: CookieJar,
    kind: SessionKind,
    s: &IssuedSession,
) -> (CookieJar, Json<LoginResponse>) {
    let expires = s
        .expires_at
        .format(&time::format_description::well_known::Rfc3339)
        .ok();
    let web = kind == SessionKind::Web;
    let jar = if web {
        session_cookies(jar, s, state.cfg.secure_cookies())
    } else {
        jar
    };
    (
        jar,
        Json(LoginResponse {
            status: "authenticated".into(),
            token: (!web).then(|| s.token.expose().clone()),
            expires_at: expires,
            challenge: None,
            refresh_token: s.refresh_token.as_ref().map(|r| r.expose().clone()),
        }),
    )
}

#[utoipa::path(post, path = "/api/v1/auth/login", tag = "auth", request_body = LoginRequest,
    responses((status = 200, body = LoginResponse), (status = 401, body = Problem),
        (status = 422, body = Problem), (status = 429, body = Problem)))]
pub async fn login(
    State(state): State<AppState>,
    ClientMeta(meta): ClientMeta,
    jar: CookieJar,
    Json(req): Json<LoginRequest>,
) -> ApiResult<(CookieJar, Json<LoginResponse>)> {
    let kind = parse_kind(req.client.as_deref())?;
    let known = protection::is_known(&state, &jar, &req.email).await?;
    let who = Who::of(meta.ip.as_deref(), &req.email, known);
    protection::begin(&state, &who, known, req.check.as_deref()).await?;
    let outcome = bragnan_identity::auth::login_with(
        &state.db,
        state.ldap.as_deref(),
        &req.email,
        req.password,
        kind,
        ttls(&state).for_kind(kind),
        &meta,
    )
    .await?;
    state.guard.passed(&who);
    // The password was right, whatever comes next: what strangers try no longer concerns this device.
    let jar = if kind == SessionKind::Web && !matches!(outcome, LoginOutcome::NoAccount) {
        protection::remember(&state, jar, &req.email).await?
    } else {
        jar
    };
    match outcome {
        LoginOutcome::SecondFactorRequired { challenge, .. } => Ok((
            jar,
            Json(LoginResponse {
                status: "second_factor_required".into(),
                token: None,
                expires_at: None,
                challenge: Some(challenge.expose().clone()),
                refresh_token: None,
            }),
        )),
        LoginOutcome::Success(s) => Ok(signed_in(&state, jar, kind, &s)),
        // Their password is right, so this tells nobody else anything.
        LoginOutcome::NoAccount => Err(Error::field("email", "no_account").into()),
    }
}

#[derive(Deserialize, ToSchema)]
pub struct SecondFactorRequest {
    /// From the login answer.
    pub challenge: String,
    /// The 6-digit code from the authenticator app.
    #[serde(default)]
    pub code: Option<String>,
    /// Or one of the recovery codes (each works once).
    #[serde(default)]
    pub recovery_code: Option<String>,
}

/// The factor given in a request: a code or a recovery code, exactly one.
pub fn factor_of(code: Option<String>, recovery: Option<String>) -> Result<Factor, Error> {
    match (
        code.filter(|c| !c.trim().is_empty()),
        recovery.filter(|c| !c.trim().is_empty()),
    ) {
        (Some(c), None) => Ok(Factor::Code(c)),
        (None, Some(r)) => Ok(Factor::Recovery(r)),
        _ => Err(Error::field("code", "required")),
    }
}

#[utoipa::path(post, path = "/api/v1/auth/login/second-factor", tag = "auth", request_body = SecondFactorRequest,
    responses((status = 200, body = LoginResponse), (status = 401, body = Problem),
        (status = 422, body = Problem), (status = 429, body = Problem)))]
pub async fn second_factor(
    State(state): State<AppState>,
    ClientMeta(meta): ClientMeta,
    jar: CookieJar,
    Json(req): Json<SecondFactorRequest>,
) -> ApiResult<(CookieJar, Json<LoginResponse>)> {
    let factor = factor_of(req.code, req.recovery_code)?;
    let who = Who::address(meta.ip.as_deref());
    state
        .guard
        .begin(&who, protection::rules(&state))
        .map_err(Error::wait)?;
    let (s, kind) = mfa::complete_login(
        &state.db,
        &state.envelope,
        &req.challenge,
        &factor,
        ttls(&state),
        &meta,
    )
    .await?;
    state.guard.passed(&who);
    Ok(signed_in(&state, jar, kind, &s))
}

#[derive(Deserialize, ToSchema)]
pub struct RefreshRequest {
    pub refresh_token: String,
}

/// Paired devices: swap the refresh token for a new access token and a new refresh token. A refresh
/// token works once; using one twice signs the device out.
#[utoipa::path(post, path = "/api/v1/auth/refresh", tag = "auth", request_body = RefreshRequest,
    responses((status = 200, body = LoginResponse), (status = 401, body = Problem), (status = 429, body = Problem)))]
pub async fn refresh(
    State(state): State<AppState>,
    ClientMeta(meta): ClientMeta,
    Json(req): Json<RefreshRequest>,
) -> ApiResult<Json<LoginResponse>> {
    if !state.auth_limiter.check(&limit_key(&meta, "refresh")) {
        return Err(Error::new(ErrorKind::RateLimited, "Too many attempts. Try again later.").into());
    }
    let s = session::refresh(&state.db, &req.refresh_token, state.cfg.device_ttl, &meta).await?;
    Ok(Json(LoginResponse {
        status: "authenticated".into(),
        token: Some(s.token.expose().clone()),
        expires_at: s
            .expires_at
            .format(&time::format_description::well_known::Rfc3339)
            .ok(),
        challenge: None,
        refresh_token: s.refresh_token.as_ref().map(|r| r.expose().clone()),
    }))
}

#[utoipa::path(post, path = "/api/v1/auth/logout", tag = "auth", responses((status = 204)))]
pub async fn logout(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    jar: CookieJar,
) -> ApiResult<(StatusCode, CookieJar)> {
    session::sign_out(&state.db, ctx.scope(), ctx.session_id).await?;
    Ok((StatusCode::NO_CONTENT, clear_cookies(jar)))
}

/// The desktop app opens its window (ADR-0143): a web session for it, in cookies, that ends with this device's.
#[utoipa::path(post, operation_id = "openDesktopWindow", path = "/api/v1/auth/window", tag = "auth",
    responses((status = 204), (status = 403, body = Problem)))]
pub async fn window(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    ClientMeta(meta): ClientMeta,
    jar: CookieJar,
) -> ApiResult<(StatusCode, CookieJar)> {
    let ttl = ttls(&state).for_kind(SessionKind::Web);
    let s = session::for_window(&state.db, ctx.scope(), ctx.session_id, ttl, &meta).await?;
    Ok((
        StatusCode::NO_CONTENT,
        session_cookies(jar, &s, state.cfg.secure_cookies()),
    ))
}

#[derive(Serialize, ToSchema)]
pub struct SessionDto {
    pub id: Uuid,
    pub kind: String,
    pub device_name: Option<String>,
    pub user_agent: Option<String>,
    #[schema(value_type = String, format = DateTime)]
    pub created_at: String,
    #[schema(value_type = String, format = DateTime)]
    pub last_seen_at: String,
    #[schema(value_type = String, format = DateTime)]
    pub expires_at: String,
    /// `true` for the session making this request; from the window of the desktop app, for that app.
    pub current: bool,
}

#[utoipa::path(get, path = "/api/v1/auth/sessions", tag = "auth", responses((status = 200, body = [SessionDto])))]
pub async fn list_sessions(
    State(state): State<AppState>,
    Authed(ctx): Authed,
) -> ApiResult<Json<Vec<SessionDto>>> {
    let fmt = |t: time::OffsetDateTime| {
        t.format(&time::format_description::well_known::Rfc3339)
            .unwrap_or_default()
    };
    let rows = session::list(&state.db, ctx.scope(), ctx.session_id).await?;
    Ok(Json(
        rows.into_iter()
            .map(|s| SessionDto {
                current: s.current,
                id: s.id,
                kind: s.kind,
                device_name: s.device_name,
                user_agent: s.user_agent,
                created_at: fmt(s.created_at),
                last_seen_at: fmt(s.last_seen_at),
                expires_at: fmt(s.expires_at),
            })
            .collect(),
    ))
}

#[utoipa::path(delete, path = "/api/v1/auth/sessions/{id}", tag = "auth",
    params(("id" = Uuid, Path)), responses((status = 204), (status = 404, body = Problem)))]
pub async fn revoke_session(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
) -> ApiResult<StatusCode> {
    if session::revoke(&state.db, ctx.scope(), id).await? {
        Ok(StatusCode::NO_CONTENT)
    } else {
        Err(Error::not_found().into())
    }
}
