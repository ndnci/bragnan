//! Model providers (My Bragnan → Models): catalog, personal and shared providers, live model lists.

use axum::{
    Json,
    extract::{Path, State},
    http::StatusCode,
};
use bragnan_agent::feature_requests;
use bragnan_agent::providers::{self, NewProvider, ProviderRow, ProviderUpdate};
use bragnan_core::Error;
use bragnan_core::access::Capability;
use bragnan_core::error::ErrorKind;
use bragnan_oauth::connections::Connection;
use bragnan_providers::{ModelInfo, ProviderConfig, ProviderKind, catalog};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;
use uuid::Uuid;
use zeroize::Zeroizing;

use crate::{
    auth::Authed,
    error::{ApiResult, Problem},
    state::AppState,
};

#[derive(Serialize, ToSchema)]
pub struct CatalogEntryDto {
    /// Provider kind identifier (e.g. `openai`, `anthropic`, `ollama`).
    pub kind: String,
    pub label: String,
    pub requires_key: bool,
    /// Whether a custom base URL can be set.
    pub custom_base_url: bool,
    pub default_base_url: Option<String>,
    /// The vendor's page where an API key is made.
    pub key_url: Option<String>,
    /// Runs on your own infrastructure.
    pub local: bool,
    /// Made of what is installed on this server (ADR-0087): nobody connects one by hand.
    pub built_in: bool,
    /// Where it stands among the others: `lab` (makes its models), `gateway` (one key for the
    /// models of many), `host` (runs open models), `studio` (only creates images, videos and
    /// sounds), `own` (your server) or `plan` (a subscription).
    pub group: String,
    /// Something to know before using it: `token_pass`, `opencode_zen` or `opencode_go`.
    pub notice: Option<String>,
    pub capabilities: CapabilitiesDto,
    /// Connected by signing in at the service (ADR-0070): `chatgpt` (the only way, no key) or
    /// `openrouter` (a key OpenRouter makes; pasting one still works).
    pub sign_in: Option<String>,
    /// The service says what is left to who has a key: `GET /providers/{id}/left` (ADR-0252).
    pub says_left: bool,
    /// Set when this kind cannot be used on this instance, with the reason: `dev_vm_only` means
    /// development on a workstation, where only the offline model runs (`make dev-vm`);
    /// `loopback_only` (ChatGPT) that Bragnan is not opened on the computer it runs on.
    pub unavailable: Option<String>,
}

/// What a provider kind offers. A given model may still lack a feature; its error is then shown.
#[derive(Serialize, ToSchema)]
pub struct CapabilitiesDto {
    pub chat: bool,
    pub streaming: bool,
    pub tools: bool,
    pub vision: bool,
    pub embeddings: bool,
    pub transcription: bool,
    pub speech: bool,
    /// Creates images, videos, music, sound effects (ADR-0086).
    pub image: bool,
    pub video: bool,
    pub music: bool,
    pub sound: bool,
}

impl From<bragnan_providers::Capabilities> for CapabilitiesDto {
    fn from(c: bragnan_providers::Capabilities) -> Self {
        Self {
            chat: c.chat,
            streaming: c.streaming,
            tools: c.tools,
            vision: c.vision,
            embeddings: c.embeddings,
            transcription: c.transcription,
            speech: c.speech,
            image: c.image,
            video: c.video,
            music: c.music,
            sound: c.sound,
        }
    }
}

#[utoipa::path(get, operation_id = "listProviderCatalog", path = "/api/v1/providers/catalog", tag = "providers",
    responses((status = 200, body = Vec<CatalogEntryDto>)))]
pub async fn catalog_list(State(state): State<AppState>, Authed(_ctx): Authed) -> Json<Vec<CatalogEntryDto>> {
    let loopback = bragnan_oauth::chatgpt::redirect_uri(&state.cfg.public_url).is_some();
    Json(
        catalog(state.cfg.mode)
            .into_iter()
            .map(|c| CatalogEntryDto {
                sign_in: c.sign_in.map(Into::into),
                unavailable: c.unavailable.map(Into::into).or_else(|| {
                    (c.kind == bragnan_providers::ProviderKind::Chatgpt && !loopback)
                        .then(|| "loopback_only".into())
                }),
                kind: c.kind.as_str().into(),
                label: c.label.into(),
                requires_key: c.requires_key,
                custom_base_url: c.custom_base_url,
                default_base_url: c.default_base_url.map(Into::into),
                key_url: c.key_url.map(Into::into),
                local: c.local,
                built_in: c.built_in,
                group: c.group.as_str().into(),
                notice: c.notice.map(Into::into),
                capabilities: c.capabilities.into(),
                says_left: bragnan_providers::left::known(c.kind),
            })
            .collect(),
    )
}

