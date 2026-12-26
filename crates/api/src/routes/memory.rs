//! Memory, contexts, documents, the knowledge graph and people (ADR-0011).
//!
//! Everything runs in the caller's scope (RLS): a user only ever sees their own memory and what a
//! workspace member chose to share with the workspace. The agent's memory step and tools use the
//! same functions as these routes.

use axum::{
    Json,
    body::Bytes,
    extract::{Path, Query, State},
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Response},
};
use bragnan_agent::embedding_models::{self, Step};
use bragnan_agent::memory::{self as agent_memory, EmbedderState};
use bragnan_agent::voice_local::Assessment;
use bragnan_core::Error;
use bragnan_core::error::ErrorKind;
use bragnan_db::{Tx, db_err, sqlx};
use bragnan_memory::contexts::{self, Context, ContextEvent, ContextMessage, ContextPatch};
use bragnan_memory::corrections::{self, Correction};
use bragnan_memory::export::{self, Export, ImportReport};
use bragnan_memory::forget::{self, Forgotten};
use bragnan_memory::graph::{self, Entity, EntityPatch, EntityRef, Graph, GraphQuery, Relation};
use bragnan_memory::ingest::{self, Added, ChunkView, NewSource, Source};
use bragnan_memory::local_models::Machine;
use bragnan_memory::people::{self, DuplicatePair, Person, PersonFields};
use bragnan_memory::search::{self, Hit};
use bragnan_memory::store::{self, ListFilter, MemoryItem, MemoryPatch, NewMemory, Provenance, Remembered};
use serde::{Deserialize, Deserializer, Serialize};
use utoipa::{IntoParams, ToSchema};
use uuid::Uuid;

use crate::{
    auth::Authed,
    error::{ApiResult, Problem},
    state::AppState,
};

/// Distinguishes an absent field (`None`) from an explicit `null` (`Some(None)`).
pub(crate) fn present<'de, D, T>(d: D) -> Result<Option<Option<T>>, D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de>,
{
    Option::<T>::deserialize(d).map(Some)
}

fn parse_time(field: &str, s: &str) -> Result<time::OffsetDateTime, Error> {
    time::OffsetDateTime::parse(s, &time::format_description::well_known::Rfc3339)
        .map_err(|_| Error::field(field, "invalid"))
}

async fn commit(tx: Tx) -> Result<(), Error> {
    tx.commit().await.map_err(db_err)
}

// ── Status and private mode ─────────────────────────────────────────────────

#[derive(Serialize, ToSchema)]
pub struct MemoryStatus {
    /// Nothing new is remembered; messages are deleted after a day.
    pub private_mode: bool,
    pub items: i64,
    /// Contradictions and hypotheses waiting for the user.
    pub to_review: i64,
    pub contexts: i64,
    pub sources: i64,
    pub people: i64,
    /// `hybrid` (words and meaning) or `lexical` (words only).
    pub search: String,
}

#[utoipa::path(get, operation_id = "getMemoryStatus", path = "/api/v1/memory/status", tag = "memory",
    responses((status = 200, body = MemoryStatus)))]
pub async fn status(State(state): State<AppState>, Authed(ctx): Authed) -> ApiResult<Json<MemoryStatus>> {
    let scope = ctx.scope();
    let hybrid = state.embedders.for_search(&state.db, scope).await.is_some();
    let mut tx = state.db.scoped(scope).await?;
    let private_mode = store::private_mode(&mut tx).await?;
    let (items, to_review, contexts, sources, people): (i64, i64, i64, i64, i64) = sqlx::query_as(
        "SELECT
           (SELECT count(*) FROM memory_items WHERE user_id = app_user() AND superseded_at IS NULL),
           (SELECT count(*) FROM memory_items WHERE user_id = app_user() AND superseded_at IS NULL
              AND (conflicts_with IS NOT NULL OR status = 'hypothesis')),
           (SELECT count(*) FROM contexts WHERE user_id = app_user() AND merged_into IS NULL AND archived_at IS NULL),
           (SELECT count(*) FROM sources s WHERE s.user_id = app_user() AND NOT s.knowledge
              AND NOT EXISTS (SELECT 1 FROM sources n WHERE n.replaces_id = s.id AND n.status = 'indexed')),
           (SELECT count(*) FROM people WHERE user_id = app_user())",
    )
    .fetch_one(&mut *tx)
    .await
    .map_err(db_err)?;
    commit(tx).await?;
    Ok(Json(MemoryStatus {
        private_mode,
        items,
        to_review,
        contexts,
        sources,
        people,
        search: if hybrid { "hybrid" } else { "lexical" }.into(),
    }))
}

#[derive(Deserialize, ToSchema)]
pub struct PrivateModeRequest {
    pub on: bool,
}

#[utoipa::path(put, operation_id = "setPrivateMode", path = "/api/v1/memory/private", tag = "memory",
    request_body = PrivateModeRequest, responses((status = 200, body = MemoryStatus)))]
pub async fn set_private(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Json(req): Json<PrivateModeRequest>,
) -> ApiResult<Json<MemoryStatus>> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    store::set_private_mode(&mut tx, req.on).await?;
    commit(tx).await?;
    status(State(state), Authed(ctx)).await
}

// ── Items ───────────────────────────────────────────────────────────────────

#[derive(Deserialize, IntoParams)]
pub struct ListItemsQuery {
    /// `profile`, `episodic`, `semantic` or `procedural`.
    pub layer: Option<String>,
    /// `confirmed`, `inferred` or `hypothesis`.
    pub status: Option<String>,
    pub context_id: Option<Uuid>,
    /// Items about this entity.
    pub subject_id: Option<Uuid>,
    /// Only contradictions and hypotheses waiting for a decision.
    #[serde(default)]
    pub review: bool,
    /// Items updated before this instant (RFC 3339), for the next page.
    pub before: Option<String>,
    /// 1–200, default 50.
    pub limit: Option<i64>,
}

#[utoipa::path(get, operation_id = "listMemoryItems", path = "/api/v1/memory/items", tag = "memory",
    params(ListItemsQuery), responses((status = 200, body = Vec<MemoryItem>)))]
pub async fn list_items(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Query(q): Query<ListItemsQuery>,
) -> ApiResult<Json<Vec<MemoryItem>>> {
    let before = q.before.as_deref().map(|s| parse_time("before", s)).transpose()?;
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let items = store::list(
        &mut tx,
        &ListFilter {
            layer: q.layer,
            status: q.status,
            context_id: q.context_id,
            subject_id: q.subject_id,
            needs_review: q.review,
            include_shared: true,
            limit: q.limit.unwrap_or(50).clamp(1, 200),
            before,
        },
    )
    .await?;
    commit(tx).await?;
    Ok(Json(items))
}

#[derive(Deserialize, ToSchema)]
pub struct CreateItemRequest {
    pub content: String,
    /// Default `semantic`.
    pub layer: Option<String>,
    /// One current value per key (e.g. `user.city`): a new value replaces the old one.
    pub fact_key: Option<String>,
    #[serde(default)]
    pub about: Vec<EntityRefDto>,
    pub context_id: Option<Uuid>,
    pub importance: Option<f32>,
    /// `normal`, `personal` or `sensitive`.
    pub sensitivity: Option<String>,
    /// Share with the workspace (read only for the other members).
    #[serde(default)]
    pub shared: bool,
    pub workspace_id: Option<Uuid>,
}

#[derive(Deserialize, ToSchema)]
pub struct EntityRefDto {
    pub name: String,
    /// `person`, `project`, `topic`, `organization`, `place`, `document`, `event` or `thing`.
    pub kind: Option<String>,
}

impl From<EntityRefDto> for EntityRef {
    fn from(e: EntityRefDto) -> Self {
        EntityRef {
            name: e.name,
            kind: e.kind.unwrap_or_else(|| "thing".into()),
        }
    }
}

