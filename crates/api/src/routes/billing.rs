//! Model profiles, prices, usage and budgets (ADR-0010).

use std::collections::HashMap;

use axum::{
    Json,
    extract::{Path, Query, State},
    http::StatusCode,
};
use bragnan_agent::{
    budgets::{self, Budget, BudgetInput, BudgetPatch, UsageDay},
    media_routes,
    routing::{self, Profile, Route, RouteOwner},
    usage::{self, NewPrice, Price, Unit},
};
use bragnan_core::Error;
use bragnan_core::error::ErrorKind;
use bragnan_db::{db_err, sqlx};
use bragnan_providers::ModelUse;
use serde::{Deserialize, Serialize};
use utoipa::{IntoParams, ToSchema};
use uuid::Uuid;

use crate::{
    auth::Authed,
    error::{ApiResult, Problem},
    state::AppState,
};

fn rfc3339(t: time::OffsetDateTime) -> String {
    t.format(&time::format_description::well_known::Rfc3339)
        .unwrap_or_default()
}

fn parse_profile(s: &str) -> Result<Profile, Error> {
    Profile::parse(s).ok_or_else(|| Error::field("profile", "invalid"))
}

// ── Profiles and routes ──────────────────────────────────────────────────────

#[derive(Serialize, ToSchema)]
pub struct RouteDto {
    pub profile: String,
    pub position: i16,
    pub provider_id: Uuid,
    pub model: String,
    /// The profile's light model for simple, read-only requests (position 0).
    pub light: bool,
    /// Set for a workspace's shared routes; absent for the user's own.
    pub workspace_id: Option<Uuid>,
}

impl From<Route> for RouteDto {
    fn from(r: Route) -> Self {
        RouteDto {
            profile: r.profile,
            position: r.position,
            provider_id: r.provider_id,
            model: r.model,
            light: r.light,
            workspace_id: r.workspace_id,
        }
    }
}

#[derive(Serialize, ToSchema)]
pub struct ModelProfilesDto {
    /// The user's own choice (`economical`, `balanced`, `performance`, `local_private`); null follows the workspace.
    pub profile: Option<String>,
    /// The profile used now.
    pub effective: String,
    /// The workspace's profile, used by those who follow it.
    pub workspace: String,
    /// The user's and their workspaces' ordered models per profile.
    pub routes: Vec<RouteDto>,
}

/// The space the user's own requests work in.
async fn personal_workspace(tx: &mut bragnan_db::Tx, scope: bragnan_db::Scope) -> Result<Uuid, Error> {
    sqlx::query_scalar("SELECT workspace_id FROM agents WHERE owner_user_id = $1")
        .bind(scope.user_id)
        .fetch_one(&mut **tx)
        .await
        .map_err(db_err)
}

async fn profiles_view(
    state: &AppState,
    ctx: &bragnan_identity::session::AuthContext,
) -> Result<ModelProfilesDto, Error> {
    let scope = ctx.scope();
    let mut tx = state.db.scoped(scope).await?;
    let personal = personal_workspace(&mut tx, scope).await?;
    let profile = routing::user_profile(&mut tx, scope).await?;
    let workspace = routing::workspace_profile(&mut tx, personal).await?;
    let routes = routing::list_routes(&mut tx).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(ModelProfilesDto {
        profile: profile.map(|p| p.as_str().into()),
        effective: profile.unwrap_or(workspace).as_str().into(),
        workspace: workspace.as_str().into(),
        routes: routes.into_iter().map(Into::into).collect(),
    })
}

#[utoipa::path(get, operation_id = "getModelProfiles", path = "/api/v1/models/profiles", tag = "billing",
    responses((status = 200, body = ModelProfilesDto)))]
pub async fn get_profiles(
    State(state): State<AppState>,
    Authed(ctx): Authed,
) -> ApiResult<Json<ModelProfilesDto>> {
    Ok(Json(profiles_view(&state, &ctx).await?))
}

