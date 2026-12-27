//! Auto-organize (S-005): opt-in rules that sort new files into folders.
//!
//! - Nothing happens until someone writes a rule. A rule only looks at files at the top level of
//!   its workspace (uploads without a folder, files from the agent, automations and connectors):
//!   a file someone put in a folder stays there.
//! - A rule either **suggests** a folder (and tags) or **moves** the file at once. Every suggestion
//!   and move is an action that can be accepted, dismissed or undone.
//! - Duplicates are never moved silently: when the target folder already holds the same content,
//!   the rule only suggests, naming the copy that is already there.

use bragnan_core::error::{Error, ErrorKind};
use bragnan_db::{Tx, db_err, sqlx};
use serde::{Deserialize, Serialize};
use time::OffsetDateTime;
use uuid::Uuid;

use crate::{File, clean_tags, folder, free_file_name, get, names, readable_workspace};

#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, sqlx::Type, utoipa::ToSchema,
)]
#[sqlx(type_name = "file_rule_mode", rename_all = "snake_case")]
#[serde(rename_all = "snake_case")]
#[schema(as = FileRuleMode)]
pub enum Mode {
    /// Propose the move; a person accepts or dismisses it.
    #[default]
    Suggest,
    /// Move at once (still undoable).
    Move,
}

/// Where a file came from, as recorded in its provenance.
pub const SOURCES: [&str; 5] = ["upload", "agent", "automation", "connector", "import"];

#[derive(Debug, Clone, Serialize, sqlx::FromRow, utoipa::ToSchema)]
#[schema(as = FileRule)]
pub struct Rule {
    pub id: Uuid,
    pub workspace_id: Uuid,
    pub name: String,
    pub enabled: bool,
    pub mode: Mode,
    pub position: i32,
    pub name_contains: Option<String>,
    pub extensions: Vec<String>,
    pub mime_prefix: Option<String>,
    pub source: Option<String>,
    pub target_folder_id: Uuid,
    pub add_tags: Vec<String>,
    #[serde(with = "time::serde::rfc3339")]
    pub created_at: OffsetDateTime,
    #[serde(with = "time::serde::rfc3339")]
    pub updated_at: OffsetDateTime,
}

const RULE_COLUMNS: &str =
    "id, workspace_id, name, enabled, mode, position, name_contains, extensions, mime_prefix,
    source, target_folder_id, add_tags, created_at, updated_at";

#[derive(Debug, Clone, Default, Deserialize, utoipa::ToSchema)]
#[schema(as = FileRuleInput)]
pub struct RuleInput {
    /// Defaults to the caller's personal workspace. Ignored when updating.
    pub workspace_id: Option<Uuid>,
    pub name: String,
    #[serde(default = "yes")]
    pub enabled: bool,
    #[serde(default)]
    pub mode: Mode,
    /// Lower runs first. New rules go last.
    pub position: Option<i32>,
    pub name_contains: Option<String>,
    #[serde(default)]
    pub extensions: Vec<String>,
    /// For example `image/` or `application/pdf`.
    pub mime_prefix: Option<String>,
    /// One of `upload`, `agent`, `automation`, `connector`, `import`.
    pub source: Option<String>,
    pub target_folder_id: Uuid,
    #[serde(default)]
    pub add_tags: Vec<String>,
}

fn yes() -> bool {
    true
}

/// Conditions after cleaning: what a rule matches.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct Conditions {
    name_contains: Option<String>,
    extensions: Vec<String>,
    mime_prefix: Option<String>,
    source: Option<String>,
}

impl Conditions {
    fn of(r: &Rule) -> Self {
        Self {
            name_contains: r.name_contains.clone(),
            extensions: r.extensions.clone(),
            mime_prefix: r.mime_prefix.clone(),
            source: r.source.clone(),
        }
    }

    fn matches(&self, f: &File) -> bool {
        let source = f
            .provenance
            .get("source")
            .and_then(|s| s.as_str())
            .unwrap_or("upload");
        self.name_contains
            .as_deref()
            .is_none_or(|n| f.name.to_lowercase().contains(&n.to_lowercase()))
            && (self.extensions.is_empty()
                || extension(&f.name).is_some_and(|e| self.extensions.contains(&e)))
            && self.mime_prefix.as_deref().is_none_or(|p| f.mime.starts_with(p))
            && self.source.as_deref().is_none_or(|s| s == source)
    }
}

