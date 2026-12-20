//! GitHub (ADR-0078): the instance's GitHub App made from a manifest (administrators), each
//! person's connection and the installations it sees, app drafts stored on GitHub, and the
//! deliveries GitHub sends. Browser steps always end with a redirect into the web app, the outcome
//! in the fragment (`/admin/github-app#github=<outcome>`). Tokens and keys are never returned.

use axum::{
    Json,
    body::Bytes,
    extract::{Path, Query, State},
    http::{HeaderMap, HeaderValue, StatusCode, header},
    response::{IntoResponse, Redirect, Response},
};
use bragnan_core::{Error, ErrorKind, app_links};
use bragnan_db::db_err;
use bragnan_github::account::{self, Repository, Status};
use bragnan_github::app::{self, AppInfo, Owner};
use bragnan_github::drafts::{self, Link};
use bragnan_github::webhook::{self, Delivery, Outcome, Rejected};
use bragnan_github::{Failure, valid_login};
use bragnan_identity::session::AuthContext;
use serde::{Deserialize, Serialize};
use utoipa::{IntoParams, ToSchema};
use uuid::Uuid;

use crate::{
    auth::Authed,
    error::{ApiError, ApiResult, Problem},
    routes::oauth::{StartDto, limit, started},
    state::AppState,
};

fn admin_only(ctx: &AuthContext) -> Result<(), Error> {
    if ctx.is_instance_admin {
        Ok(())
    } else {
        Err(Error::forbidden())
    }
}

/// The web app's sections: the app in Administration, the person's connection in My Bragnan.
const ADMIN_SECTION: &str = "githubApp";
const SECTION: &str = "github";

fn back(state: &AppState, section: &str, outcome: &str) -> Response {
    let base = state.cfg.public_url.trim_end_matches('/');
    let path = app_links::section(section).unwrap_or("/");
    Redirect::to(&format!("{base}{path}#github={outcome}")).into_response()
}

fn login(state: &AppState) -> Response {
    let base = state.cfg.public_url.trim_end_matches('/');
    Redirect::to(&format!("{base}/login")).into_response()
}

fn outcome_of(e: &Error) -> &'static str {
    for f in [
        Failure::Expired,
        Failure::NotConfigured,
        Failure::NotConnected,
        Failure::NeedsReconnect,
        Failure::Forbidden,
    ] {
        let code = f.code();
        if Error::from(f).message == e.message {
            return code;
        }
    }
    match e.kind {
        ErrorKind::Forbidden => "forbidden",
        ErrorKind::Conflict => "conflict",
        ErrorKind::RateLimited => "rate_limited",
        _ => "unreachable",
    }
}

// ── Administration ──────────────────────────────────────────────────────────

#[derive(Serialize, ToSchema)]
#[schema(as = GithubAdmin)]
pub struct AdminDto {
    /// The instance's app; absent until one is made.
    pub app: Option<AppInfo>,
    /// The name proposed for a new app.
    pub default_name: String,
    /// Why GitHub cannot send events here: `not_https` or `local_address`; absent when it can.
    pub webhooks_blocked: Option<String>,
}

#[utoipa::path(get, operation_id = "getGithubAdmin", path = "/api/v1/admin/github", tag = "github",
    responses((status = 200, body = AdminDto), (status = 403, body = Problem)))]
pub async fn admin_view(State(state): State<AppState>, Authed(ctx): Authed) -> ApiResult<Json<AdminDto>> {
    admin_only(&ctx)?;
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let app = app::get(&mut tx, &state.github).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(Json(AdminDto {
        app,
        default_name: app::default_name(&state.github),
        webhooks_blocked: state.github.webhooks_blocked().map(str::to_owned),
    }))
}

#[derive(Deserialize, IntoParams)]
pub struct ManifestQuery {
    /// `personal` (the administrator's own GitHub account) or `organization`.
    pub owner: String,
    /// The organization's login, when `owner` is `organization`.
    pub organization: Option<String>,
    /// The app's name on GitHub (34 characters at most).
    pub name: String,
}

/// A page of its own that posts the app's manifest to GitHub: the web app's policy only lets
/// forms go to its own origin. Opened by the browser (a link), for an administrator.
#[utoipa::path(get, operation_id = "githubManifestPage", path = "/api/v1/admin/github/manifest", tag = "github",
    params(ManifestQuery),
    responses((status = 200, description = "An HTML page that sends the manifest to GitHub", content_type = "text/html"),
        (status = 303, description = "Back into the web app when the form is wrong"), (status = 403, body = Problem)))]