#[derive(Serialize, Deserialize, ToSchema)]
pub struct ModelDto {
    pub id: String,
    pub display_name: Option<String>,
    pub context_window: Option<u64>,
    /// What it is for: `chat`, `embedding`, `transcription`, `speech`, `image`, `video`, `music`,
    /// `sound`.
    #[serde(default)]
    pub uses: Vec<String>,
    /// The day its service stops it, when it says it.
    #[schema(format = Date)]
    pub ends: Option<String>,
}

impl From<ModelInfo> for ModelDto {
    fn from(m: ModelInfo) -> Self {
        ModelDto {
            uses: m.uses().into_iter().map(|u| u.as_str().into()).collect(),
            id: m.id,
            display_name: m.display_name,
            context_window: m.context_window,
            ends: m.ends,
        }
    }
}

#[derive(Serialize, ToSchema)]
pub struct ProviderDto {
    pub id: Uuid,
    pub kind: String,
    pub label: String,
    pub base_url: Option<String>,
    /// Shared with every user of the instance (managed by administrators).
    pub shared: bool,
    pub allow_private: bool,
    pub has_key: bool,
    /// Last characters of the API key, to recognize it. The key itself is never returned.
    pub key_hint: Option<String>,
    pub default_model: Option<String>,
    pub enabled: bool,
    pub is_default: bool,
    /// Personal data is taken out of what is sent to it, for everyone who uses it (ADR-0197).
    pub mask_personal: bool,
    /// OpenRouter is told that its requests come from Bragnan: the name, the website and the category of the project, never
    /// anything of the person or of the instance (ADR-0240). The other services are never told.
    pub names_app: bool,
    /// Supplied by the host of the instance: it can be chosen as the default, never edited or removed.
    pub managed: bool,
    /// The models of this server (ADR-0087): an administrator installs and removes them, and may
    /// choose its default model; nothing else of it is edited.
    pub built_in: bool,
    /// For the provider the host supplies: the model each profile uses for people who chose none.
    pub profile_models: Option<ProfileModelsDto>,
    /// Models from the last successful connection test.
    pub models: Vec<ModelDto>,
    #[schema(format = DateTime)]
    pub models_fetched_at: Option<String>,
    /// Whether the caller may edit or delete it.
    pub editable: bool,
    /// The sign-in it answers through instead of a key (a ChatGPT plan, ADR-0070).
    pub connection: Option<ProviderConnectionDto>,
}

/// The sign-in behind a provider, as its owner sees it.
#[derive(Serialize, ToSchema)]
#[schema(as = ProviderConnection)]
pub struct ProviderConnectionDto {
    /// Remove it (`DELETE /api/v1/oauth/connections/{id}`) to sign out: the tokens are revoked.
    pub id: Uuid,
    /// The account's email, when known.
    pub account: String,
    /// `active`, `needs_reconnect` (sign in again), `missing_scopes` (the plan is not allowed)
    /// or `unreachable`.
    pub status: String,
}

/// The models of the host's provider. A profile the host left out uses the default model.
#[derive(Serialize, ToSchema)]
#[schema(as = ProviderProfileModels)]
pub struct ProfileModelsDto {
    pub economical: Option<String>,
    pub balanced: Option<String>,
    pub performance: Option<String>,
    /// Answers simple requests that change nothing.
    pub light: Option<String>,
}

fn rfc3339(t: time::OffsetDateTime) -> String {
    t.format(&time::format_description::well_known::Rfc3339)
        .unwrap_or_default()
}

