//! Choosing a model per message (ADR-0076): the models a person may choose, their kept choice,
//! and who may choose, for the instance (administrators) and for each shared space (its owners
//! and administrators). The performance models for code are switched here too. None of this
//! changes from the chat: the settings catalog only describes it.

use axum::{
    Json,
    extract::{Path, Query, State},
    http::StatusCode,
};
use bragnan_agent::model_choice::{self, Choosable, Gate, Policy, Refusal};
use bragnan_agent::routing;
use bragnan_core::Error;
use bragnan_db::{Scope, Tx, db_err, sqlx};
use bragnan_providers::{CanThink, ProviderKind};
use serde::{Deserialize, Serialize};
use utoipa::{IntoParams, ToSchema};
use uuid::Uuid;

use crate::{
    auth::Authed,
    error::{ApiResult, Problem},
    state::AppState,
};

#[derive(Deserialize, IntoParams)]
pub struct PlaceQuery {
    /// The space the person is working in (the one open in the app); defaults to their personal
    /// space, which follows the instance's setting.
    pub workspace_id: Option<Uuid>,
}

#[derive(Serialize, ToSchema)]
pub struct ChoosableModelDto {
    pub provider_id: Uuid,
    pub provider_label: String,
    pub provider_kind: String,
    /// Lent to everyone by an administrator.
    pub shared: bool,
    pub model: String,
    /// Whether it reads pictures; null when its provider does not say.
    pub sees: Option<bool>,
    /// The day its service stops it, when it says it.
    #[schema(format = Date)]
    pub ends: Option<String>,
    /// Null when nothing is known of it.
    pub thinking: Option<CanThinkDto>,
}

/// What asking a model to think less or more would change (ADR-0170).
#[derive(Serialize, ToSchema)]
pub struct CanThinkDto {
    /// It can think less than it usually does.
    pub quick: bool,
    /// It can think more than it usually does.
    pub deep: bool,
}

impl From<CanThink> for CanThinkDto {
    fn from(CanThink { quick, deep }: CanThink) -> Self {
        CanThinkDto { quick, deep }
    }
}

#[derive(Serialize, ToSchema)]
pub struct ThinkingChoiceDto {
    /// The instance lets people choose.
    pub allowed: bool,
    /// The model that answers with the person's settings, when they chose none.
    pub usual: Option<CanThinkDto>,
}

impl From<Choosable> for ChoosableModelDto {
    fn from(c: Choosable) -> Self {
        ChoosableModelDto {
            provider_id: c.provider_id,
            provider_label: c.provider_label,
            provider_kind: c.provider_kind,
            shared: c.shared,
            model: c.model,
            sees: c.sees,
            ends: c.ends,
            thinking: c.thinking.map(Into::into),
        }
    }
}

#[derive(Serialize, ToSchema)]
pub struct KeptChoiceDto {
    pub provider_id: Uuid,
    /// Null when the provider is gone.
    pub provider_label: Option<String>,
    pub model: String,
    /// Why it cannot be used here, if it cannot: `model_choice_off`, `model_not_allowed`,
    /// `model_unavailable` or `model_unknown`.
    pub refused: Option<String>,
    /// Refused only by this space's setting: it still applies elsewhere. Otherwise the next
    /// message clears it and says so.
    pub refused_here_only: bool,
}

#[derive(Serialize, ToSchema)]
pub struct ModelChoiceDto {
    /// Choosing a model is allowed here.
    pub allowed: bool,
    /// Why it is not: `instance` (an administrator turned it off) or `workspace` (this space's
    /// owners did).
    pub off_by: Option<String>,
    /// The models that can be chosen here, by provider.
    pub models: Vec<ChoosableModelDto>,
    /// The person's choice for every message.
    pub kept: Option<KeptChoiceDto>,
    /// When the chosen model does not answer, another one does (a setting of the instance).
    pub failover: bool,
    /// How much a request thinks before it answers.
    pub thinking: ThinkingChoiceDto,
}

/// The place's settings; a space the person is not in is refused.
async fn place_gate(tx: &mut Tx, scope: Scope, place: Option<Uuid>) -> Result<Gate, Error> {
    let place = match place {
        Some(p) => p,
        None => sqlx::query_scalar("SELECT workspace_id FROM agents WHERE owner_user_id = $1")
            .bind(scope.user_id)
            .fetch_one(&mut **tx)
            .await
            .map_err(db_err)?,
    };
    match model_choice::gate(tx, place).await {
        Err(e) if e.kind == bragnan_core::ErrorKind::NotFound => Err(Error::field("workspace_id", "invalid")),
        other => other,
    }
}

/// What the settings of the instance say of the choice.
#[derive(Clone, Copy)]
struct Instance {
    failover: bool,
    thinking_choice: bool,
    /// Without any provider, the offline model answers (tests and demo).
    fake: bool,
}

