//! Imports from other agents (ADR-0055): an archive of OpenClaw, Hermes Agent, Claude Code or a
//! ChatGPT export is unpacked into a private directory, previewed (what goes where, what does
//! not and why, the secrets found, masked, what reading it would cost), then imported in one step
//! with the secrets the person ticked. The unpacked copy is deleted when the import ends, whatever
//! the outcome. Documents become memory documents and conversations read-only conversations; then
//! Bragnan reads what the person chose ([`digest`], ADR-0056) and learns from it the usual way.

pub mod archive;
mod aside;
pub mod better;
pub mod commands;
pub mod conv;
pub mod digest;
pub mod job;
mod kept;
mod others;
pub mod reach;
pub mod reading;
pub mod remote;
pub mod scan;
pub mod stores;
pub mod text;
pub mod undo;

use std::path::{Path, PathBuf};
use std::sync::Arc;

use bragnan_core::config::Mode;
use bragnan_core::error::{Error, ErrorKind};
use bragnan_core::redact::mask_secret_lines;
use bragnan_db::{AuditEntry, Db, Scope, Tx, audit, db_err, sqlx};
use bragnan_files::{Limits, Stores, Upload};
use bragnan_memory::ingest::{self, Added, NewSource};
use bragnan_storage::Staged;
use bragnan_vault::Envelope;
use bragnan_vault::store::{NewSecret, SecretKind as VaultKind};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use time::OffsetDateTime;
use uuid::Uuid;
use zeroize::Zeroizing;

use job::Job;
pub use job::{Step, start};
pub use scan::{Noted, PLATFORMS, Platform, Preview, Scan, SecretKind};

/// A preview is kept this long before it is cancelled and its files deleted.
pub const PREVIEW_HOURS: i64 = 24;

/// What an import needs from the instance.
#[derive(Clone)]
pub struct Imports {
    pub db: Db,
    pub stores: Arc<Stores>,
    pub env: Envelope,
    pub mode: Mode,
    pub limits: Limits,
}

impl Imports {
    pub(crate) fn backups(&self) -> bragnan_backups::Backups {
        bragnan_backups::Backups {
            db: self.db.clone(),
            stores: self.stores.clone(),
            env: self.env.clone(),
        }
    }
}

/// The instance's import page, given to the control plane by the data plane's
/// `createImportLink` (ADR-0055): the archive goes from the browser to the instance only.
pub fn link(public_url: &str) -> String {
    format!("{}/import", public_url.trim_end_matches('/'))
}

/// The import page opened on a way to import: `ssh` opens the SSH tab (ADR-0057), anything else
/// the archive upload.
pub fn link_for(public_url: &str, method: Option<&str>) -> String {
    match method {
        Some("ssh") => format!("{}?method=ssh", link(public_url)),
        _ => link(public_url),
    }
}

/// A secret the person ticked: into the vault, or into a model provider when it is a key of
/// one Bragnan supports.
#[derive(Debug, Clone, Deserialize, utoipa::ToSchema, Serialize)]
#[schema(as = AgentImportChoice)]
pub struct Choice {
    pub id: String,
    #[serde(default)]
    pub as_provider: bool,
}

/// A kind of thing an import can leave aside when it is asked to: it stays in the archive. Secrets are ticked
/// one by one instead ([`Choice`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
#[schema(as = AgentImportPart)]
pub enum Part {
    Memory,
    Skills,
    Files,
    Conversations,
    Automations,
    Tasks,
}

/// What the person chose not to import, and how many there are in the archive.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[schema(as = AgentImportLeftOut)]
pub struct LeftOut {
    pub part: Part,
    pub count: usize,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, utoipa::ToSchema)]
#[schema(as = AgentImportSkillResult)]
pub struct SkillResult {
    pub path: String,
    pub name: Option<String>,
    pub skill_id: Option<Uuid>,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, utoipa::ToSchema)]
#[schema(as = AgentImportSecretResult)]
pub struct SecretResult {
    pub id: String,
    pub name: String,
    /// `vault`, `provider`, `not_chosen` or `failed`.
    pub outcome: String,
    pub item_id: Option<Uuid>,
    pub provider_id: Option<Uuid>,
    /// A model provider could not be made from it (it went to the vault instead).
    pub error: Option<String>,
}

/// Documents of an import that also become memory documents, at most.
pub const MAX_DOCUMENTS: usize = 500;