#[utoipa::path(post, operation_id = "createMemoryItem", path = "/api/v1/memory/items", tag = "memory",
    request_body = CreateItemRequest,
    responses((status = 201, body = Remembered), (status = 422, body = Problem)))]
pub async fn create_item(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Json(req): Json<CreateItemRequest>,
) -> ApiResult<(StatusCode, Json<Remembered>)> {
    if bragnan_core::redact::looks_like_secret(&req.content) {
        return Err(Error::field("content", "contains_secret").into());
    }
    let scope = ctx.scope();
    let mut tx = state.db.scoped(scope).await?;
    let r = store::remember(
        &mut tx,
        scope,
        NewMemory {
            workspace_id: req.workspace_id,
            context_id: req.context_id,
            layer: req.layer.unwrap_or_else(|| "semantic".into()),
            content: req.content,
            fact_key: req.fact_key.filter(|k| !k.trim().is_empty()),
            about: req.about.into_iter().map(Into::into).collect(),
            status: "confirmed".into(),
            importance: req.importance,
            sensitivity: req.sensitivity,
            author: "user".into(),
            shared: req.shared,
            ..Default::default()
        },
    )
    .await?;
    if r.item().is_some() {
        agent_memory::request_embedding(&mut tx, scope).await?;
    }
    commit(tx).await?;
    Ok((StatusCode::CREATED, Json(r)))
}

#[derive(Deserialize, ToSchema)]
pub struct UpdateItemRequest {
    /// A new text creates a new version (the old one stays as history).
    pub content: Option<String>,
    pub layer: Option<String>,
    pub importance: Option<f32>,
    pub sensitivity: Option<String>,
    #[serde(default, deserialize_with = "present")]
    #[schema(value_type = Option<String>, format = DateTime)]
    pub valid_from: Option<Option<String>>,
    #[serde(default, deserialize_with = "present")]
    #[schema(value_type = Option<String>, format = DateTime)]
    pub valid_to: Option<Option<String>>,
    pub shared: Option<bool>,
    #[serde(default, deserialize_with = "present")]
    #[schema(value_type = Option<Uuid>)]
    pub context_id: Option<Option<Uuid>>,
}

#[utoipa::path(patch, operation_id = "updateMemoryItem", path = "/api/v1/memory/items/{id}", tag = "memory",
    params(("id" = Uuid, Path)), request_body = UpdateItemRequest,
    responses((status = 200, body = MemoryItem), (status = 404, body = Problem), (status = 422, body = Problem)))]
pub async fn update_item(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
    Json(req): Json<UpdateItemRequest>,
) -> ApiResult<Json<MemoryItem>> {
    if req
        .content
        .as_deref()
        .is_some_and(bragnan_core::redact::looks_like_secret)
    {
        return Err(Error::field("content", "contains_secret").into());
    }
    let opt_time =
        |f: &str, v: Option<Option<String>>| -> Result<Option<Option<time::OffsetDateTime>>, Error> {
            v.map(|o| o.map(|s| parse_time(f, &s)).transpose()).transpose()
        };
    let patch = MemoryPatch {
        content: req.content,
        layer: req.layer,
        importance: req.importance,
        sensitivity: req.sensitivity,
        valid_from: opt_time("valid_from", req.valid_from)?,
        valid_to: opt_time("valid_to", req.valid_to)?,
        shared: req.shared,
        context_id: req.context_id,
    };
    let scope = ctx.scope();
    let mut tx = state.db.scoped(scope).await?;
    let item = store::update(&mut tx, scope, id, patch).await?;
    agent_memory::request_embedding(&mut tx, scope).await?;
    commit(tx).await?;
    Ok(Json(item))
}

#[utoipa::path(delete, operation_id = "forgetMemoryItem", path = "/api/v1/memory/items/{id}", tag = "memory",
    params(("id" = Uuid, Path)), responses((status = 200, body = Forgotten), (status = 404, body = Problem)))]
pub async fn forget_item(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<Forgotten>> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let f = forget::forget_item(&mut tx, id).await?;
    commit(tx).await?;
    Ok(Json(f))
}

#[utoipa::path(get, operation_id = "listMemoryVersions", path = "/api/v1/memory/items/{id}/versions", tag = "memory",
    params(("id" = Uuid, Path)), responses((status = 200, body = Vec<MemoryItem>), (status = 404, body = Problem)))]
pub async fn versions(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<Vec<MemoryItem>>> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let v = store::versions(&mut tx, id).await?;
    commit(tx).await?;
    Ok(Json(v))
}

#[utoipa::path(get, operation_id = "getMemoryProvenance", path = "/api/v1/memory/items/{id}/provenance", tag = "memory",
    params(("id" = Uuid, Path)), responses((status = 200, body = Provenance), (status = 404, body = Problem)))]
pub async fn provenance(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<Provenance>> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let p = store::provenance(&mut tx, id).await?;
    commit(tx).await?;
    Ok(Json(p))
}

#[utoipa::path(post, operation_id = "confirmMemoryItem", path = "/api/v1/memory/items/{id}/confirm", tag = "memory",
    params(("id" = Uuid, Path)), responses((status = 200, body = MemoryItem), (status = 404, body = Problem)))]
pub async fn confirm(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<MemoryItem>> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let item = store::confirm(&mut tx, id).await?;
    commit(tx).await?;
    Ok(Json(item))
}

#[derive(Deserialize, ToSchema)]
pub struct ResolveRequest {
    /// Keep this (newer) statement and drop the one it contradicts; `false` drops this one.
    pub keep_new: bool,
}

#[utoipa::path(post, operation_id = "resolveMemoryConflict", path = "/api/v1/memory/items/{id}/resolve", tag = "memory",
    params(("id" = Uuid, Path)), request_body = ResolveRequest,
    responses((status = 200, body = MemoryItem), (status = 404, body = Problem), (status = 422, body = Problem)))]
pub async fn resolve(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
    Json(req): Json<ResolveRequest>,
) -> ApiResult<Json<MemoryItem>> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let item = store::resolve(&mut tx, id, req.keep_new).await?;
    commit(tx).await?;
    Ok(Json(item))
}

#[derive(Deserialize, ToSchema)]
pub struct SearchRequest {
    pub query: String,
    /// Search memories (default true).
    pub memories: Option<bool>,
    /// Search documents (default true).
    pub documents: Option<bool>,
    pub context_id: Option<Uuid>,
    /// 1–50, default 12.
    pub limit: Option<usize>,
}

#[derive(Serialize, ToSchema)]
pub struct SearchResult {
    pub hits: Vec<Hit>,
    /// `hybrid` (words and meaning) or `lexical` (words only).
    pub strategy: String,
}

#[utoipa::path(post, operation_id = "searchMemory", path = "/api/v1/memory/search", tag = "memory",
    request_body = SearchRequest, responses((status = 200, body = SearchResult), (status = 422, body = Problem)))]
pub async fn search_memory(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Json(req): Json<SearchRequest>,
) -> ApiResult<Json<SearchResult>> {
    let query = req.query.trim().to_string();
    if query.chars().count() < 2 || query.chars().count() > 500 {
        return Err(Error::field("query", "length").into());
    }
    let scope = ctx.scope();
    // The question's vector first: no database transaction waits for a model.
    let embedder = match state.embedders.for_search(&state.db, scope).await {
        Some(e) => bragnan_memory::embed::ahead(e, &query).await,
        None => None,
    };
    let mut tx = state.db.scoped(scope).await?;
    let locale = store::user_locale(&mut tx).await?;
    let mut q = search::Query::new(query, locale);
    q.memories = req.memories.unwrap_or(true);
    q.chunks = req.documents.unwrap_or(true);
    q.context_id = req.context_id;
    q.limit = req.limit.unwrap_or(12).clamp(1, 50);
    q.memory_budget = 4000;
    q.chunk_budget = 8000;
    let hits = search::search(&mut tx, embedder.as_deref(), &q).await?;
    commit(tx).await?;
    Ok(Json(SearchResult {
        hits,
        strategy: if embedder.is_some() { "hybrid" } else { "lexical" }.into(),
    }))
}