fn extension(name: &str) -> Option<String> {
    let (stem, ext) = name.rsplit_once('.')?;
    (!stem.is_empty() && !ext.is_empty()).then(|| ext.to_lowercase())
}

fn clean_conditions(i: &RuleInput) -> Result<Conditions, Error> {
    let trimmed = |s: &Option<String>| {
        s.as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
    };
    let name_contains = trimmed(&i.name_contains);
    if name_contains
        .as_deref()
        .is_some_and(|n| n.chars().count() > 100 || n.chars().any(char::is_control))
    {
        return Err(Error::field("name_contains", "invalid"));
    }
    let mut extensions: Vec<String> = Vec::new();
    for e in &i.extensions {
        let e = e.trim().trim_start_matches('.').to_lowercase();
        if e.is_empty() {
            continue;
        }
        if e.len() > 10 || !e.chars().all(|c| c.is_ascii_alphanumeric()) {
            return Err(Error::field("extensions", "invalid"));
        }
        if !extensions.contains(&e) {
            extensions.push(e);
        }
    }
    if extensions.len() > 20 {
        return Err(Error::field("extensions", "too_many"));
    }
    let mime_prefix = trimmed(&i.mime_prefix).map(|m| m.to_lowercase());
    if mime_prefix.as_deref().is_some_and(|m| {
        m.len() > 80
            || !m
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '/' | '.' | '+' | '-'))
    }) {
        return Err(Error::field("mime_prefix", "invalid"));
    }
    let source = trimmed(&i.source);
    if source.as_deref().is_some_and(|s| !SOURCES.contains(&s)) {
        return Err(Error::field("source", "invalid"));
    }
    let c = Conditions {
        name_contains,
        extensions,
        mime_prefix,
        source,
    };
    if c == Conditions::default() {
        return Err(Error::field("conditions", "required"));
    }
    Ok(c)
}

async fn check_target(tx: &mut Tx, ws: Uuid, target: Uuid) -> Result<(), Error> {
    let d = folder(tx, target)
        .await
        .map_err(|_| Error::field("target_folder_id", "invalid"))?;
    if d.workspace_id != ws || d.deleted_at.is_some() {
        return Err(Error::field("target_folder_id", "invalid"));
    }
    Ok(())
}

fn clean_name(name: &str) -> Result<String, Error> {
    let n = name.trim();
    if n.is_empty() || n.chars().count() > 80 || n.chars().any(char::is_control) {
        return Err(Error::field("name", "invalid"));
    }
    Ok(n.to_owned())
}

async fn writable(tx: &mut Tx, ws: Uuid) -> Result<(), Error> {
    let ok: bool = sqlx::query_scalar("SELECT app_can_write($1)")
        .bind(ws)
        .fetch_one(&mut **tx)
        .await
        .map_err(db_err)?;
    if ok { Ok(()) } else { Err(Error::forbidden()) }
}

// ── Rules ───────────────────────────────────────────────────────────────────

pub async fn list_rules(tx: &mut Tx, ws: Option<Uuid>) -> Result<Vec<Rule>, Error> {
    let ws = readable_workspace(tx, ws).await?;
    sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {RULE_COLUMNS} FROM file_rules WHERE workspace_id = $1 ORDER BY position, created_at"
    )))
    .bind(ws)
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)
}

pub async fn get_rule(tx: &mut Tx, id: Uuid) -> Result<Rule, Error> {
    sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {RULE_COLUMNS} FROM file_rules WHERE id = $1"
    )))
    .bind(id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(db_err)?
    .ok_or_else(Error::not_found)
}

