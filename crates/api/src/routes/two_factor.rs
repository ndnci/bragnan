//! Two-step sign-in settings (B-008): set up an authenticator, recovery codes, turn it off.
//! Every change asks for the account password again; turning it off or replacing recovery codes
//! also asks for a current code.

use axum::{Json, extract::State, http::StatusCode};
use bragnan_core::{Error, ErrorKind};
use bragnan_identity::{mfa, password};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

use crate::{
    auth::Authed,
    error::{ApiResult, Problem},
    routes::auth::factor_of,
    state::AppState,
};

#[derive(Serialize, ToSchema)]
#[schema(as = TwoFactorStatus)]
pub struct StatusDto {
    pub enabled: bool,
    #[schema(value_type = Option<String>, format = DateTime)]
    pub enabled_at: Option<String>,
    pub recovery_codes_left: i64,
}

#[utoipa::path(get, path = "/api/v1/me/two-factor", tag = "auth",
    responses((status = 200, body = StatusDto)))]
pub async fn get_status(State(state): State<AppState>, Authed(ctx): Authed) -> ApiResult<Json<StatusDto>> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let s = mfa::status(&mut tx, ctx.scope()).await?;
    tx.commit().await.map_err(bragnan_db::db_err)?;
    Ok(Json(StatusDto {
        enabled: s.enabled,
        enabled_at: s
            .enabled_at
            .and_then(|t| t.format(&time::format_description::well_known::Rfc3339).ok()),
        recovery_codes_left: s.recovery_codes_left,
    }))
}

async fn check_password(
    state: &AppState,
    ctx: &bragnan_identity::AuthContext,
    pw: String,
) -> Result<(), Error> {
    if !state.auth_limiter.check(&format!("reauth|{}", ctx.user_id)) {
        return Err(Error::new(
            ErrorKind::RateLimited,
            "Too many attempts. Try again later.",
        ));
    }
    if !password::verify_user(&state.db, ctx.user_id, pw).await? {
        return Err(Error::field("password", "incorrect"));
    }
    Ok(())
}

#[derive(Deserialize, ToSchema)]
#[schema(as = TwoFactorSetupRequest)]
pub struct SetupRequest {
    pub password: String,
}

#[derive(Serialize, ToSchema)]
#[schema(as = TwoFactorSetup)]
pub struct SetupDto {
    /// Base32 key, to type into the authenticator by hand.
    pub secret: String,
    /// `otpauth://` URI, for the QR code.
    pub uri: String,
}

#[utoipa::path(post, path = "/api/v1/me/two-factor/setup", tag = "auth", request_body = SetupRequest,
    responses((status = 200, body = SetupDto), (status = 409, body = Problem), (status = 422, body = Problem)))]
pub async fn setup(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Json(req): Json<SetupRequest>,
) -> ApiResult<Json<SetupDto>> {
    check_password(&state, &ctx, req.password).await?;
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let email: String = bragnan_db::sqlx::query_scalar("SELECT email::text FROM users WHERE id = $1")
        .bind(ctx.user_id)
        .fetch_one(&mut *tx)
        .await
        .map_err(bragnan_db::db_err)?;
    let s = mfa::begin_setup(&mut tx, &state.envelope, ctx.scope(), "Bragnan", &email).await?;
    tx.commit().await.map_err(bragnan_db::db_err)?;
    Ok(Json(SetupDto {
        secret: s.secret.to_string(),
        uri: s.uri.to_string(),
    }))
}

#[derive(Deserialize, ToSchema)]
#[schema(as = TwoFactorConfirmRequest)]
pub struct ConfirmRequest {
    pub code: String,
}

#[derive(Serialize, ToSchema)]
#[schema(as = RecoveryCodes)]
pub struct RecoveryCodesDto {
    /// Shown once. Each works once in place of a code.
    pub codes: Vec<String>,
}

fn codes_dto(codes: Vec<bragnan_core::redact::Secret<String>>) -> Json<RecoveryCodesDto> {
    Json(RecoveryCodesDto {
        codes: codes.into_iter().map(|c| c.expose().clone()).collect(),
    })
}

#[utoipa::path(post, path = "/api/v1/me/two-factor/confirm", tag = "auth", request_body = ConfirmRequest,
    responses((status = 200, body = RecoveryCodesDto), (status = 422, body = Problem)))]
pub async fn confirm(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Json(req): Json<ConfirmRequest>,
) -> ApiResult<Json<RecoveryCodesDto>> {
    if !state.auth_limiter.check(&format!("reauth|{}", ctx.user_id)) {
        return Err(Error::new(ErrorKind::RateLimited, "Too many attempts. Try again later.").into());
    }
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let codes = mfa::confirm_setup(&mut tx, &state.envelope, ctx.scope(), &req.code).await?;
    tx.commit().await.map_err(bragnan_db::db_err)?;
    Ok(codes_dto(codes))
}

#[derive(Deserialize, ToSchema)]
#[schema(as = TwoFactorProofRequest)]
pub struct ProofRequest {
    pub password: String,
    #[serde(default)]
    pub code: Option<String>,
    #[serde(default)]
    pub recovery_code: Option<String>,
}

#[utoipa::path(post, path = "/api/v1/me/two-factor/recovery-codes", tag = "auth", request_body = ProofRequest,
    responses((status = 200, body = RecoveryCodesDto), (status = 422, body = Problem)))]
pub async fn regenerate(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Json(req): Json<ProofRequest>,
) -> ApiResult<Json<RecoveryCodesDto>> {
    check_password(&state, &ctx, req.password).await?;
    let factor = factor_of(req.code, req.recovery_code)?;
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let codes = mfa::regenerate_recovery_codes(&mut tx, &state.envelope, ctx.scope(), &factor).await?;
    tx.commit().await.map_err(bragnan_db::db_err)?;
    Ok(codes_dto(codes))
}

#[utoipa::path(post, path = "/api/v1/me/two-factor/disable", tag = "auth", request_body = ProofRequest,
    responses((status = 204), (status = 422, body = Problem)))]
pub async fn disable(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Json(req): Json<ProofRequest>,
) -> ApiResult<StatusCode> {
    check_password(&state, &ctx, req.password).await?;
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let enabled = mfa::status(&mut tx, ctx.scope()).await?.enabled;
    let factor = if enabled {
        factor_of(req.code, req.recovery_code)?
    } else {
        mfa::Factor::Code(String::new())
    };
    mfa::disable(&mut tx, &state.envelope, ctx.scope(), &factor).await?;
    tx.commit().await.map_err(bragnan_db::db_err)?;
    Ok(StatusCode::NO_CONTENT)
}