/// One kind of thing, counted at both ends.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[schema(as = AgentImportCounted)]
pub struct Counted {
    /// `conversations`, `messages`, `files`, `tasks` or `automations`.
    pub what: String,
    /// In the archive.
    pub expected: usize,
    /// In Bragnan.
    pub there: usize,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[schema(as = AgentImportCheck)]
pub struct Check {
    /// Nothing is missing.
    pub whole: bool,
    pub lines: Vec<Counted>,
}

/// What an import did. Names, paths and counts only.
#[derive(Debug, Clone, Default, Serialize, Deserialize, utoipa::ToSchema)]
#[schema(as = AgentImportReport)]
pub struct Report {
    /// Instructions files that became memory documents.
    pub instructions: usize,
    /// Memory files that became memory documents.
    pub memory_documents: usize,
    /// Other documents copied to Files that also became memory documents.
    pub documents: usize,
    /// Documents memory already had (the same content).
    pub documents_known: usize,
    pub skills: Vec<SkillResult>,
    /// Conversations with the person, those that went another way included.
    pub conversations: usize,
    pub conversation_duplicates: usize,
    /// Work of helpers and automations, kept with the conversations.
    #[serde(default)]
    #[schema(required = true)]
    pub background: usize,
    pub messages: usize,
    /// What was seen in them and is not among their messages, and why.
    #[serde(default)]
    #[schema(required = true)]
    pub aside: conv::Aside,
    /// What it ran by itself, paused here.
    #[serde(default)]
    #[schema(required = true)]
    pub automations: usize,
    /// Those whose rhythm is not kept here: they are started by hand.
    #[serde(default)]
    #[schema(required = true)]
    pub automations_by_hand: usize,
    /// Those an earlier import made.
    #[serde(default)]
    #[schema(required = true)]
    pub automations_known: usize,
    /// What it ran without a model: their files are in Files, and Bragnan writes them again (ADR-0233).
    #[serde(default)]
    #[schema(required = true)]
    pub programs: Vec<stores::Program>,
    #[serde(default)]
    #[schema(required = true)]
    pub projects: usize,
    #[serde(default)]
    #[schema(required = true)]
    pub tasks: usize,
    #[serde(default)]
    #[schema(required = true)]
    pub tasks_known: usize,
    pub secrets: Vec<SecretResult>,
    pub files_copied: usize,
    /// Of them, those an earlier import had brought, the same to the letter: they stay where they are.
    #[serde(default)]
    #[schema(required = true)]
    pub files_known: usize,
    pub files_bytes: u64,
    /// Its own folder in Files, named after the assistant and the moment: in `Imports`, or in the folder the person chose.
    pub folder_id: Option<Uuid>,
    pub logins: Vec<Noted>,
    pub not_imported: Vec<Noted>,
    /// What was left aside because the person asked for it: it can still be imported from the archive.
    #[serde(default)]
    #[schema(required = true)]
    pub left_out: Vec<LeftOut>,
    /// What is there once all is done, against what the archive holds.
    #[serde(default)]
    pub check: Option<Check>,
    /// Why the import stopped, when it failed.
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
#[schema(as = AgentImport)]
pub struct AgentImport {
    pub id: Uuid,
    pub platform: Platform,
    pub file_name: Option<String>,
    /// `previewed`, `running`, `done`, `failed`, `cancelled`, `undoing` or `undone`.
    pub status: String,
    pub preview: Preview,
    pub report: Option<Report>,
    /// Where it is, once started.
    pub steps: Vec<Step>,
    /// What was asked of it, once started: to ask the same again when it stopped.
    pub asked: Option<job::Asked>,
    /// The archive as it came, kept encrypted: its size.
    pub archive_bytes: Option<i64>,
    /// The reading of what was imported (ADR-0056).
    pub digest: digest::Progress,
    /// The price of the model that would read it, when known (for the estimate).
    pub price: Option<digest::Price>,
    #[serde(with = "time::serde::rfc3339")]
    pub created_at: OffsetDateTime,
    #[serde(with = "time::serde::rfc3339::option")]
    pub finished_at: Option<OffsetDateTime>,
    /// The backup made by itself just before it.
    pub backup_id: Option<Uuid>,
    /// The one made just before it was undone.
    pub undo_backup_id: Option<Uuid>,
    /// Why it could not be undone: nothing was taken away.
    pub undo_error: Option<String>,
    /// What Bragnan says of it, above the list: what comes well, what does not, and what it does about it (ADR-0233).
    pub summary: Option<String>,
    /// What it would do itself instead of what the old assistant used, and what became of it (ADR-0239).
    pub proposals: Vec<better::Proposal>,
    /// The latest request of the conversation where Bragnan takes care of it.
    pub run_id: Option<Uuid>,
    /// Whether that request goes on.
    pub busy: bool,
}

type Row = (
    Uuid,
    String,
    Option<String>,
    String,
    Value,
    Option<Value>,
    OffsetDateTime,
    Option<OffsetDateTime>,
    Value,
    Option<i64>,
    Option<Value>,
    Option<Uuid>,
    Option<Uuid>,
    Option<String>,
    Option<String>,
    Value,
);

const COLUMNS: &str = "id, platform, file_name, status, preview, report, created_at, finished_at, steps,
    (SELECT a.plain_size FROM kept_files a WHERE a.id = agent_imports.id), asked, backup_id, undo_backup_id, undo_error, summary, proposals";

fn from_row(r: Row) -> Result<AgentImport, Error> {
    Ok(AgentImport {
        id: r.0,
        platform: Platform::parse(&r.1).ok_or_else(|| Error::new(ErrorKind::Internal, "unknown platform"))?,
        file_name: r.2,
        status: r.3,
        preview: serde_json::from_value(r.4).map_err(Error::internal)?,
        report: r
            .5
            .map(serde_json::from_value)
            .transpose()
            .map_err(Error::internal)?,
        digest: digest::Progress::default(),
        steps: serde_json::from_value(r.8).map_err(Error::internal)?,
        archive_bytes: r.9,
        asked: r
            .10
            .map(serde_json::from_value)
            .transpose()
            .map_err(Error::internal)?,
        price: None,
        created_at: r.6,
        finished_at: r.7,
        backup_id: r.11,
        undo_backup_id: r.12,
        undo_error: r.13,
        summary: r.14,
        proposals: serde_json::from_value(r.15).map_err(Error::internal)?,
        run_id: None,
        busy: false,
    })
}

async fn with_progress(tx: &mut Tx, row: Row) -> Result<AgentImport, Error> {
    let mut out = from_row(row)?;
    out.digest = digest::progress(tx, out.id).await?;
    reach::now(tx, &mut out.proposals).await?;
    let last: Option<(Uuid, bool)> = sqlx::query_as(
        "SELECT r.id, r.status IN ('queued', 'running', 'waiting_user') FROM runs r
         JOIN agent_imports i ON i.conversation_id = r.conversation_id
         WHERE i.id = $1 AND r.parent_run_id IS NULL ORDER BY r.created_at DESC, r.id DESC LIMIT 1",
    )
    .bind(out.id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(db_err)?;
    if let Some((run, busy)) = last {
        (out.run_id, out.busy) = (Some(run), busy);
    }
    Ok(out)
}

/// The latest import of a conversation, when it takes care of one (ADR-0233).
pub async fn of_conversation(tx: &mut Tx, conversation: Uuid) -> Result<Option<AgentImport>, Error> {
    let row: Option<Row> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {COLUMNS} FROM agent_imports WHERE conversation_id = $1 AND status <> 'cancelled'
         ORDER BY created_at DESC LIMIT 1"
    )))
    .bind(conversation)
    .fetch_optional(&mut **tx)
    .await
    .map_err(db_err)?;
    match row {
        Some(r) => Ok(Some(with_progress(tx, r).await?)),
        None => Ok(None),
    }
}

/// Gives an import to a conversation: before it starts, or once it is done.
pub async fn give(tx: &mut Tx, id: Uuid, conversation: Uuid) -> Result<(), Error> {
    let given = sqlx::query(
        "UPDATE agent_imports SET conversation_id = $2 WHERE id = $1 AND status IN ('previewed', 'done')",
    )
    .bind(id)
    .bind(conversation)
    .execute(&mut **tx)
    .await
    .map_err(db_err)?
    .rows_affected();
    if given == 0 {
        return Err(Error::conflict(
            "import",
            "import_not_waiting",
            "This import is no longer waiting.",
        ));
    }
    Ok(())
}

/// What Bragnan says of an import, at most, in characters.
pub const MAX_SUMMARY: usize = 2_000;

/// Writes the few words shown above the list of what was found.
pub async fn say(tx: &mut Tx, id: Uuid, words: &str) -> Result<(), Error> {
    let words: String = words.trim().chars().take(MAX_SUMMARY).collect();
    sqlx::query("UPDATE agent_imports SET summary = nullif($2, '') WHERE id = $1")
        .bind(id)
        .bind(words)
        .execute(&mut **tx)
        .await
        .map(|_| ())
        .map_err(db_err)
}

/// The private directory an import is unpacked into.
pub fn dir_of(stores: &Stores, id: Uuid) -> PathBuf {
    stores.staging_dir().join("imports").join(id.to_string())
}

async fn remove_dir(dir: &Path) {
    let _ = tokio::fs::remove_dir_all(dir).await;
}

/// Deletes unpacked imports older than a preview may live (every person's: they are files) and
/// marks the caller's stale imports: previews cancelled, runs cut short failed.
async fn sweep(x: &Imports, tx: &mut Tx) -> Result<(), Error> {
    let root = x.stores.staging_dir().join("imports");
    if let Ok(mut entries) = tokio::fs::read_dir(&root).await {
        let limit = std::time::Duration::from_secs(u64::try_from(PREVIEW_HOURS).unwrap_or(24) * 3600 + 3600);
        while let Ok(Some(e)) = entries.next_entry().await {
            let old = e
                .metadata()
                .await
                .ok()
                .and_then(|m| m.modified().ok())
                .and_then(|t| t.elapsed().ok())
                .is_some_and(|age| age > limit);
            if old {
                remove_dir(&e.path()).await;
            }
        }
    }
    sqlx::query(sqlx::AssertSqlSafe(format!(
        "UPDATE agent_imports SET status = 'cancelled', finished_at = now()
         WHERE status = 'previewed' AND created_at < now() - interval '{PREVIEW_HOURS} hours'"
    )))
    .execute(&mut **tx)
    .await
    .map_err(db_err)?;
    // What was never imported is not kept.
    sqlx::query(
        "DELETE FROM kept_files a USING agent_imports i WHERE i.id = a.id AND i.status = 'cancelled'",
    )
    .execute(&mut **tx)
    .await
    .map_err(db_err)?;
    sqlx::query(
        "UPDATE agent_imports SET status = 'failed', finished_at = now(),
                report = '{\"error\": \"interrupted\"}'::jsonb
         WHERE status = 'running' AND coalesce(started_at, created_at) < now() - interval '1 day'",
    )
    .execute(&mut **tx)
    .await
    .map_err(db_err)?;
    sqlx::query(
        "UPDATE agent_imports SET undo_error = 'interrupted', undone_at = NULL,
                status = CASE WHEN report->>'error' IS NULL THEN 'done' ELSE 'failed' END
         WHERE status = 'undoing' AND undone_at < now() - interval '1 day'",
    )
    .execute(&mut **tx)
    .await
    .map_err(db_err)?;
    Ok(())
}