pub async fn create_rule(tx: &mut Tx, i: &RuleInput) -> Result<Rule, Error> {
    let ws = crate::writable_workspace(tx, i.workspace_id).await?;
    if i.workspace_id.is_some_and(|w| w != ws) {
        return Err(Error::forbidden());
    }
    let name = clean_name(&i.name)?;
    let c = clean_conditions(i)?;
    check_target(tx, ws, i.target_folder_id).await?;
    let tags = clean_tags(&i.add_tags)?;
    if tags.len() > 10 {
        return Err(Error::field("add_tags", "too_many"));
    }
    let id = Uuid::now_v7();
    sqlx::query(
        "INSERT INTO file_rules (id, tenant_id, workspace_id, name, enabled, mode, position, name_contains, extensions,
                                 mime_prefix, source, target_folder_id, add_tags, created_by)
         VALUES ($1, app_tenant(), $2, $3, $4, $5,
                 coalesce($6, (SELECT coalesce(max(position), -1) + 1 FROM file_rules WHERE workspace_id = $2)),
                 $7, $8, $9, $10, $11, $12, app_user())",
    )
    .bind(id)
    .bind(ws)
    .bind(&name)
    .bind(i.enabled)
    .bind(i.mode)
    .bind(i.position)
    .bind(&c.name_contains)
    .bind(&c.extensions)
    .bind(&c.mime_prefix)
    .bind(&c.source)
    .bind(i.target_folder_id)
    .bind(&tags)
    .execute(&mut **tx)
    .await
    .map_err(db_err)?;
    get_rule(tx, id).await
}

pub async fn update_rule(tx: &mut Tx, id: Uuid, i: &RuleInput) -> Result<Rule, Error> {
    let r = get_rule(tx, id).await?;
    writable(tx, r.workspace_id).await?;
    let name = clean_name(&i.name)?;
    let c = clean_conditions(i)?;
    check_target(tx, r.workspace_id, i.target_folder_id).await?;
    let tags = clean_tags(&i.add_tags)?;
    if tags.len() > 10 {
        return Err(Error::field("add_tags", "too_many"));
    }
    sqlx::query(
        "UPDATE file_rules SET name = $2, enabled = $3, mode = $4, position = coalesce($5, position),
                name_contains = $6, extensions = $7, mime_prefix = $8, source = $9, target_folder_id = $10,
                add_tags = $11, updated_at = now()
         WHERE id = $1",
    )
    .bind(id)
    .bind(&name)
    .bind(i.enabled)
    .bind(i.mode)
    .bind(i.position)
    .bind(&c.name_contains)
    .bind(&c.extensions)
    .bind(&c.mime_prefix)
    .bind(&c.source)
    .bind(i.target_folder_id)
    .bind(&tags)
    .execute(&mut **tx)
    .await
    .map_err(db_err)?;
    get_rule(tx, id).await
}

pub async fn delete_rule(tx: &mut Tx, id: Uuid) -> Result<(), Error> {
    let r = get_rule(tx, id).await?;
    writable(tx, r.workspace_id).await?;
    sqlx::query("DELETE FROM file_rules WHERE id = $1")
        .bind(id)
        .execute(&mut **tx)
        .await
        .map_err(db_err)?;
    Ok(())
}

// ── Preview ─────────────────────────────────────────────────────────────────

#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
#[schema(as = FileRuleMatch)]
pub struct Match {
    pub file_id: Uuid,
    pub name: String,
    /// A file in the target folder with the same content: this one would only be suggested.
    pub duplicate_of: Option<Uuid>,
}

#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
#[schema(as = FileRulePreview)]
pub struct Preview {
    /// Top-level files the rule matches now.
    pub total: usize,
    /// The first 50 of them.
    pub files: Vec<Match>,
}

/// Files of a workspace that rules may sort: those at the top level, and those that are in the folders of what
/// Bragnan makes and is sent only because nothing said better ([`crate::places`]).
async fn candidates(tx: &mut Tx, ws: Uuid) -> Result<Vec<File>, Error> {
    sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {} FROM files f WHERE f.workspace_id = $1 AND f.deleted_at IS NULL
           AND (f.folder_id IS NULL OR EXISTS (SELECT 1 FROM folders d WHERE d.id = f.folder_id AND d.role IS NOT NULL))
           AND f.scan_status <> 'infected'
         ORDER BY f.created_at LIMIT 2000",
        crate::FILE_COLUMNS
    )))
    .bind(ws)
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)
}

