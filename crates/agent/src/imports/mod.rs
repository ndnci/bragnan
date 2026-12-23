//! Imports from other agents (ADR-0055): an archive of OpenClaw, Hermes Agent, Claude Code or a
//! ChatGPT export is unpacked into a private directory, previewed (what goes where, what does
//! not and why, the secrets found, masked, what reading it would cost), then imported in one step
//! with the secrets the person ticked. The unpacked copy is deleted when the import ends, whatever
//! the outcome. Documents become memory documents and conversations read-only conversations; then
//! Bragnan reads what the person chose ([`digest`], ADR-0056) and learns from it the usual way.

pub mod archive;
pub mod conv;
pub mod digest;
pub mod remote;
pub mod scan;
pub mod text;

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

pub use scan::{Noted, Platform, Preview, Scan, SecretKind};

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
#[derive(Debug, Clone, Deserialize, utoipa::ToSchema)]
#[schema(as = AgentImportChoice)]
pub struct Choice {
    pub id: String,
    #[serde(default)]
    pub as_provider: bool,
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
    pub background: usize,
    pub messages: usize,
    /// What was seen in them and is not among their messages, and why.
    #[serde(default)]
    pub aside: conv::Aside,
    pub secrets: Vec<SecretResult>,
    pub files_copied: usize,
    pub files_bytes: u64,
    /// `Imports/<platform>` in Files.
    pub folder_id: Option<Uuid>,
    pub logins: Vec<Noted>,
    pub not_imported: Vec<Noted>,
    /// Why the import stopped, when it failed.
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
#[schema(as = AgentImport)]
pub struct AgentImport {
    pub id: Uuid,
    pub platform: Platform,
    pub file_name: Option<String>,
    /// `previewed`, `running`, `done`, `failed` or `cancelled`.
    pub status: String,
    pub preview: Preview,
    pub report: Option<Report>,
    /// The reading of what was imported (ADR-0056).
    pub digest: digest::Progress,
    /// The price of the model that would read it, when known (for the estimate).
    pub price: Option<digest::Price>,
    #[serde(with = "time::serde::rfc3339")]
    pub created_at: OffsetDateTime,
    #[serde(with = "time::serde::rfc3339::option")]
    pub finished_at: Option<OffsetDateTime>,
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
);

const COLUMNS: &str = "id, platform, file_name, status, preview, report, created_at, finished_at";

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
        price: None,
        created_at: r.6,
        finished_at: r.7,
    })
}