/// Lists every file under `dir`, relative to it, sorted.
fn list_files(dir: &Path) -> Vec<String> {
    let mut out = Vec::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&d) else {
            continue;
        };
        for e in entries.flatten() {
            let Ok(t) = e.file_type() else { continue };
            if t.is_dir() {
                stack.push(e.path());
            } else if t.is_file()
                && let Ok(rel) = e.path().strip_prefix(dir)
            {
                out.push(rel.to_string_lossy().replace('\\', "/"));
            }
        }
    }
    // What says that it was unpacked whole is not of the archive.
    out.retain(|f| f != job::WHOLE);
    out.sort();
    out
}

/// `any`: an assistant that is not known is read too, for its files and its documents.
async fn scan_dir(dir: PathBuf, any: bool) -> Result<Option<Scan>, Error> {
    tokio::task::spawn_blocking(move || {
        let files = list_files(&dir);
        let mut found = scan::scan(&dir, &files, any)?;
        let left = std::fs::read(dir.join(job::WHOLE)).unwrap_or_default();
        found
            .not_imported
            .extend(serde_json::from_slice::<Vec<Noted>>(&left).unwrap_or_default());
        Some(found)
    })
    .await
    .map_err(Error::internal)
}

/// An archive holds years of files and conversations: it may weigh this much even where one file may not.
pub const MAX_ARCHIVE: u64 = 8 * 1024 * 1024 * 1024;

/// The largest archive taken now: never more than this server has room for.
pub fn largest(max_upload: u64, staging: &Path) -> u64 {
    let most = max_upload.max(MAX_ARCHIVE);
    archive::room(staging).map_or(most, |room| most.min(room))
}

/// Unpacks a staged archive (deleting it), reads it and records the preview.
pub async fn create(
    x: &Imports,
    scope: Scope,
    staged: &Staged,
    file_name: Option<String>,
) -> Result<AgentImport, Error> {
    preview_of(x, scope, staged, file_name, false).await
}

/// The same for a folder known to be an assistant's, even one that Bragnan has never heard of (ADR-0181).
pub async fn create_any(
    x: &Imports,
    scope: Scope,
    staged: &Staged,
    file_name: Option<String>,
) -> Result<AgentImport, Error> {
    preview_of(x, scope, staged, file_name, true).await
}

async fn preview_of(
    x: &Imports,
    scope: Scope,
    staged: &Staged,
    file_name: Option<String>,
    any: bool,
) -> Result<AgentImport, Error> {
    {
        let mut tx = x.db.scoped(scope).await?;
        sweep(x, &mut tx).await?;
        tx.commit().await.map_err(db_err)?;
    }
    let id = Uuid::now_v7();
    let dir = dir_of(&x.stores, id);
    let (archive, target) = (staged.path.clone(), dir.clone());
    let unpacked = tokio::task::spawn_blocking(move || archive::unpack(&archive, &target))
        .await
        .map_err(Error::internal);
    if !matches!(unpacked, Ok(Ok(_))) {
        staged.discard().await;
    }
    job::mark_whole(&dir, &unpacked??.left).await?;
    let Some(found) = scan_dir(dir.clone(), any).await? else {
        staged.discard().await;
        remove_dir(&dir).await;
        return Err(archive::file_error(
            ErrorKind::Validation,
            "not_from_an_agent",
            "This is not from an assistant that Bragnan can read.",
        ));
    };
    let preview = found.preview();
    let file_name = file_name.map(|n| n.chars().take(255).collect::<String>());
    let saved = async {
        let mut tx = x.db.scoped(scope).await?;
        let row: Row = sqlx::query_as(sqlx::AssertSqlSafe(format!(
            "INSERT INTO agent_imports (id, tenant_id, user_id, platform, file_name, preview)
             VALUES ($1, $2, $3, $4, $5, $6) RETURNING {COLUMNS}"
        )))
        .bind(id)
        .bind(scope.tenant_id)
        .bind(scope.user_id)
        .bind(found.platform.as_str())
        .bind(&file_name)
        .bind(serde_json::to_value(&preview).map_err(Error::internal)?)
        .fetch_one(&mut *tx)
        .await
        .map_err(db_err)?;
        let out = with_progress(&mut tx, row).await?;
        tx.commit().await.map_err(db_err)?;
        job::keep(x, scope, id, staged).await?;
        Ok::<_, Error>(AgentImport {
            archive_bytes: Some(i64::try_from(staged.size).unwrap_or(i64::MAX)),
            ..out
        })
    }
    .await;
    staged.discard().await;
    if saved.is_err() {
        remove_dir(&dir).await;
        let mut tx = x.db.scoped(scope).await?;
        sqlx::query("UPDATE agent_imports SET status = 'cancelled', finished_at = now() WHERE id = $1")
            .bind(id)
            .execute(&mut *tx)
            .await
            .map_err(db_err)?;
        tx.commit().await.map_err(db_err)?;
    }
    tracing::info!(import = %id, platform = found.platform.as_str(), files = preview.files_total,
        secrets = preview.secrets.len(), "agent import previewed");
    saved
}

pub async fn list(x: &Imports, tx: &mut Tx) -> Result<Vec<AgentImport>, Error> {
    sweep(x, tx).await?;
    let rows: Vec<Row> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {COLUMNS} FROM agent_imports ORDER BY created_at DESC LIMIT 50"
    )))
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)?;
    let mut out = Vec::with_capacity(rows.len());
    for r in rows {
        out.push(with_progress(tx, r).await?);
    }
    Ok(out)
}

pub async fn get(tx: &mut Tx, id: Uuid) -> Result<AgentImport, Error> {
    let row: Row = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {COLUMNS} FROM agent_imports WHERE id = $1"
    )))
    .bind(id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(db_err)?
    .ok_or_else(Error::not_found)?;
    with_progress(tx, row).await
}

/// Cancels a preview and deletes its files.
pub async fn cancel(x: &Imports, scope: Scope, id: Uuid) -> Result<AgentImport, Error> {
    let mut tx = x.db.scoped(scope).await?;
    let current = get(&mut tx, id).await?;
    if current.status != "previewed" {
        return Err(Error::conflict(
            "import",
            "import_not_waiting",
            "This import is no longer waiting.",
        ));
    }
    sqlx::query("UPDATE agent_imports SET status = 'cancelled', finished_at = now() WHERE id = $1")
        .bind(id)
        .execute(&mut *tx)
        .await
        .map_err(db_err)?;
    job::forget_archive(&mut tx, id).await?;
    let out = get(&mut tx, id).await?;
    tx.commit().await.map_err(db_err)?;
    remove_dir(&dir_of(&x.stores, id)).await;
    Ok(out)
}

/// Everything an import does, in the order of its steps. What cannot be imported is noted; an error is the
/// server's own.
async fn perform(
    j: &Job<'_>,
    found: Scan,
    choices: &[Choice],
    left_out: Vec<LeftOut>,
    folder: Option<Uuid>,
) -> Result<(Report, Vec<digest::Piece>), Error> {
    let mut report = Report {
        programs: if left_out.iter().any(|l| l.part == Part::Automations) {
            Vec::new()
        } else {
            found.kept.programs.clone()
        },
        logins: found.logins.clone(),
        not_imported: found.not_imported.clone(),
        left_out,
        ..Report::default()
    };
    let mut copy = found.copy.clone();
    let mut pieces = Vec::new();

    j.begin("memory").await?;
    import_memory(j, &found, &mut report, &mut pieces).await?;
    j.end("memory").await?;
    j.begin("skills").await?;
    import_skills(j, &found, &mut report, &mut copy).await?;
    j.end("skills").await?;
    j.begin("secrets").await?;
    import_secrets(j, &found, choices, &mut report).await?;
    j.end("secrets").await?;
    // Before the conversations: a picture of a message is one of these files.
    j.begin("files").await?;
    let mut copied = copy_files(j, &found, &copy, folder, &mut report, &mut pieces).await?;
    show_files(j, &copied).await?;
    let files = Counted {
        what: "files".into(),
        expected: copy.len(),
        there: report.files_copied,
    };
    j.end("files").await?;
    j.begin("conversations").await?;
    import_conversations(j, &found, &mut copied, &mut report, &mut pieces).await?;
    j.end("conversations").await?;
    j.begin("projects").await?;
    kept::import(j, &found.kept, &copied, &mut report).await?;
    j.end("projects").await?;
    j.begin("check").await?;
    report.check = Some(check(j, &found, &report, files).await?);
    j.end("check").await?;
    Ok((report, pieces))
}

