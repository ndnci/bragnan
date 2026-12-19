//! Subscriptions a person already pays for, used for models (ADR-0070): a ChatGPT plan through
//! OpenAI's sign-in for open-source apps, and OpenRouter in one click (OAuth PKCE). Both sign-ins
//! are bound to the session that started them and end in My Bragnan → Models; the tokens and keys
//! they give are sealed and never returned.

use axum::{
    Json,
    extract::{Query, State},
    http::StatusCode,
    response::{IntoResponse, Redirect, Response},
};
use bragnan_agent::providers::{self, NewProvider};
use bragnan_core::config::{CHATGPT_API_URL, OPENROUTER_URL};
use bragnan_core::{Error, ErrorKind, app_links};
use bragnan_db::{Scope, db_err};
use bragnan_oauth::Failure;
use bragnan_oauth::chatgpt::{self, Callback, Registration};
use bragnan_oauth::openrouter::{self, Return};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use utoipa::{IntoParams, ToSchema};
use uuid::Uuid;
use zeroize::Zeroizing;

use super::providers::ProviderDto;
use crate::{
    auth::Authed,
    error::{ApiError, ApiResult, Problem},
    state::AppState,
};

#[derive(Serialize, ToSchema)]
#[schema(as = ChatgptPlanInfo)]
pub struct ChatgptDto {
    /// Why "Continue with ChatGPT" cannot be used here: `loopback_only` (OpenAI sends the browser
    /// back to `127.0.0.1`, so Bragnan must be opened on the computer it runs on) or `dev_vm_only`.
    pub unavailable: Option<String>,
    /// The ChatGPT accounts you signed in with before, most recent first.
    pub accounts: Vec<Registration>,
    /// Where you see and limit what apps use of your plan.
    pub usage_url: String,
}

#[derive(Serialize, ToSchema)]
#[schema(as = OpenRouterConnectInfo)]
pub struct OpenRouterDto {
    /// `dev_vm_only` when real models cannot run here.
    pub unavailable: Option<String>,
    /// How the code comes back: `redirect`, or `paste` for an instance at a plain-HTTP address on a
    /// local network (OpenRouter then shows the code).
    pub back: Return,
    /// Where you see and revoke your OpenRouter keys.
    pub keys_url: String,
}

#[derive(Serialize, ToSchema)]
#[schema(as = Subscriptions)]
pub struct SubscriptionsDto {
    pub chatgpt: ChatgptDto,
    pub openrouter: OpenRouterDto,
}

fn dev_vm_only(state: &AppState) -> Option<String> {
    (!bragnan_core::isolation::real_models_allowed(state.cfg.mode, bragnan_core::isolation::current()))
        .then(|| "dev_vm_only".to_owned())
}

#[utoipa::path(get, operation_id = "getSubscriptions", path = "/api/v1/providers/subscriptions", tag = "providers",
    responses((status = 200, body = SubscriptionsDto), (status = 401, body = Problem)))]
pub async fn info(State(state): State<AppState>, Authed(ctx): Authed) -> ApiResult<Json<SubscriptionsDto>> {
    let subs = &state.oauth.subscriptions;
    let accounts = chatgpt::registrations(&state.db, ctx.scope()).await?;
    let blocked = dev_vm_only(&state);
    Ok(Json(SubscriptionsDto {
        chatgpt: ChatgptDto {
            unavailable: blocked.clone().or_else(|| {
                chatgpt::redirect_uri(&subs.public_url)
                    .is_none()
                    .then(|| "loopback_only".to_owned())
            }),
            accounts,
            usage_url: chatgpt::USAGE_URL.into(),
        },
        openrouter: OpenRouterDto {
            unavailable: blocked,
            back: openrouter::return_for(&subs.public_url),
            keys_url: openrouter::KEYS_URL.into(),
        },
    }))
}

#[derive(Deserialize, ToSchema)]
#[schema(as = ChatgptSignIn)]
pub struct ChatgptSignInRequest {
    /// A saved ChatGPT account to sign in to again; none: a new one.
    pub account_id: Option<Uuid>,
}

#[derive(Serialize, ToSchema)]
#[schema(as = SignInStart)]
pub struct StartDto {
    /// Where to send the browser.
    pub url: String,
}

#[utoipa::path(post, operation_id = "startChatgptSignIn", path = "/api/v1/providers/chatgpt/sign-in", tag = "providers",
    request_body = ChatgptSignInRequest,
    responses((status = 201, body = StartDto), (status = 404, body = Problem),
        (status = 422, body = Problem, description = "`loopback_only` or `dev_vm_only` on `provider`"),
        (status = 429, body = Problem)))]