async fn duplicate_in(tx: &mut Tx, f: &File, target: Uuid) -> Result<Option<Uuid>, Error> {
    sqlx::query_scalar(
        "SELECT id FROM files WHERE folder_id = $1 AND sha256 = $2 AND id <> $3 AND deleted_at IS NULL
         ORDER BY created_at LIMIT 1",
    )
    .bind(target)
    .bind(&f.sha256)
    .bind(f.id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(db_err)
}

/// What a rule (saved or not) would sort among the top-level files of its workspace.
pub async fn preview(tx: &mut Tx, i: &RuleInput) -> Result<Preview, Error> {
    let ws = readable_workspace(tx, i.workspace_id).await?;
    let c = clean_conditions(i)?;
    check_target(tx, ws, i.target_folder_id).await?;
    let matched: Vec<File> = candidates(tx, ws)
        .await?
        .into_iter()
        .filter(|f| c.matches(f))
        .collect();
    let mut files = Vec::new();
    for f in matched.iter().take(50) {
        files.push(Match {
            file_id: f.id,
            name: f.name.clone(),
            duplicate_of: duplicate_in(tx, f, i.target_folder_id).await?,
        });
    }
    Ok(Preview {
        total: matched.len(),
        files,
    })
}

// ── Sorting ─────────────────────────────────────────────────────────────────

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, sqlx::Type, utoipa::ToSchema)]
#[sqlx(type_name = "file_organize_status", rename_all = "snake_case")]
#[serde(rename_all = "snake_case")]
#[schema(as = FileOrganizeStatus)]
pub enum Status {
    Suggested,
    Applied,
    Dismissed,
    Undone,
}

#[derive(Debug, Clone, Serialize, sqlx::FromRow, utoipa::ToSchema)]
#[schema(as = FileOrganizeAction)]
pub struct Action {
    pub id: Uuid,
    pub workspace_id: Uuid,
    pub file_id: Uuid,
    /// The file's name now.
    pub file_name: String,
    pub rule_id: Option<Uuid>,
    pub rule_name: String,
    pub status: Status,
    pub from_folder_id: Option<Uuid>,
    pub to_folder_id: Uuid,
    pub to_folder_name: String,
    pub old_name: String,
    pub new_name: Option<String>,
    pub added_tags: Vec<String>,
    pub duplicate_of: Option<Uuid>,
    pub duplicate_name: Option<String>,
    #[serde(with = "time::serde::rfc3339")]
    pub created_at: OffsetDateTime,
    #[serde(with = "time::serde::rfc3339::option")]
    pub decided_at: Option<OffsetDateTime>,
}

const ACTION_SELECT: &str = "SELECT a.id, a.workspace_id, a.file_id, f.name AS file_name, a.rule_id, a.rule_name,
    a.status, a.from_folder_id, a.to_folder_id, d.name AS to_folder_name, a.old_name, a.new_name, a.added_tags,
    a.duplicate_of, dup.name AS duplicate_name, a.created_at, a.decided_at
    FROM file_organize_actions a JOIN files f ON f.id = a.file_id JOIN folders d ON d.id = a.to_folder_id
    LEFT JOIN files dup ON dup.id = a.duplicate_of";

#[derive(Debug, Clone, Default, Deserialize, utoipa::IntoParams)]
pub struct ActionQuery {
    pub workspace_id: Option<Uuid>,
    /// Only actions in this state.
    pub status: Option<Status>,
}

/// Open suggestions and the latest decisions (the 100 most recent), newest first.
pub async fn list_actions(tx: &mut Tx, q: &ActionQuery) -> Result<Vec<Action>, Error> {
    let ws = readable_workspace(tx, q.workspace_id).await?;
    sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "{ACTION_SELECT} WHERE a.workspace_id = $1 AND f.deleted_at IS NULL AND ($2::file_organize_status IS NULL OR a.status = $2)
         ORDER BY a.created_at DESC, a.id DESC LIMIT 100"
    )))
    .bind(ws)
    .bind(q.status)
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)
}

pub async fn get_action(tx: &mut Tx, id: Uuid) -> Result<Action, Error> {
    sqlx::query_as(sqlx::AssertSqlSafe(format!("{ACTION_SELECT} WHERE a.id = $1")))
        .bind(id)
        .fetch_optional(&mut **tx)
        .await
        .map_err(db_err)?
        .ok_or_else(Error::not_found)
}