#[derive(Deserialize, ToSchema)]
pub struct ForgetEverythingRequest {
    /// Must be exactly `forget everything`.
    pub confirm: String,
}

#[utoipa::path(post, operation_id = "forgetEverything", path = "/api/v1/memory/forget-all", tag = "memory",
    request_body = ForgetEverythingRequest, responses((status = 200, body = Forgotten), (status = 422, body = Problem)))]
pub async fn forget_everything(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Json(req): Json<ForgetEverythingRequest>,
) -> ApiResult<Json<Forgotten>> {
    if req.confirm != "forget everything" {
        return Err(Error::field("confirm", "mismatch").into());
    }
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let f = forget::forget_everything(&mut tx).await?;
    commit(tx).await?;
    Ok(Json(f))
}

// ── Contexts ────────────────────────────────────────────────────────────────

#[derive(Deserialize, IntoParams)]
pub struct ListContextsQuery {
    #[serde(default)]
    pub archived: bool,
    /// 1–500, default 100.
    pub limit: Option<i64>,
}

#[derive(Serialize, ToSchema)]
pub struct TopicFiling {
    /// Whether requests are filed under topics by themselves for who chose nothing: `auto`, `propose` or
    /// `off`.
    #[schema(value_type = String)]
    pub instance: bragnan_core::config::Filing,
    /// What happens for this person.
    #[schema(value_type = String)]
    pub mode: bragnan_core::config::Filing,
}

#[utoipa::path(get, operation_id = "topicFiling", path = "/api/v1/memory/filing", tag = "memory",
    responses((status = 200, body = TopicFiling), (status = 401, body = Problem)))]
pub async fn filing(State(state): State<AppState>, Authed(ctx): Authed) -> ApiResult<Json<TopicFiling>> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let mode = bragnan_agent::memory::filing(&mut tx, state.cfg.topics).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(Json(TopicFiling {
        instance: state.cfg.topics,
        mode,
    }))
}

#[utoipa::path(get, operation_id = "listTopicCorrections", path = "/api/v1/memory/corrections", tag = "memory",
    responses((status = 200, body = Vec<Correction>), (status = 401, body = Problem)))]
/// The requests they filed by hand, which teach where the next ones go; the latest first.
pub async fn corrections(
    State(state): State<AppState>,
    Authed(ctx): Authed,
) -> ApiResult<Json<Vec<Correction>>> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let list = corrections::list(&mut tx).await?;
    commit(tx).await?;
    Ok(Json(list))
}

#[utoipa::path(delete, operation_id = "forgetTopicCorrection", path = "/api/v1/memory/corrections/{id}", tag = "memory",
    params(("id" = Uuid, Path)),
    responses((status = 204), (status = 401, body = Problem), (status = 404, body = Problem)))]
/// Forgets one: the request stays under its topic.
pub async fn forget_correction(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
) -> ApiResult<StatusCode> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    if corrections::forget(&mut tx, Some(id)).await? == 0 {
        return Err(Error::not_found().into());
    }
    commit(tx).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(delete, operation_id = "forgetTopicCorrections", path = "/api/v1/memory/corrections", tag = "memory",
    responses((status = 204), (status = 401, body = Problem)))]
/// Forgets all of them: the requests stay under their topics.
pub async fn forget_corrections(State(state): State<AppState>, Authed(ctx): Authed) -> ApiResult<StatusCode> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    corrections::forget(&mut tx, None).await?;
    commit(tx).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(get, operation_id = "listContexts", path = "/api/v1/memory/contexts", tag = "memory",
    params(ListContextsQuery), responses((status = 200, body = Vec<Context>)))]
pub async fn list_contexts(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Query(q): Query<ListContextsQuery>,
) -> ApiResult<Json<Vec<Context>>> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let list = contexts::list(&mut tx, q.archived, q.limit.unwrap_or(100).clamp(1, 500)).await?;
    commit(tx).await?;
    Ok(Json(list))
}

#[derive(Deserialize, ToSchema)]
pub struct CreateContextRequest {
    pub title: String,
    /// `topic`, `project`, `person`, `task` or `session` (default `topic`).
    pub kind: Option<String>,
}

#[utoipa::path(post, operation_id = "createContext", path = "/api/v1/memory/contexts", tag = "memory",
    request_body = CreateContextRequest, responses((status = 201, body = Context), (status = 422, body = Problem)))]
pub async fn create_context(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Json(req): Json<CreateContextRequest>,
) -> ApiResult<(StatusCode, Json<Context>)> {
    let scope = ctx.scope();
    let mut tx = state.db.scoped(scope).await?;
    let ws = store::personal_workspace(&mut tx).await?;
    let locale = store::user_locale(&mut tx).await?;
    let lang = store::text_config(&req.title, &locale);
    let c = contexts::create(
        &mut tx,
        scope,
        ws,
        &req.title,
        req.kind.as_deref().unwrap_or("topic"),
        lang,
        "user",
    )
    .await?;
    commit(tx).await?;
    Ok((StatusCode::CREATED, Json(c)))
}

#[derive(Deserialize, ToSchema)]
pub struct UpdateContextRequest {
    pub title: Option<String>,
    pub kind: Option<String>,
    /// Keep this conversation's messages in this context.
    pub pinned: Option<bool>,
    pub archived: Option<bool>,
    #[serde(default, deserialize_with = "present")]
    #[schema(value_type = Option<String>)]
    pub summary: Option<Option<String>>,
}

#[utoipa::path(patch, operation_id = "updateContext", path = "/api/v1/memory/contexts/{id}", tag = "memory",
    params(("id" = Uuid, Path)), request_body = UpdateContextRequest,
    responses((status = 200, body = Context), (status = 404, body = Problem), (status = 422, body = Problem)))]
pub async fn update_context(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
    Json(req): Json<UpdateContextRequest>,
) -> ApiResult<Json<Context>> {
    let scope = ctx.scope();
    let mut tx = state.db.scoped(scope).await?;
    let c = contexts::update(
        &mut tx,
        scope,
        id,
        ContextPatch {
            title: req.title,
            kind: req.kind,
            pinned: req.pinned,
            archived: req.archived,
            summary: req.summary,
        },
        "user",
    )
    .await?;
    bragnan_agent::events::touch_topic(&mut tx, id).await?;
    commit(tx).await?;
    Ok(Json(c))
}

#[derive(Deserialize, IntoParams)]
pub struct ForgetContextQuery {
    /// Also delete the conversation messages filed under it.
    #[serde(default)]
    pub with_messages: bool,
}

#[utoipa::path(delete, operation_id = "forgetContext", path = "/api/v1/memory/contexts/{id}", tag = "memory",
    params(("id" = Uuid, Path), ForgetContextQuery), responses((status = 200, body = Forgotten), (status = 404, body = Problem)))]
pub async fn forget_context(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
    Query(q): Query<ForgetContextQuery>,
) -> ApiResult<Json<Forgotten>> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let f = forget::forget_context(&mut tx, id, q.with_messages).await?;
    commit(tx).await?;
    Ok(Json(f))
}

#[derive(Deserialize, ToSchema)]
pub struct MergeContextRequest {
    /// The context that receives this one's messages and memories.
    pub into: Uuid,
}