pub(crate) fn dto(p: ProviderRow, is_admin: bool, connection: Option<&Connection>) -> ProviderDto {
    let profile_models = p.managed.then(|| {
        let of = |key: &str| p.profile_model(key).or_else(|| p.default_model.clone());
        ProfileModelsDto {
            economical: of("economical"),
            balanced: of("balanced"),
            performance: of("performance"),
            light: p.profile_model("light"),
        }
    });
    let models = p.listed().into_iter().map(Into::into).collect();
    let built_in = p.built_in();
    ProviderDto {
        id: p.id,
        profile_models,
        editable: !p.fixed() && (p.owner_user_id.is_some() || is_admin),
        managed: p.managed,
        built_in,
        shared: p.owner_user_id.is_none(),
        kind: p.kind,
        label: p.label,
        // Its address and its key are the instance's own business.
        base_url: p.base_url.filter(|_| !built_in),
        allow_private: p.allow_private,
        has_key: p.has_key && !built_in,
        key_hint: p.key_hint,
        default_model: p.default_model,
        enabled: p.enabled,
        is_default: p.is_default,
        mask_personal: p.mask_personal,
        names_app: p.names_app,
        models,
        models_fetched_at: p.models_fetched_at.map(rfc3339),
        connection: connection.map(|c| ProviderConnectionDto {
            id: c.id,
            account: c.account.clone(),
            status: c.status.clone(),
        }),
    }
}

#[utoipa::path(get, operation_id = "listProviders", path = "/api/v1/providers", tag = "providers", responses((status = 200, body = Vec<ProviderDto>)))]
pub async fn list(State(state): State<AppState>, Authed(ctx): Authed) -> ApiResult<Json<Vec<ProviderDto>>> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let is_admin = bragnan_db::can(&mut tx, Capability::Models).await?;
    let mut rows = providers::list(&mut tx).await?;
    // Put aside while the part that runs them is not installed, or nothing is.
    rows.retain(|p| p.enabled || !p.built_in());
    let connections = if rows.iter().any(|p| p.oauth_connection_id.is_some()) {
        bragnan_oauth::connections::list(&mut tx).await?
    } else {
        Vec::new()
    };
    let of = |p: &ProviderRow| {
        p.oauth_connection_id
            .and_then(|id| connections.iter().find(|c| c.id == id))
    };
    Ok(Json(
        rows.into_iter()
            .map(|p| {
                let c = of(&p);
                dto(p, is_admin, c)
            })
            .collect(),
    ))
}

#[derive(Deserialize, ToSchema)]
pub struct CreateProviderRequest {
    pub kind: String,
    pub label: Option<String>,
    pub base_url: Option<String>,
    /// Write-only.
    pub api_key: Option<String>,
    pub default_model: Option<String>,
    /// Share with every user of the instance (administrators only).
    #[serde(default)]
    pub shared: bool,
    /// Allow private-network destinations such as a local Ollama (administrators only, shared providers).
    #[serde(default)]
    pub allow_private: bool,
    /// For OpenRouter: tell it that the requests come from Bragnan. Yes when nothing is said.
    pub names_app: Option<bool>,
    /// Save without reaching the provider first: only for a server of your own (`ollama`,
    /// `openai_compatible`), which may be switched off for now. Every other key is tested.
    #[serde(default)]
    pub skip_test: bool,
}

impl CreateProviderRequest {
    fn new_provider(self) -> NewProvider {
        NewProvider {
            kind: self.kind,
            label: self.label,
            base_url: self.base_url,
            api_key: self.api_key.map(Zeroizing::new),
            default_model: self.default_model,
            shared: self.shared,
            allow_private: self.allow_private,
            names_app: self.names_app,
        }
    }
}

/// How long a key test may take before the provider counts as unreachable.
const TEST_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(20);

/// A refused test, as a field error: `api_key` `key_rejected` (the provider refused the key), `key_needed` (it wants
/// one, and none was given) or `key_no_credit` (no credit left); `provider_unreachable` (no answer, or one Bragnan could not
/// read) on `base_url` for a server of your own, otherwise on `api_key`.
fn test_failure(kind: ProviderKind, keyed: bool, e: &bragnan_providers::ProviderError) -> Error {
    use bragnan_providers::ErrorKind as K;
    match e.kind {
        K::Auth if !keyed => Error::field("api_key", "key_needed"),
        K::Auth => Error::field("api_key", "key_rejected"),
        K::Quota => Error::field("api_key", "key_no_credit"),
        _ if kind.custom_base_url() => Error::field("base_url", "provider_unreachable"),
        _ => Error::field("api_key", "provider_unreachable"),
    }
}