#[derive(Deserialize, ToSchema)]
pub struct SetProfileRequest {
    /// Null follows the workspace's profile.
    pub profile: Option<String>,
}

#[utoipa::path(put, operation_id = "setModelProfile", path = "/api/v1/models/profile", tag = "billing",
    request_body = SetProfileRequest, responses((status = 200, body = ModelProfilesDto), (status = 422, body = Problem)))]
pub async fn set_profile(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Json(req): Json<SetProfileRequest>,
) -> ApiResult<Json<ModelProfilesDto>> {
    let profile = req.profile.as_deref().map(parse_profile).transpose()?;
    let mut tx = state.db.scoped(ctx.scope()).await?;
    routing::set_user_profile(&mut tx, ctx.scope(), profile).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(Json(profiles_view(&state, &ctx).await?))
}

#[derive(Deserialize, ToSchema)]
pub struct RouteModel {
    pub provider_id: Uuid,
    pub model: String,
}

#[derive(Deserialize, ToSchema)]
pub struct SetRoutesRequest {
    /// Ordered: the first is used, the next ones are fallbacks (at most 5). Empty clears the profile.
    pub models: Vec<RouteModel>,
    /// Optional lighter model for simple, read-only requests; the run switches to the ordered
    /// models as soon as it needs to act. Null removes it.
    pub light: Option<RouteModel>,
    /// Set the workspace's shared routes instead of your own (workspace owners and admins).
    pub workspace_id: Option<Uuid>,
}

#[utoipa::path(put, operation_id = "setModelRoutes", path = "/api/v1/models/profiles/{profile}/routes", tag = "billing",
    params(("profile" = String, Path)), request_body = SetRoutesRequest,
    responses((status = 200, body = ModelProfilesDto), (status = 403, body = Problem), (status = 422, body = Problem)))]
pub async fn set_routes(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(profile): Path<String>,
    Json(req): Json<SetRoutesRequest>,
) -> ApiResult<Json<ModelProfilesDto>> {
    let profile = parse_profile(&profile)?;
    let owner = req.workspace_id.map_or(RouteOwner::User, RouteOwner::Workspace);
    let models: Vec<(Uuid, String)> = req.models.into_iter().map(|m| (m.provider_id, m.model)).collect();
    let light = req.light.map(|m| (m.provider_id, m.model));
    let mut tx = state.db.scoped(ctx.scope()).await?;
    routing::set_routes(&mut tx, ctx.scope(), owner, profile, &models, light.as_ref()).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(Json(profiles_view(&state, &ctx).await?))
}

// ── What creates images, videos and sounds (ADR-0086) ────────────────────────

#[derive(Serialize, ToSchema)]
pub struct UseRouteDto {
    pub position: i16,
    pub provider_id: Uuid,
    pub model: String,
    /// Set for a workspace's shared models; absent for the user's own.
    pub workspace_id: Option<Uuid>,
}

#[derive(Serialize, ToSchema)]
pub struct ModelUseDto {
    /// `image`, `video`, `music`, `sound` or `speech`.
    #[serde(rename = "use")]
    pub makes: String,
    /// The user's and their workspaces' ordered models. Without any, `current` is chosen among the
    /// connected services.
    pub routes: Vec<UseRouteDto>,
    /// The service and the model used now for the user's own work.
    pub current: Option<CurrentMakerDto>,
    /// Services that make it exist, and the private profile keeps requests from going there.
    pub kept_private: bool,
}

#[derive(Serialize, ToSchema)]
pub struct CurrentMakerDto {
    pub provider_id: Uuid,
    pub model: String,
}

