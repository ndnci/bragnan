//! Skills (§14, ADR-0019): the person's procedures for the agent. Written here they are active at
//! once; imported files and the agent's proposals wait for the person's review.

use axum::{
    Json,
    body::Bytes,
    extract::{Path, Query, State},
    http::{HeaderValue, StatusCode, header},
    response::IntoResponse,
};
use bragnan_agent::learning::{self, Change, Uses};
use bragnan_agent::shipped_skills;
use bragnan_agent::skill_files::{self, SkillFile};
use bragnan_agent::skills::{self, Draft, Skill, Status};
use bragnan_core::{Error, ErrorKind};
use bragnan_db::{AuditEntry, audit, db_err};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use time::OffsetDateTime;
use utoipa::{IntoParams, ToSchema};
use uuid::Uuid;

use crate::{
    auth::Authed,
    error::{ApiResult, Problem},
    state::AppState,
};

#[derive(Serialize, ToSchema)]
#[schema(as = Skill)]
pub struct SkillDto {
    pub id: Uuid,
    pub name: String,
    pub description: String,
    pub instructions: String,
    pub tools: Vec<String>,
    /// Tools named by the skill that this instance does not have (shown during review).
    pub unknown_tools: Vec<String>,
    /// `user`, `agent`, `import`, `bragnan` (it came with Bragnan) or `catalog`.
    pub source: String,
    /// Where a skill that came with Bragnan stands.
    pub shipped: Option<ShippedState>,
    /// Provenance: file name, sha256, author, url, license, version (imports); run id (agent).
    #[schema(value_type = Object)]
    pub origin: Value,
    /// `active`, `review` (waiting for the person) or `disabled`.
    pub status: String,
    pub version: i32,
    /// The skill's files (ADR-0053): `references/…` and `scripts/…`, without their content.
    pub files: Vec<SkillFileEntry>,
    #[serde(with = "time::serde::rfc3339")]
    #[schema(value_type = String, format = DateTime)]
    pub updated_at: OffsetDateTime,
    /// The assistant wrote it by itself and nobody changed it since (ADR-0095).
    pub learned: bool,
    /// Who wrote the text it has now: `user`, `agent`, `import`, `bragnan` or `catalog`.
    pub changed_by: String,
    /// What the assistant changed, and why.
    pub change_reason: Option<String>,
    /// The earlier version this text was put back from.
    pub restored_from: Option<i32>,
    #[serde(with = "time::serde::rfc3339")]
    #[schema(value_type = String, format = DateTime)]
    pub changed_at: OffsetDateTime,
    pub uses: SkillUses,
    /// What the assistant would change, for the person to decide.
    pub proposal: Option<SkillChange>,
}

/// The requests that followed a skill.
#[derive(Serialize, ToSchema, Default)]
pub struct SkillUses {
    pub count: i64,
    /// Those that got where they were going.
    pub worked: i64,
    pub failed: i64,
    #[serde(with = "time::serde::rfc3339::option")]
    #[schema(value_type = Option<String>, format = DateTime)]
    pub last_at: Option<OffsetDateTime>,
}

impl From<Uses> for SkillUses {
    fn from(u: Uses) -> Self {
        Self {
            count: u.count,
            worked: u.worked,
            failed: u.failed,
            last_at: u.last_at,
        }
    }
}

/// A change the assistant proposes.
#[derive(Serialize, ToSchema)]
pub struct SkillChange {
    pub id: Uuid,
    /// `improve` (another text), `merge` (one text for two skills, the other one turned off) or
    /// `retire` (turned off).
    pub kind: learning::ChangeKind,
    /// The skill that would be turned off (merge).
    pub replaces: Option<String>,
    pub description: Option<String>,
    pub instructions: Option<String>,
    pub tools: Option<Vec<String>>,
    pub reason: Option<String>,
    #[serde(with = "time::serde::rfc3339")]
    #[schema(value_type = String, format = DateTime)]
    pub created_at: OffsetDateTime,
}

impl From<Change> for SkillChange {
    fn from(c: Change) -> Self {
        Self {
            id: c.id,
            kind: c.kind,
            replaces: c.other.map(|(_, name)| name),
            description: c.description,
            instructions: c.instructions,
            tools: c.tools,
            reason: c.reason,
            created_at: c.created_at,
        }
    }
}