/// Reaches the provider with `cfg` and returns its models, with free calls that prove a key works.
async fn reach(state: &AppState, mut cfg: ProviderConfig) -> Result<Vec<ModelInfo>, Error> {
    let kind = cfg.kind;
    let keyed = cfg.api_key.is_some() || cfg.token.is_some();
    // Tests send the vendors' own APIs to a stand-in; a server of one's own keeps its address.
    let vendor = kind != ProviderKind::Fake && !kind.custom_base_url();
    if let Some(url) = state.model_stand_in.as_ref().filter(|_| vendor) {
        cfg.base_url = Some(url.clone());
        cfg.allow_private = true;
    }
    let provider =
        bragnan_providers::build(cfg, state.cfg.mode).map_err(|e| test_failure(kind, keyed, &e))?;
    let models = tokio::time::timeout(TEST_TIMEOUT, provider.check_key())
        .await
        .map_err(|_| {
            test_failure(
                kind,
                keyed,
                &bragnan_providers::ProviderError::new(bragnan_providers::ErrorKind::Unavailable, "timeout"),
            )
        })?
        .map_err(|e| {
            tracing::info!(
                kind = kind.as_str(),
                error = e.kind.code(),
                "provider key test refused"
            );
            test_failure(kind, keyed, &e)
        })?;
    Ok(models)
}

/// Whether a failed test may be skipped: only for a server of one's own.
fn may_skip(kind: ProviderKind) -> bool {
    !kind.requires_key() && kind != ProviderKind::Fake
}

/// Tests a provider's settings without saving anything: its model list is fetched with the key
/// given. Refused with the field errors of `createProvider`.
#[utoipa::path(post, operation_id = "testProvider", path = "/api/v1/providers/test", tag = "providers", request_body = CreateProviderRequest,
    responses((status = 200, body = Vec<ModelDto>), (status = 403, body = Problem), (status = 422, body = Problem)))]
pub async fn test(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Json(req): Json<CreateProviderRequest>,
) -> ApiResult<Json<Vec<ModelDto>>> {
    let cfg = {
        let mut tx = state.db.scoped(ctx.scope()).await?;
        providers::candidate(&mut tx, &state.envelope, state.cfg.mode, &req.new_provider()).await?
    };
    let models = reach(&state, cfg).await?;
    Ok(Json(models.into_iter().map(Into::into).collect()))
}

#[utoipa::path(post, operation_id = "createProvider", path = "/api/v1/providers", tag = "providers", request_body = CreateProviderRequest,
    responses((status = 201, body = ProviderDto), (status = 403, body = Problem), (status = 422, body = Problem)))]
pub async fn create(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Json(req): Json<CreateProviderRequest>,
) -> ApiResult<(StatusCode, Json<ProviderDto>)> {
    let skip = req.skip_test;
    let new = req.new_provider();
    // Tested before anything is stored, outside any transaction: the provider may be slow.
    let cfg = {
        let mut tx = state.db.scoped(ctx.scope()).await?;
        providers::candidate(&mut tx, &state.envelope, state.cfg.mode, &new).await?
    };
    if skip && !may_skip(cfg.kind) {
        return Err(Error::field("skip_test", "not_allowed").into());
    }
    let models = if skip {
        None
    } else {
        Some(reach(&state, cfg).await?)
    };
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let mut row = providers::create(&mut tx, &state.envelope, ctx.scope(), state.cfg.mode, new).await?;
    if let Some(models) = models {
        providers::store_models(&mut tx, row.id, &models).await?;
        row = providers::get(&mut tx, row.id).await?;
    }
    let is_admin = bragnan_db::can(&mut tx, Capability::Models).await?;
    tx.commit().await.map_err(bragnan_db::db_err)?;
    feature_requests::connected(&state.db, ctx.scope()).await?;
    Ok((StatusCode::CREATED, Json(dto(row, is_admin, None))))
}

/// Distinguishes an absent field (`None`) from an explicit `null` (`Some(None)`).
fn present<'de, D, T>(d: D) -> Result<Option<Option<T>>, D::Error>
where
    D: serde::Deserializer<'de>,
    T: Deserialize<'de>,
{
    Option::<T>::deserialize(d).map(Some)
}