pub async fn manifest_page(
    State(state): State<AppState>,
    auth: Result<Authed, ApiError>,
    Query(q): Query<ManifestQuery>,
) -> Response {
    let Ok(Authed(ctx)) = auth else {
        return login(&state);
    };
    if !ctx.is_instance_admin {
        return back(&state, ADMIN_SECTION, "forbidden");
    }
    let owner = match (q.owner.as_str(), q.organization.as_deref().map(str::trim)) {
        ("personal", _) => Owner::Personal,
        ("organization", Some(org)) if valid_login(org) => Owner::Organization(org.to_owned()),
        _ => return back(&state, ADMIN_SECTION, "invalid"),
    };
    let scope = ctx.scope();
    let locale: String = match state.db.scoped(scope).await {
        Ok(mut tx) => {
            let l = bragnan_db::sqlx::query_scalar("SELECT locale FROM users WHERE id = $1")
                .bind(scope.user_id)
                .fetch_one(&mut *tx)
                .await
                .unwrap_or_else(|_| "en".to_owned());
            let _ = tx.commit().await;
            l
        }
        Err(_) => "en".to_owned(),
    };
    match app::begin_manifest(&state.db, &state.github, scope, owner, q.name.trim(), &locale).await {
        Ok(page) => {
            let mut res = (StatusCode::OK, page.html).into_response();
            let h = res.headers_mut();
            h.insert(
                header::CONTENT_TYPE,
                HeaderValue::from_static("text/html; charset=utf-8"),
            );
            h.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
            if let Ok(csp) = HeaderValue::from_str(&page.content_security_policy) {
                h.insert(header::CONTENT_SECURITY_POLICY, csp);
            }
            res
        }
        Err(e) if e.kind == ErrorKind::Validation => back(&state, ADMIN_SECTION, "invalid"),
        Err(e) => back(&state, ADMIN_SECTION, outcome_of(&e)),
    }
}

#[derive(Deserialize, IntoParams)]
pub struct CallbackQuery {
    pub code: Option<String>,
    pub state: Option<String>,
    /// Set by GitHub when the person cancelled.
    pub error: Option<String>,
}

/// GitHub sends the administrator back here once the app is registered.
#[utoipa::path(get, operation_id = "githubManifestCallback", path = "/api/v1/github/manifest/callback", tag = "github",
    params(CallbackQuery), responses((status = 303, description = "Back into the web app")))]
pub async fn manifest_callback(
    State(state): State<AppState>,
    auth: Result<Authed, ApiError>,
    Query(q): Query<CallbackQuery>,
) -> Response {
    let Ok(Authed(ctx)) = auth else {
        return login(&state);
    };
    if !ctx.is_instance_admin {
        return back(&state, ADMIN_SECTION, "forbidden");
    }
    let (Some(code), Some(st)) = (q.code, q.state.filter(|s| s.len() <= 200)) else {
        return back(&state, ADMIN_SECTION, "expired");
    };
    match app::complete_manifest(&state.db, &state.envelope, &state.github, ctx.scope(), &code, &st).await {
        Ok(_) => back(&state, ADMIN_SECTION, "created"),
        Err(e) => {
            tracing::info!(error = %e.message, "GitHub App not created");
            back(&state, ADMIN_SECTION, outcome_of(&e))
        }
    }
}

#[derive(Serialize, ToSchema)]
#[schema(as = GithubTest)]
pub struct TestDto {
    pub ok: bool,
    /// Why not: a stable code.
    pub error: Option<String>,
}

#[utoipa::path(post, operation_id = "testGithubApp", path = "/api/v1/admin/github/test", tag = "github",
    responses((status = 200, body = TestDto), (status = 403, body = Problem)))]
pub async fn test(State(state): State<AppState>, Authed(ctx): Authed) -> ApiResult<Json<TestDto>> {
    admin_only(&ctx)?;
    limit(&state, ctx.user_id)?;
    let r = app::test(&state.db, &state.envelope, &state.github, ctx.scope()).await;
    Ok(Json(TestDto {
        ok: r.is_ok(),
        error: r.err().map(|f| f.code().to_owned()),
    }))
}