/// An earlier text of a skill.
#[derive(Serialize, ToSchema)]
pub struct SkillVersion {
    pub version: i32,
    pub name: String,
    pub description: String,
    pub instructions: String,
    pub tools: Vec<String>,
    /// `user`, `agent`, `import`, `bragnan` or `catalog`.
    pub changed_by: String,
    pub reason: Option<String>,
    pub restored_from: Option<i32>,
    #[serde(with = "time::serde::rfc3339")]
    #[schema(value_type = String, format = DateTime)]
    pub changed_at: OffsetDateTime,
}

#[derive(Serialize, ToSchema)]
#[schema(as = ShippedSkillState)]
pub struct ShippedState {
    /// The name it came with, which the interface has a translation for.
    pub name: String,
    /// The person changed it: updates of Bragnan leave it as it is.
    pub edited: bool,
    /// They changed it, and Bragnan now has a newer one.
    pub update: bool,
    /// Bragnan no longer ships it.
    pub retired: bool,
}

#[derive(Serialize, ToSchema)]
pub struct SkillFileEntry {
    pub path: String,
    /// `reference` or `script`.
    pub kind: String,
    pub size: i64,
}

#[derive(Serialize, ToSchema)]
pub struct SkillFileDto {
    pub path: String,
    /// `reference` or `script`.
    pub kind: String,
    pub content: String,
}

fn entries(index: Vec<(String, i64)>) -> Vec<SkillFileEntry> {
    index
        .into_iter()
        .map(|(path, size)| SkillFileEntry {
            kind: skill_files::kind(&path).into(),
            path,
            size,
        })
        .collect()
}

/// The skill with its files' index, read in the same transaction.
async fn with_files(tx: &mut bragnan_db::Tx, s: Skill, known: &[String]) -> Result<SkillDto, Error> {
    let files = entries(skill_files::index(tx, s.id).await?);
    let shipped = if s.source == "bragnan" {
        shipped_skills::states(tx).await?.remove(&s.id)
    } else {
        None
    };
    let id = s.id;
    let mut d = dto(s, known);
    d.files = files;
    d.shipped = shipped.map(shipped_state);
    d.uses = learning::uses(tx).await?.remove(&id).unwrap_or_default().into();
    d.proposal = learning::proposals(tx).await?.remove(&id).map(Into::into);
    Ok(d)
}

fn shipped_state((name, s): (String, shipped_skills::State)) -> ShippedState {
    ShippedState {
        name,
        edited: s.edited,
        update: s.update,
        retired: s.retired,
    }
}

/// One skill as the API gives it.
pub(super) async fn full(
    state: &AppState,
    ctx: &bragnan_identity::session::AuthContext,
    s: Skill,
) -> Result<SkillDto, Error> {
    let known = known_tools(state, ctx).await?;
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let d = with_files(&mut tx, s, &known).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(d)
}

fn dto(s: Skill, known: &[String]) -> SkillDto {
    SkillDto {
        learned: learning::learned(&s),
        changed_by: s.changed_by,
        change_reason: s.change_reason,
        restored_from: s.restored_from,
        changed_at: s.changed_at,
        uses: SkillUses::default(),
        proposal: None,
        files: Vec::new(),
        shipped: None,
        unknown_tools: s.tools.iter().filter(|t| !known.contains(t)).cloned().collect(),
        id: s.id,
        name: s.name,
        description: s.description,
        instructions: s.instructions,
        tools: s.tools,
        source: s.source,
        origin: s.origin,
        status: s.status.as_str().into(),
        version: s.version,
        updated_at: s.updated_at,
    }
}

/// Every tool name the person could have: built-in plus their apps' tools.
async fn known_tools(
    state: &AppState,
    ctx: &bragnan_identity::session::AuthContext,
) -> Result<Vec<String>, Error> {
    let mut names: Vec<String> = state.tools.defs().map(|d| d.name.to_string()).collect();
    names.extend(
        bragnan_agent::tools::apps::tool_defs(&state.db, ctx.scope())
            .await?
            .into_iter()
            .map(|d| d.name.to_string()),
    );
    Ok(names)
}

#[utoipa::path(get, operation_id = "listSkills", path = "/api/v1/skills", tag = "skills",
    responses((status = 200, body = [SkillDto]), (status = 401, body = Problem)))]
