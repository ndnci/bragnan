//! Administration: models that run on this server (ADR-0087). Everything here is an
//! administrator's; what people see of it is the shared provider **This server**.

use axum::{
    Json,
    extract::{Path, Query, State},
    http::StatusCode,
};
use bragnan_agent::local_models::{self, LocalModels, Places, Removal, Status};
use bragnan_core::error::{Error, ErrorKind};
use bragnan_db::{audit, db_err, sqlx};
use bragnan_identity::session::AuthContext;
use bragnan_local_models::catalog::{self, CatalogModel, Use};
use bragnan_local_models::machine::{Assessment, Rating};
use bragnan_local_models::settings::{ModelSettings, ServiceSettings};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use utoipa::{IntoParams, ToSchema};
use uuid::Uuid;

use crate::{
    auth::Authed,
    error::{ApiResult, Problem},
    state::AppState,
};

#[derive(Serialize, ToSchema)]
pub struct LocalModelsView {
    /// The part that runs models is installed on this server.
    pub installed: bool,
    /// What it has and what it is doing; absent while it does not answer (it may be starting).
    pub status: Option<Status>,
    /// Models in the catalog.
    pub catalog: usize,
    /// The provider these models make up, once one is installed.
    pub provider_id: Option<Uuid>,
    /// The model it answers messages with when nobody chose one.
    pub default_model: Option<String>,
}

fn admin_only(ctx: &AuthContext) -> Result<(), Error> {
    if ctx.is_instance_admin {
        Ok(())
    } else {
        Err(Error::forbidden())
    }
}

fn service(state: &AppState) -> Result<&LocalModels, Error> {
    state.local_models.as_ref().ok_or_else(|| {
        Error::new(
            ErrorKind::Conflict,
            "Models cannot run on this server yet: install that part in Administration → Local models.",
        )
    })
}

async fn record(
    state: &AppState,
    ctx: &AuthContext,
    action: &str,
    name: Option<&str>,
    metadata: Value,
) -> Result<(), Error> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    audit(&mut tx, local_models::record(action, ctx.scope(), name, metadata)).await?;
    tx.commit().await.map_err(db_err)
}

async fn view(state: &AppState, ctx: &AuthContext) -> Result<LocalModelsView, Error> {
    let status = match &state.local_models {
        Some(m) => match m.status(&state.db).await {
            Ok(s) => Some(s),
            Err(e) if e.kind == ErrorKind::Unavailable => None,
            Err(e) => return Err(e),
        },
        None => None,
    };
    let provider: Option<(Uuid, Option<String>)> = sqlx::query_as(
        "SELECT id, default_model FROM model_providers
          WHERE tenant_id = $1 AND kind = 'local_models' AND enabled",
    )
    .bind(ctx.tenant_id)
    .fetch_optional(state.db.system())
    .await
    .map_err(db_err)?;
    let (provider_id, default_model) = provider.map_or((None, None), |(id, m)| (Some(id), m));
    Ok(LocalModelsView {
        installed: state.local_models.is_some(),
        status,
        catalog: catalog::catalog().len(),
        provider_id,
        default_model,
    })
}

/// Whether models can run on this server, what it has, what is installed and being installed.
#[utoipa::path(get, operation_id = "getLocalModels", path = "/api/v1/admin/local-models", tag = "local-models",
    responses((status = 200, body = LocalModelsView), (status = 403, body = Problem)))]
pub async fn get(State(state): State<AppState>, Authed(ctx): Authed) -> ApiResult<Json<LocalModelsView>> {
    admin_only(&ctx)?;
    Ok(Json(view(&state, &ctx).await?))
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum CatalogSort {
    /// What runs well here first, the most capable before the others; then what runs slowly or
    /// tightly, then what cannot run.
    #[default]
    Suggested,
    Smallest,
    Largest,
    Name,
}

#[derive(Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct CatalogQuery {
    /// Only the models for this use.
    #[serde(rename = "use")]
    #[param(rename = "use")]
    pub wanted: Option<Use>,
    /// Words of their name, description, license or size.
    #[serde(default)]
    pub q: String,
    /// Only what this server can run, also slowly.
    #[serde(default)]
    pub fits: bool,
    #[serde(default)]
    #[param(inline)]
    pub sort: CatalogSort,
    #[serde(default)]
    pub offset: usize,
    /// 1 to 100, 24 when absent.
    pub limit: Option<usize>,
}