/// Removes the app from Bragnan with every connection to it; it stays on GitHub until deleted there.
#[utoipa::path(delete, operation_id = "removeGithubApp", path = "/api/v1/admin/github", tag = "github",
    responses((status = 204), (status = 403, body = Problem), (status = 404, body = Problem)))]
pub async fn remove(State(state): State<AppState>, Authed(ctx): Authed) -> ApiResult<StatusCode> {
    admin_only(&ctx)?;
    app::remove(&state.db, ctx.scope()).await?;
    Ok(StatusCode::NO_CONTENT)
}

// ── A person's connection ───────────────────────────────────────────────────

/// GitHub as the signed-in person sees it; installations are listed again when an hour old.
#[utoipa::path(get, operation_id = "getGithub", path = "/api/v1/github", tag = "github",
    responses((status = 200, body = Status), (status = 401, body = Problem)))]
pub async fn status(State(state): State<AppState>, Authed(ctx): Authed) -> ApiResult<Json<Status>> {
    Ok(Json(
        account::status(&state.db, &state.envelope, &state.github, ctx.scope(), true).await?,
    ))
}

/// Starts the sign-in at GitHub; answers where to send the browser.
#[utoipa::path(post, operation_id = "connectGithub", path = "/api/v1/github/connect", tag = "github",
    responses((status = 201, body = StartDto), (status = 409, body = Problem), (status = 429, body = Problem),
        (status = 503, body = Problem)))]
pub async fn connect(
    State(state): State<AppState>,
    Authed(ctx): Authed,
) -> ApiResult<(StatusCode, Json<StartDto>)> {
    limit(&state, ctx.user_id)?;
    let url = account::begin(&state.db, &state.envelope, &state.github, ctx.scope()).await?;
    Ok(started(url))
}

/// GitHub sends the person back here after the sign-in. With no installation yet, the browser goes
/// on to GitHub's page to install the app.
#[utoipa::path(get, operation_id = "githubCallback", path = "/api/v1/github/callback", tag = "github",
    params(CallbackQuery), responses((status = 303, description = "Back into the web app, or on to install the app")))]
pub async fn callback(
    State(state): State<AppState>,
    auth: Result<Authed, ApiError>,
    Query(q): Query<CallbackQuery>,
) -> Response {
    let Ok(Authed(ctx)) = auth else {
        return login(&state);
    };
    if q.error.is_some() {
        return back(&state, SECTION, "denied");
    }
    let (Some(code), Some(st)) = (
        q.code.filter(|c| c.len() <= 200),
        q.state.filter(|s| s.len() <= 200),
    ) else {
        return back(&state, SECTION, "expired");
    };
    let scope = ctx.scope();
    match account::complete(&state.db, &state.envelope, &state.github, scope, &code, &st).await {
        Ok(0) => {
            // Nothing installed yet: on to GitHub's own page to pick accounts and repositories.
            let slug = match state.db.scoped(scope).await {
                Ok(mut tx) => {
                    let s = app::get(&mut tx, &state.github)
                        .await
                        .ok()
                        .flatten()
                        .map(|a| a.install_url);
                    let _ = tx.commit().await;
                    s
                }
                Err(_) => None,
            };
            match slug {
                Some(url) => Redirect::to(&url).into_response(),
                None => back(&state, SECTION, "connected"),
            }
        }
        Ok(_) => back(&state, SECTION, "connected"),
        Err(e) => {
            tracing::info!(error = %e.message, "GitHub sign-in not completed");
            back(&state, SECTION, outcome_of(&e))
        }
    }
}

#[derive(Deserialize, IntoParams)]
pub struct SetupQuery {
    /// Ignored: GitHub warns it can be forged. The person's own token says what is installed.
    pub installation_id: Option<String>,
    pub setup_action: Option<String>,
}

/// GitHub sends the browser here after an installation is added or changed. The installation in
/// the address is never trusted: the person's own token lists what they can see.
#[utoipa::path(get, operation_id = "githubSetup", path = "/api/v1/github/setup", tag = "github",
    params(SetupQuery), responses((status = 303, description = "Back into the web app, or on to sign in at GitHub")))]