pub async fn chatgpt_start(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Json(req): Json<ChatgptSignInRequest>,
) -> ApiResult<(StatusCode, Json<StartDto>)> {
    if let Some(code) = dev_vm_only(&state) {
        return Err(Error::field("provider", &code).into());
    }
    super::oauth::limit(&state, ctx.user_id)?;
    let url = chatgpt::begin(
        &state.db,
        &state.envelope,
        &state.oauth,
        ctx.scope(),
        req.account_id,
    )
    .await?;
    Ok((StatusCode::CREATED, Json(StartDto { url })))
}

#[derive(Deserialize, IntoParams)]
pub struct ChatgptCallbackQuery {
    pub state: Option<String>,
    pub code: Option<String>,
    /// The client ID OpenAI issued, on a first sign-in.
    pub client_id: Option<String>,
    /// The scopes granted (the token response is what counts).
    pub scope: Option<String>,
    /// Set when the person refused.
    pub error: Option<String>,
}

impl ChatgptCallbackQuery {
    /// The parameters worth passing on, each within bounds.
    fn pairs(&self) -> Vec<(&'static str, &str)> {
        [
            ("state", &self.state),
            ("code", &self.code),
            ("client_id", &self.client_id),
            ("scope", &self.scope),
            ("error", &self.error),
        ]
        .into_iter()
        .filter_map(|(k, v)| {
            v.as_deref()
                .filter(|v| !v.is_empty() && v.len() <= 4096)
                .map(|v| (k, v))
        })
        .collect()
    }
}

/// Where OpenAI sends the browser back: `http://127.0.0.1:<port>/auth/callback`, which the web
/// app forwards here. That address may not carry the session (the instance is usually opened as
/// `localhost`), so this only passes the answer on to [`chatgpt_finish`] under the public URL,
/// where the session that started the sign-in finishes it.
#[utoipa::path(get, operation_id = "chatgptCallback", path = "/api/v1/providers/chatgpt/callback", tag = "providers",
    params(ChatgptCallbackQuery), responses((status = 303, description = "On to the public URL")))]
pub async fn chatgpt_callback(
    State(state): State<AppState>,
    Query(q): Query<ChatgptCallbackQuery>,
) -> Response {
    let base = state.cfg.public_url.trim_end_matches('/');
    let mut url = match url::Url::parse(&format!("{base}/api/v1/providers/chatgpt/finish")) {
        Ok(u) => u,
        Err(_) => return StatusCode::INTERNAL_SERVER_ERROR.into_response(),
    };
    url.query_pairs_mut().extend_pairs(q.pairs());
    Redirect::to(url.as_str()).into_response()
}

/// Back into the web app, the outcome in the fragment: `#models=<outcome>&provider=<kind>`.
fn back(state: &AppState, provider: &str, outcome: &str) -> Response {
    let base = state.cfg.public_url.trim_end_matches('/');
    let path = app_links::section("models").unwrap_or("/");
    Redirect::to(&format!("{base}{path}#models={outcome}&provider={provider}")).into_response()
}

/// Finishes a ChatGPT sign-in in the session that started it: the code is exchanged, the ID token
/// verified, the tokens sealed, and the person's ChatGPT provider made or renewed.
#[utoipa::path(get, operation_id = "chatgptFinish", path = "/api/v1/providers/chatgpt/finish", tag = "providers",
    params(ChatgptCallbackQuery), responses((status = 303, description = "Back into the web app")))]
pub async fn chatgpt_finish(
    State(state): State<AppState>,
    auth: Result<Authed, ApiError>,
    Query(q): Query<ChatgptCallbackQuery>,
) -> Response {
    let base = state.cfg.public_url.trim_end_matches('/').to_owned();
    // Only the person who started the sign-in can finish it: their session finds the attempt.
    let Ok(Authed(ctx)) = auth else {
        return Redirect::to(&format!("{base}/login")).into_response();
    };
    let Some(st) = q.state.clone().filter(|s| !s.is_empty() && s.len() <= 200) else {
        return back(&state, "chatgpt", Failure::Expired.code());
    };
    let scope = ctx.scope();
    let done = chatgpt::complete(
        &state.db,
        &state.envelope,
        &state.oauth,
        scope,
        &Callback {
            state: st,
            code: q.code.clone(),
            client_id: q.client_id.clone(),
            error: q.error.clone(),
        },
    )
    .await;
    let c = match done {
        Ok(c) => c,
        Err(f) => {
            tracing::info!(outcome = f.code(), "chatgpt sign-in not completed");
            return back(&state, "chatgpt", f.code());
        }
    };
    if !c.plan {
        return back(&state, "chatgpt", "plan_off");
    }
    match chatgpt_provider(&state, scope, c.connection_id).await {
        Ok(()) => back(&state, "chatgpt", if c.first { "welcome" } else { "connected" }),
        Err(e) => {
            tracing::warn!(error = %e.message, "chatgpt provider not saved");
            back(&state, "chatgpt", "failed")
        }
    }
}