impl Instance {
    fn of(state: &AppState) -> Self {
        Instance {
            failover: state.cfg.model_failover,
            thinking_choice: state.cfg.thinking_choice,
            fake: state.cfg.mode.allows_fake_providers(),
        }
    }
}

/// How much the first model of the person's settings can be asked to think.
async fn usual(tx: &mut Tx, scope: Scope, fake: bool) -> Result<Option<CanThink>, Error> {
    let own: Uuid = sqlx::query_scalar("SELECT workspace_id FROM agents WHERE owner_user_id = $1")
        .bind(scope.user_id)
        .fetch_one(&mut **tx)
        .await
        .map_err(db_err)?;
    Ok(match routing::choices(tx, scope, own).await?.main {
        Ok(Some(models)) => models.first().and_then(|c| c.provider.can_think(&c.model)),
        Ok(None) if fake => {
            bragnan_providers::thinking::by_name(ProviderKind::Fake, bragnan_providers::fake::MODEL)
                .map(|t| t.can())
        }
        _ => None,
    })
}

async fn view(
    tx: &mut Tx,
    scope: Scope,
    place: Option<Uuid>,
    Instance {
        failover,
        thinking_choice,
        fake,
    }: Instance,
) -> Result<ModelChoiceDto, Error> {
    let gate = place_gate(tx, scope, place).await?;
    let off = gate.off();
    let models = model_choice::choosable(tx, &gate).await?;
    let kept = match model_choice::kept(tx).await? {
        None => None,
        Some((provider_id, model)) => {
            let refusal = model_choice::check(tx, &gate, provider_id, &model).await?.err();
            let provider_label = bragnan_agent::providers::get(tx, provider_id)
                .await
                .ok()
                .map(|p| p.label);
            Some(KeptChoiceDto {
                provider_id,
                provider_label,
                model,
                refused: refusal.map(|r| r.code().to_string()),
                refused_here_only: refusal.is_some_and(Refusal::by_workspace),
            })
        }
    };
    Ok(ModelChoiceDto {
        allowed: off.is_none(),
        off_by: off.map(|r| if r.by_workspace() { "workspace" } else { "instance" }.to_string()),
        models: models.into_iter().map(Into::into).collect(),
        kept,
        failover,
        thinking: ThinkingChoiceDto {
            allowed: thinking_choice,
            usual: usual(tx, scope, fake).await?.map(Into::into),
        },
    })
}

#[utoipa::path(get, operation_id = "getModelChoice", path = "/api/v1/models/choice", tag = "billing",
    params(PlaceQuery),
    responses((status = 200, body = ModelChoiceDto), (status = 422, body = Problem)))]
pub async fn get_choice(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Query(q): Query<PlaceQuery>,
) -> ApiResult<Json<ModelChoiceDto>> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let v = view(&mut tx, ctx.scope(), q.workspace_id, Instance::of(&state)).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(Json(v))
}

#[derive(Deserialize, ToSchema)]
pub struct KeepChoiceRequest {
    pub provider_id: Uuid,
    pub model: String,
    /// The space the person is working in; its setting must allow the choice.
    pub workspace_id: Option<Uuid>,
}

#[utoipa::path(put, operation_id = "keepModelChoice", path = "/api/v1/models/choice", tag = "billing",
    request_body = KeepChoiceRequest,
    responses((status = 200, body = ModelChoiceDto), (status = 403, body = Problem), (status = 422, body = Problem)))]
pub async fn keep_choice(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Json(req): Json<KeepChoiceRequest>,
) -> ApiResult<Json<ModelChoiceDto>> {
    let scope = ctx.scope();
    let mut tx = state.db.scoped(scope).await?;
    let gate = place_gate(&mut tx, scope, req.workspace_id).await?;
    model_choice::set_kept(&mut tx, scope, &gate, req.provider_id, &req.model).await?;
    let v = view(&mut tx, scope, req.workspace_id, Instance::of(&state)).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(Json(v))
}

#[utoipa::path(delete, operation_id = "clearModelChoice", path = "/api/v1/models/choice", tag = "billing",
    responses((status = 204)))]
pub async fn clear_choice(State(state): State<AppState>, Authed(ctx): Authed) -> ApiResult<StatusCode> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    model_choice::clear_kept(&mut tx, None).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(StatusCode::NO_CONTENT)
}

// ── Who may choose ───────────────────────────────────────────────────────────

#[derive(Serialize, Deserialize, ToSchema)]
pub struct ModelChoicePolicyDto {
    /// `off` (nobody chooses), `all` (any model the person may use) or `list` (only `models`).
    pub mode: String,
    /// Model ids that may be chosen, through any provider the person may use (`list` only).
    #[serde(default)]
    pub models: Vec<String>,
}

impl From<Policy> for ModelChoicePolicyDto {
    fn from(p: Policy) -> Self {
        ModelChoicePolicyDto {
            mode: p.mode.as_str().into(),
            models: p.models,
        }
    }
}