async fn uses_view(
    state: &AppState,
    ctx: &bragnan_identity::session::AuthContext,
) -> Result<Vec<ModelUseDto>, Error> {
    let scope = ctx.scope();
    let mut tx = state.db.scoped(scope).await?;
    let personal = personal_workspace(&mut tx, scope).await?;
    let routes = media_routes::list(&mut tx).await?;
    let mut out = Vec::new();
    for makes in ModelUse::CREATING {
        let m = media_routes::makers(&mut tx, scope, personal, makes).await?;
        out.push(ModelUseDto {
            makes: makes.as_str().into(),
            routes: routes
                .iter()
                .filter(|r| r.makes == makes.as_str())
                .map(|r| UseRouteDto {
                    position: r.position,
                    provider_id: r.provider_id,
                    model: r.model.clone(),
                    workspace_id: r.workspace_id,
                })
                .collect(),
            current: m.first.into_iter().next().map(|c| CurrentMakerDto {
                provider_id: c.provider.id,
                model: c.model,
            }),
            kept_private: m.kept_private,
        });
    }
    tx.commit().await.map_err(db_err)?;
    Ok(out)
}

/// What creates images, videos, music, sound effects and speech, and which models were chosen.
#[utoipa::path(get, operation_id = "listModelUses", path = "/api/v1/models/uses", tag = "billing",
    responses((status = 200, body = Vec<ModelUseDto>)))]
pub async fn list_uses(
    State(state): State<AppState>,
    Authed(ctx): Authed,
) -> ApiResult<Json<Vec<ModelUseDto>>> {
    Ok(Json(uses_view(&state, &ctx).await?))
}

#[derive(Deserialize, ToSchema)]
pub struct SetUseRoutesRequest {
    /// Ordered: the first is used, the next ones when it fails (at most 5). Empty goes back to the
    /// automatic choice.
    pub models: Vec<RouteModel>,
    /// Set the workspace's shared models instead of your own (workspace owners and admins).
    pub workspace_id: Option<Uuid>,
}

/// Chooses the models that create one kind of thing: `image`, `video`, `music`, `sound` or
/// `speech`.
#[utoipa::path(put, operation_id = "setModelUseRoutes", path = "/api/v1/models/uses/{use}/routes", tag = "billing",
    params(("use" = String, Path)), request_body = SetUseRoutesRequest,
    responses((status = 200, body = Vec<ModelUseDto>), (status = 403, body = Problem), (status = 422, body = Problem)))]
pub async fn set_use_routes(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(makes): Path<String>,
    Json(req): Json<SetUseRoutesRequest>,
) -> ApiResult<Json<Vec<ModelUseDto>>> {
    let makes = ModelUse::parse(&makes).ok_or_else(|| Error::field("use", "invalid"))?;
    let owner = req.workspace_id.map_or(RouteOwner::User, RouteOwner::Workspace);
    let models: Vec<(Uuid, String)> = req.models.into_iter().map(|m| (m.provider_id, m.model)).collect();
    let mut tx = state.db.scoped(ctx.scope()).await?;
    media_routes::set(&mut tx, ctx.scope(), owner, makes, &models).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(Json(uses_view(&state, &ctx).await?))
}

// ── Prices ───────────────────────────────────────────────────────────────────

#[derive(Serialize, ToSchema)]
pub struct PriceDto {
    pub id: Uuid,
    pub provider_id: Uuid,
    pub model: String,
    pub currency: String,
    /// Millionths of the currency unit per million tokens.
    pub input_per_mtok: i64,
    pub output_per_mtok: i64,
    pub cached_input_per_mtok: Option<i64>,
    /// Writing to the provider's prompt cache, when billed apart (null: as normal input).
    pub cache_write_per_mtok: Option<i64>,
    /// What else is billed, for a model that creates: `image`, `second`, `file` or
    /// `thousand_characters` (ADR-0086).
    pub unit: Option<String>,
    /// Millionths of the currency unit for one unit.
    pub per_unit: Option<i64>,
    #[schema(format = DateTime)]
    pub effective_from: String,
    pub note: Option<String>,
}