#[utoipa::path(post, operation_id = "mergeContext", path = "/api/v1/memory/contexts/{id}/merge", tag = "memory",
    params(("id" = Uuid, Path)), request_body = MergeContextRequest,
    responses((status = 200, body = Context), (status = 404, body = Problem), (status = 422, body = Problem)))]
pub async fn merge_context(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
    Json(req): Json<MergeContextRequest>,
) -> ApiResult<Json<Context>> {
    let scope = ctx.scope();
    let mut tx = state.db.scoped(scope).await?;
    let c = contexts::merge(&mut tx, scope, id, req.into).await?;
    agent_memory::request_embedding(&mut tx, scope).await?;
    commit(tx).await?;
    Ok(Json(c))
}

#[derive(Deserialize, ToSchema)]
pub struct SplitContextRequest {
    /// Messages moved to the new context.
    pub message_ids: Vec<Uuid>,
    pub title: String,
}

#[utoipa::path(post, operation_id = "splitContext", path = "/api/v1/memory/contexts/{id}/split", tag = "memory",
    params(("id" = Uuid, Path)), request_body = SplitContextRequest,
    responses((status = 201, body = Context), (status = 404, body = Problem), (status = 422, body = Problem)))]
pub async fn split_context(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
    Json(req): Json<SplitContextRequest>,
) -> ApiResult<(StatusCode, Json<Context>)> {
    if req.message_ids.is_empty() || req.message_ids.len() > 500 {
        return Err(Error::field("message_ids", "count").into());
    }
    let scope = ctx.scope();
    let mut tx = state.db.scoped(scope).await?;
    let c = contexts::split(&mut tx, scope, id, &req.message_ids, &req.title).await?;
    agent_memory::request_embedding(&mut tx, scope).await?;
    commit(tx).await?;
    Ok((StatusCode::CREATED, Json(c)))
}

#[utoipa::path(get, operation_id = "listContextEvents", path = "/api/v1/memory/contexts/{id}/events", tag = "memory",
    params(("id" = Uuid, Path)), responses((status = 200, body = Vec<ContextEvent>), (status = 404, body = Problem)))]
pub async fn context_events(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<Vec<ContextEvent>>> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    contexts::get(&mut tx, id).await?;
    let e = contexts::events(&mut tx, id, 200).await?;
    commit(tx).await?;
    Ok(Json(e))
}

#[utoipa::path(get, operation_id = "listContextMessages", path = "/api/v1/memory/contexts/{id}/messages", tag = "memory",
    params(("id" = Uuid, Path)), responses((status = 200, body = Vec<ContextMessage>), (status = 404, body = Problem)))]
pub async fn context_messages(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<Vec<ContextMessage>>> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    contexts::get(&mut tx, id).await?;
    let m = contexts::messages(&mut tx, id, 500).await?;
    commit(tx).await?;
    Ok(Json(m))
}

// ── Documents ───────────────────────────────────────────────────────────────

#[derive(Deserialize, IntoParams)]
pub struct ListSourcesQuery {
    pub context_id: Option<Uuid>,
    /// 1–500, default 100.
    pub limit: Option<i64>,
}

#[utoipa::path(get, operation_id = "listSources", path = "/api/v1/memory/sources", tag = "memory",
    params(ListSourcesQuery), responses((status = 200, body = Vec<Source>)))]
pub async fn list_sources(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Query(q): Query<ListSourcesQuery>,
) -> ApiResult<Json<Vec<Source>>> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let list = ingest::list(&mut tx, q.context_id, q.limit.unwrap_or(100).clamp(1, 500)).await?;
    commit(tx).await?;
    Ok(Json(list))
}

#[derive(Serialize, ToSchema)]
pub struct AddedSource {
    pub source: Source,
    /// False when the same content was already added (nothing new to index).
    pub queued: bool,
}

async fn add_source(
    state: &AppState,
    ctx: &bragnan_identity::session::AuthContext,
    s: NewSource,
) -> Result<AddedSource, Error> {
    let scope = ctx.scope();
    let mut tx = state.db.scoped(scope).await?;
    let out = match ingest::add(&mut tx, scope, s).await? {
        Added::Queued { source } => {
            agent_memory::request_ingest(&mut tx, scope, source.id).await?;
            AddedSource {
                source: *source,
                queued: true,
            }
        }
        Added::Unchanged { source } => AddedSource {
            source: *source,
            queued: false,
        },
    };
    commit(tx).await?;
    Ok(out)
}

#[derive(Deserialize, IntoParams)]
pub struct UploadQuery {
    /// The file's name (its extension helps recognise the format).
    pub file_name: String,
    pub title: Option<String>,
    pub context_id: Option<Uuid>,
    /// Share with a space (read only for its other members).
    #[serde(default)]
    pub shared: bool,
    /// The space to share with; without it, the only shared space the person can share with.
    pub workspace_id: Option<Uuid>,
}

/// Upload a document as the raw request body (text, Markdown, HTML, email, PDF, Word, Excel,
/// PowerPoint, or a photo in PNG, JPEG or WebP; at most 25 MB).
#[utoipa::path(post, operation_id = "uploadSource", path = "/api/v1/memory/sources/upload", tag = "memory",
    params(UploadQuery), request_body(content = Vec<u8>, content_type = "application/octet-stream"),
    responses((status = 201, body = AddedSource), (status = 413, body = Problem), (status = 422, body = Problem)))]
pub async fn upload_source(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Query(q): Query<UploadQuery>,
    headers: HeaderMap,
    body: Bytes,
) -> ApiResult<(StatusCode, Json<AddedSource>)> {
    let mime = headers
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("application/octet-stream")
        .to_string();
    let file_name = q.file_name.trim().chars().take(255).collect::<String>();
    if file_name.is_empty() {
        return Err(Error::field("file_name", "required").into());
    }
    let kind = if bragnan_memory::extract::Kind::detect(&mime, Some(&file_name))
        == Some(bragnan_memory::extract::Kind::Email)
    {
        "email"
    } else {
        "document"
    };
    let added = add_source(
        &state,
        &ctx,
        NewSource {
            workspace_id: q.shared.then_some(q.workspace_id).flatten(),
            context_id: q.context_id,
            kind: kind.into(),
            title: q.title.or(Some(file_name.clone())),
            origin: Some(file_name),
            mime,
            bytes: body.to_vec(),
            shared: q.shared,
            knowledge: false,
        },
    )
    .await?;
    Ok((StatusCode::CREATED, Json(added)))
}

#[derive(Deserialize, ToSchema)]
pub struct NoteRequest {
    pub title: Option<String>,
    /// Markdown.
    pub text: String,
    pub context_id: Option<Uuid>,
    #[serde(default)]
    pub shared: bool,
    /// The space to share with; without it, the only shared space the person can share with.
    pub workspace_id: Option<Uuid>,
}

#[utoipa::path(post, operation_id = "addNote", path = "/api/v1/memory/sources/note", tag = "memory",
    request_body = NoteRequest, responses((status = 201, body = AddedSource), (status = 422, body = Problem)))]
pub async fn add_note(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Json(req): Json<NoteRequest>,
) -> ApiResult<(StatusCode, Json<AddedSource>)> {
    if req.text.trim().is_empty() {
        return Err(Error::field("text", "required").into());
    }
    let added = add_source(
        &state,
        &ctx,
        NewSource {
            workspace_id: req.shared.then_some(req.workspace_id).flatten(),
            context_id: req.context_id,
            kind: "note".into(),
            title: req.title,
            origin: None,
            mime: "text/markdown".into(),
            bytes: req.text.into_bytes(),
            shared: req.shared,
            knowledge: false,
        },
    )
    .await?;
    Ok((StatusCode::CREATED, Json(added)))
}

