use axum::{
    Json,
    extract::{Query, State},
    http::StatusCode,
};
use bragnan_core::Error;
use bragnan_identity::profile;
use bragnan_identity::workspace::{self, SharedKind};
use serde::{Deserialize, Serialize};
use utoipa::{IntoParams, ToSchema};
use uuid::Uuid;

use crate::{
    auth::Authed,
    error::{ApiResult, Problem},
    routes::me::WorkspaceDto,
    state::AppState,
};

/// How many a list shows before anything is typed, and the most it asks for at once.
const FIRST: i64 = 5;
const MOST: i64 = 20;
/// No name of a workspace is longer.
const LONGEST: usize = 200;

#[derive(Deserialize, IntoParams)]
pub struct FindWorkspaces {
    /// Words of the name; without them, the first ones.
    #[serde(default)]
    pub q: String,
    /// How many at most: 5 unless said, 20 at the most.
    pub limit: Option<i64>,
}

/// The workspaces of the caller, the personal one first, for a list that is searched as they type.
#[utoipa::path(get, operation_id = "findWorkspaces", path = "/api/v1/workspaces", tag = "workspaces", params(FindWorkspaces),
    responses((status = 200, body = Vec<WorkspaceDto>), (status = 422, body = Problem)))]
pub async fn find(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Query(query): Query<FindWorkspaces>,
) -> ApiResult<Json<Vec<WorkspaceDto>>> {
    if query.q.len() > LONGEST {
        return Err(Error::field("q", "too_long").into());
    }
    let limit = query.limit.unwrap_or(FIRST).clamp(1, MOST);
    let found = profile::find_workspaces(&state.db, ctx.scope(), &query.q, limit).await?;
    Ok(Json(found.into_iter().map(Into::into).collect()))
}

#[derive(Deserialize, ToSchema)]
pub struct CreateWorkspaceRequest {
    /// `family` or `team`.
    pub kind: String,
    pub name: String,
}

#[derive(Serialize, ToSchema)]
pub struct CreatedWorkspace {
    pub id: Uuid,
}

#[utoipa::path(post, operation_id = "createWorkspace", path = "/api/v1/workspaces", tag = "workspaces", request_body = CreateWorkspaceRequest,
    responses((status = 201, body = CreatedWorkspace), (status = 422, body = Problem)))]
pub async fn create(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Json(req): Json<CreateWorkspaceRequest>,
) -> ApiResult<(StatusCode, Json<CreatedWorkspace>)> {
    let kind = match req.kind.as_str() {
        "family" => SharedKind::Family,
        "team" => SharedKind::Team,
        _ => return Err(Error::field("kind", "unsupported").into()),
    };
    let id = workspace::create_shared(&state.db, ctx.scope(), kind, &req.name).await?;
    Ok((StatusCode::CREATED, Json(CreatedWorkspace { id })))
}
