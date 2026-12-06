//! API tokens (C-004): create, list and revoke personal tokens for scripts and programs.

use axum::{
    Json,
    extract::{Path, State},
    http::{StatusCode, header},
    response::IntoResponse,
};
use bragnan_core::{Error, ErrorKind};
use bragnan_identity::{api_tokens, password};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;
use uuid::Uuid;

use crate::{
    auth::{Authed, ClientMeta},
    error::{ApiResult, Problem},
    state::AppState,
};

#[derive(Debug, Clone, Copy, Serialize, Deserialize, ToSchema, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
#[schema(as = ApiTokenAccess)]
pub enum AccessDto {
    /// GET and HEAD requests only.
    Read,
    /// Reading and changing (never account security, the vault or administration).
    Full,
}

impl From<AccessDto> for api_tokens::Access {
    fn from(a: AccessDto) -> Self {
        match a {
            AccessDto::Read => api_tokens::Access::Read,
            AccessDto::Full => api_tokens::Access::Full,
        }
    }
}

#[derive(Serialize, ToSchema)]
#[schema(as = ApiToken)]
pub struct TokenDto {
    pub id: Uuid,
    pub name: String,
    /// The first characters after `bgk_`, to recognise the token.
    pub hint: String,
    pub access: AccessDto,
    #[schema(value_type = String, format = DateTime)]
    pub expires_at: String,
    #[schema(value_type = Option<String>, format = DateTime)]
    pub last_used_at: Option<String>,
    #[schema(value_type = String, format = DateTime)]
    pub created_at: String,
}

fn rfc3339(t: time::OffsetDateTime) -> String {
    t.format(&time::format_description::well_known::Rfc3339)
        .unwrap_or_default()
}

fn dto(t: api_tokens::ApiToken) -> TokenDto {
    TokenDto {
        access: match t.access() {
            api_tokens::Access::Read => AccessDto::Read,
            api_tokens::Access::Full => AccessDto::Full,
        },
        id: t.id,
        hint: t.hint,
        name: t.name,
        expires_at: rfc3339(t.expires_at),
        last_used_at: t.last_used_at.map(rfc3339),
        created_at: rfc3339(t.created_at),
    }
}

#[derive(Deserialize, ToSchema)]
#[schema(as = CreateApiTokenRequest)]
pub struct CreateRequest {
    /// What uses it ("Backup script", "Home Assistant"…).
    pub name: String,
    pub access: AccessDto,
    /// 1 to 366 days.
    pub expires_in_days: i64,
    /// The account password: a token acts on your behalf.
    pub password: String,
}

#[derive(Serialize, ToSchema)]
#[schema(as = CreatedApiToken)]
pub struct CreatedDto {
    #[serde(flatten)]
    pub info: TokenDto,
    /// Shown this once; send it as `Authorization: Bearer <token>`.
    pub token: String,
}

#[utoipa::path(post, operation_id = "createApiToken", path = "/api/v1/me/tokens", tag = "auth",
    request_body = CreateRequest,
    responses((status = 201, body = CreatedDto), (status = 409, body = Problem), (status = 422, body = Problem),
              (status = 429, body = Problem)))]
pub async fn create(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    ClientMeta(meta): ClientMeta,
    Json(req): Json<CreateRequest>,
) -> ApiResult<impl IntoResponse> {
    if !state.auth_limiter.check(&format!("reauth|{}", ctx.user_id)) {
        return Err(Error::new(ErrorKind::RateLimited, "Too many attempts. Try again later.").into());
    }
    if !password::verify_user(&state.db, ctx.user_id, req.password).await? {
        return Err(Error::field("password", "incorrect").into());
    }
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let (row, plain) = api_tokens::create(
        &mut tx,
        ctx.scope(),
        &req.name,
        req.access.into(),
        req.expires_in_days,
        &meta,
    )
    .await?;
    tx.commit().await.map_err(bragnan_db::db_err)?;
    Ok((
        StatusCode::CREATED,
        [(header::CACHE_CONTROL, "no-store")],
        Json(CreatedDto {
            info: dto(row),
            token: plain.expose().clone(),
        }),
    ))
}

#[utoipa::path(get, operation_id = "listApiTokens", path = "/api/v1/me/tokens", tag = "auth",
    responses((status = 200, body = Vec<TokenDto>)))]
pub async fn list(State(state): State<AppState>, Authed(ctx): Authed) -> ApiResult<Json<Vec<TokenDto>>> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let rows = api_tokens::list(&mut tx, ctx.scope()).await?;
    tx.commit().await.map_err(bragnan_db::db_err)?;
    Ok(Json(rows.into_iter().map(dto).collect()))
}

#[utoipa::path(delete, operation_id = "revokeApiToken", path = "/api/v1/me/tokens/{id}", tag = "auth",
    params(("id" = Uuid, Path)), responses((status = 204), (status = 404, body = Problem)))]
pub async fn revoke(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
) -> ApiResult<impl IntoResponse> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    api_tokens::revoke(&mut tx, ctx.scope(), id).await?;
    tx.commit().await.map_err(bragnan_db::db_err)?;
    Ok(StatusCode::NO_CONTENT)
}
