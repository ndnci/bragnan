use axum::{Json, extract::State, http::StatusCode};
use bragnan_core::Error;
use bragnan_identity::workspace::{self, SharedKind};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;
use uuid::Uuid;

use crate::{
    auth::Authed,
    error::{ApiResult, Problem},
    state::AppState,
};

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