/// Takes what the person did not want out of what was found, and says how many there were.
fn leave_out(found: &mut Scan, skip: &[Part]) -> Vec<LeftOut> {
    let all = [
        Part::Memory,
        Part::Conversations,
        Part::Automations,
        Part::Tasks,
        Part::Skills,
        Part::Files,
    ];
    all.into_iter()
        .filter(|part| skip.contains(part))
        .map(|part| LeftOut {
            part,
            count: match part {
                Part::Memory => std::mem::take(&mut found.docs).len(),
                Part::Conversations => std::mem::take(&mut found.conversations)
                    .iter()
                    .map(|c| c.plan.conversations + c.plan.branches)
                    .sum(),
                Part::Automations => {
                    std::mem::take(&mut found.kept.automations).len()
                        + std::mem::take(&mut found.kept.programs).len()
                }
                Part::Tasks => std::mem::take(&mut found.kept.projects)
                    .iter()
                    .map(|p| p.tasks.len())
                    .sum(),
                Part::Skills => std::mem::take(&mut found.skills).len(),
                Part::Files => std::mem::take(&mut found.copy).len(),
            },
        })
        .filter(|l| l.count > 0)
        .collect()
}

/// Conversations imported before their files show them now that they are here.
async fn show_files(j: &Job<'_>, copied: &Copied) -> Result<(), Error> {
    if copied.by_path.is_empty() {
        return Ok(());
    }
    let mut tx = j.x.db.scoped(j.scope).await?;
    let waiting: Vec<(Uuid, Value)> = sqlx::query_as(
        "SELECT m.id, m.imported FROM messages m
         JOIN agent_import_items i ON i.object_id = m.conversation_id AND i.kind = 'conversation'
         WHERE i.import_id = $1 AND EXISTS (
             SELECT 1 FROM jsonb_array_elements(m.imported->'attachments') a
             WHERE a ? 'path' AND NOT a ? 'file_id')",
    )
    .bind(j.id)
    .fetch_all(&mut *tx)
    .await
    .map_err(db_err)?;
    for (id, extra) in waiting {
        let mut extra: conv::Extra = serde_json::from_value(extra).map_err(Error::internal)?;
        for a in extra.attachments.iter_mut().filter(|a| a.file_id.is_none()) {
            a.file_id = a.path.as_deref().and_then(|p| copied.find(p));
        }
        sqlx::query("UPDATE messages SET imported = $2 WHERE id = $1")
            .bind(id)
            .bind(serde_json::to_value(&extra).map_err(Error::internal)?)
            .execute(&mut *tx)
            .await
            .map_err(db_err)?;
    }
    tx.commit().await.map_err(db_err)
}

/// Counts what is there against what the archive holds.
async fn check(j: &Job<'_>, found: &Scan, report: &Report, files: Counted) -> Result<Check, Error> {
    let mut tx = j.x.db.scoped(j.scope).await?;
    let there: Vec<(String, i64)> =
        sqlx::query_as("SELECT kind, count(*) FROM agent_import_items WHERE import_id = $1 GROUP BY kind")
            .bind(j.id)
            .fetch_all(&mut *tx)
            .await
            .map_err(db_err)?;
    let messages: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM messages m JOIN agent_import_items i ON i.object_id = m.conversation_id
         WHERE i.import_id = $1 AND i.kind = 'conversation'",
    )
    .bind(j.id)
    .fetch_one(&mut *tx)
    .await
    .map_err(db_err)?;
    let of = |kind: &str| {
        there
            .iter()
            .find(|(k, _)| k == kind)
            .and_then(|(_, n)| usize::try_from(*n).ok())
            .unwrap_or(0)
    };
    let line = |what: &str, expected: usize, there: usize| Counted {
        what: what.into(),
        expected,
        there,
    };
    let plan =
        |f: fn(&scan::ConvPlan) -> usize| found.conversations.iter().map(|c| f(&c.plan)).sum::<usize>();
    let known = report.conversation_duplicates;
    let mut lines = vec![
        line(
            "conversations",
            plan(scan::ConvPlan::all).saturating_sub(known),
            of("conversation"),
        ),
        files,
        line(
            "tasks",
            found.kept.projects.iter().map(|p| p.tasks.len()).sum(),
            report.tasks + report.tasks_known,
        ),
        line(
            "automations",
            found.kept.automations.len(),
            report.automations + report.automations_known,
        ),
    ];
    // Those of conversations known from an earlier import are not counted again.
    if known == 0 {
        lines.insert(
            1,
            line(
                "messages",
                plan(|p| p.messages),
                usize::try_from(messages).unwrap_or(0),
            ),
        );
    }
    lines.retain(|l| l.expected > 0);
    Ok(Check {
        whole: lines.iter().all(|l| l.there >= l.expected),
        lines,
    })
}

/// Adds a memory document of the import and queues its indexing; `None` when memory already
/// had the same content.
async fn add_document(j: &Job<'_>, path: &str, mime: &str, bytes: Vec<u8>) -> Result<Option<Uuid>, Error> {
    if let Some(id) = j.earlier("document", path) {
        return Ok(Some(id));
    }
    let (scope, platform) = (j.scope, j.platform);
    let title: String = path
        .rsplit('/')
        .next()
        .unwrap_or(path)
        .chars()
        .take(300)
        .collect();
    let mut tx = j.x.db.scoped(scope).await?;
    let added = ingest::add(
        &mut tx,
        scope,
        NewSource {
            workspace_id: None,
            context_id: None,
            kind: "import".into(),
            title: Some(title),
            origin: Some(
                format!("import:{}/{path}", platform.as_str())
                    .chars()
                    .take(500)
                    .collect(),
            ),
            mime: mime.into(),
            bytes,
            shared: false,
            knowledge: false,
        },
    )
    .await?;
    let id = match added {
        Added::Queued { source } => {
            crate::memory::request_ingest(&mut tx, scope, source.id).await?;
            kept::made(&mut tx, scope, j.id, "document", source.id, Some(path)).await?;
            Some(source.id)
        }
        Added::Unchanged { .. } => None,
    };
    tx.commit().await.map_err(db_err)?;
    Ok(id)
}

/// Instructions and memory files become memory documents (secret lines masked), read later.
async fn import_memory(
    j: &Job<'_>,
    found: &Scan,
    report: &mut Report,
    pieces: &mut Vec<digest::Piece>,
) -> Result<(), Error> {
    for d in &found.docs {
        let text = mask_secret_lines(&d.text).into_owned();
        let chars = text.chars().count();
        j.one_more("memory").await?;
        match add_document(j, &d.path, "text/markdown", text.into_bytes()).await {
            Ok(Some(source_id)) => {
                if d.instructions {
                    report.instructions += 1;
                } else {
                    report.memory_documents += 1;
                }
                pieces.push(digest::Piece {
                    kind: if d.instructions { "instructions" } else { "memory" },
                    title: d.path.clone(),
                    source_id: Some(source_id),
                    conversation_id: None,
                    chars,
                    at: d.date.map(|day| day.midnight().assume_utc()),
                });
            }
            Ok(None) => report.documents_known += 1,
            Err(_) => report.not_imported.push(Noted {
                path: d.path.clone(),
                reason: "failed".into(),
            }),
        }
    }
    Ok(())
}

