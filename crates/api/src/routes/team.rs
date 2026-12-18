//! Bragnan for a team (ADR-0073): the knowledge base of a shared space, and for the instance's
//! administrators its accounts (deactivate, reactivate) and its audit log.

use axum::{
    Json,
    body::Bytes,
    extract::{Path, Query, State},
    http::{HeaderMap, StatusCode, header},
};
use bragnan_core::Error;
use bragnan_db::{AuditEntry, Tx, audit, db_err};
use bragnan_identity::accounts::{self, Account, AuditFilter, AuditPage};
use bragnan_memory::ingest::{Added, Source};
use bragnan_memory::knowledge::{self, Access};
use bragnan_memory::search::{self, Hit, Query as SearchQuery};
use serde::{Deserialize, Serialize};
use utoipa::{IntoParams, ToSchema};
use uuid::Uuid;

use crate::{
    auth::Authed,
    error::{ApiResult, Problem},
    routes::memory::AddedSource,
    state::AppState,
};

async fn commit(tx: Tx) -> Result<(), Error> {
    tx.commit().await.map_err(db_err)
}

// ── Knowledge base ──────────────────────────────────────────────────────────

#[derive(Serialize, ToSchema)]
pub struct KnowledgeBase {
    /// `manage` for the space's owners and administrators, `read` for its other members.
    pub access: Access,
    pub documents: Vec<Source>,
}

/// The documents of a shared space's knowledge base (its members only).
#[utoipa::path(get, operation_id = "getKnowledgeBase", path = "/api/v1/workspaces/{id}/knowledge", tag = "workspaces",
    params(("id" = Uuid, Path)), responses((status = 200, body = KnowledgeBase), (status = 404, body = Problem)))]
pub async fn list(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<KnowledgeBase>> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let access = knowledge::access(&mut tx, id).await?;
    let documents = knowledge::list(&mut tx, id, 500).await?;
    commit(tx).await?;
    Ok(Json(KnowledgeBase { access, documents }))
}

#[derive(Deserialize, IntoParams)]
pub struct KnowledgeUpload {
    /// The file's name (its extension helps recognise the format).
    pub file_name: String,
    pub title: Option<String>,
}

/// Adds a document to the knowledge base as the raw request body (text, Markdown, HTML, email,
/// PDF, Word, Excel or PowerPoint; at most 25 MB). The space's administrators only.
#[utoipa::path(post, operation_id = "addKnowledgeDocument", path = "/api/v1/workspaces/{id}/knowledge/upload", tag = "workspaces",
    params(("id" = Uuid, Path), KnowledgeUpload),
    request_body(content = Vec<u8>, content_type = "application/octet-stream"),
    responses((status = 201, body = AddedSource), (status = 403, body = Problem), (status = 404, body = Problem),
        (status = 413, body = Problem), (status = 422, body = Problem)))]
pub async fn upload(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
    Query(q): Query<KnowledgeUpload>,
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
    let scope = ctx.scope();
    let mut tx = state.db.scoped(scope).await?;
    let added = knowledge::add(&mut tx, scope, id, file_name, q.title, mime, body.to_vec()).await?;
    let out = match added {
        Added::Queued { source } => {
            bragnan_agent::memory::request_ingest(&mut tx, scope, source.id).await?;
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
    if out.queued {
        audit(
            &mut tx,
            AuditEntry {
                tenant_id: Some(scope.tenant_id),
                actor_type: "user",
                actor_id: Some(scope.user_id),
                target_type: Some("knowledge_document"),
                target_id: Some(out.source.id.to_string()),
                metadata: serde_json::json!({ "workspace_id": id, "version": out.source.version }),
                ..AuditEntry::new("knowledge.added", "success")
            },
        )
        .await?;
    }
    commit(tx).await?;
    Ok((StatusCode::CREATED, Json(out)))
}

/// Removes a document from the knowledge base, with its earlier versions (administrators only).
#[utoipa::path(delete, operation_id = "removeKnowledgeDocument", path = "/api/v1/workspaces/{id}/knowledge/{source_id}", tag = "workspaces",
    params(("id" = Uuid, Path), ("source_id" = Uuid, Path)),
    responses((status = 204), (status = 403, body = Problem), (status = 404, body = Problem)))]
pub async fn remove(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path((id, source_id)): Path<(Uuid, Uuid)>,
) -> ApiResult<StatusCode> {
    let scope = ctx.scope();
    let mut tx = state.db.scoped(scope).await?;
    knowledge::remove(&mut tx, id, source_id).await?;
    audit(
        &mut tx,
        AuditEntry {
            tenant_id: Some(scope.tenant_id),
            actor_type: "user",
            actor_id: Some(scope.user_id),
            target_type: Some("knowledge_document"),
            target_id: Some(source_id.to_string()),
            metadata: serde_json::json!({ "workspace_id": id }),
            ..AuditEntry::new("knowledge.removed", "success")
        },
    )
    .await?;
    commit(tx).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize, IntoParams)]
pub struct KnowledgeSearch {
    /// What to look for (2–500 characters).
    pub q: String,
    /// 1–20, default 10.
    pub limit: Option<usize>,
}

/// Searches the knowledge base by meaning and words; each passage cites its document.
#[utoipa::path(get, operation_id = "searchKnowledgeBase", path = "/api/v1/workspaces/{id}/knowledge/search", tag = "workspaces",
    params(("id" = Uuid, Path), KnowledgeSearch),
    responses((status = 200, body = Vec<Hit>), (status = 404, body = Problem), (status = 422, body = Problem)))]