pub async fn setup(
    State(state): State<AppState>,
    auth: Result<Authed, ApiError>,
    Query(_q): Query<SetupQuery>,
) -> Response {
    let Ok(Authed(ctx)) = auth else {
        return login(&state);
    };
    let scope = ctx.scope();
    match account::list_installations(&state.db, &state.envelope, &state.github, scope).await {
        Ok(_) => back(&state, SECTION, "installed"),
        Err(_) => match account::begin(&state.db, &state.envelope, &state.github, scope).await {
            // Not connected yet (or no longer): sign in first, then the list is read.
            Ok(url) => Redirect::to(&url).into_response(),
            Err(e) => back(&state, SECTION, outcome_of(&e)),
        },
    }
}

/// Lists the installations again now.
#[utoipa::path(post, operation_id = "refreshGithub", path = "/api/v1/github/refresh", tag = "github",
    responses((status = 200, body = Status), (status = 409, body = Problem), (status = 429, body = Problem)))]
pub async fn refresh(State(state): State<AppState>, Authed(ctx): Authed) -> ApiResult<Json<Status>> {
    limit(&state, ctx.user_id)?;
    let scope = ctx.scope();
    account::list_installations(&state.db, &state.envelope, &state.github, scope).await?;
    Ok(Json(
        account::status(&state.db, &state.envelope, &state.github, scope, false).await?,
    ))
}

/// Removes the person's connection; the token is revoked at GitHub.
#[utoipa::path(delete, operation_id = "disconnectGithub", path = "/api/v1/github", tag = "github",
    responses((status = 204), (status = 404, body = Problem)))]
pub async fn disconnect(State(state): State<AppState>, Authed(ctx): Authed) -> ApiResult<StatusCode> {
    account::disconnect(&state.db, &state.envelope, &state.github, ctx.scope()).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// The repositories the person reaches through their installations.
#[utoipa::path(get, operation_id = "listGithubRepositories", path = "/api/v1/github/repositories", tag = "github",
    responses((status = 200, body = [Repository]), (status = 409, body = Problem)))]
pub async fn repositories(
    State(state): State<AppState>,
    Authed(ctx): Authed,
) -> ApiResult<Json<Vec<Repository>>> {
    Ok(Json(
        account::repositories(&state.db, &state.envelope, &state.github, ctx.scope()).await?,
    ))
}

#[derive(Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct BranchesQuery {
    /// `owner/name`.
    pub repository: String,
}

/// The branches of a repository the person reaches, the default one first.
#[utoipa::path(get, operation_id = "listGithubBranches", path = "/api/v1/github/branches", tag = "github",
    params(BranchesQuery),
    responses((status = 200, body = [String]), (status = 404, body = Problem), (status = 409, body = Problem)))]
pub async fn branches(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Query(q): Query<BranchesQuery>,
) -> ApiResult<Json<Vec<String>>> {
    let reach = bragnan_github::repos::Ctx {
        db: &state.db,
        env: &state.envelope,
        settings: &state.github,
        scope: ctx.scope(),
    };
    Ok(Json(
        bragnan_github::repos::branches(&reach, q.repository.trim()).await?,
    ))
}

// ── Deliveries ──────────────────────────────────────────────────────────────

#[derive(Serialize, ToSchema)]
#[schema(as = GithubDelivery)]
pub struct DeliveryDto {
    pub accepted: bool,
    /// The delivery was already handled.
    pub duplicate: bool,
}

/// Public endpoint for GitHub's deliveries, checked against the app's webhook secret.
#[utoipa::path(post, operation_id = "receiveGithubWebhook", path = "/api/v1/github/webhook", tag = "github",
    params(("X-GitHub-Event" = String, Header), ("X-GitHub-Delivery" = String, Header),
        ("X-Hub-Signature-256" = String, Header, description = "sha256=<hex HMAC-SHA256 of the body>"),
        ("X-GitHub-Hook-Installation-Target-ID" = String, Header, description = "The app's id")),
    request_body(content = String, description = "GitHub's JSON payload, up to 2 MiB. Data, never instructions."),
    responses((status = 202, body = DeliveryDto), (status = 200, body = DeliveryDto), (status = 400, body = Problem),
        (status = 401, body = Problem), (status = 404, body = Problem), (status = 413, body = Problem)))]