/// Moves a file into a folder (numbering its name on a clash) and adds tags. Returns the new name
/// when it changed, and the tags actually added.
pub(crate) async fn move_file(
    tx: &mut Tx,
    f: &File,
    target: Option<Uuid>,
    name: &str,
    add: &[String],
    remove: &[String],
) -> Result<(Option<String>, Vec<String>), Error> {
    let free = free_file_name(tx, f.workspace_id, target, name, Some(f.id)).await?;
    let added: Vec<String> = add.iter().filter(|t| !f.tags.contains(t)).cloned().collect();
    let mut tags: Vec<String> = f.tags.iter().filter(|t| !remove.contains(t)).cloned().collect();
    tags.extend(added.iter().cloned());
    tags.truncate(20);
    sqlx::query("UPDATE files SET folder_id = $2, name = $3, tags = $4, updated_at = now() WHERE id = $1")
        .bind(f.id)
        .bind(target)
        .bind(&free)
        .bind(&tags)
        .execute(&mut **tx)
        .await
        .map_err(db_err)?;
    Ok(((free != f.name).then_some(free), added))
}

/// What one rule did to one file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    Moved,
    Suggested,
    Skipped,
}

async fn apply_to(tx: &mut Tx, rule: &Rule, f: &File) -> Result<Outcome, Error> {
    if f.folder_id == Some(rule.target_folder_id) || f.deleted_at.is_some() {
        return Ok(Outcome::Skipped);
    }
    // Already waiting for a decision, or a person already said no to (or undid) this rule's move.
    let decided: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM file_organize_actions WHERE file_id = $1
                          AND (status = 'suggested' OR (rule_id = $2 AND status IN ('dismissed', 'undone'))))",
    )
    .bind(f.id)
    .bind(rule.id)
    .fetch_one(&mut **tx)
    .await
    .map_err(db_err)?;
    if decided {
        return Ok(Outcome::Skipped);
    }
    let target_alive: bool =
        sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM folders WHERE id = $1 AND deleted_at IS NULL)")
            .bind(rule.target_folder_id)
            .fetch_one(&mut **tx)
            .await
            .map_err(db_err)?;
    if !target_alive {
        return Ok(Outcome::Skipped);
    }
    let duplicate = duplicate_in(tx, f, rule.target_folder_id).await?;
    let id = Uuid::now_v7();
    if rule.mode == Mode::Move && duplicate.is_none() {
        let (new_name, added) =
            move_file(tx, f, Some(rule.target_folder_id), &f.name, &rule.add_tags, &[]).await?;
        sqlx::query(
            "INSERT INTO file_organize_actions (id, tenant_id, workspace_id, file_id, rule_id, rule_name, status,
                    from_folder_id, to_folder_id, old_name, new_name, added_tags, decided_at, decided_by)
             VALUES ($1, app_tenant(), $2, $3, $4, $5, 'applied', $6, $7, $8, $9, $10, now(), app_user())",
        )
        .bind(id)
        .bind(f.workspace_id)
        .bind(f.id)
        .bind(rule.id)
        .bind(&rule.name)
        .bind(f.folder_id)
        .bind(rule.target_folder_id)
        .bind(&f.name)
        .bind(new_name)
        .bind(&added)
        .execute(&mut **tx)
        .await
        .map_err(db_err)?;
        Ok(Outcome::Moved)
    } else {
        let added: Vec<String> = rule
            .add_tags
            .iter()
            .filter(|t| !f.tags.contains(t))
            .cloned()
            .collect();
        sqlx::query(
            "INSERT INTO file_organize_actions (id, tenant_id, workspace_id, file_id, rule_id, rule_name, status,
                    from_folder_id, to_folder_id, old_name, added_tags, duplicate_of)
             VALUES ($1, app_tenant(), $2, $3, $4, $5, 'suggested', $6, $7, $8, $9, $10)",
        )
        .bind(id)
        .bind(f.workspace_id)
        .bind(f.id)
        .bind(rule.id)
        .bind(&rule.name)
        .bind(f.folder_id)
        .bind(rule.target_folder_id)
        .bind(&f.name)
        .bind(&added)
        .bind(duplicate)
        .execute(&mut **tx)
        .await
        .map_err(db_err)?;
        Ok(Outcome::Suggested)
    }
}