pub async fn search(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
    Query(q): Query<KnowledgeSearch>,
) -> ApiResult<Json<Vec<Hit>>> {
    let text = q.q.trim().to_string();
    if text.chars().count() < 2 || text.chars().count() > 500 {
        return Err(Error::field("q", "length").into());
    }
    let embedder = state.embedders.for_search(&state.db, ctx.scope()).await;
    let mut tx = state.db.scoped(ctx.scope()).await?;
    knowledge::access(&mut tx, id).await?;
    let locale = bragnan_memory::store::user_locale(&mut tx).await?;
    let mut query = SearchQuery::new(text, locale);
    query.memories = false;
    query.knowledge_of = Some(id);
    query.limit = q.limit.unwrap_or(10).clamp(1, 20);
    query.chunk_budget = 4000;
    let hits = search::search(&mut tx, embedder.as_deref(), &query).await?;
    commit(tx).await?;
    Ok(Json(hits))
}

// ── Accounts (instance administrators) ──────────────────────────────────────

/// The accounts of the instance: who they are and whether they can sign in (administrators only).
#[utoipa::path(get, operation_id = "listAccounts", path = "/api/v1/admin/users", tag = "workspaces",
    responses((status = 200, body = Vec<Account>), (status = 403, body = Problem)))]
pub async fn accounts(State(state): State<AppState>, Authed(ctx): Authed) -> ApiResult<Json<Vec<Account>>> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let list = accounts::list(&mut tx).await?;
    commit(tx).await?;
    Ok(Json(list))
}

async fn set_active(
    state: &AppState,
    ctx: &bragnan_identity::AuthContext,
    id: Uuid,
    active: bool,
) -> ApiResult<Json<Account>> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let account = accounts::set_active(&mut tx, ctx.scope(), id, active).await?;
    commit(tx).await?;
    Ok(Json(account))
}

/// Deactivates an account: signing in is refused, its sessions, API tokens and share links are
/// revoked, its data is kept (administrators only; never yourself or the last administrator).
#[utoipa::path(post, operation_id = "deactivateAccount", path = "/api/v1/admin/users/{id}/deactivate", tag = "workspaces",
    params(("id" = Uuid, Path)),
    responses((status = 200, body = Account), (status = 403, body = Problem), (status = 404, body = Problem), (status = 422, body = Problem)))]
pub async fn deactivate(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<Account>> {
    set_active(&state, &ctx, id, false).await
}

/// Lets a deactivated account sign in again (administrators only).
#[utoipa::path(post, operation_id = "reactivateAccount", path = "/api/v1/admin/users/{id}/reactivate", tag = "workspaces",
    params(("id" = Uuid, Path)),
    responses((status = 200, body = Account), (status = 403, body = Problem), (status = 404, body = Problem)))]
pub async fn reactivate(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<Account>> {
    set_active(&state, &ctx, id, true).await
}

// ── Audit log (instance administrators) ─────────────────────────────────────

#[derive(Deserialize, IntoParams)]
pub struct AuditQuery {
    /// An action, or its first part (`auth` matches `auth.login`).
    pub action: Option<String>,
    pub actor_id: Option<Uuid>,
    /// `success`, `failure` or `denied`.
    pub outcome: Option<String>,
    /// RFC 3339; entries at or after it.
    pub since: Option<String>,
    /// RFC 3339; entries before it.
    pub until: Option<String>,
    /// The previous page's `next`.
    pub before: Option<i64>,
    /// 1–200, default 50.
    pub limit: Option<i64>,
}

fn time_param(field: &str, v: Option<&str>) -> Result<Option<time::OffsetDateTime>, Error> {
    v.filter(|s| !s.is_empty())
        .map(|s| {
            time::OffsetDateTime::parse(s, &time::format_description::well_known::Rfc3339)
                .map_err(|_| Error::field(field, "invalid"))
        })
        .transpose()
}

/// The instance's audit log, newest first, by pages (administrators only). Details say how
/// something was done, never what a person wrote or keeps.
#[utoipa::path(get, operation_id = "listAuditLog", path = "/api/v1/admin/audit", tag = "workspaces",
    params(AuditQuery), responses((status = 200, body = AuditPage), (status = 403, body = Problem), (status = 422, body = Problem)))]
pub async fn audit_log(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Query(q): Query<AuditQuery>,
) -> ApiResult<Json<AuditPage>> {
    let filter = AuditFilter {
        action: q.action,
        actor_id: q.actor_id,
        outcome: q.outcome.filter(|o| !o.is_empty()),
        since: time_param("since", q.since.as_deref())?,
        until: time_param("until", q.until.as_deref())?,
        before: q.before,
        limit: q.limit.unwrap_or(50),
    };
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let page = accounts::audit_page(&mut tx, &filter).await?;
    commit(tx).await?;
    Ok(Json(page))
}

/// The actions found in the audit log, for its filter (administrators only).
#[utoipa::path(get, operation_id = "listAuditActions", path = "/api/v1/admin/audit/actions", tag = "workspaces",
    responses((status = 200, body = Vec<String>), (status = 403, body = Problem)))]
pub async fn audit_actions(
    State(state): State<AppState>,
    Authed(ctx): Authed,
) -> ApiResult<Json<Vec<String>>> {
    if !ctx.is_instance_admin {
        return Err(Error::forbidden().into());
    }
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let list = accounts::audit_actions(&mut tx).await?;
    commit(tx).await?;
    Ok(Json(list))
}
