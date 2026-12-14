//! Imports from other agents (ADR-0055): an archive of OpenClaw, Hermes Agent, Claude Code or a
//! ChatGPT export is unpacked into a private directory, previewed (what goes where, what does
//! not and why, the secrets found, masked), then imported in one step with the secrets the person
//! ticked. The unpacked copy is deleted when the import ends, whatever the outcome.

pub mod archive;
pub mod conv;
pub mod scan;
pub mod text;

use std::path::{Path, PathBuf};
use std::sync::Arc;

use bragnan_core::config::Mode;
use bragnan_core::error::{Error, ErrorKind};
use bragnan_core::redact::mask_secret_lines;
use bragnan_db::{AuditEntry, Db, Scope, Tx, audit, db_err, sqlx};
use bragnan_files::{Limits, Stores, Upload};
use bragnan_memory::export::{Export, ExportItem, ExportSource};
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

/// What an import did. Names, paths and counts only.
#[derive(Debug, Clone, Default, Serialize, Deserialize, utoipa::ToSchema)]
#[schema(as = AgentImportReport)]
pub struct Report {
    pub instructions: usize,
    pub memory_items: usize,
    pub memory_sources: usize,
    pub memory_duplicates: usize,
    pub memory_skipped: usize,
    pub skills: Vec<SkillResult>,
    pub conversations: usize,
    pub conversation_duplicates: usize,
    pub messages: usize,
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
        created_at: r.6,
        finished_at: r.7,
    })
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
        tx.commit().await.map_err(db_err)?;
        from_row(row)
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
    rows.into_iter().map(from_row).collect()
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
    from_row(row)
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