#[utoipa::path(get, operation_id = "getSource", path = "/api/v1/memory/sources/{id}", tag = "memory",
    params(("id" = Uuid, Path)), responses((status = 200, body = Source), (status = 404, body = Problem)))]
pub async fn get_source(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<Source>> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let s = ingest::get(&mut tx, id).await?;
    commit(tx).await?;
    Ok(Json(s))
}

#[utoipa::path(delete, operation_id = "forgetSource", path = "/api/v1/memory/sources/{id}", tag = "memory",
    params(("id" = Uuid, Path)), responses((status = 200, body = Forgotten), (status = 404, body = Problem)))]
pub async fn forget_source(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<Forgotten>> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let f = forget::forget_source(&mut tx, id).await?;
    commit(tx).await?;
    Ok(Json(f))
}

/// Read again a document that could not be read: a model that reads pictures was added meanwhile, a limit
/// was raised, a service is back.
#[utoipa::path(post, operation_id = "readSourceAgain", path = "/api/v1/memory/sources/{id}/again", tag = "memory",
    params(("id" = Uuid, Path)), responses((status = 200, body = Source), (status = 404, body = Problem),
    (status = 409, body = Problem)))]
pub async fn read_source_again(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<Source>> {
    let scope = ctx.scope();
    let mut tx = state.db.scoped(scope).await?;
    let source = ingest::again(&mut tx, id).await?;
    agent_memory::request_ingest_again(&mut tx, scope, id).await?;
    commit(tx).await?;
    Ok(Json(source))
}

#[utoipa::path(get, operation_id = "listSourceChunks", path = "/api/v1/memory/sources/{id}/chunks", tag = "memory",
    params(("id" = Uuid, Path)), responses((status = 200, body = Vec<ChunkView>), (status = 404, body = Problem)))]
pub async fn source_chunks(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<Vec<ChunkView>>> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    ingest::get(&mut tx, id).await?;
    let c = ingest::chunks(&mut tx, id).await?;
    commit(tx).await?;
    Ok(Json(c))
}

/// The original file, as a download (never rendered by the browser).
#[utoipa::path(get, operation_id = "downloadSource", path = "/api/v1/memory/sources/{id}/original", tag = "memory",
    params(("id" = Uuid, Path)),
    responses((status = 200, content_type = "application/octet-stream", body = Vec<u8>), (status = 404, body = Problem)))]
pub async fn source_original(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
) -> ApiResult<Response> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let (title, mime, bytes) = ingest::original(&mut tx, id).await?;
    commit(tx).await?;
    // Active content is never served with its own type.
    let safe = matches!(mime.as_str(), "text/plain" | "text/markdown" | "application/pdf");
    let content_type = if safe {
        mime
    } else {
        "application/octet-stream".into()
    };
    let name: String = title
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_') {
                c
            } else {
                '_'
            }
        })
        .take(120)
        .collect();
    Ok((
        [
            (header::CONTENT_TYPE, content_type),
            (
                header::CONTENT_DISPOSITION,
                format!("attachment; filename=\"{name}\""),
            ),
        ],
        bytes,
    )
        .into_response())
}

#[derive(Deserialize, ToSchema)]
pub struct ShareRequest {
    pub shared: bool,
    /// The space to share with (one the person belongs to, not as a viewer); without it, their
    /// only such space. Ignored when `shared` is false: the document returns to their own space.
    pub workspace_id: Option<Uuid>,
}

#[utoipa::path(put, operation_id = "shareSource", path = "/api/v1/memory/sources/{id}/shared", tag = "memory",
    params(("id" = Uuid, Path)), request_body = ShareRequest,
    responses((status = 200, body = Source), (status = 404, body = Problem), (status = 422, body = Problem)))]
pub async fn share_source(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
    Json(req): Json<ShareRequest>,
) -> ApiResult<Json<Source>> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let s = ingest::set_shared(&mut tx, id, req.shared, req.workspace_id).await?;
    commit(tx).await?;
    Ok(Json(s))
}

// ── Graph ───────────────────────────────────────────────────────────────────

#[derive(Deserialize, IntoParams)]
pub struct GraphParams {
    /// Local view around this node.
    pub center: Option<Uuid>,
    /// Steps from the center (1–3, default 2).
    pub depth: Option<usize>,
    /// Comma-separated node kinds.
    pub kinds: Option<String>,
    /// 10–500 nodes, default 150.
    pub limit: Option<usize>,
}

#[utoipa::path(get, operation_id = "getMemoryGraph", path = "/api/v1/memory/graph", tag = "memory",
    params(GraphParams), responses((status = 200, body = Graph)))]
pub async fn get_graph(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Query(q): Query<GraphParams>,
) -> ApiResult<Json<Graph>> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let g = graph::graph(
        &mut tx,
        &GraphQuery {
            center: q.center,
            depth: q.depth.unwrap_or(2).clamp(1, 3),
            kinds: q
                .kinds
                .map(|k| {
                    k.split(',')
                        .map(|s| s.trim().to_string())
                        .filter(|s| !s.is_empty())
                        .collect()
                })
                .unwrap_or_default(),
            limit: q.limit.unwrap_or(150).clamp(10, 500),
        },
    )
    .await?;
    commit(tx).await?;
    Ok(Json(g))
}

#[derive(Deserialize, IntoParams)]
pub struct EntitiesQuery {
    pub kind: Option<String>,
    pub q: Option<String>,
    pub limit: Option<i64>,
}

#[utoipa::path(get, operation_id = "listEntities", path = "/api/v1/memory/entities", tag = "memory",
    params(EntitiesQuery), responses((status = 200, body = Vec<Entity>)))]
pub async fn list_entities(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Query(q): Query<EntitiesQuery>,
) -> ApiResult<Json<Vec<Entity>>> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let e = graph::list_entities(
        &mut tx,
        q.kind.as_deref(),
        q.q.as_deref(),
        q.limit.unwrap_or(100).clamp(1, 500),
    )
    .await?;
    commit(tx).await?;
    Ok(Json(e))
}

#[derive(Deserialize, ToSchema)]
pub struct UpdateEntityRequest {
    pub name: Option<String>,
    pub aliases: Option<Vec<String>>,
    #[serde(default, deserialize_with = "present")]
    #[schema(value_type = Option<String>)]
    pub description: Option<Option<String>>,
    pub shared: Option<bool>,
}

#[utoipa::path(patch, operation_id = "updateEntity", path = "/api/v1/memory/entities/{id}", tag = "memory",
    params(("id" = Uuid, Path)), request_body = UpdateEntityRequest,
    responses((status = 200, body = Entity), (status = 404, body = Problem), (status = 422, body = Problem)))]
pub async fn update_entity(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
    Json(req): Json<UpdateEntityRequest>,
) -> ApiResult<Json<Entity>> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let e = graph::update_entity(
        &mut tx,
        id,
        EntityPatch {
            name: req.name,
            aliases: req.aliases,
            description: req.description,
            shared: req.shared,
        },
    )
    .await?;
    commit(tx).await?;
    Ok(Json(e))
}

#[utoipa::path(delete, operation_id = "deleteEntity", path = "/api/v1/memory/entities/{id}", tag = "memory",
    params(("id" = Uuid, Path)), responses((status = 204), (status = 404, body = Problem)))]
pub async fn delete_entity(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
) -> ApiResult<StatusCode> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    graph::delete_entity(&mut tx, id).await?;
    commit(tx).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize, ToSchema)]
pub struct RelateRequest {
    pub from_id: Uuid,
    pub to_id: Uuid,
    /// e.g. `works_at`, `sister_of`, `part_of`.
    pub kind: String,
}

#[utoipa::path(post, operation_id = "createRelation", path = "/api/v1/memory/relations", tag = "memory",
    request_body = RelateRequest, responses((status = 201, body = Relation), (status = 404, body = Problem), (status = 422, body = Problem)))]
