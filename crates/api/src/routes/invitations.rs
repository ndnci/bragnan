//! Invitations and workspace members (B-012).

use axum::{
    Json,
    extract::{Path, State},
    http::StatusCode,
};
use axum_extra::extract::cookie::CookieJar;
use bragnan_core::access::Capability;
use bragnan_core::{Error, ErrorKind};
use bragnan_identity::PersonName;
use bragnan_identity::invitations::{self, NewAccount, Role};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;
use uuid::Uuid;

use crate::{
    auth::{Authed, ClientMeta, limit_key, session_cookies},
    error::{ApiResult, Problem},
    state::AppState,
};

fn rfc3339(t: time::OffsetDateTime) -> String {
    t.format(&time::format_description::well_known::Rfc3339)
        .unwrap_or_default()
}

#[derive(Serialize, ToSchema)]
#[schema(as = Invitation)]
pub struct InvitationDto {
    pub id: Uuid,
    pub email: String,
    pub workspace_id: Option<Uuid>,
    pub workspace_name: Option<String>,
    /// `admin`, `member` or `viewer` in the workspace.
    pub role: String,
    /// The role of the account it creates; only for those who manage people.
    pub account_role_id: Option<Uuid>,
    pub invited_by_name: Option<String>,
    #[schema(value_type = String, format = DateTime)]
    pub expires_at: String,
    #[schema(value_type = String, format = DateTime)]
    pub created_at: String,
}

impl From<invitations::Invitation> for InvitationDto {
    fn from(i: invitations::Invitation) -> Self {
        Self {
            id: i.id,
            email: i.email,
            workspace_id: i.workspace_id,
            workspace_name: i.workspace_name,
            role: i.role,
            account_role_id: i.account_role_id,
            invited_by_name: i.invited_by_name,
            expires_at: rfc3339(i.expires_at),
            created_at: rfc3339(i.created_at),
        }
    }
}

#[derive(Deserialize, ToSchema)]
#[schema(as = CreateInvitation)]
pub struct CreateRequest {
    pub email: String,
    /// A shared workspace to join; without it, the role of who invites needs `people`.
    #[serde(default)]
    pub workspace_id: Option<Uuid>,
    /// `admin`, `member` (default) or `viewer`.
    #[serde(default)]
    pub role: Option<String>,
    /// The role of the account this creates (one of `listRoles` that may be given); needs `people`.
    /// By default: member, or the inviter's own role when it allows less.
    #[serde(default)]
    pub account_role_id: Option<Uuid>,
}

#[derive(Serialize, ToSchema)]
#[schema(as = NewInvitation)]
pub struct NewInvitationDto {
    pub invitation: InvitationDto,
    /// Send this link to the person. It works once, for 7 days.
    pub link: String,
}

#[utoipa::path(post, operation_id = "createInvitation", path = "/api/v1/invitations", tag = "workspaces", request_body = CreateRequest,
    responses((status = 201, body = NewInvitationDto), (status = 403, body = Problem),
        (status = 409, body = Problem), (status = 422, body = Problem)))]
pub async fn create(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Json(req): Json<CreateRequest>,
) -> ApiResult<(StatusCode, Json<NewInvitationDto>)> {
    let role = match req.role.as_deref() {
        None => Role::Member,
        Some(r) => Role::parse(r)
            .filter(|r| *r != Role::Owner)
            .ok_or_else(|| Error::field("role", "invalid"))?,
    };
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let new = invitations::create(
        &mut tx,
        ctx.scope(),
        ctx.can(Capability::People),
        &req.email,
        req.workspace_id,
        role,
        req.account_role_id,
    )
    .await?;
    tx.commit().await.map_err(bragnan_db::db_err)?;
    Ok((
        StatusCode::CREATED,
        Json(NewInvitationDto {
            invitation: new.invitation.into(),
            link: format!(
                "{}/invite#token={}",
                state.cfg.public_url.trim_end_matches('/'),
                new.token.expose()
            ),
        }),
    ))
}

#[utoipa::path(get, operation_id = "listSentInvitations", path = "/api/v1/invitations", tag = "workspaces",
    responses((status = 200, body = [InvitationDto])))]
pub async fn list_sent(
    State(state): State<AppState>,
    Authed(ctx): Authed,
) -> ApiResult<Json<Vec<InvitationDto>>> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let rows = invitations::list_sent(&mut tx, ctx.scope()).await?;
    tx.commit().await.map_err(bragnan_db::db_err)?;
    Ok(Json(rows.into_iter().map(Into::into).collect()))
}