#[derive(Deserialize, ToSchema)]
pub struct UpdateProviderRequest {
    pub label: Option<String>,
    /// Write-only; replaces the stored key.
    pub api_key: Option<String>,
    #[serde(default, deserialize_with = "present")]
    pub base_url: Option<Option<String>>,
    #[serde(default, deserialize_with = "present")]
    pub default_model: Option<Option<String>>,
    pub enabled: Option<bool>,
    pub is_default: Option<bool>,
    /// Share with every user of the instance, or take it back as your own (administrators only).
    /// Taking it back is refused with a code on `shared`: `managed`, `memory_search` or
    /// `private_address`.
    pub shared: Option<bool>,
    /// Take personal data out of what is sent to it. The host's provider takes it too, not the models of this server.
    pub mask_personal: Option<bool>,
    /// For OpenRouter: tell it that the requests come from Bragnan.
    pub names_app: Option<bool>,
    /// Save a new key or address without reaching the provider first (a server of your own only).
    #[serde(default)]
    pub skip_test: bool,
}

#[utoipa::path(patch, operation_id = "updateProvider", path = "/api/v1/providers/{id}", tag = "providers", params(("id" = Uuid, Path)),
    request_body = UpdateProviderRequest,
    responses((status = 200, body = ProviderDto), (status = 403, body = Problem), (status = 404, body = Problem),
              (status = 409, body = Problem)))]
pub async fn update(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
    Json(req): Json<UpdateProviderRequest>,
) -> ApiResult<Json<ProviderDto>> {
    let up = ProviderUpdate {
        label: req.label,
        base_url: req.base_url,
        api_key: req.api_key.filter(|k| !k.trim().is_empty()).map(Zeroizing::new),
        default_model: req.default_model,
        enabled: req.enabled,
        is_default: req.is_default,
        shared: req.shared,
        mask_personal: req.mask_personal,
        names_app: req.names_app,
    };
    // A new key or address is tested before it replaces the one that works.
    let cfg = {
        let mut tx = state.db.scoped(ctx.scope()).await?;
        providers::updated_config(&mut tx, &state.envelope, ctx.scope(), id, &up).await?
    };
    let models = match cfg {
        Some(cfg) if req.skip_test && !may_skip(cfg.kind) => {
            return Err(Error::field("skip_test", "not_allowed").into());
        }
        Some(cfg) if !req.skip_test => Some(reach(&state, cfg).await?),
        _ => None,
    };
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let mut row = providers::update(&mut tx, &state.envelope, ctx.scope(), id, up).await?;
    if let Some(models) = models {
        providers::store_models(&mut tx, id, &models).await?;
        row = providers::get(&mut tx, id).await?;
    }
    let is_admin = bragnan_db::can(&mut tx, Capability::Models).await?;
    let connection = match row.oauth_connection_id {
        Some(id) => Some(bragnan_oauth::connections::get(&mut tx, id).await?),
        None => None,
    };
    tx.commit().await.map_err(bragnan_db::db_err)?;
    feature_requests::connected(&state.db, ctx.scope()).await?;
    Ok(Json(dto(row, is_admin, connection.as_ref())))
}

#[derive(Deserialize, ToSchema)]
pub struct ProviderOrderRequest {
    /// Your own providers, or those lent to everyone, never both. The first that answers becomes the default; the others
    /// take over in this order when it fails or has no credit left.
    #[schema(min_items = 1, max_items = 200)]
    pub ids: Vec<Uuid>,
}

#[utoipa::path(put, operation_id = "orderProviders", path = "/api/v1/providers/order", tag = "providers",
    request_body = ProviderOrderRequest,
    responses((status = 204), (status = 403, body = Problem), (status = 422, body = Problem)))]
pub async fn order(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Json(req): Json<ProviderOrderRequest>,
) -> ApiResult<StatusCode> {
    if req.ids.len() > 200 {
        return Err(Error::field("ids", "too_many").into());
    }
    let mut tx = state.db.scoped(ctx.scope()).await?;
    providers::arrange(&mut tx, ctx.scope(), &req.ids).await?;
    tx.commit().await.map_err(bragnan_db::db_err)?;
    Ok(StatusCode::NO_CONTENT)
}

/// What depends on a provider besides you, as counts: read it before you stop sharing it.
#[derive(Serialize, ToSchema)]
pub struct ProviderSharingDto {
    /// Other people whose own models name it.
    pub people: i64,
    /// Other people who use it because they have no provider of their own.
    pub by_default: i64,
    /// Workspaces with other members whose models name it.
    pub workspaces: i64,
    /// Other people whose voice goes through it.
    pub voice: i64,
    /// Why it has to stay shared: `managed` (it comes with the hosting), `memory_search` (the
    /// instance's memory search uses it) or `private_address` (only shared providers may use one).
    pub blocked: Option<String>,
}