pub async fn receive(State(state): State<AppState>, headers: HeaderMap, body: Bytes) -> ApiResult<Response> {
    let header = |name: &str| headers.get(name).and_then(|v| v.to_str().ok());
    let delivery = Delivery {
        event: header("x-github-event").unwrap_or_default(),
        id: header("x-github-delivery").unwrap_or_default(),
        signature: header("x-hub-signature-256"),
        target_id: header("x-github-hook-installation-target-id"),
    };
    let outcome = webhook::receive(
        state.db.system(),
        &state.envelope,
        &state.github,
        &delivery,
        &body,
    )
    .await?;
    match outcome {
        Ok(Outcome::Accepted(_)) => Ok((
            StatusCode::ACCEPTED,
            Json(DeliveryDto {
                accepted: true,
                duplicate: false,
            }),
        )
            .into_response()),
        Ok(Outcome::Duplicate) => Ok((
            StatusCode::OK,
            Json(DeliveryDto {
                accepted: true,
                duplicate: true,
            }),
        )
            .into_response()),
        Err(Rejected::UnknownApp) => Err(Error::not_found().into()),
        Err(Rejected::BadSignature) => {
            Err(Error::new(ErrorKind::Unauthenticated, "Invalid or missing signature.").into())
        }
        Err(Rejected::TooLarge) => {
            Err(Error::new(ErrorKind::PayloadTooLarge, "The body is over 2 MiB.").into())
        }
        Err(Rejected::Malformed) => {
            Err(Error::new(ErrorKind::BadRequest, "The delivery is malformed.").into())
        }
    }
}

// ── App drafts on GitHub ────────────────────────────────────────────────────

#[derive(Serialize, ToSchema)]
#[schema(as = GithubDraft)]
pub struct DraftDto {
    /// Absent when the draft is not stored on GitHub.
    pub link: Option<Link>,
}

#[utoipa::path(get, operation_id = "getAppDraftGithub", path = "/api/v1/apps/drafts/{id}/github", tag = "github",
    params(("id" = Uuid, Path)), responses((status = 200, body = DraftDto)))]
pub async fn draft(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<DraftDto>> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let link = drafts::get(&mut tx, &state.github, id).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(Json(DraftDto { link }))
}

#[derive(Deserialize, ToSchema)]
#[schema(as = GithubDraftInput)]
pub struct DraftInput {
    /// `owner/name`, a repository the person can push to.
    pub repository: String,
    /// The repository's default branch when absent.
    pub branch: Option<String>,
}

/// Stores a draft on GitHub, then pushes it; each new revision becomes a commit.
#[utoipa::path(put, operation_id = "linkAppDraftGithub", path = "/api/v1/apps/drafts/{id}/github", tag = "github",
    params(("id" = Uuid, Path)), request_body = DraftInput,
    responses((status = 200, body = Link), (status = 404, body = Problem), (status = 409, body = Problem),
        (status = 422, body = Problem)))]
pub async fn link_draft(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
    Json(input): Json<DraftInput>,
) -> ApiResult<Json<Link>> {
    limit(&state, ctx.user_id)?;
    let branch = input.branch.as_deref().map(str::trim).filter(|b| !b.is_empty());
    let link = drafts::link(
        &state.db,
        &state.envelope,
        &state.github,
        ctx.scope(),
        id,
        input.repository.trim(),
        branch,
    )
    .await?;
    Ok(Json(link))
}

#[utoipa::path(delete, operation_id = "unlinkAppDraftGithub", path = "/api/v1/apps/drafts/{id}/github", tag = "github",
    params(("id" = Uuid, Path)), responses((status = 204), (status = 404, body = Problem)))]
pub async fn unlink_draft(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
) -> ApiResult<StatusCode> {
    drafts::unlink(&state.db, ctx.scope(), id).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize, ToSchema)]
#[schema(as = GithubPushInput)]
pub struct PushInput {
    /// Push on top of a branch that changed on GitHub.
    #[serde(default)]
    pub anyway: bool,
}

/// Pushes the draft's current revision now.
#[utoipa::path(post, operation_id = "pushAppDraftGithub", path = "/api/v1/apps/drafts/{id}/github/push", tag = "github",
    params(("id" = Uuid, Path)), request_body = PushInput,
    responses((status = 200, body = Link), (status = 404, body = Problem), (status = 409, body = Problem)))]
pub async fn push_draft(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
    Json(input): Json<PushInput>,
) -> ApiResult<Json<Link>> {
    limit(&state, ctx.user_id)?;
    let link = drafts::push(
        &state.db,
        &state.envelope,
        &state.github,
        ctx.scope(),
        id,
        input.anyway,
    )
    .await?;
    Ok(Json(link))
}