impl From<Price> for PriceDto {
    fn from(p: Price) -> Self {
        PriceDto {
            id: p.id,
            provider_id: p.provider_id,
            model: p.model,
            currency: p.currency,
            input_per_mtok: p.input_per_mtok,
            output_per_mtok: p.output_per_mtok,
            cached_input_per_mtok: p.cached_input_per_mtok,
            cache_write_per_mtok: p.cache_write_per_mtok,
            unit: p.unit,
            per_unit: p.per_unit,
            effective_from: rfc3339(p.effective_from),
            note: p.note,
        }
    }
}

#[utoipa::path(get, operation_id = "listModelPrices", path = "/api/v1/models/prices", tag = "billing",
    responses((status = 200, body = Vec<PriceDto>)))]
pub async fn list_prices(
    State(state): State<AppState>,
    Authed(ctx): Authed,
) -> ApiResult<Json<Vec<PriceDto>>> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let rows = usage::list_prices(&mut tx).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(Json(rows.into_iter().map(Into::into).collect()))
}

#[derive(Deserialize, ToSchema)]
pub struct NewPriceRequest {
    pub provider_id: Uuid,
    pub model: String,
    pub input_per_mtok: i64,
    pub output_per_mtok: i64,
    pub cached_input_per_mtok: Option<i64>,
    /// Writing to the provider's prompt cache, when billed apart (null: as normal input).
    pub cache_write_per_mtok: Option<i64>,
    /// What else is billed, for a model that creates: `image`, `second`, `file` or
    /// `thousand_characters`. Given with `per_unit`, or not at all.
    pub unit: Option<String>,
    /// Millionths of the currency unit for one unit.
    pub per_unit: Option<i64>,
    /// Defaults to now. A later price replaces an earlier one from its date on.
    #[schema(format = DateTime)]
    pub effective_from: Option<String>,
    pub note: Option<String>,
}

#[utoipa::path(post, operation_id = "addModelPrice", path = "/api/v1/models/prices", tag = "billing",
    request_body = NewPriceRequest,
    responses((status = 201, body = PriceDto), (status = 403, body = Problem), (status = 422, body = Problem)))]
pub async fn add_price(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Json(req): Json<NewPriceRequest>,
) -> ApiResult<(StatusCode, Json<PriceDto>)> {
    let effective_from = req
        .effective_from
        .as_deref()
        .map(|s| time::OffsetDateTime::parse(s, &time::format_description::well_known::Rfc3339))
        .transpose()
        .map_err(|_| Error::field("effective_from", "invalid"))?;
    let per_unit = match (req.unit.as_deref(), req.per_unit) {
        (None, None) => None,
        (Some(unit), Some(price)) => Some((
            Unit::parse(unit).ok_or_else(|| Error::field("unit", "invalid"))?,
            price,
        )),
        (None, Some(_)) => return Err(Error::field("unit", "required").into()),
        (Some(_), None) => return Err(Error::field("per_unit", "required").into()),
    };
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let p = usage::add_price(
        &mut tx,
        ctx.scope(),
        NewPrice {
            provider_id: req.provider_id,
            model: req.model,
            input_per_mtok: req.input_per_mtok,
            output_per_mtok: req.output_per_mtok,
            cached_input_per_mtok: req.cached_input_per_mtok,
            cache_write_per_mtok: req.cache_write_per_mtok,
            per_unit,
            effective_from,
            note: req.note,
        },
    )
    .await?;
    tx.commit().await.map_err(db_err)?;
    Ok((StatusCode::CREATED, Json(p.into())))
}

#[utoipa::path(delete, operation_id = "deleteModelPrice", path = "/api/v1/models/prices/{id}", tag = "billing",
    params(("id" = Uuid, Path)), responses((status = 204), (status = 403, body = Problem), (status = 404, body = Problem)))]
pub async fn delete_price(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
) -> ApiResult<StatusCode> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    usage::delete_price(&mut tx, id).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(StatusCode::NO_CONTENT)
}