pub async fn create_relation(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Json(req): Json<RelateRequest>,
) -> ApiResult<(StatusCode, Json<Relation>)> {
    let scope = ctx.scope();
    let mut tx = state.db.scoped(scope).await?;
    let r = graph::relate(
        &mut tx,
        scope,
        req.from_id,
        req.to_id,
        &req.kind,
        "confirmed",
        None,
        None,
    )
    .await?;
    commit(tx).await?;
    Ok((StatusCode::CREATED, Json(r)))
}

#[utoipa::path(delete, operation_id = "deleteRelation", path = "/api/v1/memory/relations/{id}", tag = "memory",
    params(("id" = Uuid, Path)), responses((status = 204), (status = 404, body = Problem)))]
pub async fn delete_relation(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
) -> ApiResult<StatusCode> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    graph::delete_relation(&mut tx, id).await?;
    commit(tx).await?;
    Ok(StatusCode::NO_CONTENT)
}

// ── People ──────────────────────────────────────────────────────────────────

#[derive(Deserialize, IntoParams)]
pub struct PeopleQuery {
    pub q: Option<String>,
    pub limit: Option<i64>,
}

#[utoipa::path(get, operation_id = "listPeople", path = "/api/v1/people", tag = "people",
    params(PeopleQuery), responses((status = 200, body = Vec<Person>)))]
pub async fn list_people(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Query(q): Query<PeopleQuery>,
) -> ApiResult<Json<Vec<Person>>> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let p = people::list(&mut tx, q.q.as_deref(), q.limit.unwrap_or(200).clamp(1, 500)).await?;
    commit(tx).await?;
    Ok(Json(p))
}

#[derive(Deserialize, ToSchema)]
pub struct BirthdayDto {
    pub day: i16,
    pub month: i16,
    pub year: Option<i16>,
}

#[derive(Deserialize, ToSchema)]
pub struct PersonRequest {
    /// Required when creating.
    pub name: Option<String>,
    #[serde(default, deserialize_with = "present")]
    #[schema(value_type = Option<String>)]
    pub first_name: Option<Option<String>>,
    #[serde(default, deserialize_with = "present")]
    #[schema(value_type = Option<String>)]
    pub last_name: Option<Option<String>>,
    #[serde(default, deserialize_with = "present")]
    #[schema(value_type = Option<String>)]
    pub nickname: Option<Option<String>>,
    #[serde(default, deserialize_with = "present")]
    #[schema(value_type = Option<String>)]
    pub relationship: Option<Option<String>>,
    #[serde(default, deserialize_with = "present")]
    #[schema(value_type = Option<BirthdayDto>)]
    pub birthday: Option<Option<BirthdayDto>>,
    #[serde(default, deserialize_with = "present")]
    #[schema(value_type = Option<String>)]
    pub notes: Option<Option<String>>,
    /// Remind the user before this person's birthday.
    pub remind_birthday: Option<bool>,
    /// The person's own card. They have one: another card stops being it.
    pub is_self: Option<bool>,
}

impl PersonRequest {
    fn fields(self) -> Result<PersonFields, Error> {
        if let Some(Some(n)) = &self.notes
            && bragnan_core::redact::looks_like_secret(n)
        {
            return Err(Error::field("notes", "contains_secret"));
        }
        Ok(PersonFields {
            name: self.name,
            first_name: self.first_name,
            last_name: self.last_name,
            nickname: self.nickname,
            relationship: self.relationship,
            birthday: self.birthday.map(|b| b.map(|b| (b.day, b.month, b.year))),
            notes: self.notes,
            remind_birthday: self.remind_birthday,
            last_contact_at: None,
            is_self: self.is_self,
        })
    }
}

#[utoipa::path(post, operation_id = "createPerson", path = "/api/v1/people", tag = "people",
    request_body = PersonRequest, responses((status = 201, body = Person), (status = 422, body = Problem)))]
pub async fn create_person(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Json(req): Json<PersonRequest>,
) -> ApiResult<(StatusCode, Json<Person>)> {
    let name = req.name.clone().unwrap_or_default();
    if name.trim().is_empty() {
        return Err(Error::field("name", "required").into());
    }
    let mut fields = req.fields()?;
    fields.name = None;
    let scope = ctx.scope();
    let mut tx = state.db.scoped(scope).await?;
    let p = people::create(&mut tx, scope, name.trim(), fields, "user").await?;
    commit(tx).await?;
    Ok((StatusCode::CREATED, Json(p)))
}

#[utoipa::path(get, operation_id = "getPerson", path = "/api/v1/people/{id}", tag = "people",
    params(("id" = Uuid, Path)), responses((status = 200, body = Person), (status = 404, body = Problem)))]
pub async fn get_person(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<Person>> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let p = people::get(&mut tx, id).await?;
    commit(tx).await?;
    Ok(Json(p))
}

#[utoipa::path(patch, operation_id = "updatePerson", path = "/api/v1/people/{id}", tag = "people",
    params(("id" = Uuid, Path)), request_body = PersonRequest,
    responses((status = 200, body = Person), (status = 403, body = Problem), (status = 404, body = Problem), (status = 422, body = Problem)))]
pub async fn update_person(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
    Json(req): Json<PersonRequest>,
) -> ApiResult<Json<Person>> {
    let fields = req.fields()?;
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let p = people::apply(&mut tx, id, fields, "user").await?;
    commit(tx).await?;
    Ok(Json(p))
}

#[utoipa::path(get, operation_id = "listPeopleDuplicates", path = "/api/v1/people/duplicates", tag = "people",
    responses((status = 200, body = Vec<DuplicatePair>)))]
pub async fn people_duplicates(
    State(state): State<AppState>,
    Authed(ctx): Authed,
) -> ApiResult<Json<Vec<DuplicatePair>>> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let d = people::duplicates(&mut tx).await?;
    commit(tx).await?;
    Ok(Json(d))
}

#[derive(Deserialize, ToSchema)]
pub struct MergePersonRequest {
    /// The card merged into this one, then removed.
    pub drop: Uuid,
}

#[utoipa::path(post, operation_id = "mergePerson", path = "/api/v1/people/{id}/merge", tag = "people",
    params(("id" = Uuid, Path)), request_body = MergePersonRequest,
    responses((status = 200, body = Person), (status = 404, body = Problem), (status = 422, body = Problem)))]
pub async fn merge_person(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
    Json(req): Json<MergePersonRequest>,
) -> ApiResult<Json<Person>> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let p = people::merge(&mut tx, id, req.drop).await?;
    commit(tx).await?;
    Ok(Json(p))
}

#[derive(Deserialize, IntoParams)]
pub struct BirthdaysQuery {
    /// 1–366, default 30.
    pub days: Option<i64>,
}

#[utoipa::path(get, operation_id = "upcomingBirthdays", path = "/api/v1/people/birthdays", tag = "people",
    params(BirthdaysQuery), responses((status = 200, body = Vec<Person>)))]
pub async fn birthdays(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Query(q): Query<BirthdaysQuery>,
) -> ApiResult<Json<Vec<Person>>> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let p = people::upcoming_birthdays(&mut tx, q.days.unwrap_or(30).clamp(1, 366)).await?;
    commit(tx).await?;
    Ok(Json(p))
}

// ── Export / import ─────────────────────────────────────────────────────────

#[utoipa::path(get, operation_id = "exportMemory", path = "/api/v1/memory/export", tag = "memory",
    responses((status = 200, body = Export)))]
pub async fn export_memory(State(state): State<AppState>, Authed(ctx): Authed) -> ApiResult<Response> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let e = export::export(&mut tx).await?;
    commit(tx).await?;
    let date = e.exported_at.date();
    Ok((
        [(
            header::CONTENT_DISPOSITION,
            format!("attachment; filename=\"bragnan-memory-{date}.json\""),
        )],
        Json(e),
    )
        .into_response())
}

