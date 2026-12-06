//! Passkeys (B-010): add and remove them, and sign in with one.

use axum::{
    Json,
    extract::{Path, State},
    http::{StatusCode, header},
    response::IntoResponse,
};
use axum_extra::extract::cookie::CookieJar;
use bragnan_core::{Error, ErrorKind};
use bragnan_identity::passkeys::{self, AssertionResponse, RegistrationResponse, RelyingParty};
use bragnan_identity::password;
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;
use uuid::Uuid;

use crate::{
    auth::{Authed, ClientMeta, limit_key},
    error::{ApiResult, Problem},
    routes::auth::{LoginResponse, parse_kind, signed_in, ttls},
    state::AppState,
};

fn rp(state: &AppState) -> Result<RelyingParty, Error> {
    RelyingParty::from_public_url(&state.cfg.public_url)
}

#[derive(Deserialize, ToSchema)]
#[schema(as = PasskeyOptionsRequest)]
pub struct OptionsRequest {
    /// The account password: a passkey is a new way to sign in.
    pub password: String,
}

#[utoipa::path(post, operation_id = "passkeyRegistrationOptions", path = "/api/v1/me/passkeys/options",
    tag = "auth", request_body = OptionsRequest,
    responses((status = 200, description = "Options for navigator.credentials.create(), binary values in Base64url",
               body = Object),
              (status = 409, body = Problem), (status = 422, body = Problem), (status = 429, body = Problem)))]
pub async fn registration_options(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Json(req): Json<OptionsRequest>,
) -> ApiResult<Json<serde_json::Value>> {
    if !state.auth_limiter.check(&format!("reauth|{}", ctx.user_id)) {
        return Err(Error::new(ErrorKind::RateLimited, "Too many attempts. Try again later.").into());
    }
    if !password::verify_user(&state.db, ctx.user_id, req.password).await? {
        return Err(Error::field("password", "incorrect").into());
    }
    let (email, name): (String, String) =
        bragnan_db::sqlx::query_as("SELECT email::text, display_name FROM users WHERE id = $1")
            .bind(ctx.user_id)
            .fetch_one(state.db.system())
            .await
            .map_err(bragnan_db::db_err)?;
    let options = passkeys::registration_options(&state.db, &rp(&state)?, ctx.scope(), &email, &name).await?;
    Ok(Json(options))
}

/// The browser's answer to `navigator.credentials.create()`, binary values in Base64url.
#[derive(Deserialize, ToSchema)]
#[schema(as = PasskeyRegistration)]
pub struct RegistrationDto {
    pub id: String,
    pub client_data_json: String,
    pub attestation_object: String,
    #[serde(default)]
    pub transports: Vec<String>,
}

#[derive(Deserialize, ToSchema)]
#[schema(as = AddPasskeyRequest)]
pub struct AddRequest {
    /// A name to recognise it by ("Phone", "Laptop"…).
    pub name: Option<String>,
    pub credential: RegistrationDto,
}

#[derive(Serialize, ToSchema)]
#[schema(as = Passkey)]
pub struct PasskeyDto {
    pub id: Uuid,
    pub name: String,
    /// Synced by a password manager or platform account (usable on several devices).
    pub synced: bool,
    #[schema(value_type = String, format = DateTime)]
    pub created_at: String,
    #[schema(value_type = Option<String>, format = DateTime)]
    pub last_used_at: Option<String>,
}

fn rfc3339(t: time::OffsetDateTime) -> String {
    t.format(&time::format_description::well_known::Rfc3339)
        .unwrap_or_default()
}

impl From<passkeys::Passkey> for PasskeyDto {
    fn from(p: passkeys::Passkey) -> Self {
        Self {
            id: p.id,
            name: p.name,
            synced: p.backup_eligible,
            created_at: rfc3339(p.created_at),
            last_used_at: p.last_used_at.map(rfc3339),
        }
    }
}

#[utoipa::path(post, operation_id = "addPasskey", path = "/api/v1/me/passkeys", tag = "auth",
    request_body = AddRequest,
    responses((status = 201, body = PasskeyDto), (status = 400, body = Problem), (status = 409, body = Problem)))]