// ── Budgets and usage ────────────────────────────────────────────────────────

#[derive(Serialize, ToSchema)]
pub struct BudgetDto {
    pub id: Uuid,
    /// `instance`, `workspace`, `user` or `agent`.
    pub scope: String,
    pub workspace_id: Option<Uuid>,
    pub user_id: Option<Uuid>,
    pub agent_id: Option<Uuid>,
    /// `day`, `week`, `month` (UTC) or `total`.
    pub period: String,
    /// Millionths of the instance currency.
    pub limit_micros: Option<i64>,
    pub limit_tokens: Option<i64>,
    pub alert_percent: i16,
    pub hard_stop: bool,
    /// Set by an administrator: only administrators can change it.
    pub set_by_admin: bool,
    pub spent_micros: i64,
    pub spent_tokens: i64,
    #[schema(format = DateTime)]
    pub period_start: String,
    /// Whether the caller may change or remove it.
    pub editable: bool,
    /// Whether it limits the caller. Administrators also see the limits of others.
    pub applies_to_you: bool,
    /// Name of the workspace or of the person it limits, when that is not the caller.
    pub subject: Option<String>,
}

#[derive(Serialize, ToSchema)]
pub struct BudgetsDto {
    pub currency: String,
    pub budgets: Vec<BudgetDto>,
}

async fn budgets_view(
    state: &AppState,
    ctx: &bragnan_identity::session::AuthContext,
) -> Result<BudgetsDto, Error> {
    let scope = ctx.scope();
    let mut tx = state.db.scoped(scope).await?;
    let currency = usage::instance_currency(&mut tx).await?;
    let rows = budgets::list(&mut tx).await?;
    let workspaces: Vec<(Uuid, bool)> =
        sqlx::query_as("SELECT workspace_id, role IN ('owner', 'admin') FROM memberships WHERE user_id = $1")
            .bind(scope.user_id)
            .fetch_all(&mut *tx)
            .await
            .map_err(db_err)?;
    let names: HashMap<Uuid, String> = sqlx::query_as(
        "SELECT b.id, coalesce(w.name, u.display_name) FROM budgets b
         LEFT JOIN workspaces w ON w.id = b.workspace_id
         LEFT JOIN agents a ON a.id = b.agent_id
         LEFT JOIN users u ON u.id = coalesce(b.user_id, a.owner_user_id) AND u.id <> $1
         WHERE coalesce(w.name, u.display_name) IS NOT NULL",
    )
    .bind(scope.user_id)
    .fetch_all(&mut *tx)
    .await
    .map_err(db_err)?
    .into_iter()
    .collect();
    let own_agent: Option<Uuid> = sqlx::query_scalar("SELECT id FROM agents WHERE owner_user_id = $1")
        .bind(scope.user_id)
        .fetch_optional(&mut *tx)
        .await
        .map_err(db_err)?;
    tx.commit().await.map_err(db_err)?;
    let editable = |b: &Budget| {
        ctx.is_instance_admin
            || (!b.set_by_admin
                && match b.scope.as_str() {
                    "workspace" => b.workspace_id.is_some_and(|w| workspaces.contains(&(w, true))),
                    "user" => b.user_id == Some(scope.user_id),
                    "agent" => b.agent_id.is_some() && b.agent_id == own_agent,
                    _ => false,
                })
    };
    let applies = |b: &Budget| match b.scope.as_str() {
        "instance" => true,
        "workspace" => workspaces.iter().any(|(w, _)| Some(*w) == b.workspace_id),
        "user" => b.user_id == Some(scope.user_id),
        _ => b.agent_id.is_some() && b.agent_id == own_agent,
    };
    Ok(BudgetsDto {
        currency,
        budgets: rows
            .into_iter()
            .map(|b| BudgetDto {
                editable: editable(&b),
                applies_to_you: applies(&b),
                subject: names.get(&b.id).cloned(),
                id: b.id,
                scope: b.scope,
                workspace_id: b.workspace_id,
                user_id: b.user_id,
                agent_id: b.agent_id,
                period: b.period,
                limit_micros: b.limit_micros,
                limit_tokens: b.limit_tokens,
                alert_percent: b.alert_percent,
                hard_stop: b.hard_stop,
                set_by_admin: b.set_by_admin,
                spent_micros: b.spent_micros,
                spent_tokens: b.spent_tokens,
                period_start: rfc3339(b.period_start),
            })
            .collect(),
    })
}

