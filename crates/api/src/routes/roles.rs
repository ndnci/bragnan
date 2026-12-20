//! Roles (ADR-0096): what each person may do on the instance, and who has which.

use axum::{
    Json,
    extract::{Path, State},
    http::StatusCode,
};
use bragnan_core::access::Capability;
use bragnan_db::db_err;
use bragnan_identity::accounts::{self, Account};
use bragnan_identity::roles::{self, Role, RoleInput};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;
use uuid::Uuid;

use crate::{
    auth::Authed,
    error::{ApiResult, Problem},
    state::AppState,
};

#[derive(Serialize, ToSchema)]
pub struct Roles {
    /// The provided ones first, from the one that allows most, then those of the instance.
    pub roles: Vec<Role>,
    /// Every capability there is, in the order to show them; those to run the instance come first.
    pub capabilities: Vec<CapabilityInfo>,
    /// ISO 4217 code of the limits.
    pub currency: String,
}

#[derive(Serialize, ToSchema)]
#[schema(as = Capability)]
pub struct CapabilityInfo {
    pub id: String,
    /// To run the instance, rather than to use it.
    pub administration: bool,
}

#[utoipa::path(get, operation_id = "listRoles", path = "/api/v1/admin/roles", tag = "roles",
    responses((status = 200, body = Roles), (status = 403, body = Problem)))]
pub async fn list(State(state): State<AppState>, Authed(ctx): Authed) -> ApiResult<Json<Roles>> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let v = Roles {
        roles: roles::list(&mut tx).await?,
        capabilities: Capability::ALL
            .iter()
            .map(|c| CapabilityInfo {
                id: c.as_str().into(),
                administration: c.administration(),
            })
            .collect(),
        currency: bragnan_agent::usage::instance_currency(&mut tx).await?,
    };
    tx.commit().await.map_err(db_err)?;
    Ok(Json(v))
}

/// Adds a role of the instance. It cannot allow more than the caller's own role (`403`, field
/// `capabilities`, code `role_above_yours`).
#[utoipa::path(post, operation_id = "createRole", path = "/api/v1/admin/roles", tag = "roles", request_body = RoleInput,
    responses((status = 201, body = Role), (status = 403, body = Problem), (status = 422, body = Problem)))]
pub async fn create(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Json(input): Json<RoleInput>,
) -> ApiResult<(StatusCode, Json<Role>)> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let role = roles::create(&mut tx, ctx.scope(), &input).await?;
    tx.commit().await.map_err(db_err)?;
    Ok((StatusCode::CREATED, Json(role)))
}

/// Replaces a role of the instance; it applies at once to everyone who has it. The provided roles
/// cannot change (`409`, code `provided`), nor can the caller's own.
#[utoipa::path(put, operation_id = "updateRole", path = "/api/v1/admin/roles/{id}", tag = "roles",
    params(("id" = Uuid, Path)), request_body = RoleInput,
    responses((status = 200, body = Role), (status = 403, body = Problem), (status = 404, body = Problem),
              (status = 409, body = Problem), (status = 422, body = Problem)))]
pub async fn update(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
    Json(input): Json<RoleInput>,
) -> ApiResult<Json<Role>> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let role = roles::update(&mut tx, ctx.scope(), id, &input).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(Json(role))
}

/// Deletes a role nobody has and no open invitation gives (`409`, code `in_use`).
#[utoipa::path(delete, operation_id = "deleteRole", path = "/api/v1/admin/roles/{id}", tag = "roles",
    params(("id" = Uuid, Path)),
    responses((status = 204), (status = 403, body = Problem), (status = 404, body = Problem), (status = 409, body = Problem)))]
pub async fn remove(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
) -> ApiResult<StatusCode> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    roles::delete(&mut tx, ctx.scope(), id).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize, ToSchema)]
pub struct AccountRole {
    /// One of `listRoles` that the caller may give (`givable`).
    pub role_id: Uuid,
}

/// Gives an account another role, at once. Refused for one's own account (`self`), for someone who
/// may do more than the caller (`above_you`), and for a role that allows more (`role_above_yours`).
#[utoipa::path(put, operation_id = "setAccountRole", path = "/api/v1/admin/users/{id}/role", tag = "roles",
    params(("id" = Uuid, Path)), request_body = AccountRole,
    responses((status = 200, body = Account), (status = 403, body = Problem), (status = 404, body = Problem),
              (status = 422, body = Problem)))]
pub async fn give(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
    Json(b): Json<AccountRole>,
) -> ApiResult<Json<Account>> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    roles::give(&mut tx, ctx.scope(), id, b.role_id).await?;
    let account = accounts::get(&mut tx, id).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(Json(account))
}