/// The names a skill may be saved under: its own, then with where it comes from.
fn names_for(name: &str, platform: Platform) -> Vec<String> {
    let from = platform.as_str().replace('_', "-");
    let with = |end: String| {
        // Letters, digits and hyphens only: a character is a byte.
        let kept: String = name
            .chars()
            .take(crate::skills::MAX_NAME.saturating_sub(end.len() + 1))
            .collect();
        format!("{}-{end}", kept.trim_end_matches('-'))
    };
    std::iter::once(name.to_owned())
        .chain(std::iter::once(with(from.clone())))
        .chain((2..=5).map(|n| with(format!("{from}-{n}"))))
        .collect()
}

async fn import_skills(
    j: &Job<'_>,
    found: &Scan,
    report: &mut Report,
    copy: &mut Vec<(String, u64)>,
) -> Result<(), Error> {
    let (x, scope, dir) = (j.x, j.scope, j.dir);
    for k in &found.skills {
        j.one_more("skills").await?;
        let earlier = j.earlier("skill", &k.path);
        let mut result = SkillResult {
            path: k.path.clone(),
            ..SkillResult::default()
        };
        let outcome = match &k.folder {
            Ok(folder) if earlier.is_some() => {
                result.name = Some(folder.parsed.draft.name.clone());
                earlier.ok_or_else(String::new)
            }
            Ok(folder) => {
                result.name = Some(folder.parsed.draft.name.clone());
                let origin = format!("import:{}/{}", found.platform.as_str(), k.path);
                let mut made = Err(String::new());
                // The person may already have a skill of this name, one that came with Bragnan for instance.
                for name in names_for(&folder.parsed.draft.name, found.platform) {
                    let mut folder = folder.clone();
                    folder.parsed.draft.name.clone_from(&name);
                    let tried = async {
                        let mut tx = x.db.scoped(scope).await?;
                        let skill = crate::skill_files::import(&mut tx, scope, folder, Some(&origin)).await?;
                        kept::made(&mut tx, scope, j.id, "skill", skill.id, Some(&k.path)).await?;
                        tx.commit().await.map_err(db_err)?;
                        Ok::<_, Error>(skill.id)
                    }
                    .await;
                    let taken = matches!(&tried, Err(e) if e.fields.iter().any(|f| f.field == "name" && f.code == "taken"));
                    if tried.is_ok() {
                        result.name = Some(name);
                    }
                    made = tried.map_err(|e| match e.fields.first() {
                        Some(f) => format!("{} ({}: {})", e.message, f.field, f.code),
                        None => e.message,
                    });
                    if !taken {
                        break;
                    }
                }
                made
            }
            Err(e) => Err(e.clone()),
        };
        match outcome {
            Ok(id) => result.skill_id = Some(id),
            Err(e) => {
                result.error = Some(e.chars().take(300).collect());
                // Nothing lost: the skill's own files go to Files with the rest.
                if let Ok(folder) = &k.folder {
                    for rel in std::iter::once("SKILL.md".to_owned())
                        .chain(folder.files.iter().map(|f| f.path.clone()))
                    {
                        let path = format!("{}/{rel}", k.path);
                        let size = std::fs::metadata(dir.join(&path)).map(|m| m.len()).unwrap_or(0);
                        copy.push((path, size));
                    }
                }
            }
        }
        report.skills.push(result);
    }
    Ok(())
}

/// Where the files of an import went, to give each message its own.
#[derive(Default)]
struct Copied {
    /// The folder the person chose, to make its own in.
    chosen: Option<Uuid>,
    /// Its own folder, made with the first file: an archive that was imported before may bring nothing new.
    own: Option<Uuid>,
    /// The path of that folder in Files.
    folder: String,
    by_path: std::collections::HashMap<String, Uuid>,
    /// Those an earlier import brought, by their path in Files.
    elsewhere: std::collections::HashMap<Uuid, String>,
}

impl Copied {
    /// What an import taken up again had made.
    async fn of(j: &Job<'_>, chosen: Option<Uuid>, report: &mut Report) -> Result<Self, Error> {
        let mut out = Self {
            chosen,
            ..Self::default()
        };
        if let Some(id) = j.earlier("folder", OWN_FOLDER) {
            let mut tx = j.x.db.scoped(j.scope).await?;
            if let Some(path) = path_of_folder(&mut tx, id).await? {
                (out.own, out.folder, report.folder_id) = (Some(id), path, Some(id));
            }
        }
        Ok(out)
    }

    /// Its own folder, made when it is not there yet.
    async fn own(&mut self, j: &Job<'_>, tx: &mut Tx, report: &mut Report) -> Result<Uuid, Error> {
        if let Some(id) = self.own {
            return Ok(id);
        }
        let id = own_folder(j, tx, self.chosen).await?;
        self.folder = path_of_folder(tx, id).await?.unwrap_or_default();
        report.folder_id = Some(id);
        Ok(*self.own.insert(id))
    }

    fn add(&mut self, path: &str, id: Uuid) {
        self.by_path.insert(path.to_owned(), id);
    }

    /// Where a file of the other agent is in Files, or was there when it was not copied.
    fn place(&self, path: &str) -> String {
        let id = self.find(path);
        if let Some(there) = id.and_then(|id| self.elsewhere.get(&id)) {
            return there.clone();
        }
        self.by_path
            .iter()
            .find(|(_, i)| Some(**i) == id)
            .map_or_else(|| path.to_owned(), |(p, _)| format!("{}/{p}", self.folder))
    }

    /// The file a message shows: where the other agent had it, seen from any folder above it, or
    /// named by its id (`file_123-photo.png` for `file_123`).
    fn find(&self, path: &str) -> Option<Uuid> {
        let path = path.replace('\\', "/");
        let mut rest = path.trim_start_matches('/');
        loop {
            if let Some(id) = self.by_path.get(rest) {
                return Some(*id);
            }
            // In an archive of the folder itself, or of the one above.
            let end = format!("/{rest}");
            if rest.contains('/')
                && let Some((_, id)) = self.by_path.iter().find(|(p, _)| p.ends_with(&end))
            {
                return Some(*id);
            }
            match rest.split_once('/') {
                Some((_, r)) => rest = r,
                None => break,
            }
        }
        let name = |p: &str| p.rsplit('/').next().unwrap_or(p).to_owned();
        let mut same = self.by_path.iter().filter(|(p, _)| {
            let n = name(p);
            n == rest || (rest.starts_with("file") && n.starts_with(rest))
        });
        // Two files of that name: which one is not known.
        match (same.next(), same.next()) {
            (Some((_, id)), None) => Some(*id),
            _ => None,
        }
    }
}

/// Reads the conversations of a file one at a time, on a thread of its own.
fn conversations_of(
    format: conv::Format,
    path: PathBuf,
) -> (
    tokio::sync::mpsc::Receiver<conv::Conversation>,
    tokio::task::JoinHandle<Result<(), String>>,
) {
    let (send, receive) = tokio::sync::mpsc::channel(8);
    let read = tokio::task::spawn_blocking(move || {
        conv::read(format, &path, &mut |c| send.blocking_send(c).is_ok())
    });
    (receive, read)
}

