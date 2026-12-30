//! What the assistant follows in one topic, or in one shared space (ADR-0257).

use std::collections::BTreeSet;

use axum::{
    Json,
    extract::{Path, State},
};
use bragnan_agent::guidance::{self, Guidance, Place, Wanted};
use bragnan_agent::model_choice::{self, Refusal};
use bragnan_core::Error;
use bragnan_db::{Scope, Tx, db_err, sqlx};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;
use uuid::Uuid;

use crate::{
    auth::Authed,
    error::{ApiResult, Problem},
    state::AppState,
};

#[derive(Serialize, ToSchema)]
#[schema(as = GuidanceView)]
pub struct GuidanceDto {
    #[serde(flatten)]
    pub guidance: Guidance,
    /// Why the model of the topic does not answer, when it does not: `model_choice_off`, `model_not_allowed`,
    /// `model_unavailable`, `model_unknown`…
    pub model_problem: Option<String>,
    /// The person may change it: always in their own topic, as an owner or administrator in a space.
    pub can_change: bool,
}

#[derive(Deserialize, ToSchema)]
#[schema(as = SetGuidance)]
pub struct SetRequest {
    /// The instructions; empty for none.
    pub words: String,
    /// Tools the assistant does without there.
    #[serde(default)]
    pub tools_off: Vec<String>,
    /// Files to refer to.
    #[serde(default)]
    pub files: Vec<Uuid>,
    /// The model that answers, with its provider; a topic only.
    pub provider_id: Option<Uuid>,
    pub model: Option<String>,
}

async fn view(tx: &mut Tx, place: Place) -> Result<GuidanceDto, Error> {
    let guidance = guidance::of(tx, place).await?;
    let can_change = match place {
        Place::Topic(_) => true,
        Place::Space(id) => {
            let role: Option<String> = sqlx::query_scalar("SELECT app_workspace_role($1)::text")
                .bind(id)
                .fetch_one(&mut **tx)
                .await
                .map_err(db_err)?;
            guidance::manages(role.as_deref())
        }
    };
    let model_problem = match (guidance.provider_id, guidance.model.as_deref()) {
        (Some(provider), Some(model)) => problem(tx, provider, model).await?,
        _ => None,
    };
    Ok(GuidanceDto {
        guidance,
        model_problem: model_problem.map(|r| r.code().to_owned()),
        can_change,
    })
}

async fn problem(tx: &mut Tx, provider: Uuid, model: &str) -> Result<Option<Refusal>, Error> {
    let own: Uuid =
        sqlx::query_scalar("SELECT id FROM workspaces WHERE kind = 'personal' AND created_by = app_user()")
            .fetch_one(&mut **tx)
            .await
            .map_err(db_err)?;
    let gate = model_choice::gate(tx, own).await?;
    Ok(model_choice::check(tx, &gate, provider, model).await?.err())
}

/// Sets what applies there. Only a tool the assistant has can be taken away; one that is gone since may stay on the list.
async fn put(state: &AppState, scope: Scope, place: Place, req: SetRequest) -> Result<GuidanceDto, Error> {
    let model = match (req.provider_id, req.model.map(|m| m.trim().to_owned())) {
        (Some(provider), Some(model)) if !model.is_empty() => Some((provider, model)),
        (None, None) => None,
        _ => return Err(Error::field("model", "invalid")),
    };
    let mut known: BTreeSet<String> = state
        .tools
        .defs()
        .filter(|d| !d.internal)
        .map(|d| d.name.to_owned())
        .collect();
    known.extend(
        bragnan_agent::tools::apps::tool_defs(&state.db, scope)
            .await?
            .iter()
            .map(|d| d.name.to_owned()),
    );
    let mut tx = state.db.scoped(scope).await?;
    known.extend(guidance::of(&mut tx, place).await?.tools_off);
    let wanted = Wanted {
        words: req.words,
        tools_off: req.tools_off,
        files: req.files,
        model,
    };
    guidance::set(&mut tx, scope, place, wanted, |t| known.contains(t)).await?;
    let v = view(&mut tx, place).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(v)
}

#[utoipa::path(get, operation_id = "getTopicGuidance", path = "/api/v1/memory/contexts/{id}/guidance", tag = "memory",
    params(("id" = Uuid, Path)),
    responses((status = 200, body = GuidanceDto), (status = 404, body = Problem)))]
pub async fn get_topic(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<GuidanceDto>> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    // Of a topic that is theirs: not found otherwise.
    bragnan_memory::contexts::get(&mut tx, id).await?;
    let v = view(&mut tx, Place::Topic(id)).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(Json(v))
}

#[utoipa::path(put, operation_id = "setTopicGuidance", path = "/api/v1/memory/contexts/{id}/guidance", tag = "memory",
    params(("id" = Uuid, Path)), request_body = SetRequest,
    responses((status = 200, body = GuidanceDto), (status = 404, body = Problem), (status = 409, body = Problem), (status = 422, body = Problem)))]
pub async fn set_topic(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
    Json(req): Json<SetRequest>,
) -> ApiResult<Json<GuidanceDto>> {
    Ok(Json(put(&state, ctx.scope(), Place::Topic(id), req).await?))
}

#[utoipa::path(get, operation_id = "getSpaceGuidance", path = "/api/v1/workspaces/{id}/guidance", tag = "workspaces",
    params(("id" = Uuid, Path)),
    responses((status = 200, body = GuidanceDto), (status = 404, body = Problem), (status = 422, body = Problem)))]
pub async fn get_space(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<GuidanceDto>> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let personal: Option<bool> = sqlx::query_scalar(
        "SELECT kind = 'personal' FROM workspaces WHERE id = $1 AND id = ANY (app_workspaces())",
    )
    .bind(id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(db_err)?;
    match personal {
        None => return Err(Error::not_found().into()),
        Some(true) => return Err(Error::field("workspace_id", "personal").into()),
        Some(false) => {}
    }
    let v = view(&mut tx, Place::Space(id)).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(Json(v))
}

#[utoipa::path(put, operation_id = "setSpaceGuidance", path = "/api/v1/workspaces/{id}/guidance", tag = "workspaces",
    params(("id" = Uuid, Path)), request_body = SetRequest,
    responses((status = 200, body = GuidanceDto), (status = 403, body = Problem), (status = 404, body = Problem), (status = 422, body = Problem)))]
pub async fn set_space(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
    Json(req): Json<SetRequest>,
) -> ApiResult<Json<GuidanceDto>> {
    Ok(Json(put(&state, ctx.scope(), Place::Space(id), req).await?))
}