pub async fn add(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Json(req): Json<AddRequest>,
) -> ApiResult<(StatusCode, Json<PasskeyDto>)> {
    let c = req.credential;
    let response = RegistrationResponse {
        id: c.id,
        client_data_json: c.client_data_json,
        attestation_object: c.attestation_object,
        transports: c.transports,
    };
    let saved = passkeys::register(
        &state.db,
        &rp(&state)?,
        ctx.scope(),
        &response,
        req.name.as_deref(),
    )
    .await?;
    Ok((StatusCode::CREATED, Json(saved.into())))
}

#[utoipa::path(get, operation_id = "listPasskeys", path = "/api/v1/me/passkeys", tag = "auth",
    responses((status = 200, body = Vec<PasskeyDto>)))]
pub async fn list(State(state): State<AppState>, Authed(ctx): Authed) -> ApiResult<Json<Vec<PasskeyDto>>> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let rows = passkeys::list(&mut tx, ctx.scope()).await?;
    tx.commit().await.map_err(bragnan_db::db_err)?;
    Ok(Json(rows.into_iter().map(Into::into).collect()))
}

#[utoipa::path(delete, operation_id = "removePasskey", path = "/api/v1/me/passkeys/{id}", tag = "auth",
    params(("id" = Uuid, Path)), responses((status = 204), (status = 404, body = Problem)))]
pub async fn remove(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
) -> ApiResult<impl IntoResponse> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    passkeys::remove(&mut tx, ctx.scope(), id).await?;
    tx.commit().await.map_err(bragnan_db::db_err)?;
    Ok((StatusCode::NO_CONTENT, [(header::CACHE_CONTROL, "no-store")]))
}

#[derive(Deserialize, ToSchema)]
#[schema(as = PasskeyLoginOptionsRequest)]
pub struct LoginOptionsRequest {
    /// `web` (default), `mobile`, `extension` or `cli`.
    pub client: Option<String>,
}

#[utoipa::path(post, operation_id = "passkeyLoginOptions", path = "/api/v1/auth/passkey/options", tag = "auth",
    request_body = LoginOptionsRequest,
    responses((status = 200, description = "Options for navigator.credentials.get(), binary values in Base64url",
               body = Object), (status = 429, body = Problem)))]
pub async fn login_options(
    State(state): State<AppState>,
    ClientMeta(meta): ClientMeta,
    Json(req): Json<LoginOptionsRequest>,
) -> ApiResult<Json<serde_json::Value>> {
    if !state.auth_limiter.check(&limit_key(&meta, "passkey")) {
        return Err(Error::new(ErrorKind::RateLimited, "Too many attempts. Try again later.").into());
    }
    let kind = parse_kind(req.client.as_deref())?;
    Ok(Json(
        passkeys::login_options(&state.db, &rp(&state)?, kind).await?,
    ))
}

/// The browser's answer to `navigator.credentials.get()`, binary values in Base64url.
#[derive(Deserialize, ToSchema)]
#[schema(as = PasskeyAssertion)]
pub struct AssertionDto {
    pub id: String,
    pub client_data_json: String,
    pub authenticator_data: String,
    pub signature: String,
    pub user_handle: Option<String>,
}

#[derive(Deserialize, ToSchema)]
#[schema(as = PasskeyLoginRequest)]
pub struct LoginRequest {
    pub credential: AssertionDto,
}

#[utoipa::path(post, operation_id = "passkeyLogin", path = "/api/v1/auth/passkey", tag = "auth",
    request_body = LoginRequest,
    responses((status = 200, body = LoginResponse), (status = 401, body = Problem)))]
pub async fn login(
    State(state): State<AppState>,
    ClientMeta(meta): ClientMeta,
    jar: CookieJar,
    Json(req): Json<LoginRequest>,
) -> ApiResult<(CookieJar, Json<LoginResponse>)> {
    let c = req.credential;
    let response = AssertionResponse {
        id: c.id,
        client_data_json: c.client_data_json,
        authenticator_data: c.authenticator_data,
        signature: c.signature,
        user_handle: c.user_handle,
    };
    let (issued, kind) = passkeys::login(&state.db, &rp(&state)?, &response, ttls(&state), &meta).await?;
    Ok(signed_in(&state, jar, kind, &issued))
}