#[utoipa::path(get, operation_id = "getProviderSharing", path = "/api/v1/providers/{id}/sharing", tag = "providers",
    params(("id" = Uuid, Path)),
    responses((status = 200, body = ProviderSharingDto), (status = 403, body = Problem), (status = 404, body = Problem)))]
pub async fn sharing(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<ProviderSharingDto>> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let (i, blocked) = providers::sharing_impact(&mut tx, id).await?;
    Ok(Json(ProviderSharingDto {
        people: i.people,
        by_default: i.by_default,
        workspaces: i.workspaces,
        voice: i.voice,
        blocked: blocked.map(Into::into),
    }))
}

#[utoipa::path(delete, operation_id = "deleteProvider", path = "/api/v1/providers/{id}", tag = "providers", params(("id" = Uuid, Path)),
    responses((status = 204), (status = 403, body = Problem), (status = 404, body = Problem),
              (status = 409, body = Problem)))]
pub async fn delete(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
) -> ApiResult<StatusCode> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let row = providers::get(&mut tx, id).await?;
    // A provider behind a sign-in goes with it: the tokens are revoked at the service.
    if let Some(connection) = row.oauth_connection_id {
        tx.commit().await.map_err(bragnan_db::db_err)?;
        bragnan_oauth::connections::remove(&state.db, &state.envelope, &state.oauth, ctx.scope(), connection)
            .await?;
        return Ok(StatusCode::NO_CONTENT);
    }
    providers::delete(&mut tx, ctx.scope(), id).await?;
    tx.commit().await.map_err(bragnan_db::db_err)?;
    Ok(StatusCode::NO_CONTENT)
}

/// A provider the caller reaches, ready to be asked.
async fn built(
    state: &AppState,
    scope: bragnan_db::Scope,
    id: Uuid,
) -> Result<Box<dyn bragnan_providers::ChatProvider>, Error> {
    let mut tx = state.db.scoped(scope).await?;
    let (row, mut cfg) = providers::config(&mut tx, &state.envelope, scope, id).await?;
    tx.commit().await.map_err(bragnan_db::db_err)?;
    providers::attach_token(&mut cfg, &row, &state.db, &state.envelope, &state.oauth, scope);
    bragnan_providers::build(cfg, state.cfg.mode).map_err(|e| Error::new(ErrorKind::Validation, e.message))
}

#[derive(Serialize, ToSchema)]
#[schema(as = ProviderVoice)]
pub struct VoiceDto {
    /// What the voice settings keep.
    pub id: String,
    pub name: String,
    /// In the provider's own words.
    pub description: Option<String>,
}

/// The voices a provider reads with (a free call); empty when it has no list of them.
#[utoipa::path(get, operation_id = "listProviderVoices", path = "/api/v1/providers/{id}/voices", tag = "providers", params(("id" = Uuid, Path)),
    responses((status = 200, body = Vec<VoiceDto>), (status = 503, body = Problem)))]
pub async fn voices(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<Vec<VoiceDto>>> {
    let provider = built(&state, ctx.scope(), id).await?;
    let voices = provider.voices().await.map_err(|e| {
        Error::new(
            ErrorKind::Unavailable,
            format!("The provider could not be reached: {}", e.message),
        )
    })?;
    Ok(Json(
        voices
            .into_iter()
            .map(|v| VoiceDto {
                id: v.id,
                name: v.name,
                description: v.description,
            })
            .collect(),
    ))
}

/// Connection test: fetches the provider's model list (a free call) and stores it.
#[utoipa::path(post, operation_id = "refreshProviderModels", path = "/api/v1/providers/{id}/models", tag = "providers", params(("id" = Uuid, Path)),
    responses((status = 200, body = Vec<ModelDto>), (status = 502, body = Problem)))]
pub async fn refresh_models(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<Vec<ModelDto>>> {
    let provider = built(&state, ctx.scope(), id).await?;
    let models = provider.check_key().await.map_err(|e| {
        Error::new(
            ErrorKind::Unavailable,
            format!("The provider could not be reached: {}", e.message),
        )
    })?;
    let mut tx = state.db.scoped(ctx.scope()).await?;
    providers::store_models(&mut tx, id, &models).await?;
    tx.commit().await.map_err(bragnan_db::db_err)?;
    Ok(Json(models.into_iter().map(Into::into).collect()))
}