#[utoipa::path(post, operation_id = "importMemory", path = "/api/v1/memory/import", tag = "memory",
    request_body = Export, responses((status = 200, body = ImportReport), (status = 422, body = Problem)))]
pub async fn import_memory(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Json(e): Json<Export>,
) -> ApiResult<Json<ImportReport>> {
    let scope = ctx.scope();
    let mut tx = state.db.scoped(scope).await?;
    let r = export::import(&mut tx, scope, e).await?;
    agent_memory::request_embedding(&mut tx, scope).await?;
    commit(tx).await?;
    Ok(Json(r))
}

// ── Administration: embeddings ──────────────────────────────────────────────

#[derive(Serialize, ToSchema)]
pub struct EmbeddingSettingsDto {
    /// `local`, `provider` or `off`.
    pub mode: String,
    pub provider_id: Option<Uuid>,
    /// Local model directory name, or the provider's embedding model.
    pub model: Option<String>,
    /// Allow private text to be sent to a remote embedding provider.
    pub allow_remote: bool,
    /// The models that run on this server.
    pub local: LocalModelsDto,
    pub state: EmbedderStateDto,
    /// Texts with a vector for the configured model, out of all texts.
    pub covered: i64,
    pub total: i64,
}

#[derive(Serialize, ToSchema)]
pub struct EmbedderStateDto {
    /// The model's id when it is available.
    pub model: Option<String>,
    /// The model search uses now (switches once every text has a vector).
    pub active: Option<String>,
    /// The model runs on this machine or the local network.
    pub local: bool,
    /// Why there is no model: `off`, `not_installed`, `engine`, `worker`, `incomplete`,
    /// `provider`, `remote_refused` or `failed`.
    pub reason_code: Option<String>,
    /// The same, in English.
    pub reason: Option<String>,
}

impl From<EmbedderState> for EmbedderStateDto {
    fn from(s: EmbedderState) -> Self {
        EmbedderStateDto {
            model: s.model,
            active: s.active,
            local: s.local,
            reason_code: s.problem.as_ref().map(|p| p.code.into()),
            reason: s.problem.map(|p| p.message),
        }
    }
}

#[derive(Serialize, ToSchema)]
pub struct LocalModelsDto {
    /// `ready`, or why this server cannot run models: `worker` (the worker is not running),
    /// `build` or `library` (this build lacks what they need).
    pub engine: String,
    /// The machine the models run on, when the worker has said it.
    pub machine: Option<ModelMachineDto>,
    /// Memory search has no model: the next one installed is used at once.
    pub takes_next: bool,
    /// The catalog, and what an operator installed by hand.
    pub models: Vec<LocalModelDto>,
}

#[derive(Serialize, ToSchema)]
pub struct ModelMachineDto {
    pub cores: u32,
    pub memory_mb: u64,
    /// Free space for models, when it can be read.
    pub disk_free_mb: Option<u64>,
}

#[derive(Serialize, ToSchema)]
pub struct LocalModelDto {
    pub id: String,
    pub name: String,
    /// `recommended`, `small` or `precise`; nothing for a model installed by hand.
    pub tier: Option<String>,
    /// Language codes, or `multi`.
    pub languages: Vec<String>,
    pub license: Option<String>,
    /// The model's page.
    pub source: Option<String>,
    /// Download size in bytes.
    pub size: u64,
    /// Memory it takes while memory search uses it.
    pub memory_mb: Option<u64>,
    /// `available`, `waiting`, `downloading`, `failed` or `installed`.
    pub state: String,
    /// Bytes received so far.
    pub received: u64,
    /// Why the last installation failed: `no_answer`, `source`, `interrupted`, `checksum`,
    /// `disk_full`, `disk`, `busy`, `stopped`, `unknown` or `other`.
    pub error: Option<String>,
    /// Memory search is set to this model: it cannot be removed.
    pub in_use: bool,
    /// How well the machine runs it, when it is known.
    pub assessment: Option<Assessment>,
}

async fn local_models(
    state: &AppState,
    settings: &agent_memory::EmbeddingSettings,
) -> Result<LocalModelsDto, Error> {
    let store = state.embedders.store().clone();
    let worker = embedding_models::worker_machine(&state.db).await;
    let attempts = embedding_models::attempts(state.db.system()).await?;
    let settings = settings.clone();
    // In test and demo modes a model without the engine is the hashed test double, which works.
    let stand_in = state.cfg.mode.allows_fake_providers();
    tokio::task::spawn_blocking(move || {
        let machine = worker.map(|w| Machine {
            cores: w.cores,
            memory_mb: w.memory_mb,
            // The worker and the API share the directory of the models.
            disk_free_mb: Machine::read(store.dir()).disk_free_mb,
        });
        let in_use = |id: &str| settings.local_model() == Some(id);
        let mut models: Vec<LocalModelDto> = store
            .catalog()
            .models
            .iter()
            .map(|m| {
                let installed = store.version(&m.id).is_some();
                let attempt = attempts.iter().find(|a| a.model == m.id);
                let step = match attempt.map(|a| a.step) {
                    _ if installed => "installed",
                    None => "available",
                    Some(Step::Waiting) => "waiting",
                    Some(Step::Downloading) => "downloading",
                    Some(Step::Failed) => "failed",
                };
                LocalModelDto {
                    id: m.id.clone(),
                    name: m.name.clone(),
                    tier: Some(m.tier.clone()),
                    languages: m.languages.clone(),
                    license: Some(m.license.clone()),
                    source: Some(m.source.clone()),
                    size: m.size(),
                    memory_mb: Some(m.memory_mb),
                    state: step.into(),
                    received: if matches!(step, "waiting" | "downloading") {
                        store.received(&m.id).min(m.size())
                    } else {
                        0
                    },
                    error: attempt.filter(|_| step == "failed").and_then(|a| a.error.clone()),
                    in_use: installed && in_use(&m.id),
                    assessment: machine.map(|machine| {
                        let (rating, reasons) = machine.assess(m, installed);
                        Assessment {
                            rating: rating.into(),
                            reasons: reasons.into_iter().map(Into::into).collect(),
                        }
                    }),
                }
            })
            .collect();
        models.extend(
            store
                .installed()
                .into_iter()
                .filter(|i| store.catalog().get(&i.name).is_none())
                .map(|i| LocalModelDto {
                    in_use: in_use(&i.name),
                    name: i.name.clone(),
                    id: i.name,
                    tier: None,
                    languages: vec![],
                    license: None,
                    source: None,
                    size: 0,
                    memory_mb: None,
                    state: "installed".into(),
                    received: 0,
                    error: None,
                    assessment: None,
                }),
        );
        LocalModelsDto {
            engine: match worker.map(|w| w.engine) {
                None => "worker",
                Some(Ok(())) => "ready",
                Some(Err(_)) if stand_in => "ready",
                Some(Err(why)) => why,
            }
            .into(),
            machine: machine.map(|m| ModelMachineDto {
                cores: m.cores,
                memory_mb: m.memory_mb,
                disk_free_mb: m.disk_free_mb,
            }),
            takes_next: !embedding_models::has_model(&settings, &store),
            models,
        }
    })
    .await
    .map_err(Error::internal)
}