#[utoipa::path(get, operation_id = "listBudgets", path = "/api/v1/budgets", tag = "billing",
    responses((status = 200, body = BudgetsDto)))]
pub async fn list_budgets(State(state): State<AppState>, Authed(ctx): Authed) -> ApiResult<Json<BudgetsDto>> {
    Ok(Json(budgets_view(&state, &ctx).await?))
}

#[derive(Deserialize, ToSchema)]
pub struct NewBudgetRequest {
    pub scope: String,
    pub workspace_id: Option<Uuid>,
    /// Administrators only: put a limit on another user.
    pub user_id: Option<Uuid>,
    pub period: String,
    pub limit_micros: Option<i64>,
    pub limit_tokens: Option<i64>,
    pub alert_percent: Option<i16>,
    pub hard_stop: Option<bool>,
}

#[utoipa::path(post, operation_id = "createBudget", path = "/api/v1/budgets", tag = "billing",
    request_body = NewBudgetRequest,
    responses((status = 201, body = BudgetsDto), (status = 403, body = Problem), (status = 422, body = Problem)))]
pub async fn create_budget(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Json(req): Json<NewBudgetRequest>,
) -> ApiResult<(StatusCode, Json<BudgetsDto>)> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    budgets::create(
        &mut tx,
        ctx.scope(),
        ctx.is_instance_admin,
        BudgetInput {
            scope: req.scope,
            workspace_id: req.workspace_id,
            user_id: req.user_id,
            period: req.period,
            limit_micros: req.limit_micros,
            limit_tokens: req.limit_tokens,
            alert_percent: req.alert_percent,
            hard_stop: req.hard_stop,
        },
    )
    .await?;
    tx.commit().await.map_err(db_err)?;
    Ok((StatusCode::CREATED, Json(budgets_view(&state, &ctx).await?)))
}

/// Distinguishes a missing field from an explicit `null` (which removes a limit).
fn double_option<'de, D, T>(d: D) -> Result<Option<Option<T>>, D::Error>
where
    D: serde::Deserializer<'de>,
    T: Deserialize<'de>,
{
    Option::<T>::deserialize(d).map(Some)
}

#[derive(Deserialize, ToSchema)]
pub struct BudgetPatchRequest {
    pub period: Option<String>,
    /// `null` removes the money limit.
    #[serde(default, deserialize_with = "double_option")]
    #[schema(value_type = Option<i64>)]
    pub limit_micros: Option<Option<i64>>,
    /// `null` removes the token limit.
    #[serde(default, deserialize_with = "double_option")]
    #[schema(value_type = Option<i64>)]
    pub limit_tokens: Option<Option<i64>>,
    pub alert_percent: Option<i16>,
    pub hard_stop: Option<bool>,
}

#[utoipa::path(patch, operation_id = "updateBudget", path = "/api/v1/budgets/{id}", tag = "billing",
    params(("id" = Uuid, Path)), request_body = BudgetPatchRequest,
    responses((status = 200, body = BudgetsDto), (status = 403, body = Problem), (status = 404, body = Problem), (status = 422, body = Problem)))]