/// Where a subscription service's API is, when tests moved it.
fn moved(configured: &str, default: &str) -> Option<String> {
    let c = configured.trim_end_matches('/');
    (c != default.trim_end_matches('/')).then(|| c.to_owned())
}

/// Makes or finds the person's provider for a ChatGPT connection, then lists its models.
async fn chatgpt_provider(state: &AppState, scope: Scope, connection: Uuid) -> Result<(), Error> {
    let api = moved(&state.oauth.subscriptions.chatgpt_api_url, CHATGPT_API_URL);
    let mut tx = state.db.scoped(scope).await?;
    let (row, _) = providers::signed_in_chatgpt(&mut tx, scope, connection).await?;
    // A renewed sign-in brings a provider turned off back.
    if !row.enabled {
        bragnan_db::sqlx::query("UPDATE model_providers SET enabled = true WHERE id = $1")
            .bind(row.id)
            .execute(&mut *tx)
            .await
            .map_err(db_err)?;
    }
    if let Some(url) = api {
        providers::point_to(&mut tx, row.id, &url).await?;
    }
    tx.commit().await.map_err(db_err)?;
    fetch_models(state, scope, row.id).await;
    Ok(())
}

/// Lists a new provider's models and picks the first as its model, as the form does after a key
/// is added. Failures are left for the connection test on the card to show.
async fn fetch_models(state: &AppState, scope: Scope, id: Uuid) {
    let outcome: Result<(), Error> = async {
        let (row, mut cfg) = {
            let mut tx = state.db.scoped(scope).await?;
            providers::config(&mut tx, &state.envelope, scope, id).await?
        };
        providers::attach_token(&mut cfg, &row, &state.db, &state.envelope, &state.oauth, scope);
        let provider = bragnan_providers::build(cfg, state.cfg.mode)
            .map_err(|e| Error::new(ErrorKind::Validation, e.message))?;
        let models = provider
            .models()
            .await
            .map_err(|e| Error::new(ErrorKind::Unavailable, e.message))?;
        let mut tx = state.db.scoped(scope).await?;
        providers::store_models(&mut tx, id, &models).await?;
        if row.default_model.is_none()
            && let Some(first) = models.first()
        {
            bragnan_db::sqlx::query("UPDATE model_providers SET default_model = $2 WHERE id = $1")
                .bind(id)
                .bind(&first.id)
                .execute(&mut *tx)
                .await
                .map_err(db_err)?;
        }
        tx.commit().await.map_err(db_err)?;
        Ok(())
    }
    .await;
    if let Err(e) = outcome {
        tracing::info!(error = %e.message, "models of a signed-in provider not listed yet");
    }
}

#[derive(Deserialize, ToSchema)]
#[schema(as = OpenRouterConnect)]
pub struct OpenRouterConnectRequest {
    pub label: Option<String>,
    /// Share with every user of the instance (administrators only).
    #[serde(default)]
    pub shared: bool,
}

#[derive(Serialize, ToSchema)]
#[schema(as = OpenRouterStart)]
pub struct OpenRouterStartDto {
    /// Where to send the person.
    pub url: String,
    pub back: Return,
    /// For `paste` only: send it back with the code OpenRouter shows.
    pub state: Option<String>,
}

#[utoipa::path(post, operation_id = "startOpenRouterConnect", path = "/api/v1/providers/openrouter/connect", tag = "providers",
    request_body = OpenRouterConnectRequest,
    responses((status = 201, body = OpenRouterStartDto), (status = 403, body = Problem), (status = 422, body = Problem),
        (status = 429, body = Problem)))]
pub async fn openrouter_start(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Json(req): Json<OpenRouterConnectRequest>,
) -> ApiResult<(StatusCode, Json<OpenRouterStartDto>)> {
    if let Some(code) = dev_vm_only(&state) {
        return Err(Error::field("provider", &code).into());
    }
    if req
        .label
        .as_deref()
        .is_some_and(|l| l.trim().chars().count() > 80)
    {
        return Err(Error::field("label", "too_long").into());
    }
    if req.shared {
        let mut tx = state.db.scoped(ctx.scope()).await?;
        let admin: bool = bragnan_db::sqlx::query_scalar("SELECT app_is_instance_admin()")
            .fetch_one(&mut *tx)
            .await
            .map_err(db_err)?;
        if !admin {
            return Err(Error::forbidden().into());
        }
    }
    super::oauth::limit(&state, ctx.user_id)?;
    let started = openrouter::begin(
        &state.db,
        &state.envelope,
        &state.oauth,
        ctx.scope(),
        json!({ "label": req.label, "shared": req.shared }),
    )
    .await?;
    Ok((
        StatusCode::CREATED,
        Json(OpenRouterStartDto {
            url: started.url,
            back: started.back,
            state: started.state.map(|s| s.to_string()),
        }),
    ))
}