async fn embeddings_view(
    state: &AppState,
    ctx: &bragnan_identity::session::AuthContext,
) -> Result<EmbeddingSettingsDto, Error> {
    let scope = ctx.scope();
    let mut tx = state.db.scoped(scope).await?;
    let s = agent_memory::settings(&mut tx).await?;
    commit(tx).await?;
    let st = state.embedders.state(&state.db, scope).await?;
    let (covered, total) = match &st.model {
        Some(m) => bragnan_memory::embed::coverage(state.db.system(), m).await?,
        None => (0, 0),
    };
    let local = local_models(state, &s).await?;
    Ok(EmbeddingSettingsDto {
        local,
        mode: s.mode,
        provider_id: s.provider_id,
        model: s.model,
        allow_remote: s.allow_remote,
        state: st.into(),
        covered,
        total,
    })
}

#[utoipa::path(get, operation_id = "getEmbeddingSettings", path = "/api/v1/admin/embeddings", tag = "memory",
    responses((status = 200, body = EmbeddingSettingsDto), (status = 403, body = Problem)))]
pub async fn get_embeddings(
    State(state): State<AppState>,
    Authed(ctx): Authed,
) -> ApiResult<Json<EmbeddingSettingsDto>> {
    Ok(Json(embeddings_view(&state, &ctx).await?))
}

#[derive(Deserialize, ToSchema)]
pub struct EmbeddingSettingsRequest {
    /// `local`, `provider` or `off`.
    pub mode: String,
    pub provider_id: Option<Uuid>,
    pub model: Option<String>,
    #[serde(default)]
    pub allow_remote: bool,
}

#[utoipa::path(put, operation_id = "setEmbeddingSettings", path = "/api/v1/admin/embeddings", tag = "memory",
    request_body = EmbeddingSettingsRequest,
    responses((status = 200, body = EmbeddingSettingsDto), (status = 403, body = Problem), (status = 422, body = Problem)))]
pub async fn set_embeddings(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Json(req): Json<EmbeddingSettingsRequest>,
) -> ApiResult<Json<EmbeddingSettingsDto>> {
    if !["local", "provider", "off"].contains(&req.mode.as_str()) {
        return Err(Error::field("mode", "invalid").into());
    }
    let model = req.model.map(|m| m.trim().to_string()).filter(|m| !m.is_empty());
    if model.as_ref().is_some_and(|m| m.chars().count() > 200) {
        return Err(Error::field("model", "too_long").into());
    }
    if req.mode == "provider" && (req.provider_id.is_none() || model.is_none()) {
        return Err(Error::field(
            if req.provider_id.is_none() {
                "provider_id"
            } else {
                "model"
            },
            "required",
        )
        .into());
    }
    let scope = ctx.scope();
    let mut tx = state.db.scoped(scope).await?;
    // A model being removed cannot be chosen meanwhile, and the other way round.
    embedding_models::lock(&mut tx).await?;
    if req.mode == "local"
        && model
            .as_deref()
            .is_some_and(|m| state.embedders.store().version(m).is_none())
    {
        return Err(Error::field("model", "not_installed").into());
    }
    if let Some(p) = req.provider_id {
        // Shared providers only: an instance setting must not depend on someone's personal key. The
        // lock keeps it shared until this choice is saved (see `providers::update`).
        let shared: Option<bool> =
            sqlx::query_scalar("SELECT owner_user_id IS NULL FROM model_providers WHERE id = $1 FOR SHARE")
                .bind(p)
                .fetch_optional(&mut *tx)
                .await
                .map_err(db_err)?;
        if shared != Some(true) {
            return Err(Error::field("provider_id", "shared_only").into());
        }
    }
    sqlx::query("SELECT set_embedding_settings($1, $2, $3, $4)")
        .bind(&req.mode)
        .bind(req.provider_id.filter(|_| req.mode == "provider"))
        .bind(&model)
        .bind(req.allow_remote)
        .execute(&mut *tx)
        .await
        .map_err(db_err)?;
    bragnan_db::audit(
        &mut tx,
        bragnan_db::AuditEntry {
            tenant_id: Some(scope.tenant_id),
            actor_type: "user",
            actor_id: Some(scope.user_id),
            metadata: serde_json::json!({ "mode": req.mode, "model": model, "allow_remote": req.allow_remote }),
            ..bragnan_db::AuditEntry::new("embeddings.configure", "success")
        },
    )
    .await?;
    commit(tx).await?;
    state.embedders.invalidate().await;
    // Start catching up right away rather than at the next sweep.
    let job = bragnan_queue::NewJob::new(
        agent_memory::MEMORY_QUEUE,
        agent_memory::SWEEP_KIND,
        serde_json::json!({}),
    )
    .idempotency_key(format!("memory.sweep:settings:{}", bragnan_core::ids::new_id()))
    .max_attempts(2);
    state.queue.enqueue(job).await?;
    Ok(Json(embeddings_view(&state, &ctx).await?))
}

// ── Administration: models that run on this server (ADR-0062) ───────────────

/// The audit log's record of an administrator's action on a model.
async fn record_model(
    state: &AppState,
    ctx: &bragnan_identity::session::AuthContext,
    id: &str,
    action: &str,
) -> Result<(), Error> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    bragnan_db::audit(
        &mut tx,
        bragnan_db::AuditEntry {
            tenant_id: Some(ctx.tenant_id),
            actor_type: "user",
            actor_id: Some(ctx.user_id),
            target_type: Some("embedding_model"),
            target_id: Some(id.to_owned()),
            ..bragnan_db::AuditEntry::new(action, "success")
        },
    )
    .await?;
    commit(tx).await
}

/// Installs a model of the catalog on this server, in the background (administrators). The files
/// come from the catalog's fixed addresses and are kept only when their checksums match. Asking
/// again while it downloads changes nothing.
#[utoipa::path(post, operation_id = "installEmbeddingModel", path = "/api/v1/admin/embeddings/models/{id}", tag = "memory",
    params(("id" = String, Path)),
    responses((status = 202, body = EmbeddingSettingsDto), (status = 403, body = Problem), (status = 404, body = Problem),
              (status = 409, body = Problem)))]
pub async fn install_model(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<String>,
) -> ApiResult<Response> {
    if matches!(state.embedders.engine(&state.db).await, Err("build" | "library"))
        && !state.cfg.mode.allows_fake_providers()
    {
        return Err(Error::new(ErrorKind::Conflict, "This server cannot run models itself.").into());
    }
    if embedding_models::request(&state.db, state.embedders.store(), &id).await? {
        record_model(&state, &ctx, &id, "embeddings.model.install").await?;
    }
    Ok((StatusCode::ACCEPTED, Json(embeddings_view(&state, &ctx).await?)).into_response())
}

/// Stops the installation of a model (administrators).
#[utoipa::path(post, operation_id = "cancelEmbeddingModel", path = "/api/v1/admin/embeddings/models/{id}/cancel", tag = "memory",
    params(("id" = String, Path)),
    responses((status = 200, body = EmbeddingSettingsDto), (status = 403, body = Problem)))]
pub async fn cancel_model(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<String>,
) -> ApiResult<Json<EmbeddingSettingsDto>> {
    if embedding_models::cancel(&state.db, &id).await? {
        record_model(&state, &ctx, &id, "embeddings.model.cancel").await?;
    }
    Ok(Json(embeddings_view(&state, &ctx).await?))
}

/// Removes a model from this server (administrators), unless memory search is set to it.
#[utoipa::path(delete, operation_id = "removeEmbeddingModel", path = "/api/v1/admin/embeddings/models/{id}", tag = "memory",
    params(("id" = String, Path)),
    responses((status = 200, body = EmbeddingSettingsDto), (status = 403, body = Problem), (status = 404, body = Problem),
              (status = 422, body = Problem)))]
pub async fn remove_model(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<String>,
) -> ApiResult<Json<EmbeddingSettingsDto>> {
    embedding_models::remove(&state.db, state.embedders.store(), &id).await?;
    record_model(&state, &ctx, &id, "embeddings.model.remove").await?;
    Ok(Json(embeddings_view(&state, &ctx).await?))
}
