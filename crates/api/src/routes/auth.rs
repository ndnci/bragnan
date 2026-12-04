//! Login, logout and session management.

use axum::{
    Json,
    extract::{Path, State},
    http::StatusCode,
};
use axum_extra::extract::cookie::CookieJar;
use bragnan_core::{Error, ErrorKind};
use bragnan_identity::{SessionKind, auth::LoginOutcome, session};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;
use uuid::Uuid;

use crate::{
    auth::{Authed, ClientMeta, clear_cookies, limit_key, session_cookies},
    error::{ApiResult, Problem},
    state::AppState,
};

#[derive(Deserialize, ToSchema)]
pub struct LoginRequest {
    pub email: String,
    pub password: String,
    /// `web` (cookie session) or `mobile`/`extension`/`cli` (bearer token returned in the body).
    #[serde(default)]
    pub client: Option<String>,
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
}

#[utoipa::path(post, path = "/api/v1/auth/login", tag = "auth", request_body = LoginRequest,
    responses((status = 200, body = LoginResponse), (status = 401, body = Problem), (status = 429, body = Problem)))]
pub async fn login(
    State(state): State<AppState>,
    ClientMeta(meta): ClientMeta,
    jar: CookieJar,
    Json(req): Json<LoginRequest>,
) -> ApiResult<(CookieJar, Json<LoginResponse>)> {
    if !state.auth_limiter.check(&limit_key(&meta, "login"))
        || !state
            .auth_limiter
            .check(&format!("email|{}", req.email.trim().to_lowercase()))
    {
        return Err(Error::new(ErrorKind::RateLimited, "Too many attempts. Try again later.").into());
    }
    let kind = match req.client.as_deref().unwrap_or("web") {
        "web" => SessionKind::Web,
        "mobile" => SessionKind::Mobile,
        "extension" => SessionKind::Extension,
        "cli" => SessionKind::Cli,
        _ => return Err(Error::field("client", "unsupported").into()),
    };
    let outcome = bragnan_identity::auth::login(
        &state.db,
        &req.email,
        req.password,
        kind,
        state.cfg.session_ttl,
        &meta,
    )
    .await?;
    match outcome {
        LoginOutcome::SecondFactorRequired { .. } => Ok((
            jar,
            Json(LoginResponse {
                status: "second_factor_required".into(),
                token: None,
                expires_at: None,
            }),
        )),
        LoginOutcome::Success(s) => {
            let expires = s
                .expires_at
                .format(&time::format_description::well_known::Rfc3339)
                .ok();
            if kind == SessionKind::Web {
                let jar = session_cookies(jar, &s, state.cfg.secure_cookies());
                Ok((
                    jar,
                    Json(LoginResponse {
                        status: "authenticated".into(),
                        token: None,
                        expires_at: expires,
                    }),
                ))
            } else {
                Ok((
                    jar,
                    Json(LoginResponse {
                        status: "authenticated".into(),
                        token: Some(s.token.expose().clone()),
                        expires_at: expires,
                    }),
                ))
            }
        }
    }
}

#[utoipa::path(post, path = "/api/v1/auth/logout", tag = "auth", responses((status = 204)))]
pub async fn logout(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    jar: CookieJar,
) -> ApiResult<(StatusCode, CookieJar)> {
    session::revoke(&state.db, ctx.scope(), ctx.session_id).await?;
    Ok((StatusCode::NO_CONTENT, clear_cookies(jar)))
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
    /// `true` for the session making this request.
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
    let rows = session::list(&state.db, ctx.scope()).await?;
    Ok(Json(
        rows.into_iter()
            .map(|s| SessionDto {
                current: s.id == ctx.session_id,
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