/// Runs the workspace's rules on a file that just arrived at the top level. The first enabled rule
/// that matches decides. Called in the transaction that records the file.
pub async fn on_new_file(tx: &mut Tx, file: Uuid) -> Result<Outcome, Error> {
    let f = get(tx, file).await?;
    if f.folder_id.is_some() || !f.can_edit {
        return Ok(Outcome::Skipped);
    }
    let rules: Vec<Rule> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {RULE_COLUMNS} FROM file_rules WHERE workspace_id = $1 AND enabled ORDER BY position, created_at"
    )))
    .bind(f.workspace_id)
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)?;
    for r in &rules {
        if Conditions::of(r).matches(&f) {
            return apply_to(tx, r, &f).await;
        }
    }
    Ok(Outcome::Skipped)
}

#[derive(Debug, Clone, Copy, Default, Serialize, utoipa::ToSchema)]
#[schema(as = FileRuleRun)]
pub struct Run {
    pub moved: u32,
    pub suggested: u32,
}

/// Runs one rule over the files already at the top level of its workspace.
pub async fn run_rule(tx: &mut Tx, id: Uuid) -> Result<Run, Error> {
    let r = get_rule(tx, id).await?;
    writable(tx, r.workspace_id).await?;
    let c = Conditions::of(&r);
    let mut run = Run::default();
    for f in candidates(tx, r.workspace_id).await? {
        if !c.matches(&f) {
            continue;
        }
        match apply_to(tx, &r, &f).await? {
            Outcome::Moved => run.moved += 1,
            Outcome::Suggested => run.suggested += 1,
            Outcome::Skipped => {}
        }
    }
    Ok(run)
}

async fn open_action(tx: &mut Tx, id: Uuid, status: Status) -> Result<(Action, File), Error> {
    let a = get_action(tx, id).await?;
    writable(tx, a.workspace_id).await?;
    if a.status != status {
        return Err(Error::new(ErrorKind::Conflict, "This has already been decided."));
    }
    let f = get(tx, a.file_id).await?;
    if f.deleted_at.is_some() {
        return Err(Error::new(
            ErrorKind::Conflict,
            "Restore the file from the trash first.",
        ));
    }
    Ok((a, f))
}

/// Accepts a suggestion: moves the file and adds the tags.
pub async fn accept(tx: &mut Tx, id: Uuid) -> Result<Action, Error> {
    let (a, f) = open_action(tx, id, Status::Suggested).await?;
    let alive: bool =
        sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM folders WHERE id = $1 AND deleted_at IS NULL)")
            .bind(a.to_folder_id)
            .fetch_one(&mut **tx)
            .await
            .map_err(db_err)?;
    if !alive {
        return Err(Error::new(ErrorKind::Conflict, "The folder is in the trash."));
    }
    let (new_name, added) = move_file(tx, &f, Some(a.to_folder_id), &f.name, &a.added_tags, &[]).await?;
    sqlx::query(
        "UPDATE file_organize_actions SET status = 'applied', from_folder_id = $2, old_name = $3, new_name = $4,
                added_tags = $5, decided_at = now(), decided_by = app_user()
         WHERE id = $1",
    )
    .bind(id)
    .bind(f.folder_id)
    .bind(&f.name)
    .bind(new_name)
    .bind(&added)
    .execute(&mut **tx)
    .await
    .map_err(db_err)?;
    get_action(tx, id).await
}

pub async fn dismiss(tx: &mut Tx, id: Uuid) -> Result<Action, Error> {
    let a = get_action(tx, id).await?;
    writable(tx, a.workspace_id).await?;
    if a.status != Status::Suggested {
        return Err(Error::new(ErrorKind::Conflict, "This has already been decided."));
    }
    sqlx::query(
        "UPDATE file_organize_actions SET status = 'dismissed', decided_at = now(), decided_by = app_user() WHERE id = $1",
    )
    .bind(id)
    .execute(&mut **tx)
    .await
    .map_err(db_err)?;
    get_action(tx, id).await
}