pub async fn update_budget(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
    Json(req): Json<BudgetPatchRequest>,
) -> ApiResult<Json<BudgetsDto>> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    budgets::update(
        &mut tx,
        id,
        BudgetPatch {
            period: req.period,
            limit_micros: req.limit_micros,
            limit_tokens: req.limit_tokens,
            alert_percent: req.alert_percent,
            hard_stop: req.hard_stop,
        },
    )
    .await?;
    tx.commit().await.map_err(db_err)?;
    Ok(Json(budgets_view(&state, &ctx).await?))
}

#[utoipa::path(delete, operation_id = "deleteBudget", path = "/api/v1/budgets/{id}", tag = "billing",
    params(("id" = Uuid, Path)),
    responses((status = 200, body = BudgetsDto), (status = 403, body = Problem), (status = 404, body = Problem)))]
pub async fn delete_budget(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<BudgetsDto>> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    budgets::delete(&mut tx, id).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(Json(budgets_view(&state, &ctx).await?))
}

#[derive(Deserialize, IntoParams)]
pub struct UsageQuery {
    /// 1–366, default 30.
    pub days: Option<i64>,
}

#[derive(Serialize, ToSchema)]
pub struct UsageDayDto {
    #[schema(format = Date)]
    pub day: String,
    pub model: String,
    pub calls: i64,
    pub tokens_in: i64,
    pub tokens_out: i64,
    pub cached_tokens: i64,
    pub reasoning_tokens: i64,
    /// Known costs only; see `unpriced_calls`.
    pub cost_micros: i64,
    /// Calls without a known price (cost unknown, not zero).
    pub unpriced_calls: i64,
    /// Calls whose tokens were estimated because the provider reported none.
    pub estimated_calls: i64,
}

impl From<UsageDay> for UsageDayDto {
    fn from(u: UsageDay) -> Self {
        UsageDayDto {
            day: u.day.to_string(),
            model: u.model,
            calls: u.calls,
            tokens_in: u.tokens_in,
            tokens_out: u.tokens_out,
            cached_tokens: u.cached_tokens,
            reasoning_tokens: u.reasoning_tokens,
            cost_micros: u.cost_micros,
            unpriced_calls: u.unpriced_calls,
            estimated_calls: u.estimated_calls,
        }
    }
}

#[utoipa::path(get, operation_id = "getUsage", path = "/api/v1/usage", tag = "billing", params(UsageQuery),
    responses((status = 200, body = Vec<UsageDayDto>)))]
pub async fn usage_days(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Query(q): Query<UsageQuery>,
) -> ApiResult<Json<Vec<UsageDayDto>>> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let rows = budgets::usage_by_day(&mut tx, ctx.scope(), q.days.unwrap_or(30)).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(Json(rows.into_iter().map(Into::into).collect()))
}

#[derive(Deserialize, ToSchema)]
pub struct CurrencyRequest {
    /// ISO 4217 code, e.g. `EUR`. Existing prices keep their currency and stop counting until re-entered.
    pub currency: String,
}

#[utoipa::path(put, operation_id = "setInstanceCurrency", path = "/api/v1/admin/currency", tag = "billing",
    request_body = CurrencyRequest,
    responses((status = 200, body = BudgetsDto), (status = 403, body = Problem), (status = 422, body = Problem)))]
pub async fn set_currency(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Json(req): Json<CurrencyRequest>,
) -> ApiResult<Json<BudgetsDto>> {
    let c = req.currency.trim().to_ascii_uppercase();
    if c.len() != 3 || !c.chars().all(|ch| ch.is_ascii_uppercase()) {
        return Err(Error::field("currency", "invalid").into());
    }
    if !ctx.is_instance_admin {
        return Err(Error::new(ErrorKind::Forbidden, "Only instance administrators can do this.").into());
    }
    let mut tx = state.db.scoped(ctx.scope()).await?;
    sqlx::query("SELECT set_instance_currency($1)")
        .bind(&c)
        .execute(&mut *tx)
        .await
        .map_err(db_err)?;
    tx.commit().await.map_err(db_err)?;
    Ok(Json(budgets_view(&state, &ctx).await?))
}