#[derive(Serialize, ToSchema)]
pub struct ModelSettingsDto {
    /// Who may choose a model per message on this instance.
    pub choice: ModelChoicePolicyDto,
    /// Runs that write code move to the performance models.
    pub code_on_performance: bool,
    /// Someone here has performance models (their own, a space's, or the host's): without any,
    /// `code_on_performance` changes nothing.
    pub performance_configured: bool,
}

async fn settings_view(tx: &mut Tx) -> Result<ModelSettingsDto, Error> {
    Ok(ModelSettingsDto {
        choice: model_choice::instance_policy(tx).await?.into(),
        code_on_performance: routing::code_on_performance(tx).await?,
        performance_configured: routing::performance_configured(tx).await?,
    })
}

#[utoipa::path(get, operation_id = "getModelSettings", path = "/api/v1/admin/models/settings", tag = "billing",
    responses((status = 200, body = ModelSettingsDto), (status = 403, body = Problem)))]
pub async fn get_settings(
    State(state): State<AppState>,
    Authed(ctx): Authed,
) -> ApiResult<Json<ModelSettingsDto>> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let v = settings_view(&mut tx).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(Json(v))
}

#[utoipa::path(put, operation_id = "setInstanceModelChoice", path = "/api/v1/admin/models/choice", tag = "billing",
    request_body = ModelChoicePolicyDto,
    responses((status = 200, body = ModelSettingsDto), (status = 403, body = Problem), (status = 422, body = Problem)))]
pub async fn set_instance_choice(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Json(req): Json<ModelChoicePolicyDto>,
) -> ApiResult<Json<ModelSettingsDto>> {
    let policy = Policy::new(&req.mode, req.models)?;
    let mut tx = state.db.scoped(ctx.scope()).await?;
    model_choice::set_instance_policy(&mut tx, ctx.scope(), &policy).await?;
    let v = settings_view(&mut tx).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(Json(v))
}

#[derive(Deserialize, ToSchema)]
pub struct CodeOnPerformanceRequest {
    pub enabled: bool,
}

#[utoipa::path(put, operation_id = "setCodeOnPerformance", path = "/api/v1/admin/models/code", tag = "billing",
    request_body = CodeOnPerformanceRequest,
    responses((status = 200, body = ModelSettingsDto), (status = 403, body = Problem)))]
pub async fn set_code_on_performance(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Json(req): Json<CodeOnPerformanceRequest>,
) -> ApiResult<Json<ModelSettingsDto>> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    routing::set_code_on_performance(&mut tx, ctx.scope(), req.enabled).await?;
    let v = settings_view(&mut tx).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(Json(v))
}

#[derive(Serialize, ToSchema)]
pub struct WorkspaceModelChoiceDto {
    /// Who may choose a model per message for work in this space.
    pub choice: ModelChoicePolicyDto,
    /// The person may change it (the space's owners and administrators).
    pub can_manage: bool,
}

async fn workspace_view(tx: &mut Tx, id: Uuid) -> Result<WorkspaceModelChoiceDto, Error> {
    let policy = model_choice::workspace_policy(tx, id)
        .await?
        .ok_or_else(|| Error::field("workspace_id", "personal"))?;
    let role: Option<String> = sqlx::query_scalar("SELECT app_workspace_role($1)::text")
        .bind(id)
        .fetch_one(&mut **tx)
        .await
        .map_err(db_err)?;
    Ok(WorkspaceModelChoiceDto {
        choice: policy.into(),
        can_manage: matches!(role.as_deref(), Some("owner" | "admin")),
    })
}

#[utoipa::path(get, operation_id = "getWorkspaceModelChoice", path = "/api/v1/workspaces/{id}/model-choice", tag = "workspaces",
    params(("id" = Uuid, Path)),
    responses((status = 200, body = WorkspaceModelChoiceDto), (status = 404, body = Problem), (status = 422, body = Problem)))]
pub async fn get_workspace_choice(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<WorkspaceModelChoiceDto>> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let v = workspace_view(&mut tx, id).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(Json(v))
}

#[utoipa::path(put, operation_id = "setWorkspaceModelChoice", path = "/api/v1/workspaces/{id}/model-choice", tag = "workspaces",
    params(("id" = Uuid, Path)), request_body = ModelChoicePolicyDto,
    responses((status = 200, body = WorkspaceModelChoiceDto), (status = 403, body = Problem), (status = 404, body = Problem), (status = 422, body = Problem)))]
pub async fn set_workspace_choice(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
    Json(req): Json<ModelChoicePolicyDto>,
) -> ApiResult<Json<WorkspaceModelChoiceDto>> {
    let policy = Policy::new(&req.mode, req.models)?;
    let mut tx = state.db.scoped(ctx.scope()).await?;
    model_choice::set_workspace_policy(&mut tx, ctx.scope(), id, &policy).await?;
    let v = workspace_view(&mut tx, id).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(Json(v))
}