/// Runs a previewed import with the secrets the person ticked, then deletes its files.
pub async fn run(x: &Imports, scope: Scope, id: Uuid, choices: &[Choice]) -> Result<AgentImport, Error> {
    {
        let mut tx = x.db.scoped(scope).await?;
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
    let (status, report) = match outcome {
        Ok(r) => ("done", r),
        Err(e) => (
            "failed",
            Report {
                error: Some(e.message.chars().take(300).collect()),
                ..Report::default()
            },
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
    audit(
        &mut tx,
        AuditEntry {
            tenant_id: Some(scope.tenant_id),
            actor_type: "user",
            actor_id: Some(scope.user_id),
            target_type: Some("agent_import"),
            target_id: Some(id.to_string()),
            metadata: json!({
                "memory_items": report.memory_items + report.instructions,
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
    tracing::info!(import = %id, status, memory = report.memory_items, conversations = report.conversations,
        files = report.files_copied, "agent import finished");
    Ok(out)
}

async fn perform(
    x: &Imports,
    scope: Scope,
    dir: &Path,
    found: Scan,
    choices: &[Choice],
) -> Result<Report, Error> {
    let platform = found.platform;
    let mut report = Report {
        logins: found.logins.clone(),
        not_imported: found.not_imported.clone(),
        ..Report::default()
    };
    let mut copy = found.copy.clone();

    import_memory(x, scope, &found, &mut report).await?;
    import_skills(x, scope, dir, &found, &mut report, &mut copy).await;
    import_conversations(x, scope, dir, &found, &mut report).await?;
    import_secrets(x, scope, &found, choices, &mut report).await?;
    copy_files(x, scope, dir, platform, &copy, &mut report).await?;
    Ok(report)
}

async fn import_memory(x: &Imports, scope: Scope, found: &Scan, report: &mut Report) -> Result<(), Error> {
    // Instructions and memory are imported apart, so the report counts each.
    for instructions in [true, false] {
        let docs: Vec<&scan::Doc> = found
            .docs
            .iter()
            .filter(|d| d.instructions == instructions)
            .collect();
        if docs.is_empty() {
            continue;
        }
        let export = export_of(found.platform, &docs);
        let mut tx = x.db.scoped(scope).await?;
        let r = bragnan_memory::export::import(&mut tx, scope, export).await?;
        tx.commit().await.map_err(db_err)?;
        if instructions {
            report.instructions = r.items;
        } else {
            report.memory_items = r.items;
        }
        report.memory_sources += r.sources;
        report.memory_duplicates += r.duplicates;
        report.memory_skipped += r.skipped + docs.iter().map(|d| d.withheld).sum::<usize>();
    }
    Ok(())
}

/// Documents as a memory export: each one a source of kind `import`, its statements items.
fn export_of(platform: Platform, docs: &[&scan::Doc]) -> Export {
    let now = OffsetDateTime::now_utc();
    let mut export = Export {
        format: bragnan_memory::export::FORMAT.into(),
        version: bragnan_memory::export::VERSION,
        exported_at: now,
        contexts: Vec::new(),
        items: Vec::new(),
        entities: Vec::new(),
        relations: Vec::new(),
        people: Vec::new(),
        sources: Vec::new(),
    };
    for d in docs {
        let source_id = Uuid::now_v7();
        let title = d.path.rsplit('/').next().unwrap_or(&d.path).to_owned();
        export.sources.push(ExportSource {
            id: source_id,
            kind: "import".into(),
            title,
            origin: Some(
                format!("import:{}/{}", platform.as_str(), d.path)
                    .chars()
                    .take(500)
                    .collect(),
            ),
            mime: "text/markdown".into(),
            text: Some(mask_secret_lines(&d.text).into_owned()),
            context_id: None,
        });
        for item in &d.items {
            export.items.push(ExportItem {
                id: Uuid::now_v7(),
                context_id: None,
                layer: d.layer.into(),
                content: item.clone(),
                fact_key: None,
                status: d.status.into(),
                confidence: if d.status == "confirmed" { 0.9 } else { 0.6 },
                importance: if d.instructions { 0.7 } else { 0.5 },
                sensitivity: if d.layer == "profile" {
                    "personal".into()
                } else {
                    "normal".into()
                },
                author: "import".into(),
                source_id: Some(source_id),
                valid_from: d.date.map(|day| day.midnight().assume_utc()),
                valid_to: None,
                observed_at: now,
                version: 1,
                superseded_at: None,
                about: Vec::new(),
            });
        }
    }
    export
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

async fn import_conversations(
    x: &Imports,
    scope: Scope,
    dir: &Path,
    found: &Scan,
    report: &mut Report,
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
    let Some((agent_id, workspace_id)) = agent else {
        for c in &found.conversations {
            report.not_imported.push(Noted {
                path: c.path.clone(),
                reason: "agent_not_set_up".into(),
            });
        }
        return Ok(());
    };
    let platform = found.platform.as_str();
    for file in &found.conversations {
        let (format, path) = (file.format, dir.join(&file.path));
        let list = tokio::task::spawn_blocking(move || conv::read(format, &path))
            .await
            .map_err(Error::internal)?;
        let Ok(list) = list else {
            report.not_imported.push(Noted {
                path: file.path.clone(),
                reason: "unreadable".into(),
            });
            continue;
        };
        for chunk in list.chunks(50) {
            let mut tx = x.db.scoped(scope).await?;
            for c in chunk {
                let id = Uuid::now_v7();
                let started = c.started.unwrap_or_else(OffsetDateTime::now_utc);
                let last = c.messages.iter().filter_map(|m| m.at).max().unwrap_or(started);
                let inserted: Option<Uuid> = sqlx::query_scalar(
                    "INSERT INTO conversations (id, tenant_id, workspace_id, user_id, agent_id, title, created_at,
                                                updated_at, imported_from, import_key)
                     VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10)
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
                .bind(platform)
                .bind(&c.key)
                .fetch_optional(&mut *tx)
                .await
                .map_err(db_err)?;
                if inserted.is_none() {
                    report.conversation_duplicates += 1;
                    continue;
                }
                let mut ids = Vec::with_capacity(c.messages.len());
                let mut roles = Vec::with_capacity(c.messages.len());
                let mut texts = Vec::with_capacity(c.messages.len());
                let mut times = Vec::with_capacity(c.messages.len());
                let mut at = started;
                for m in &c.messages {
                    // Keep the order even where a source has no or equal times.
                    at =
                        m.at.filter(|t| *t > at)
                            .unwrap_or(at + time::Duration::milliseconds(1));
                    ids.push(Uuid::now_v7());
                    roles.push(if m.role == conv::Role::User {
                        "user"
                    } else {
                        "agent"
                    });
                    texts.push(m.text.as_str());
                    times.push(at);
                }
                sqlx::query(
                    "INSERT INTO messages (id, tenant_id, conversation_id, user_id, role, content, created_at)
                     SELECT m.id, $2, $3, $4, m.role::message_role, m.content, m.at
                     FROM UNNEST($1::uuid[], $5::text[], $6::text[], $7::timestamptz[]) AS m(id, role, content, at)",
                )
                .bind(&ids)
                .bind(scope.tenant_id)
                .bind(id)
                .bind(scope.user_id)
                .bind(&roles)
                .bind(&texts)
                .bind(&times)
                .execute(&mut *tx)
                .await
                .map_err(db_err)?;
                report.conversations += 1;
                report.messages += c.messages.len();
            }
            tx.commit().await.map_err(db_err)?;
        }
    }
    Ok(())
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

async fn copy_files(
    x: &Imports,
    scope: Scope,
    dir: &Path,
    platform: Platform,
    copy: &[(String, u64)],
    report: &mut Report,
) -> Result<(), Error> {
    if copy.is_empty() {
        return Ok(());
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
            provenance: Some(json!({ "source": "import", "platform": platform.as_str(), "path": path })),
        };
        match bragnan_files::store_upload(&x.db, &x.stores, scope, &up, &staged, x.limits).await {
            Ok(f) => {
                report.files_copied += 1;
                report.files_bytes += f.size.max(0) as u64;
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
    Ok(())
}
