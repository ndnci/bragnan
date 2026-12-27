//! The page of an app on the web, for people without an account (ADR-0202): put there, changed and taken off by the
//! person, opened by anyone who has its address.

use axum::{
    Json,
    extract::{Path, State},
    http::{StatusCode, header},
    response::{IntoResponse, Response},
};
use bragnan_agent::live::Live;
use bragnan_agent::public_apps::{self, FEATURE, Key, Opened, Public, Shared};
use bragnan_core::error::{Error, ErrorKind};
use bragnan_db::db_err;
use bragnan_notify::text::texts;
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

use crate::{
    auth::{Authed, ClientMeta, limit_key},
    error::{ApiResult, Problem},
    routes::{files::audit, invitations::check_limit, runs::rfc3339},
    state::AppState,
};

/// The page of an app on the web, for the person who put it there.
#[derive(Serialize, ToSchema)]
pub struct PublicApp {
    pub app_id: String,
    pub title: String,
    /// The address to give.
    pub url: String,
    /// Visitors see what its views read from the APIs of the person.
    pub live: bool,
    /// It asks for a password.
    pub locked: bool,
    /// How many times it was opened.
    pub opened: i64,
    /// The app was changed since: visitors still see what it was.
    pub outdated: bool,
    #[schema(format = DateTime)]
    pub created_at: String,
    #[schema(format = DateTime)]
    pub updated_at: String,
}

fn dto(state: &AppState, p: Public) -> PublicApp {
    PublicApp {
        url: format!("{}/p/{}", state.cfg.public_url.trim_end_matches('/'), p.slug),
        app_id: p.app_id,
        title: p.title,
        live: p.live,
        locked: p.locked,
        opened: p.opened,
        outdated: p.outdated,
        created_at: rfc3339(p.created_at),
        updated_at: rfc3339(p.updated_at),
    }
}

#[derive(Deserialize, ToSchema)]
pub struct PutPublicApp {
    /// Shows visitors what its views read from the person's own APIs, read again every few minutes at most. Without it,
    /// those views say that they are only for the person.
    #[serde(default)]
    pub live: bool,
    /// Asks visitors for a password.
    #[serde(default)]
    pub locked: bool,
    /// A new password, 6 characters at least; without it, the page keeps the one it has.
    #[serde(default)]
    #[schema(min_length = 6, max_length = 128)]
    pub password: Option<String>,
}

fn on(state: &AppState) -> Result<(), Error> {
    if state.cfg.features.has(FEATURE) {
        return Ok(());
    }
    Err(Error::field("app", "feature_off"))
}

/// Puts the page of an installed app on the web, where anyone who has its address opens it without an account; or puts
/// there what the app is now. Its address stays the same. Its buttons send nothing.
#[utoipa::path(put, operation_id = "putPublicApp", path = "/api/v1/apps/{app_id}/public", tag = "apps",
    params(("app_id" = String, Path)), request_body = PutPublicApp,
    responses((status = 200, body = PublicApp), (status = 403, body = Problem), (status = 404, body = Problem),
              (status = 409, body = Problem), (status = 422, body = Problem)))]
pub async fn put(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(app_id): Path<String>,
    Json(req): Json<PutPublicApp>,
) -> ApiResult<Json<PublicApp>> {
    on(&state)?;
    let how = Shared {
        live: req.live,
        locked: req.locked,
        password: req.password,
    };
    let public = public_apps::put(&state.db, ctx.scope(), &app_id, how).await?;
    let mut tx = state.db.scoped(ctx.scope()).await?;
    audit(&mut tx, ctx.scope(), "app.public", "public_app", public.id).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(Json(dto(&state, public)))
}

/// Takes the page of an app off the web: its address opens nothing any more, and what it showed is deleted.
#[utoipa::path(delete, operation_id = "removePublicApp", path = "/api/v1/apps/{app_id}/public", tag = "apps",
    params(("app_id" = String, Path)), responses((status = 204), (status = 404, body = Problem)))]
pub async fn remove(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(app_id): Path<String>,
) -> ApiResult<StatusCode> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let id = public_apps::remove(&mut tx, &app_id).await?;
    audit(&mut tx, ctx.scope(), "app.public_stop", "public_app", id).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(StatusCode::NO_CONTENT)
}

/// The person's pages on the web.
#[utoipa::path(get, operation_id = "listPublicApps", path = "/api/v1/me/public-apps", tag = "apps",
    responses((status = 200, body = [PublicApp])))]
pub async fn list(State(state): State<AppState>, Authed(ctx): Authed) -> ApiResult<Json<Vec<PublicApp>>> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let all = public_apps::list(&mut tx).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(Json(all.into_iter().map(|p| dto(&state, p)).collect()))
}

#[derive(Deserialize, ToSchema)]
pub struct OpenPublicApp {
    /// What its address ends with.
    pub slug: String,
    #[serde(default)]
    pub password: Option<String>,
    /// What an opening with the password gave: it opens the page again without it.
    #[serde(default)]
    pub pass: Option<String>,
}

/// What a visitor sees.
#[derive(Serialize, ToSchema)]
pub struct OpenedPublicApp {
    /// It asks for its password, and says nothing else.
    pub locked: bool,
    pub page: Option<PublicAppPage>,
}

#[derive(Serialize, ToSchema)]
pub struct PublicAppPage {
    pub title: String,
    /// The language of whoever put it there.
    pub locale: String,
    /// Markdown, with its views.
    pub markdown: String,
    #[schema(format = DateTime)]
    pub updated_at: String,
    /// When the oldest of the values it reads was read.
    #[schema(format = DateTime)]
    pub read_at: Option<String>,
    pub pass: Option<String>,
}

/// Public: the page of an app at this address.
#[utoipa::path(post, operation_id = "openPublicApp", path = "/api/v1/shared/app", tag = "apps", request_body = OpenPublicApp,
    responses((status = 200, body = OpenedPublicApp), (status = 404, body = Problem), (status = 422, body = Problem),
              (status = 429, body = Problem)))]
pub async fn open(
    State(state): State<AppState>,
    ClientMeta(meta): ClientMeta,
    Json(req): Json<OpenPublicApp>,
) -> ApiResult<Response> {
    // A page many people open from one network, such as a class: more than what guards a sign-in.
    if !state.app_call_limiter.check(&limit_key(&meta, "public-app")) {
        return Err(Error::new(ErrorKind::RateLimited, "Too many attempts. Try again later.").into());
    }
    if !state.cfg.features.has(FEATURE) {
        return Err(Error::not_found().into());
    }
    let found = public_apps::find(&state.db, &req.slug).await?;
    let key = Key {
        password: req.password,
        pass: req.pass,
    };
    if found.tries(&key) {
        check_limit(&state, &meta, "public-app-password")?;
    }
    let reads = Live {
        db: &state.db,
        scope: found.scope(),
        envelope: &state.envelope,
        private: &state.cfg.api_private,
        tunnels: state.tunnels.as_ref(),
    };
    let words = texts(found.locale());
    let body = match found.open(reads, key, &words.views).await? {
        Opened::Locked => OpenedPublicApp {
            locked: true,
            page: None,
        },
        Opened::Page(p) => OpenedPublicApp {
            locked: false,
            page: Some(PublicAppPage {
                title: p.title,
                locale: p.locale,
                markdown: p.markdown,
                updated_at: rfc3339(p.updated_at),
                read_at: p.read_at.map(rfc3339),
                pass: p.pass,
            }),
        },
    };
    Ok(([(header::CACHE_CONTROL, "no-store")], Json(body)).into_response())
}