pub async fn list(State(state): State<AppState>, Authed(ctx): Authed) -> ApiResult<Json<Vec<SkillDto>>> {
    shipped_skills::sync(&state.db, ctx.scope()).await?;
    let known = known_tools(&state, &ctx).await?;
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let all = skills::list(&mut tx).await?;
    let mut shipped = shipped_skills::states(&mut tx).await?;
    let mut files = skill_files::index_all(&mut tx).await?;
    let mut uses = learning::uses(&mut tx).await?;
    let mut proposals = learning::proposals(&mut tx).await?;
    let out = all
        .into_iter()
        .map(|s| {
            let (files, state) = (files.remove(&s.id), shipped.remove(&s.id));
            let (uses, proposal) = (uses.remove(&s.id), proposals.remove(&s.id));
            let mut d = dto(s, &known);
            d.uses = uses.unwrap_or_default().into();
            d.proposal = proposal.map(Into::into);
            d.files = entries(files.unwrap_or_default());
            d.shipped = state.map(shipped_state);
            d
        })
        .collect();
    tx.commit().await.map_err(db_err)?;
    Ok(Json(out))
}

#[derive(Deserialize, ToSchema)]
#[schema(as = SkillInput)]
pub struct SkillBody {
    pub name: String,
    pub description: String,
    pub instructions: String,
    #[serde(default)]
    pub tools: Vec<String>,
}

impl From<SkillBody> for Draft {
    fn from(b: SkillBody) -> Self {
        Draft {
            name: b.name,
            description: b.description,
            instructions: b.instructions,
            tools: b.tools,
        }
    }
}

fn no_secrets(text: &str) -> Result<(), Error> {
    if bragnan_core::redact::looks_like_secret(text) {
        return Err(Error::field("instructions", "secret"));
    }
    Ok(())
}

#[utoipa::path(post, operation_id = "createSkill", path = "/api/v1/skills", tag = "skills",
    request_body = SkillBody,
    responses((status = 201, body = SkillDto), (status = 422, body = Problem)))]
pub async fn create(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Json(body): Json<SkillBody>,
) -> ApiResult<(StatusCode, Json<SkillDto>)> {
    no_secrets(&body.instructions)?;
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let s = skills::create(&mut tx, ctx.scope(), body.into(), "user", json!({})).await?;
    tx.commit().await.map_err(db_err)?;
    let known = known_tools(&state, &ctx).await?;
    Ok((StatusCode::CREATED, Json(dto(s, &known))))
}

#[utoipa::path(put, operation_id = "updateSkill", path = "/api/v1/skills/{id}", tag = "skills",
    params(("id" = Uuid, Path)), request_body = SkillBody,
    responses((status = 200, body = SkillDto), (status = 404, body = Problem), (status = 422, body = Problem)))]
pub async fn update(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
    Json(body): Json<SkillBody>,
) -> ApiResult<Json<SkillDto>> {
    no_secrets(&body.instructions)?;
    let known = known_tools(&state, &ctx).await?;
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let s = skills::update(&mut tx, id, body.into()).await?;
    let d = with_files(&mut tx, s, &known).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(Json(d))
}

#[derive(Deserialize, ToSchema)]
pub struct SkillStatusBody {
    /// `active` (approve, or turn back on) or `disabled`.
    pub status: String,
}

#[utoipa::path(put, operation_id = "setSkillStatus", path = "/api/v1/skills/{id}/status", tag = "skills",
    params(("id" = Uuid, Path)), request_body = SkillStatusBody,
    responses((status = 200, body = SkillDto), (status = 404, body = Problem), (status = 422, body = Problem)))]
pub async fn set_status(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
    Json(body): Json<SkillStatusBody>,
) -> ApiResult<Json<SkillDto>> {
    let status = match body.status.as_str() {
        "active" => Status::Active,
        "disabled" => Status::Disabled,
        _ => return Err(Error::field("status", "invalid").into()),
    };
    let scope = ctx.scope();
    let mut tx = state.db.scoped(scope).await?;
    let before = skills::get(&mut tx, id).await?;
    let s = skills::set_status(&mut tx, id, status).await?;
    if before.status == Status::Review && status == Status::Active {
        audit(
            &mut tx,
            AuditEntry {
                tenant_id: Some(scope.tenant_id),
                actor_type: "user",
                actor_id: Some(scope.user_id),
                target_type: Some("skill"),
                target_id: Some(id.to_string()),
                metadata: json!({"name": s.name, "source": s.source, "tools": s.tools}),
                ..AuditEntry::new("skill.approved", "success")
            },
        )
        .await?;
    }
    let known = known_tools(&state, &ctx).await?;
    let d = with_files(&mut tx, s, &known).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(Json(d))
}