#[utoipa::path(get, operation_id = "listMyInvitations", path = "/api/v1/me/invitations", tag = "workspaces",
    responses((status = 200, body = [InvitationDto])))]
pub async fn list_mine(
    State(state): State<AppState>,
    Authed(ctx): Authed,
) -> ApiResult<Json<Vec<InvitationDto>>> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let rows = invitations::list_mine(&mut tx, ctx.scope()).await?;
    tx.commit().await.map_err(bragnan_db::db_err)?;
    Ok(Json(rows.into_iter().map(Into::into).collect()))
}

/// Revoke an invitation you sent or administer, or decline one addressed to you.
#[utoipa::path(delete, operation_id = "revokeInvitation", path = "/api/v1/invitations/{id}", tag = "workspaces",
    params(("id" = Uuid, Path)), responses((status = 204), (status = 404, body = Problem)))]
pub async fn revoke(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
) -> ApiResult<StatusCode> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    invitations::revoke(&mut tx, ctx.scope(), id).await?;
    tx.commit().await.map_err(bragnan_db::db_err)?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize, ToSchema)]
#[schema(as = AcceptMyInvitation)]
pub struct AcceptMineRequest {
    /// From the link…
    #[serde(default)]
    pub token: Option<String>,
    /// …or from the list of invitations addressed to you.
    #[serde(default)]
    pub id: Option<Uuid>,
}

#[utoipa::path(post, operation_id = "acceptMyInvitation", path = "/api/v1/me/invitations/accept", tag = "workspaces", request_body = AcceptMineRequest,
    responses((status = 204), (status = 404, body = Problem)))]
pub async fn accept_mine(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Json(req): Json<AcceptMineRequest>,
) -> ApiResult<StatusCode> {
    invitations::accept_existing(&state.db, ctx.scope(), req.token.as_deref(), req.id).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize, ToSchema)]
#[schema(as = InvitationToken)]
pub struct TokenRequest {
    pub token: String,
}

#[derive(Serialize, ToSchema)]
#[schema(as = InvitationPreview)]
pub struct PreviewDto {
    pub email: String,
    pub invited_by_name: String,
    pub workspace_name: Option<String>,
    pub role: String,
    /// Sign in to accept instead of creating an account.
    pub account_exists: bool,
    #[schema(value_type = String, format = DateTime)]
    pub expires_at: String,
}

fn check_limit(state: &AppState, meta: &bragnan_identity::SessionMeta, what: &str) -> Result<(), Error> {
    if state.auth_limiter.check(&limit_key(meta, what)) {
        Ok(())
    } else {
        Err(Error::new(
            ErrorKind::RateLimited,
            "Too many attempts. Try again later.",
        ))
    }
}

/// Public: what an invitation link is for.
#[utoipa::path(post, operation_id = "previewInvitation", path = "/api/v1/invitations/preview", tag = "workspaces", request_body = TokenRequest,
    responses((status = 200, body = PreviewDto), (status = 404, body = Problem), (status = 429, body = Problem)))]
pub async fn preview(
    State(state): State<AppState>,
    ClientMeta(meta): ClientMeta,
    Json(req): Json<TokenRequest>,
) -> ApiResult<Json<PreviewDto>> {
    check_limit(&state, &meta, "invite-preview")?;
    let p = invitations::preview(&state.db, &req.token).await?;
    Ok(Json(PreviewDto {
        email: p.email,
        invited_by_name: p.invited_by_name,
        workspace_name: p.workspace_name,
        role: p.role,
        account_exists: p.account_exists,
        expires_at: rfc3339(p.expires_at),
    }))
}

#[derive(Deserialize, ToSchema)]
#[schema(as = AcceptInvitation)]
pub struct AcceptNewRequest {
    pub token: String,
    /// Required, unless `display_name` is sent.
    #[serde(default)]
    pub first_name: Option<String>,
    #[serde(default)]
    pub last_name: Option<String>,
    /// The whole name, from a client that does not know the two others: its first word is the first name.
    #[serde(default)]
    pub display_name: Option<String>,
    pub password: String,
    pub locale: String,
    pub timezone: String,
}