async fn import_conversations(
    j: &Job<'_>,
    found: &Scan,
    copied: &mut Copied,
    report: &mut Report,
    pieces: &mut Vec<digest::Piece>,
) -> Result<(), Error> {
    if found.conversations.is_empty() {
        return Ok(());
    }
    let (x, scope, dir) = (j.x, j.scope, j.dir);
    let agent: Option<(Uuid, Uuid)> = {
        let mut tx = x.db.scoped(scope).await?;
        sqlx::query_as("SELECT id, workspace_id FROM agents WHERE owner_user_id = $1")
            .bind(scope.user_id)
            .fetch_optional(&mut *tx)
            .await
            .map_err(db_err)?
    };
    let Some(agent) = agent else {
        for c in &found.conversations {
            report.not_imported.push(Noted {
                path: c.path.clone(),
                reason: "agent_not_set_up".into(),
            });
        }
        return Ok(());
    };
    for file in &found.conversations {
        let (mut list, read) = conversations_of(file.format, dir.join(&file.path));
        while let Some(mut c) = list.recv().await {
            j.one_more("conversations").await?;
            let id = match j.earlier("conversation", &c.key) {
                Some(id) => Some(id),
                None => {
                    attach(j, copied, &mut c, report).await?;
                    let mut tx = x.db.scoped(scope).await?;
                    let id = add_conversation(&mut tx, scope, agent, found.platform, &c).await?;
                    if let Some(id) = id {
                        kept::made(&mut tx, scope, j.id, "conversation", id, Some(&c.key)).await?;
                    }
                    tx.commit().await.map_err(db_err)?;
                    id
                }
            };
            let Some(id) = id else {
                report.conversation_duplicates += 1;
                continue;
            };
            report.messages += c.messages.len();
            report.aside += c.aside;
            if !c.kind.is_of_a_person() {
                report.background += 1;
                continue;
            }
            report.conversations += 1;
            pieces.push(digest::Piece {
                kind: "conversation",
                title: c.title.clone().unwrap_or_else(|| "Conversation".into()),
                source_id: None,
                conversation_id: Some(id),
                chars: c.messages.iter().map(|m| m.text.chars().count() + 40).sum(),
                at: c.messages.iter().filter_map(|m| m.at).max().or(c.started),
            });
        }
        if read.await.map_err(Error::internal)?.is_err() {
            report.not_imported.push(Noted {
                path: file.path.clone(),
                reason: "unreadable".into(),
            });
        }
    }
    Ok(())
}

/// Gives the files of each message their copy in Files; one the conversation holds itself is
/// written there now.
async fn attach(
    j: &Job<'_>,
    copied: &mut Copied,
    c: &mut conv::Conversation,
    report: &mut Report,
) -> Result<(), Error> {
    let (x, scope, dir, platform) = (j.x, j.scope, j.dir, j.platform);
    let mut folder = None;
    for a in c.messages.iter_mut().flat_map(|m| &mut m.extra.attachments) {
        let Some(data) = a.data.take() else {
            a.file_id = a.path.as_deref().and_then(|p| copied.find(p));
            continue;
        };
        let into = match folder {
            Some(f) => f,
            None => {
                let mut tx = x.db.scoped(scope).await?;
                let own = copied.own(j, &mut tx, report).await?;
                let parts = ["Pictures".to_owned()];
                let f = folder_for(&mut tx, Some(own), &parts, &mut std::collections::HashMap::new()).await?;
                tx.commit().await.map_err(db_err)?;
                *folder.insert(f)
            }
        };
        let path = dir.join(format!("picture-{}", Uuid::now_v7()));
        tokio::fs::write(&path, data).await.map_err(Error::internal)?;
        let staged = staged_of(path).await?;
        let up = Upload {
            folder_id: Some(into),
            name: bragnan_files::names::clean(&a.name).unwrap_or_else(|| "image".into()),
            provenance: Some(
                json!({ "source": "import", "platform": platform.as_str(), "conversation": c.key }),
            ),
            ..Upload::default()
        };
        match bragnan_files::store_upload(&x.db, &x.stores, scope, &up, &staged, x.limits).await {
            Ok(f) => {
                a.file_id = Some(f.id);
                j.made("file", f.id, &format!("{}: {}", c.key, a.name)).await?;
                report.files_copied += 1;
                report.files_bytes += f.size.max(0) as u64;
            }
            Err(e) => report.not_imported.push(Noted {
                path: format!("{}: {}", c.title.as_deref().unwrap_or(&c.key), a.name),
                reason: if e.fields.iter().any(|f| f.code == "quota") {
                    "quota"
                } else {
                    "failed"
                }
                .into(),
            }),
        }
    }
    Ok(())
}

/// PostgreSQL keeps no zero byte, in JSON either.
fn without_zeros(v: &mut Value) {
    match v {
        Value::String(s) if s.contains('\0') => *s = s.replace('\0', ""),
        Value::Array(a) => a.iter_mut().for_each(without_zeros),
        Value::Object(o) => o.values_mut().for_each(without_zeros),
        _ => {}
    }
}

/// Writes one conversation, unless it is there already.
async fn add_conversation(
    tx: &mut Tx,
    scope: Scope,
    (agent_id, workspace_id): (Uuid, Uuid),
    platform: Platform,
    c: &conv::Conversation,
) -> Result<Option<Uuid>, Error> {
    let id = Uuid::now_v7();
    let started = c.started.unwrap_or_else(OffsetDateTime::now_utc);
    let last = c.messages.iter().filter_map(|m| m.at).max().unwrap_or(started);
    let inserted: Option<Uuid> = sqlx::query_scalar(
        "INSERT INTO conversations (id, tenant_id, workspace_id, user_id, agent_id, title, created_at,
                                    updated_at, imported_from, import_key, import_kind, import_parent,
                                    import_channel)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, left($13, 100))
         ON CONFLICT (tenant_id, user_id, import_key) WHERE import_key IS NOT NULL DO NOTHING
         RETURNING id",
    )
    .bind(id)
    .bind(scope.tenant_id)
    .bind(workspace_id)
    .bind(scope.user_id)
    .bind(agent_id)
    .bind(&c.title)
    .bind(started)
    .bind(last)
    .bind(platform.as_str())
    .bind(&c.key)
    .bind(c.kind.as_str())
    .bind(&c.parent)
    .bind(&c.channel)
    .fetch_optional(&mut **tx)
    .await
    .map_err(db_err)?;
    if inserted.is_none() {
        return Ok(None);
    }
    let mut at = started;
    for part in c.messages.chunks(500) {
        let (mut ids, mut roles, mut texts, mut times, mut extras) =
            (Vec::new(), Vec::new(), Vec::new(), Vec::new(), Vec::new());
        for m in part {
            // Keep the order even where a source has no or equal times.
            at =
                m.at.filter(|t| *t > at)
                    .unwrap_or(at + time::Duration::milliseconds(1));
            ids.push(Uuid::now_v7());
            roles.push(match m.role {
                conv::Role::User => "user",
                conv::Role::Agent => "agent",
            });
            // PostgreSQL keeps no zero byte in a text.
            texts.push(m.text.replace('\0', ""));
            times.push(at);
            extras.push(if m.extra.is_empty() {
                None
            } else {
                let mut v = serde_json::to_value(&m.extra).map_err(Error::internal)?;
                without_zeros(&mut v);
                Some(v)
            });
        }
        sqlx::query(
            "INSERT INTO messages (id, tenant_id, conversation_id, user_id, role, content, created_at, imported)
             SELECT m.id, $2, $3, $4, m.role::message_role, m.content, m.at, m.extra
             FROM UNNEST($1::uuid[], $5::text[], $6::text[], $7::timestamptz[], $8::jsonb[])
                  AS m(id, role, content, at, extra)",
        )
        .bind(&ids)
        .bind(scope.tenant_id)
        .bind(id)
        .bind(scope.user_id)
        .bind(&roles)
        .bind(&texts)
        .bind(&times)
        .bind(&extras)
        .execute(&mut **tx)
        .await
        .map_err(db_err)?;
    }
    Ok(Some(id))
}

fn vault_fields(kind: SecretKind, value: &str, note: &str) -> Zeroizing<String> {
    let v = match kind {
        SecretKind::ApiKey => json!({ "key": value, "notes": note }),
        SecretKind::Login => json!({ "password": value, "notes": note }),
        SecretKind::Note => json!({ "text": format!("{value}\n\n{note}") }),
    };
    Zeroizing::new(v.to_string())
}