#[derive(Serialize, ToSchema)]
pub struct LocalCatalogModel {
    pub id: String,
    pub uses: Vec<Use>,
    /// Bytes to download.
    pub size: u64,
    /// How large the model is, as its publisher says it (`8B`).
    pub params: Option<String>,
    /// How its numbers are rounded to take less room (`Q4_K_M`).
    pub quant: Option<String>,
    pub license: Option<String>,
    /// Its license forbids commercial use.
    pub noncommercial: bool,
    /// Published without the training that makes it refuse harmful requests.
    pub unfiltered: bool,
    /// Its engine is downloaded with it, gigabytes more.
    pub heavy: bool,
    pub page: Option<String>,
    /// One sentence of its publisher, in English.
    pub about: Option<String>,
    pub assessment: Assessment,
}

#[derive(Serialize, ToSchema)]
pub struct LocalCatalogPage {
    pub models: Vec<LocalCatalogModel>,
    /// How many there are in all for this search.
    pub total: usize,
}

fn suggested(m: &CatalogModel, a: &Assessment) -> (Rating, bool, i128) {
    let size = i128::from(m.size);
    (
        a.rating,
        m.unfiltered,
        // The largest that runs well is the most capable; among the others, the smallest suffers least.
        if a.rating == Rating::Suited { -size } else { size },
    )
}

/// The models that can be installed, with how well this server runs each.
#[utoipa::path(get, operation_id = "listLocalModelCatalog", path = "/api/v1/admin/local-models/catalog",
    tag = "local-models", params(CatalogQuery),
    responses((status = 200, body = LocalCatalogPage), (status = 403, body = Problem), (status = 409, body = Problem)))]
pub async fn list_catalog(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Query(q): Query<CatalogQuery>,
) -> ApiResult<Json<LocalCatalogPage>> {
    admin_only(&ctx)?;
    let machine = service(&state)?.machine().await?;
    let mut found: Vec<(&CatalogModel, Assessment)> = catalog::search(q.wanted, &q.q)
        .map(|m| (m, machine.assess(&m.needs(), false)))
        .filter(|(_, a)| !q.fits || a.rating != Rating::CannotRun)
        .collect();
    match q.sort {
        CatalogSort::Suggested => found.sort_by_cached_key(|(m, a)| suggested(m, a)),
        CatalogSort::Smallest => found.sort_by_key(|(m, _)| m.size),
        CatalogSort::Largest => found.sort_by_key(|(m, _)| std::cmp::Reverse(m.size)),
        CatalogSort::Name => {}
    }
    let total = found.len();
    let models = found
        .into_iter()
        .skip(q.offset)
        .take(q.limit.unwrap_or(24).clamp(1, 100))
        .map(|(m, assessment)| LocalCatalogModel {
            id: m.id.clone(),
            uses: m.uses.clone(),
            size: m.size,
            params: m.params.clone(),
            quant: m.quant.clone(),
            license: m.license.clone(),
            noncommercial: m.noncommercial,
            unfiltered: m.unfiltered,
            heavy: m.heavy,
            page: m.page.clone(),
            about: m.about.clone(),
            assessment,
        })
        .collect();
    Ok(Json(LocalCatalogPage { models, total }))
}

/// One of the two.
#[derive(Deserialize, ToSchema)]
pub struct InstallLocalModel {
    /// A model of the catalog, by its id.
    pub id: Option<String>,
    /// Another model, by its address on Hugging Face (`owner/model`, its page or one of its files).
    pub address: Option<String>,
}

/// Downloads a model to this server, in the background, one at a time. Refused with a code on
/// `model` when this server cannot run it: `disk_low`, `memory_low` or `gpu_needed`. Asking again
/// changes nothing while it downloads and starts again after a failure.
#[utoipa::path(post, operation_id = "installLocalModel", path = "/api/v1/admin/local-models/models",
    tag = "local-models", request_body = InstallLocalModel,
    responses((status = 202, body = LocalModelsView), (status = 403, body = Problem), (status = 404, body = Problem),
              (status = 409, body = Problem), (status = 422, body = Problem)))]
pub async fn install(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Json(req): Json<InstallLocalModel>,
) -> ApiResult<(StatusCode, Json<LocalModelsView>)> {
    admin_only(&ctx)?;
    let models = service(&state)?;
    let name = match (req.id, req.address) {
        (Some(id), None) => models.request(&state.db, &id).await?.then_some(id),
        (None, Some(a)) => Some(models.request_address(&state.db, &a).await?),
        _ => return Err(Error::field("id", "required").into()),
    };
    if let Some(name) = name {
        record(&state, &ctx, "local_models.install", Some(&name), json!({})).await?;
    }
    Ok((StatusCode::ACCEPTED, Json(view(&state, &ctx).await?)))
}