/// Public: a new person accepts by creating their account; signs in on the web.
#[utoipa::path(post, operation_id = "acceptInvitation", path = "/api/v1/invitations/accept", tag = "workspaces", request_body = AcceptNewRequest,
    responses((status = 204), (status = 404, body = Problem), (status = 409, body = Problem),
        (status = 422, body = Problem), (status = 429, body = Problem)))]
pub async fn accept_new(
    State(state): State<AppState>,
    ClientMeta(meta): ClientMeta,
    jar: CookieJar,
    Json(req): Json<AcceptNewRequest>,
) -> ApiResult<(StatusCode, CookieJar)> {
    check_limit(&state, &meta, "invite-accept")?;
    let s = invitations::accept_new(
        &state.db,
        NewAccount {
            token: req.token,
            name: PersonName::given(
                req.first_name.as_deref(),
                req.last_name.as_deref(),
                req.display_name.as_deref(),
            )?,
            password: req.password,
            locale: req.locale,
            timezone: req.timezone,
        },
        state.cfg.session_ttl,
        &meta,
    )
    .await?;
    Ok((
        StatusCode::NO_CONTENT,
        session_cookies(jar, &s, state.cfg.secure_cookies()),
    ))
}

#[derive(Serialize, ToSchema)]
#[schema(as = WorkspaceMember)]
pub struct MemberDto {
    pub user_id: Uuid,
    pub display_name: String,
    pub email: String,
    pub role: String,
    #[schema(value_type = String, format = DateTime)]
    pub joined_at: String,
    pub avatar: crate::routes::me::AvatarDto,
}

#[utoipa::path(get, operation_id = "listWorkspaceMembers", path = "/api/v1/workspaces/{id}/members", tag = "workspaces",
    params(("id" = Uuid, Path)), responses((status = 200, body = [MemberDto]), (status = 404, body = Problem)))]
pub async fn members(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<Vec<MemberDto>>> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let rows = invitations::members(&mut tx, ctx.scope(), id).await?;
    let ids: Vec<Uuid> = rows.iter().map(|m| m.user_id).collect();
    let mut avatars = bragnan_identity::avatar::of_users(&mut tx, &ids).await?;
    tx.commit().await.map_err(bragnan_db::db_err)?;
    Ok(Json(
        rows.into_iter()
            .map(|m| MemberDto {
                avatar: avatars.remove(&m.user_id).unwrap_or_default().into(),
                user_id: m.user_id,
                display_name: m.display_name,
                email: m.email,
                role: m.role,
                joined_at: rfc3339(m.joined_at),
            })
            .collect(),
    ))
}

#[derive(Deserialize, ToSchema)]
#[schema(as = UpdateMember)]
pub struct UpdateMemberRequest {
    /// `owner`, `admin`, `member` or `viewer`.
    pub role: String,
}

#[utoipa::path(patch, operation_id = "setMemberRole", path = "/api/v1/workspaces/{id}/members/{user_id}", tag = "workspaces",
    params(("id" = Uuid, Path), ("user_id" = Uuid, Path)), request_body = UpdateMemberRequest,
    responses((status = 204), (status = 403, body = Problem), (status = 422, body = Problem)))]
pub async fn set_role(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path((id, user_id)): Path<(Uuid, Uuid)>,
    Json(req): Json<UpdateMemberRequest>,
) -> ApiResult<StatusCode> {
    let role = Role::parse(&req.role).ok_or_else(|| Error::field("role", "invalid"))?;
    let mut tx = state.db.scoped(ctx.scope()).await?;
    invitations::set_role(&mut tx, ctx.scope(), id, user_id, role).await?;
    tx.commit().await.map_err(bragnan_db::db_err)?;
    Ok(StatusCode::NO_CONTENT)
}

/// Remove someone, or leave (your own user id).
#[utoipa::path(delete, operation_id = "removeMember", path = "/api/v1/workspaces/{id}/members/{user_id}", tag = "workspaces",
    params(("id" = Uuid, Path), ("user_id" = Uuid, Path)),
    responses((status = 204), (status = 403, body = Problem), (status = 422, body = Problem)))]
pub async fn remove(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path((id, user_id)): Path<(Uuid, Uuid)>,
) -> ApiResult<StatusCode> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    invitations::remove(&mut tx, ctx.scope(), id, user_id).await?;
    tx.commit().await.map_err(bragnan_db::db_err)?;
    Ok(StatusCode::NO_CONTENT)
}