async fn import_secrets(
    j: &Job<'_>,
    found: &Scan,
    choices: &[Choice],
    report: &mut Report,
) -> Result<(), Error> {
    let (x, scope) = (j.x, j.scope);
    let label = found.platform.label();
    for s in &found.secrets {
        let mut result = SecretResult {
            id: s.id.clone(),
            name: s.name.clone(),
            outcome: "not_chosen".into(),
            ..SecretResult::default()
        };
        let Some(choice) = choices.iter().find(|c| c.id == s.id) else {
            report.secrets.push(result);
            continue;
        };
        j.one_more("secrets").await?;
        if let Some(id) = j.earlier("provider", &s.id) {
            result.outcome = "provider".into();
            result.provider_id = Some(id);
            report.secrets.push(result);
            continue;
        }
        if let Some(id) = j.earlier("secret", &s.id) {
            result.outcome = "vault".into();
            result.item_id = Some(id);
            report.secrets.push(result);
            continue;
        }
        if choice.as_provider
            && let Some(kind) = s.provider
        {
            let made = async {
                let mut tx = x.db.scoped(scope).await?;
                let p = crate::providers::create(
                    &mut tx,
                    &x.env,
                    scope,
                    x.mode,
                    crate::providers::NewProvider {
                        kind: kind.as_str().into(),
                        label: Some(format!("{} ({label})", kind.label())),
                        base_url: None,
                        api_key: Some(s.value.clone()),
                        default_model: None,
                        shared: false,
                        allow_private: false,
                        names_app: None,
                    },
                )
                .await?;
                kept::made(&mut tx, scope, j.id, "provider", p.id, Some(&s.id)).await?;
                tx.commit().await.map_err(db_err)?;
                Ok::<_, Error>(p.id)
            }
            .await;
            match made {
                Ok(id) => {
                    result.outcome = "provider".into();
                    result.provider_id = Some(id);
                    report.secrets.push(result);
                    continue;
                }
                Err(e) => {
                    result.error = Some(
                        e.fields
                            .first()
                            .map(|f| f.code.clone())
                            .unwrap_or_else(|| "refused".into()),
                    );
                }
            }
        }
        let kind = match s.kind {
            SecretKind::ApiKey => VaultKind::ApiKey,
            SecretKind::Login => VaultKind::Login,
            SecretKind::Note => VaultKind::Note,
        };
        let note = format!("Imported from {label} ({}).", s.source);
        let fields = vault_fields(s.kind, &s.value, &note);
        let saved = async {
            let checked = bragnan_vault::items::check_fields(
                kind,
                &serde_json::from_str::<Value>(&fields).map_err(Error::internal)?,
            )?;
            let mut tx = x.db.scoped(scope).await?;
            let ws = bragnan_memory::store::personal_workspace(&mut tx).await?;
            let meta = bragnan_vault::store::create(
                &mut tx,
                &x.env,
                scope,
                NewSecret {
                    workspace_id: ws,
                    kind,
                    name: format!("{} ({label})", s.name).chars().take(200).collect(),
                    metadata: bragnan_vault::items::metadata(None, false)?,
                    tags: vec!["imported".into(), found.platform.as_str().replace('_', "-")],
                    fields: Zeroizing::new(serde_json::to_string(&checked).map_err(Error::internal)?),
                    expires_at: None,
                    rotate_after: None,
                },
            )
            .await?;
            kept::made(&mut tx, scope, j.id, "secret", meta.id, Some(&s.id)).await?;
            tx.commit().await.map_err(db_err)?;
            Ok::<_, Error>(meta.id)
        }
        .await;
        match saved {
            Ok(id) => {
                result.outcome = "vault".into();
                result.item_id = Some(id);
            }
            Err(e) => {
                result.outcome = "failed".into();
                result.error = Some(
                    e.fields
                        .first()
                        .map(|f| f.code.clone())
                        .unwrap_or_else(|| "refused".into()),
                );
            }
        }
        report.secrets.push(result);
    }
    Ok(())
}

/// The folder of this import and of no other, by the assistant and the moment it came, in the person's time: in the
/// folder they chose, or in `Imports`.
async fn own_folder(j: &Job<'_>, tx: &mut Tx, chosen: Option<Uuid>) -> Result<Uuid, Error> {
    let above = match chosen {
        // Deleted since: where it would have gone without a choice.
        Some(id) if path_of_folder(tx, id).await?.is_some() => id,
        _ => {
            folder_for(
                tx,
                None,
                &["Imports".to_owned()],
                &mut std::collections::HashMap::new(),
            )
            .await?
        }
    };
    let (at, zone): (OffsetDateTime, String) = sqlx::query_as(
        "SELECT i.created_at, u.timezone FROM agent_imports i JOIN users u ON u.id = i.user_id WHERE i.id = $1",
    )
    .bind(j.id)
    .fetch_one(&mut **tx)
    .await
    .map_err(db_err)?;
    let when = jiff::Timestamp::from_second(at.unix_timestamp())
        .map_err(Error::internal)?
        .in_tz(&zone)
        .or_else(|_| jiff::Timestamp::from_second(at.unix_timestamp()).and_then(|t| t.in_tz("UTC")))
        .map_err(Error::internal)?
        .strftime("%Y-%m-%d %H.%M")
        .to_string();
    let name = format!("{} {when}", j.platform.label());
    let mut free = name.clone();
    for n in 2..100 {
        let taken: bool = sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM folders WHERE parent_id = $1 AND lower(name) = lower($2) AND deleted_at IS NULL)",
        )
        .bind(above)
        .bind(&free)
        .fetch_one(&mut **tx)
        .await
        .map_err(db_err)?;
        if !taken {
            break;
        }
        free = format!("{name} ({n})");
    }
    let id = bragnan_files::create_folder(tx, None, Some(above), &free)
        .await?
        .id;
    kept::made(tx, j.scope, j.id, "folder", id, Some(OWN_FOLDER)).await?;
    Ok(id)
}

/// How the folder of an import is written among what it made.
const OWN_FOLDER: &str = "the import";

/// The same file, brought by an earlier import and still there: it is not copied twice.
async fn earlier_file(
    tx: &mut Tx,
    platform: Platform,
    path: &str,
    sha256: &str,
) -> Result<Option<(Uuid, Option<Uuid>)>, Error> {
    sqlx::query_as(
        "SELECT f.id, f.folder_id FROM agent_import_items i JOIN agent_imports a ON a.id = i.import_id JOIN files f ON f.id = i.object_id
         WHERE i.kind = 'file' AND i.source_key = left($1, 300) AND a.platform = $2 AND f.sha256 = $3
           AND f.deleted_at IS NULL LIMIT 1",
    )
    .bind(path)
    .bind(platform.as_str())
    .bind(sha256)
    .fetch_optional(&mut **tx)
    .await
    .map_err(db_err)
}

/// The path of a folder of the person's own Files, when it is there.
pub(super) async fn path_of_folder(tx: &mut Tx, id: Uuid) -> Result<Option<String>, Error> {
    let own = bragnan_files::writable_workspace(tx, None).await?;
    sqlx::query_scalar(
        "WITH RECURSIVE up AS (
             SELECT id, parent_id, name, 1 AS depth FROM folders
              WHERE id = $1 AND workspace_id = $2 AND deleted_at IS NULL
             UNION ALL
             SELECT f.id, f.parent_id, f.name, up.depth + 1 FROM folders f JOIN up ON f.id = up.parent_id
              WHERE up.depth < 64
         ) SELECT string_agg(name, '/' ORDER BY depth DESC) FROM up",
    )
    .bind(id)
    .bind(own)
    .fetch_one(&mut **tx)
    .await
    .map_err(db_err)
}

