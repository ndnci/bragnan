//! The page of an app made from an answer (ADR-0139): its text and views, and the connections its person
//! chose for the APIs it names. A package says which API it needs, never whose key goes there.

use std::collections::BTreeMap;

use axum::{
    Json,
    extract::{Path, State},
    http::StatusCode,
};
use bragnan_agent::answer_apps;
use bragnan_apis::{Setup, services, store};
use bragnan_apps::page;
use bragnan_db::db_err;
use serde::{Deserialize, Serialize};
use tokio_util::sync::CancellationToken;
use utoipa::ToSchema;
use uuid::Uuid;

use super::{apis, app_drafts};
use crate::{
    auth::Authed,
    error::{ApiResult, Problem},
    state::AppState,
};

/// The connection chosen for an API of the page.
#[derive(Serialize, ToSchema)]
pub struct AppChosenConnection {
    pub id: Uuid,
    pub name: String,
    /// Why nothing goes through it now: `off`, `waiting` (never approved) or `read_only` (the page sends,
    /// and the connection only lets one read).
    pub problem: Option<String>,
}

/// An API the page needs.
#[derive(Serialize, ToSchema)]
pub struct AppPageConnection {
    /// How the page names it.
    pub name: String,
    pub title: BTreeMap<String, String>,
    /// The ready-made service, when it is one.
    pub service: Option<String>,
    /// Where another API is and how it is signed in to, to prepare a connection to it.
    pub setup: Option<apis::SetupDto>,
    /// What its views read: `GET /orders`.
    pub reads: Vec<String>,
    /// What its buttons send: `POST /orders/{id}/sent`.
    pub sends: Vec<String>,
    pub chosen: Option<AppChosenConnection>,
    /// The person's own connections to the same API.
    pub fitting: Vec<Uuid>,
}

#[derive(Serialize, ToSchema)]
pub struct AppPage {
    pub checksum: String,
    /// The answer, with its views as they were written.
    pub markdown: String,
    pub connections: Vec<AppPageConnection>,
}

#[utoipa::path(get, operation_id = "getAppPage", path = "/api/v1/apps/{app_id}/page", tag = "apps",
    params(("app_id" = String, Path)),
    responses((status = 200, body = AppPage), (status = 403, body = Problem), (status = 404, body = Problem)))]
pub async fn get(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(app_id): Path<String>,
) -> ApiResult<Json<AppPage>> {
    let scope = ctx.scope();
    let installed = page::installed(&state.db, scope, &app_id).await?;
    let mut tx = state.db.scoped(scope).await?;
    let mine = store::list(&mut tx).await?;
    tx.commit().await.map_err(db_err)?;
    let connections = installed
        .connections
        .into_iter()
        .map(|(needed, chosen)| {
            let chosen = mine.iter().find(|c| Some(c.id) == chosen);
            let problem = |c: &store::Connection| {
                if c.setup.is_none() {
                    Some("waiting")
                } else if !c.enabled {
                    Some("off")
                } else if !c.allow_changes && !needed.sends.is_empty() {
                    Some("read_only")
                } else {
                    None
                }
            };
            AppPageConnection {
                service: match &needed.setup {
                    Setup::Service { service, .. } => services::find(service).map(|s| s.id.clone()),
                    Setup::Custom(_) => None,
                },
                setup: match &needed.setup {
                    Setup::Service { .. } => None,
                    Setup::Custom(_) => apis::shown(&needed.setup),
                },
                chosen: chosen.map(|c| AppChosenConnection {
                    id: c.id,
                    name: c.name.clone(),
                    problem: problem(c).map(str::to_owned),
                }),
                fitting: mine
                    .iter()
                    .filter(|c| c.setup.as_ref().is_some_and(|s| page::same_api(&needed.setup, s)))
                    .map(|c| c.id)
                    .collect(),
                name: needed.name,
                title: needed.title,
                reads: needed.reads,
                sends: needed.sends,
            }
        })
        .collect();
    Ok(Json(AppPage {
        checksum: installed.checksum,
        markdown: installed.markdown,
        connections,
    }))
}

#[derive(Deserialize, ToSchema)]
pub struct ChooseAppConnection {
    /// One of the person's own connections; null: none any more.
    #[schema(required = true)]
    pub connection_id: Option<Uuid>,
}

/// Chooses which of the person's connections an API of the page goes through.
#[utoipa::path(put, operation_id = "chooseAppConnection", path = "/api/v1/apps/{app_id}/connections/{name}",
    tag = "apps", params(("app_id" = String, Path), ("name" = String, Path)), request_body = ChooseAppConnection,
    responses((status = 204), (status = 403, body = Problem), (status = 404, body = Problem),
              (status = 422, body = Problem)))]
pub async fn choose(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path((app_id, name)): Path<(String, String)>,
    Json(b): Json<ChooseAppConnection>,
) -> ApiResult<StatusCode> {
    page::choose(&state.db, ctx.scope(), &app_id, &name, b.connection_id).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize, ToSchema)]
pub struct AppFromAnswer {
    /// What to call it; without one, the title of the answer.
    #[serde(default)]
    pub title: Option<String>,
}

/// Makes a draft of an app from an answer that does something once it is written (settings, quantities,
/// an API), and builds it. Nothing is installed: the person reads what it may do first.
#[utoipa::path(post, operation_id = "createAppFromAnswer", path = "/api/v1/runs/{id}/app", tag = "apps",
    params(("id" = Uuid, Path)), request_body = AppFromAnswer,
    responses((status = 201, body = app_drafts::DraftDto), (status = 404, body = Problem),
              (status = 409, body = Problem), (status = 422, body = Problem)))]
pub async fn from_answer(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
    Json(b): Json<AppFromAnswer>,
) -> ApiResult<(StatusCode, Json<app_drafts::DraftDto>)> {
    let builder = bragnan_agent::app_build::Builder {
        sandbox: state.sandbox.clone(),
        runtime: state.app_runtime()?,
    };
    let cancel = CancellationToken::new();
    // Stopped with the request: nobody waits for its picture any more.
    let _stop = cancel.clone().drop_guard();
    let title = b.title.as_deref();
    let draft = answer_apps::make(&state.db, ctx.scope(), &builder, id, title, &cancel).await?;
    Ok((StatusCode::CREATED, Json(app_drafts::draft_dto(&draft))))
}