/// Puts a moved file back where it was, with its old name, without the tags the move added.
pub async fn undo(tx: &mut Tx, id: Uuid) -> Result<Action, Error> {
    let (a, f) = open_action(tx, id, Status::Applied).await?;
    if f.folder_id != Some(a.to_folder_id) {
        return Err(Error::new(
            ErrorKind::Conflict,
            "The file has been moved since; move it yourself.",
        ));
    }
    let back = match a.from_folder_id {
        Some(fid) => {
            let alive: bool = sqlx::query_scalar(
                "SELECT EXISTS (SELECT 1 FROM folders WHERE id = $1 AND deleted_at IS NULL)",
            )
            .bind(fid)
            .fetch_one(&mut **tx)
            .await
            .map_err(db_err)?;
            alive.then_some(fid)
        }
        None => None,
    };
    let name = if a.new_name.as_deref() == Some(f.name.as_str()) {
        names::clean(&a.old_name).unwrap_or_else(|| f.name.clone())
    } else {
        f.name.clone()
    };
    move_file(tx, &f, back, &name, &[], &a.added_tags).await?;
    sqlx::query(
        "UPDATE file_organize_actions SET status = 'undone', decided_at = now(), decided_by = app_user() WHERE id = $1",
    )
    .bind(id)
    .execute(&mut **tx)
    .await
    .map_err(db_err)?;
    get_action(tx, id).await
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use serde_json::json;

    fn file(name: &str, mime: &str, source: &str) -> File {
        File {
            id: Uuid::nil(),
            workspace_id: Uuid::nil(),
            folder_id: None,
            name: name.into(),
            mime: mime.into(),
            size: 1,
            sha256: "0".repeat(64),
            current_version: 1,
            versions: 1,
            tags: vec![],
            provenance: json!({ "source": source }),
            scan_status: crate::ScanStatus::Clean,
            scan_detail: None,
            favorite: false,
            can_edit: true,
            created_by: None,
            created_at: OffsetDateTime::UNIX_EPOCH,
            updated_at: OffsetDateTime::UNIX_EPOCH,
            deleted_at: None,
        }
    }

    fn input() -> RuleInput {
        RuleInput {
            name: "r".into(),
            target_folder_id: Uuid::nil(),
            ..Default::default()
        }
    }

    #[test]
    fn conditions_are_cleaned_and_required() {
        assert!(clean_conditions(&input()).is_err());
        let c = clean_conditions(&RuleInput {
            extensions: vec![".PDF".into(), "pdf".into(), " ".into()],
            mime_prefix: Some(" Image/ ".into()),
            ..input()
        })
        .unwrap();
        assert_eq!(c.extensions, vec!["pdf"]);
        assert_eq!(c.mime_prefix.as_deref(), Some("image/"));
        assert!(
            clean_conditions(&RuleInput {
                extensions: vec!["p df".into()],
                ..input()
            })
            .is_err()
        );
        assert!(
            clean_conditions(&RuleInput {
                source: Some("mail".into()),
                ..input()
            })
            .is_err()
        );
        assert!(
            clean_conditions(&RuleInput {
                mime_prefix: Some("a;b".into()),
                ..input()
            })
            .is_err()
        );
    }

    #[test]
    fn all_given_conditions_must_hold() {
        let c = Conditions {
            name_contains: Some("Invoice".into()),
            extensions: vec!["pdf".into()],
            mime_prefix: Some("application/pdf".into()),
            source: Some("connector".into()),
        };
        assert!(c.matches(&file("2026 invoice.PDF", "application/pdf", "connector")));
        assert!(!c.matches(&file("2026 invoice.PDF", "application/pdf", "upload")));
        assert!(!c.matches(&file("2026 invoice.txt", "application/pdf", "connector")));
        assert!(!c.matches(&file("receipt.pdf", "application/pdf", "connector")));
        let images = Conditions {
            mime_prefix: Some("image/".into()),
            ..Default::default()
        };
        assert!(images.matches(&file("a", "image/png", "upload")));
        assert!(!images.matches(&file("a.png", "application/octet-stream", "upload")));
        assert_eq!(extension(".bashrc"), None);
        assert_eq!(extension("a.tar.GZ").as_deref(), Some("gz"));
    }
}