/// Makes the provider for a key OpenRouter made.
async fn openrouter_provider(
    state: &AppState,
    scope: Scope,
    key: Zeroizing<String>,
    extra: &Value,
) -> Result<ProviderDto, Error> {
    let mut tx = state.db.scoped(scope).await?;
    let row = providers::create(
        &mut tx,
        &state.envelope,
        scope,
        state.cfg.mode,
        NewProvider {
            kind: "openrouter".into(),
            label: extra.get("label").and_then(Value::as_str).map(str::to_owned),
            api_key: Some(key),
            shared: extra.get("shared").and_then(Value::as_bool).unwrap_or(false),
            ..NewProvider::default()
        },
    )
    .await?;
    let base = &state.oauth.subscriptions.openrouter_url;
    if let Some(url) = moved(base, OPENROUTER_URL) {
        providers::point_to(&mut tx, row.id, &format!("{url}/api/v1")).await?;
    }
    tx.commit().await.map_err(db_err)?;
    fetch_models(state, scope, row.id).await;
    let mut tx = state.db.scoped(scope).await?;
    let row = providers::get(&mut tx, row.id).await?;
    let admin: bool = bragnan_db::sqlx::query_scalar("SELECT app_is_instance_admin()")
        .fetch_one(&mut *tx)
        .await
        .map_err(db_err)?;
    tx.commit().await.map_err(db_err)?;
    Ok(super::providers::dto(row, admin, None))
}

#[derive(Deserialize, IntoParams)]
pub struct OpenRouterCallbackQuery {
    pub state: Option<String>,
    pub code: Option<String>,
}

/// Where OpenRouter sends the browser back, in the session that started the connection.
#[utoipa::path(get, operation_id = "openRouterCallback", path = "/api/v1/providers/openrouter/callback", tag = "providers",
    params(OpenRouterCallbackQuery), responses((status = 303, description = "Back into the web app")))]
pub async fn openrouter_callback(
    State(state): State<AppState>,
    auth: Result<Authed, ApiError>,
    Query(q): Query<OpenRouterCallbackQuery>,
) -> Response {
    let base = state.cfg.public_url.trim_end_matches('/').to_owned();
    let Ok(Authed(ctx)) = auth else {
        return Redirect::to(&format!("{base}/login")).into_response();
    };
    // OpenRouter sends no `state` when the person refuses: nothing to finish.
    let Some(st) = q.state.as_deref().filter(|s| !s.is_empty()) else {
        return back(&state, "openrouter", Failure::Denied.code());
    };
    let scope = ctx.scope();
    let done = openrouter::complete(
        &state.db,
        &state.envelope,
        &state.oauth,
        scope,
        st,
        q.code.as_deref(),
    )
    .await;
    let c = match done {
        Ok(c) => c,
        Err(f) => {
            tracing::info!(outcome = f.code(), "openrouter connection not completed");
            return back(&state, "openrouter", f.code());
        }
    };
    match openrouter_provider(&state, scope, c.key, &c.extra).await {
        Ok(_) => back(&state, "openrouter", "connected"),
        Err(e) => {
            tracing::warn!(error = %e.message, "openrouter provider not saved");
            back(&state, "openrouter", "failed")
        }
    }
}

#[derive(Deserialize, ToSchema)]
#[schema(as = OpenRouterPaste)]
pub struct OpenRouterFinishRequest {
    /// What the start gave back.
    pub state: String,
    /// The code OpenRouter showed.
    pub code: String,
}

/// Finishes a connection with the code OpenRouter showed (`paste`).
#[utoipa::path(post, operation_id = "finishOpenRouterConnect", path = "/api/v1/providers/openrouter/finish", tag = "providers",
    request_body = OpenRouterFinishRequest,
    responses((status = 201, body = ProviderDto),
        (status = 422, body = Problem, description = "A code on `code`: `expired`, `refused`, `unreachable`...")))]
pub async fn openrouter_finish(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Json(req): Json<OpenRouterFinishRequest>,
) -> ApiResult<(StatusCode, Json<ProviderDto>)> {
    super::oauth::limit(&state, ctx.user_id)?;
    let scope = ctx.scope();
    let c = openrouter::complete(
        &state.db,
        &state.envelope,
        &state.oauth,
        scope,
        &req.state,
        Some(&req.code),
    )
    .await
    .map_err(|f| f.into_field("code"))?;
    let dto = openrouter_provider(&state, scope, c.key, &c.extra).await?;
    Ok((StatusCode::CREATED, Json(dto)))
}