/// Stops a download, or puts away one that failed.
#[utoipa::path(delete, operation_id = "cancelLocalModel", path = "/api/v1/admin/local-models/installs/{name}",
    tag = "local-models", params(("name" = String, Path)),
    responses((status = 200, body = LocalModelsView), (status = 403, body = Problem), (status = 409, body = Problem)))]
pub async fn cancel(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(name): Path<String>,
) -> ApiResult<Json<LocalModelsView>> {
    admin_only(&ctx)?;
    if service(&state)?.cancel(&state.db, &name).await? {
        record(&state, &ctx, "local_models.cancel", Some(&name), json!({})).await?;
    }
    Ok(Json(view(&state, &ctx).await?))
}

#[derive(Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct RemoveQuery {
    /// Also when people or spaces use it: they go on with their next model.
    #[serde(default)]
    pub force: bool,
}

#[derive(Serialize, ToSchema)]
pub struct LocalModelRemoval {
    pub removed: bool,
    /// Where it is used, when that kept it.
    pub used: Option<Places>,
}

/// Deletes a model from this server. When it is used, nothing is deleted and the answer says
/// where; asking again with `force` deletes it, unless memory search reads with it.
#[utoipa::path(delete, operation_id = "removeLocalModel", path = "/api/v1/admin/local-models/models/{name}",
    tag = "local-models", params(("name" = String, Path), RemoveQuery),
    responses((status = 200, body = LocalModelRemoval), (status = 403, body = Problem), (status = 404, body = Problem)))]
pub async fn remove(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(name): Path<String>,
    Query(q): Query<RemoveQuery>,
) -> ApiResult<Json<LocalModelRemoval>> {
    admin_only(&ctx)?;
    let used = match service(&state)?.remove(&state.db, &name, q.force).await? {
        Removal::Used(places) => Some(places),
        Removal::Removed => {
            let note = json!({ "force": q.force });
            record(&state, &ctx, "local_models.remove", Some(&name), note).await?;
            None
        }
    };
    Ok(Json(LocalModelRemoval {
        removed: used.is_none(),
        used,
    }))
}

/// The advanced settings of an installed model. What is absent is worked out for this server.
#[utoipa::path(get, operation_id = "getLocalModelSettings",
    path = "/api/v1/admin/local-models/models/{name}/settings", tag = "local-models", params(("name" = String, Path)),
    responses((status = 200, body = ModelSettings), (status = 403, body = Problem), (status = 404, body = Problem)))]
pub async fn model_settings(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(name): Path<String>,
) -> ApiResult<Json<ModelSettings>> {
    admin_only(&ctx)?;
    Ok(Json(service(&state)?.model_settings(&name).await?))
}

/// Changes them; the model is loaded again with them at its next request.
#[utoipa::path(put, operation_id = "setLocalModelSettings",
    path = "/api/v1/admin/local-models/models/{name}/settings", tag = "local-models", params(("name" = String, Path)),
    request_body = ModelSettings,
    responses((status = 200, body = ModelSettings), (status = 403, body = Problem), (status = 404, body = Problem),
              (status = 422, body = Problem)))]
pub async fn set_model_settings(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(name): Path<String>,
    Json(req): Json<ModelSettings>,
) -> ApiResult<Json<ModelSettings>> {
    admin_only(&ctx)?;
    let models = service(&state)?;
    models.set_model_settings(&state.db, &name, &req).await?;
    let note = serde_json::to_value(&req).unwrap_or_default();
    record(&state, &ctx, "local_models.configure", Some(&name), note).await?;
    Ok(Json(models.model_settings(&name).await?))
}

/// Changes the settings of the service that runs the models.
#[utoipa::path(put, operation_id = "setLocalModelsSettings", path = "/api/v1/admin/local-models/settings",
    tag = "local-models", request_body = ServiceSettings,
    responses((status = 200, body = LocalModelsView), (status = 403, body = Problem), (status = 422, body = Problem)))]
pub async fn set_settings(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Json(req): Json<ServiceSettings>,
) -> ApiResult<Json<LocalModelsView>> {
    admin_only(&ctx)?;
    service(&state)?.set_service_settings(&req).await?;
    let note = serde_json::to_value(&req).unwrap_or_default();
    record(&state, &ctx, "local_models.configure", None, note).await?;
    Ok(Json(view(&state, &ctx).await?))
}
