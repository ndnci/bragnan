//! Links that show an answer to someone without an account (ADR-0158): made, listed and stopped by the person, opened
//! by anyone who has one.

use axum::{
    Json,
    extract::{Path, Query, State},
    http::{StatusCode, header},
    response::{IntoResponse, Response},
};
use bragnan_agent::answer_links::{self, NewLink};
use bragnan_core::error::{Error, ErrorKind};
use bragnan_db::{db_err, sqlx};
use bragnan_notify::text::texts;
use serde::{Deserialize, Serialize};
use time::OffsetDateTime;
use utoipa::{IntoParams, ToSchema};
use uuid::Uuid;

use crate::{
    auth::{Authed, ClientMeta},
    error::{ApiResult, Problem},
    routes::{files::audit, invitations::check_limit, runs::rfc3339},
    state::AppState,
};

/// The feature that lets people share this way.
const FEATURE: &str = "answer_links";

/// A link to an answer, for the person who made it.
#[derive(Serialize, ToSchema)]
#[schema(as = AnswerLink)]
pub struct LinkDto {
    pub id: Uuid,
    /// The request whose answer it shows.
    pub run_id: Uuid,
    pub title: String,
    /// How many questions and answers it shows.
    pub exchanges: i32,
    /// How many times it was opened.
    pub opened: i32,
    #[schema(format = DateTime)]
    pub expires_at: String,
    #[schema(format = DateTime)]
    pub created_at: String,
}

impl From<answer_links::Link> for LinkDto {
    fn from(l: answer_links::Link) -> Self {
        Self {
            id: l.id,
            run_id: l.run_id,
            title: l.title,
            exchanges: l.exchanges,
            opened: l.opened,
            expires_at: rfc3339(l.expires_at),
            created_at: rfc3339(l.created_at),
        }
    }
}

#[derive(Deserialize, ToSchema)]
#[schema(as = NewAnswerLink)]
pub struct NewLinkRequest {
    /// Every question and answer of its conversation (the last 100), rather than this answer alone.
    #[serde(default)]
    pub whole: bool,
    /// 1 to 2160 hours (90 days).
    pub expires_in_hours: i64,
}

#[derive(Serialize, ToSchema)]
#[schema(as = CreatedAnswerLink)]
pub struct CreatedDto {
    pub link: LinkDto,
    /// The address to give, shown once.
    pub url: String,
}

fn on(state: &AppState) -> Result<(), Error> {
    if state.cfg.features.has(FEATURE) {
        return Ok(());
    }
    Err(Error::new(
        ErrorKind::Forbidden,
        "Sharing an answer by link is off on this Bragnan.",
    ))
}

/// Makes a link to the answer of a request, or to its whole conversation. It shows a copy made now, to anyone who has
/// it, until it expires or is stopped.
#[utoipa::path(post, operation_id = "shareAnswer", path = "/api/v1/runs/{id}/links", tag = "runs",
    params(("id" = Uuid, Path)), request_body = NewLinkRequest,
    responses((status = 201, body = CreatedDto), (status = 403, body = Problem), (status = 404, body = Problem),
              (status = 409, body = Problem), (status = 422, body = Problem)))]
pub async fn create(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
    Json(req): Json<NewLinkRequest>,
) -> ApiResult<(StatusCode, Json<CreatedDto>)> {
    on(&state)?;
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let locale: String = sqlx::query_scalar("SELECT locale FROM users WHERE id = app_user()")
        .fetch_one(&mut *tx)
        .await
        .map_err(db_err)?;
    let new = NewLink {
        whole: req.whole,
        expires_in_hours: req.expires_in_hours,
    };
    let (link, token) =
        answer_links::create(&mut tx, id, new, &texts(&locale).views, OffsetDateTime::now_utc()).await?;
    audit(&mut tx, ctx.scope(), "answer.link_create", "answer_link", link.id).await?;
    tx.commit().await.map_err(db_err)?;
    Ok((
        StatusCode::CREATED,
        Json(CreatedDto {
            link: link.into(),
            // After `#`: the browser keeps it, no server on the way writes it in its journal.
            url: format!("{}/shared#{token}", state.cfg.public_url.trim_end_matches('/')),
        }),
    ))
}

#[derive(Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct ListQuery {
    /// Only those of this request.
    pub run: Option<Uuid>,
}

#[utoipa::path(get, operation_id = "listAnswerLinks", path = "/api/v1/me/answer-links", tag = "runs", params(ListQuery),
    responses((status = 200, body = [LinkDto])))]
pub async fn list(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Query(q): Query<ListQuery>,
) -> ApiResult<Json<Vec<LinkDto>>> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let all = answer_links::list(&mut tx, q.run, OffsetDateTime::now_utc()).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(Json(all.into_iter().map(Into::into).collect()))
}

/// Stops a link: it opens nothing any more, and what it showed is deleted.
#[utoipa::path(delete, operation_id = "stopAnswerLink", path = "/api/v1/me/answer-links/{id}", tag = "runs",
    params(("id" = Uuid, Path)), responses((status = 204), (status = 404, body = Problem)))]
pub async fn stop(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
) -> ApiResult<StatusCode> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    answer_links::stop(&mut tx, id).await?;
    audit(&mut tx, ctx.scope(), "answer.link_stop", "answer_link", id).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize, ToSchema)]
#[schema(as = SharedAnswerToken)]
pub struct TokenRequest {
    pub token: String,
}

#[derive(Serialize, ToSchema)]
#[schema(as = SharedExchange)]
pub struct ExchangeDto {
    pub question: String,
    /// Markdown, with its views: charts, tables, cards.
    pub answer: String,
}

/// What a link shows.
#[derive(Serialize, ToSchema)]
#[schema(as = SharedAnswer)]
pub struct SharedDto {
    pub title: String,
    /// The language of whoever made it.
    pub locale: String,
    pub exchanges: Vec<ExchangeDto>,
    #[schema(format = DateTime)]
    pub created_at: String,
    #[schema(format = DateTime)]
    pub expires_at: String,
}

/// Public: what the link of this token shows.
#[utoipa::path(post, operation_id = "openSharedAnswer", path = "/api/v1/shared/answer", tag = "runs", request_body = TokenRequest,
    responses((status = 200, body = SharedDto), (status = 404, body = Problem), (status = 429, body = Problem)))]
pub async fn open(
    State(state): State<AppState>,
    ClientMeta(meta): ClientMeta,
    Json(req): Json<TokenRequest>,
) -> ApiResult<Response> {
    check_limit(&state, &meta, "shared-answer")?;
    if !state.cfg.features.has(FEATURE) {
        return Err(Error::not_found().into());
    }
    let shown = answer_links::open(state.db.system(), &req.token, OffsetDateTime::now_utc()).await?;
    let body = SharedDto {
        title: shown.title,
        locale: shown.locale,
        exchanges: shown
            .exchanges
            .0
            .into_iter()
            .map(|e| ExchangeDto {
                question: e.question,
                answer: e.answer,
            })
            .collect(),
        created_at: rfc3339(shown.created_at),
        expires_at: rfc3339(shown.expires_at),
    };
    Ok(([(header::CACHE_CONTROL, "no-store")], Json(body)).into_response())
}