async fn with_progress(tx: &mut Tx, row: Row) -> Result<AgentImport, Error> {
    let mut out = from_row(row)?;
    out.digest = digest::progress(tx, out.id).await?;
    Ok(out)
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
    sqlx::query(
        "UPDATE agent_imports SET status = 'failed', finished_at = now(),
                report = '{\"error\": \"interrupted\"}'::jsonb
         WHERE status = 'running' AND created_at < now() - interval '1 day'",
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
    out.sort();
    out
}

async fn scan_dir(dir: PathBuf) -> Result<Option<Scan>, Error> {
    tokio::task::spawn_blocking(move || {
        let files = list_files(&dir);
        scan::scan(&dir, &files)
    })
    .await
    .map_err(Error::internal)
}

/// Unpacks a staged archive (deleting it), reads it and records the preview.
pub async fn create(
    x: &Imports,
    scope: Scope,
    staged: &Staged,
    file_name: Option<String>,
) -> Result<AgentImport, Error> {
    create_with(x, scope, staged, file_name, archive::Links::Refuse).await
}

/// Like [`create`], with the rule for links (a folder fetched over SSH leaves them out).
pub(crate) async fn create_with(
    x: &Imports,
    scope: Scope,
    staged: &Staged,
    file_name: Option<String>,
    links: archive::Links,
) -> Result<AgentImport, Error> {
    {
        let mut tx = x.db.scoped(scope).await?;
        sweep(x, &mut tx).await?;
        tx.commit().await.map_err(db_err)?;
    }
    let id = Uuid::now_v7();
    let dir = dir_of(&x.stores, id);
    let (archive, target) = (staged.path.clone(), dir.clone());
    let unpacked = tokio::task::spawn_blocking(move || archive::unpack_with(&archive, &target, links))
        .await
        .map_err(Error::internal);
    staged.discard().await;
    unpacked??;
    let Some(found) = scan_dir(dir.clone()).await? else {
        remove_dir(&dir).await;
        return Err(archive::file_error(
            ErrorKind::Validation,
            "not_from_an_agent",
            "This archive is not from OpenClaw, Hermes Agent, Claude Code or a ChatGPT export.",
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
        Ok::<_, Error>(out)
    }
    .await;
    if saved.is_err() {
        remove_dir(&dir).await;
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
        return Err(Error::new(
            ErrorKind::Conflict,
            "This import is no longer waiting.",
        ));
    }
    sqlx::query("UPDATE agent_imports SET status = 'cancelled', finished_at = now() WHERE id = $1")
        .bind(id)
        .execute(&mut *tx)
        .await
        .map_err(db_err)?;
    let out = get(&mut tx, id).await?;
    tx.commit().await.map_err(db_err)?;
    remove_dir(&dir_of(&x.stores, id)).await;
    Ok(out)
}

/// Runs a previewed import with the secrets the person ticked, then deletes its files and starts
/// reading what the person chose to have read (ADR-0056).
pub async fn run(
    x: &Imports,
    scope: Scope,
    id: Uuid,
    choices: &[Choice],
    read: &digest::Choice,
) -> Result<AgentImport, Error> {
    {
        let mut tx = x.db.scoped(scope).await?;
        if bragnan_memory::store::private_mode(&mut tx).await? {
            return Err(Error::new(
                ErrorKind::Conflict,
                "“Remember nothing for now” is on in Memory. Turn it off to import.",
            ));
        }
        let (status, fresh): (String, bool) = sqlx::query_as(sqlx::AssertSqlSafe(format!(
            "SELECT status, created_at > now() - interval '{PREVIEW_HOURS} hours' FROM agent_imports
             WHERE id = $1 FOR UPDATE"
        )))
        .bind(id)
        .fetch_optional(&mut *tx)
        .await
        .map_err(db_err)?
        .ok_or_else(Error::not_found)?;
        if status != "previewed" || !fresh {
            return Err(Error::new(
                ErrorKind::Conflict,
                "This import is no longer waiting: upload the archive again.",
            ));
        }
        sqlx::query("UPDATE agent_imports SET status = 'running' WHERE id = $1")
            .bind(id)
            .execute(&mut *tx)
            .await
            .map_err(db_err)?;
        tx.commit().await.map_err(db_err)?;
    }
    let dir = dir_of(&x.stores, id);
    let outcome = match scan_dir(dir.clone()).await {
        Ok(Some(found)) => perform(x, scope, &dir, found, choices).await,
        Ok(None) => Err(Error::new(
            ErrorKind::Conflict,
            "The archive's files are gone: upload it again.",
        )),
        Err(e) => Err(e),
    };
    remove_dir(&dir).await;
    let (status, report, read_now) = match outcome {
        Ok((r, read_now)) => ("done", r, Some(read_now)),
        Err(e) => (
            "failed",
            Report {
                error: Some(e.message.chars().take(300).collect()),
                ..Report::default()
            },
            None,
        ),
    };
    let mut tx = x.db.scoped(scope).await?;
    sqlx::query("UPDATE agent_imports SET status = $2, report = $3, finished_at = now() WHERE id = $1")
        .bind(id)
        .bind(status)
        .bind(serde_json::to_value(&report).map_err(Error::internal)?)
        .execute(&mut *tx)
        .await
        .map_err(db_err)?;
    if let Some((platform, pieces)) = read_now {
        digest::start(&mut tx, scope, id, platform, read, pieces).await?;
    }
    audit(
        &mut tx,
        AuditEntry {
            tenant_id: Some(scope.tenant_id),
            actor_type: "user",
            actor_id: Some(scope.user_id),
            target_type: Some("agent_import"),
            target_id: Some(id.to_string()),
            metadata: json!({
                "memory_documents": report.memory_documents + report.instructions + report.documents,
                "skills": report.skills.iter().filter(|s| s.skill_id.is_some()).count(),
                "conversations": report.conversations,
                "secrets": report.secrets.iter().filter(|s| s.outcome == "vault" || s.outcome == "provider").count(),
                "files": report.files_copied,
            }),
            ..AuditEntry::new("agent_import.run", if status == "done" { "success" } else { "failure" })
        },
    )
    .await?;
    let out = get(&mut tx, id).await?;
    tx.commit().await.map_err(db_err)?;
    tracing::info!(import = %id, status, documents = report.memory_documents + report.documents,
        conversations = report.conversations, files = report.files_copied, "agent import finished");
    Ok(out)
}

async fn perform(
    x: &Imports,
    scope: Scope,
    dir: &Path,
    found: Scan,
    choices: &[Choice],
) -> Result<(Report, (Platform, Vec<digest::Piece>)), Error> {
    let platform = found.platform;
    let mut report = Report {
        logins: found.logins.clone(),
        not_imported: found.not_imported.clone(),
        ..Report::default()
    };
    let mut copy = found.copy.clone();
    let mut pieces = Vec::new();

    import_memory(x, scope, &found, &mut report, &mut pieces).await?;
    import_skills(x, scope, dir, &found, &mut report, &mut copy).await;
    import_secrets(x, scope, &found, choices, &mut report).await?;
    // Before the conversations: a picture of a message is one of these files.
    let copied = copy_files(x, scope, dir, &found, &copy, &mut report, &mut pieces).await?;
    import_conversations(x, scope, dir, &found, &copied, &mut report, &mut pieces).await?;
    Ok((report, (platform, pieces)))
}

/// Adds a memory document of the import and queues its indexing; `None` when memory already
/// had the same content.
async fn add_document(
    x: &Imports,
    scope: Scope,
    platform: Platform,
    path: &str,
    mime: &str,
    bytes: Vec<u8>,
) -> Result<Option<Uuid>, Error> {
    let title: String = path
        .rsplit('/')
        .next()
        .unwrap_or(path)
        .chars()
        .take(300)
        .collect();
    let mut tx = x.db.scoped(scope).await?;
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
            Some(source.id)
        }
        Added::Unchanged { .. } => None,
    };
    tx.commit().await.map_err(db_err)?;
    Ok(id)
}

/// Instructions and memory files become memory documents (secret lines masked), read later.
async fn import_memory(
    x: &Imports,
    scope: Scope,
    found: &Scan,
    report: &mut Report,
    pieces: &mut Vec<digest::Piece>,
) -> Result<(), Error> {
    for d in &found.docs {
        let text = mask_secret_lines(&d.text).into_owned();
        let chars = text.chars().count();
        match add_document(
            x,
            scope,
            found.platform,
            &d.path,
            "text/markdown",
            text.into_bytes(),
        )
        .await
        {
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

async fn import_skills(
    x: &Imports,
    scope: Scope,
    dir: &Path,
    found: &Scan,
    report: &mut Report,
    copy: &mut Vec<(String, u64)>,
) {
    for k in &found.skills {
        let mut result = SkillResult {
            path: k.path.clone(),
            ..SkillResult::default()
        };
        let outcome = match &k.folder {
            Ok(folder) => {
                result.name = Some(folder.parsed.draft.name.clone());
                let origin = format!("import:{}/{}", found.platform.as_str(), k.path);
                async {
                    let mut tx = x.db.scoped(scope).await?;
                    let skill =
                        crate::skill_files::import(&mut tx, scope, folder.clone(), Some(&origin)).await?;
                    tx.commit().await.map_err(db_err)?;
                    Ok::<_, Error>(skill.id)
                }
                .await
                .map_err(|e| e.message)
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
}

/// Where the files of an import went, to give each message its own.
#[derive(Default)]
struct Copied {
    by_path: std::collections::HashMap<String, Uuid>,
}

impl Copied {
    fn add(&mut self, path: &str, id: Uuid) {
        self.by_path.insert(path.to_owned(), id);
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
    x: &Imports,
    scope: Scope,
    dir: &Path,
    found: &Scan,
    copied: &Copied,
    report: &mut Report,
    pieces: &mut Vec<digest::Piece>,
) -> Result<(), Error> {
    if found.conversations.is_empty() {
        return Ok(());
    }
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
            attach(x, scope, dir, found.platform, copied, &mut c, report).await?;
            let mut tx = x.db.scoped(scope).await?;
            let id = add_conversation(&mut tx, scope, agent, found.platform, &c).await?;
            tx.commit().await.map_err(db_err)?;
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
    x: &Imports,
    scope: Scope,
    dir: &Path,
    platform: Platform,
    copied: &Copied,
    c: &mut conv::Conversation,
    report: &mut Report,
) -> Result<(), Error> {
    let mut folder = None;
    for a in c.messages.iter_mut().flat_map(|m| &mut m.extra.attachments) {
        let Some(data) = a.data.take() else {
            a.file_id = a.path.as_deref().and_then(|p| copied.find(p));
            continue;
        };
        let into = match folder {
            Some(f) => f,
            None => {
                let parts = ["Imports", platform.label(), "Pictures"].map(str::to_owned);
                let mut tx = x.db.scoped(scope).await?;
                let f = folder_for(&mut tx, &parts, &mut std::collections::HashMap::new()).await?;
                tx.commit().await.map_err(db_err)?;
                *folder.insert(f)
            }
        };
        let path = dir.join(format!("picture-{}", Uuid::now_v7()));
        tokio::fs::write(&path, data).await.map_err(Error::internal)?;
        let staged = staged_of(path).await?;
        let up = Upload {
            workspace_id: None,
            folder_id: Some(into),
            name: bragnan_files::names::clean(&a.name).unwrap_or_else(|| "image".into()),
            replace: None,
            base: None,
            provenance: Some(
                json!({ "source": "import", "platform": platform.as_str(), "conversation": c.key }),
            ),
        };
        match bragnan_files::store_upload(&x.db, &x.stores, scope, &up, &staged, x.limits).await {
            Ok(f) => {
                a.file_id = Some(f.id);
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
    x: &Imports,
    scope: Scope,
    found: &Scan,
    choices: &[Choice],
    report: &mut Report,
) -> Result<(), Error> {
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
                    },
                )
                .await?;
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

/// The folder `Imports/<platform>/<dirs…>` in the person's Files, made as needed.
async fn folder_for(
    tx: &mut Tx,
    parts: &[String],
    cache: &mut std::collections::HashMap<String, Uuid>,
) -> Result<Uuid, Error> {
    let mut parent: Option<Uuid> = None;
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
#[allow(clippy::too_many_arguments)]
async fn add_file_document(
    x: &Imports,
    scope: Scope,
    platform: Platform,
    dir: &Path,
    path: &str,
    name: &str,
    report: &mut Report,
    pieces: &mut Vec<digest::Piece>,
) {
    let Some(kind) = bragnan_memory::extract::Kind::detect("", Some(name)) else {
        return;
    };
    let bytes = tokio::fs::read(dir.join(path)).await.unwrap_or_default();
    if bytes.is_empty() {
        return;
    }
    let chars = if kind == bragnan_memory::extract::Kind::Pdf {
        bytes.len() / 8
    } else {
        bytes.len()
    };
    match add_document(x, scope, platform, path, kind.mime(), bytes).await {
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

async fn copy_files(
    x: &Imports,
    scope: Scope,
    dir: &Path,
    found: &Scan,
    copy: &[(String, u64)],
    report: &mut Report,
    pieces: &mut Vec<digest::Piece>,
) -> Result<Copied, Error> {
    let platform = found.platform;
    let mut copied = Copied::default();
    if copy.is_empty() {
        return Ok(copied);
    }
    let mut cache = std::collections::HashMap::new();
    let base = vec!["Imports".to_owned(), platform.label().to_owned()];
    {
        let mut tx = x.db.scoped(scope).await?;
        report.folder_id = Some(folder_for(&mut tx, &base, &mut cache).await?);
        tx.commit().await.map_err(db_err)?;
    }
    let mut full = false;
    for (path, _) in copy {
        if full {
            report.not_imported.push(Noted {
                path: path.clone(),
                reason: "quota".into(),
            });
            continue;
        }
        let mut parts = base.clone();
        let segments: Vec<&str> = path.split('/').collect();
        parts.extend(segments[..segments.len() - 1].iter().map(|s| (*s).to_owned()));
        let name = segments.last().copied().unwrap_or("file");
        let folder = {
            let mut tx = x.db.scoped(scope).await?;
            let id = folder_for(&mut tx, &parts, &mut cache).await?;
            tx.commit().await.map_err(db_err)?;
            id
        };
        let staged = staged_of(dir.join(path)).await?;
        let up = Upload {
            workspace_id: None,
            folder_id: Some(folder),
            name: bragnan_files::names::clean(name).unwrap_or_else(|| "file".into()),
            replace: None,
            base: None,
            provenance: Some(json!({ "source": "import", "platform": platform.as_str(), "path": path })),
        };
        match bragnan_files::store_upload(&x.db, &x.stores, scope, &up, &staged, x.limits).await {
            Ok(f) => {
                copied.add(path, f.id);
                report.files_copied += 1;
                report.files_bytes += f.size.max(0) as u64;
                // A document memory can read is also a memory document, cited by recall.
                let size = f.size.max(0) as u64;
                let is_doc = found.docs.iter().any(|d| &d.path == path);
                if !is_doc && report.documents < MAX_DOCUMENTS && scan::readable(path, size) {
                    add_file_document(x, scope, platform, dir, path, name, report, pieces).await;
                }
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