#[utoipa::path(delete, operation_id = "deleteSkill", path = "/api/v1/skills/{id}", tag = "skills",
    params(("id" = Uuid, Path)), responses((status = 204), (status = 404, body = Problem)))]
pub async fn delete(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
) -> ApiResult<StatusCode> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    skills::delete(&mut tx, id).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize, IntoParams)]
pub struct ImportQuery {
    /// The file's name, kept as provenance.
    pub file_name: Option<String>,
}

/// Imports a skill: a `SKILL.md` file, or a zip folder with `references/` and `scripts/`
/// (ADR-0053). It waits for the person's review before the agent may use it.
#[utoipa::path(post, operation_id = "importSkill", path = "/api/v1/skills/import", tag = "skills",
    params(ImportQuery),
    request_body(content = String, content_type = "text/markdown",
        description = "A SKILL.md file, or a zip archive of a skill folder (application/zip)"),
    responses((status = 201, body = SkillDto), (status = 409, body = Problem), (status = 413, body = Problem),
              (status = 422, body = Problem)))]
pub async fn import(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Query(q): Query<ImportQuery>,
    body: Bytes,
) -> ApiResult<(StatusCode, Json<SkillDto>)> {
    let folder = if skill_files::is_archive(&body) {
        skill_files::read_archive(&body)?
    } else {
        if body.len() > skills::MAX_FILE_BYTES {
            return Err(Error::new(ErrorKind::PayloadTooLarge, "A skill file is at most 64 KB.").into());
        }
        let text = std::str::from_utf8(&body).map_err(|_| {
            Error::new(
                ErrorKind::Validation,
                "A skill file is UTF-8 text or a zip archive.",
            )
        })?;
        skill_files::Folder {
            parsed: skills::parse(text)?,
            files: Vec::new(),
            skipped: Vec::new(),
        }
    };
    no_secrets(&folder.parsed.draft.instructions)?;
    let known = known_tools(&state, &ctx).await?;
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let s = skill_files::import(&mut tx, ctx.scope(), folder, q.file_name.as_deref())
        .await
        .map_err(|e| match e.fields.first() {
            Some(f) if f.code == "taken" => Error::new(
                ErrorKind::Conflict,
                "You already have a skill with this name: rename or delete it first.",
            ),
            _ => e,
        })?;
    let d = with_files(&mut tx, s, &known).await?;
    tx.commit().await.map_err(db_err)?;
    Ok((StatusCode::CREATED, Json(d)))
}

/// A skill's files with their content, for the person's review (ADR-0053).
#[utoipa::path(get, operation_id = "listSkillFiles", path = "/api/v1/skills/{id}/files", tag = "skills",
    params(("id" = Uuid, Path)),
    responses((status = 200, body = [SkillFileDto]), (status = 404, body = Problem)))]
pub async fn files(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<Vec<SkillFileDto>>> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let s = skills::get(&mut tx, id).await?;
    let files = skill_files::list(&mut tx, s.id).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(Json(
        files
            .into_iter()
            .map(|SkillFile { path, content }| SkillFileDto {
                kind: skill_files::kind(&path).into(),
                path,
                content,
            })
            .collect(),
    ))
}

#[utoipa::path(get, operation_id = "exportSkill", path = "/api/v1/skills/{id}/export", tag = "skills",
    params(("id" = Uuid, Path)),
    responses((status = 200, description = "The skill as a SKILL.md file, or a zip folder when it has files",
               content_type = "text/markdown"),
              (status = 404, body = Problem)))]
pub async fn export(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
) -> ApiResult<impl IntoResponse> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let s = skills::get(&mut tx, id).await?;
    let files = skill_files::list(&mut tx, s.id).await?;
    tx.commit().await.map_err(db_err)?;
    // A skill without files stays a single SKILL.md; with files, a zip folder (ADR-0053).
    let (content_type, name, body) = if files.is_empty() {
        (
            "text/markdown; charset=utf-8",
            format!("{}.md", s.name),
            skills::export(&s).into_bytes(),
        )
    } else {
        (
            "application/zip",
            format!("{}.zip", s.name),
            skill_files::export_archive(&s, &files)?,
        )
    };
    let disposition = format!("attachment; filename=\"{name}\"");
    Ok((
        [
            (header::CONTENT_TYPE, HeaderValue::from_static(content_type)),
            (
                header::CONTENT_DISPOSITION,
                HeaderValue::from_str(&disposition).map_err(|_| Error::new(ErrorKind::Internal, "name"))?,
            ),
        ],
        body,
    ))
}