/// The folder `<root>/<dirs…>` in the person's Files, made as needed.
async fn folder_for(
    tx: &mut Tx,
    root: Option<Uuid>,
    parts: &[String],
    cache: &mut std::collections::HashMap<String, Uuid>,
) -> Result<Uuid, Error> {
    let mut parent = root;
    let mut key = String::new();
    for part in parts {
        let name = bragnan_files::names::clean(part).unwrap_or_else(|| "_".into());
        key.push('/');
        key.push_str(&name.to_lowercase());
        if let Some(id) = cache.get(&key) {
            parent = Some(*id);
            continue;
        }
        let ws = bragnan_files::writable_workspace(tx, None).await?;
        let existing: Option<Uuid> = sqlx::query_scalar(
            "SELECT id FROM folders WHERE workspace_id = $1 AND parent_id IS NOT DISTINCT FROM $2
               AND lower(name) = lower($3) AND deleted_at IS NULL LIMIT 1",
        )
        .bind(ws)
        .bind(parent)
        .bind(&name)
        .fetch_optional(&mut **tx)
        .await
        .map_err(db_err)?;
        let id = match existing {
            Some(id) => id,
            None => bragnan_files::create_folder(tx, None, parent, &name).await?.id,
        };
        cache.insert(key.clone(), id);
        parent = Some(id);
    }
    parent.ok_or_else(|| Error::new(ErrorKind::Internal, "empty folder path"))
}

async fn staged_of(path: PathBuf) -> Result<Staged, Error> {
    tokio::task::spawn_blocking(move || {
        use std::io::Read;
        let mut f = std::fs::File::open(&path).map_err(Error::internal)?;
        let mut hasher = Sha256::new();
        let mut head = Vec::new();
        let mut size: u64 = 0;
        let mut buf = vec![0u8; 64 * 1024];
        loop {
            let n = f.read(&mut buf).map_err(Error::internal)?;
            if n == 0 {
                break;
            }
            if head.len() < 512 {
                head.extend_from_slice(&buf[..n.min(512 - head.len())]);
            }
            hasher.update(&buf[..n]);
            size += n as u64;
        }
        let sha256 = hasher.finalize().iter().map(|b| format!("{b:02x}")).collect();
        Ok(Staged {
            path,
            size,
            sha256,
            head,
        })
    })
    .await
    .map_err(Error::internal)?
}

/// A copied file memory can read becomes a memory document too.
async fn add_file_document(
    j: &Job<'_>,
    path: &str,
    name: &str,
    report: &mut Report,
    pieces: &mut Vec<digest::Piece>,
) {
    let Some(kind) = bragnan_memory::extract::Kind::detect("", Some(name)) else {
        return;
    };
    let bytes = tokio::fs::read(j.dir.join(path)).await.unwrap_or_default();
    if bytes.is_empty() {
        return;
    }
    let chars = if kind == bragnan_memory::extract::Kind::Pdf {
        bytes.len() / 8
    } else {
        bytes.len()
    };
    match add_document(j, path, kind.mime(), bytes).await {
        Ok(Some(source_id)) => {
            report.documents += 1;
            pieces.push(digest::Piece {
                kind: "document",
                title: path.to_owned(),
                source_id: Some(source_id),
                conversation_id: None,
                chars,
                at: None,
            });
        }
        Ok(None) => report.documents_known += 1,
        Err(_) => {}
    }
}

/// A document memory can read is also a memory document, cited by recall.
async fn read_too(
    j: &Job<'_>,
    found: &Scan,
    path: &str,
    size: u64,
    report: &mut Report,
    pieces: &mut Vec<digest::Piece>,
) {
    let is_doc = found.docs.iter().any(|d| d.path == path);
    if !is_doc && report.documents < MAX_DOCUMENTS && scan::readable(path, size) {
        let name = path.rsplit('/').next().unwrap_or(path);
        add_file_document(j, path, name, report, pieces).await;
    }
}

async fn copy_files(
    j: &Job<'_>,
    found: &Scan,
    copy: &[(String, u64)],
    folder: Option<Uuid>,
    report: &mut Report,
    pieces: &mut Vec<digest::Piece>,
) -> Result<Copied, Error> {
    let (x, scope, dir, platform) = (j.x, j.scope, j.dir, j.platform);
    let mut copied = Copied::of(j, folder, report).await?;
    if copy.is_empty() {
        return Ok(copied);
    }
    let mut cache = std::collections::HashMap::new();
    let mut full = false;
    for (path, size) in copy {
        j.one_more("files").await?;
        if let Some(id) = j.earlier("file", path) {
            copied.add(path, id);
            report.files_copied += 1;
            report.files_bytes += size;
            read_too(j, found, path, *size, report, pieces).await;
            continue;
        }
        if full {
            report.not_imported.push(Noted {
                path: path.clone(),
                reason: "quota".into(),
            });
            continue;
        }
        let staged = staged_of(dir.join(path)).await?;
        let segments: Vec<&str> = path.split('/').collect();
        let parts: Vec<String> = segments[..segments.len() - 1]
            .iter()
            .map(|s| (*s).to_owned())
            .collect();
        let name = segments.last().copied().unwrap_or("file");
        let folder = {
            let mut tx = x.db.scoped(scope).await?;
            if let Some((id, there)) = earlier_file(&mut tx, platform, path, &staged.sha256).await? {
                let above = match there {
                    Some(folder) => path_of_folder(&mut tx, folder).await?,
                    None => None,
                };
                tx.commit().await.map_err(db_err)?;
                copied.add(path, id);
                let at = above.map_or_else(|| name.to_owned(), |a| format!("{a}/{name}"));
                copied.elsewhere.insert(id, at);
                report.files_copied += 1;
                report.files_known += 1;
                report.files_bytes += size;
                continue;
            }
            let root = copied.own(j, &mut tx, report).await?;
            let id = folder_for(&mut tx, Some(root), &parts, &mut cache).await?;
            tx.commit().await.map_err(db_err)?;
            id
        };
        let up = Upload {
            folder_id: Some(folder),
            name: bragnan_files::names::clean(name).unwrap_or_else(|| "file".into()),
            provenance: Some(json!({ "source": "import", "platform": platform.as_str(), "path": path })),
            ..Upload::default()
        };
        match bragnan_files::store_upload(&x.db, &x.stores, scope, &up, &staged, x.limits).await {
            Ok(f) => {
                copied.add(path, f.id);
                j.made("file", f.id, path).await?;
                report.files_copied += 1;
                report.files_bytes += f.size.max(0) as u64;
                read_too(j, found, path, f.size.max(0) as u64, report, pieces).await;
            }
            Err(e) => {
                let quota = e.fields.iter().any(|f| f.code == "quota");
                full = quota;
                report.not_imported.push(Noted {
                    path: path.clone(),
                    reason: if quota { "quota" } else { "failed" }.into(),
                });
            }
        }
    }
    Ok(copied)
}

/// Deletes the archive an import came from; what it brought stays.
pub async fn forget_archive(x: &Imports, scope: Scope, id: Uuid) -> Result<AgentImport, Error> {
    let mut tx = x.db.scoped(scope).await?;
    let current = get(&mut tx, id).await?;
    if matches!(current.status.as_str(), "previewed" | "running" | "undoing") {
        return Err(Error::conflict(
            "archive",
            "archive_needed",
            "This import still needs its archive.",
        ));
    }
    if job::forget_archive(&mut tx, id).await? {
        audit(
            &mut tx,
            AuditEntry {
                tenant_id: Some(scope.tenant_id),
                actor_type: "user",
                actor_id: Some(scope.user_id),
                target_type: Some("agent_import"),
                target_id: Some(id.to_string()),
                ..AuditEntry::new("agent_import.archive_deleted", "success")
            },
        )
        .await?;
    }
    let out = get(&mut tx, id).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(out)
}