/// How the assistant learns here, for this person.
#[derive(Serialize, ToSchema)]
pub struct SkillLearning {
    /// What the instance does with what is learned from this person: `off`, `propose`, `apply` or
    /// `all`.
    #[schema(value_type = String)]
    pub instance: bragnan_core::config::Learning,
    /// What happens for this person, who may want it more careful.
    #[schema(value_type = String)]
    pub mode: bragnan_core::config::Learning,
}

#[utoipa::path(get, operation_id = "skillLearning", path = "/api/v1/skills/learning", tag = "skills",
    responses((status = 200, body = SkillLearning), (status = 401, body = Problem)))]
pub async fn learning_mode(
    State(state): State<AppState>,
    Authed(ctx): Authed,
) -> ApiResult<Json<SkillLearning>> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let instance = learning::here(&mut tx, state.cfg.learning).await?;
    let mode = learning::mode(&mut tx, state.cfg.learning).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(Json(SkillLearning { instance, mode }))
}

/// A skill's earlier texts, the latest first.
#[utoipa::path(get, operation_id = "listSkillVersions", path = "/api/v1/skills/{id}/versions", tag = "skills",
    params(("id" = Uuid, Path)),
    responses((status = 200, body = [SkillVersion]), (status = 404, body = Problem)))]
pub async fn versions(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<Vec<SkillVersion>>> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    skills::get(&mut tx, id).await?;
    let all = learning::versions(&mut tx, id).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(Json(
        all.into_iter()
            .map(|v| SkillVersion {
                version: v.version,
                name: v.name,
                description: v.description,
                instructions: v.instructions,
                tools: v.tools,
                changed_by: v.changed_by,
                reason: v.reason,
                restored_from: v.restored_from,
                changed_at: v.changed_at,
            })
            .collect(),
    ))
}

/// Puts an earlier text back. It becomes the latest version: the one it replaces is kept too.
#[utoipa::path(post, operation_id = "restoreSkillVersion", path = "/api/v1/skills/{id}/versions/{version}/restore",
    tag = "skills", params(("id" = Uuid, Path), ("version" = i32, Path)),
    responses((status = 200, body = SkillDto), (status = 404, body = Problem)))]
pub async fn restore_version(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path((id, version)): Path<(Uuid, i32)>,
) -> ApiResult<Json<SkillDto>> {
    let known = known_tools(&state, &ctx).await?;
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let s = learning::restore(&mut tx, id, version).await?;
    let d = with_files(&mut tx, s, &known).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(Json(d))
}

#[derive(Deserialize, ToSchema)]
pub struct SkillChangeDecision {
    pub accept: bool,
}

/// Accepts or refuses a change the assistant proposes. Returns the skill it is about.
#[utoipa::path(post, operation_id = "decideSkillChange", path = "/api/v1/skills/changes/{id}", tag = "skills",
    params(("id" = Uuid, Path)), request_body = SkillChangeDecision,
    responses((status = 200, body = SkillDto), (status = 409, body = Problem)))]
pub async fn decide_change(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
    Json(body): Json<SkillChangeDecision>,
) -> ApiResult<Json<SkillDto>> {
    let scope = ctx.scope();
    let known = known_tools(&state, &ctx).await?;
    let mut tx = state.db.scoped(scope).await?;
    let s = learning::decide(&mut tx, id, body.accept).await?;
    if body.accept {
        audit(
            &mut tx,
            AuditEntry {
                tenant_id: Some(scope.tenant_id),
                actor_type: "user",
                actor_id: Some(scope.user_id),
                target_type: Some("skill"),
                target_id: Some(s.id.to_string()),
                metadata: json!({"name": s.name, "version": s.version}),
                ..AuditEntry::new("skill.change_accepted", "success")
            },
        )
        .await?;
    }
    let d = with_files(&mut tx, s, &known).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(Json(d))
}
