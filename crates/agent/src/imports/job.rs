//! The work of an import (ADR-0135): a job of the worker, one step after the other, each written down as it
//! goes so that its window can be closed and opened again. The archive is kept as it came, encrypted: a job
//! cut short starts again from it and passes over what it had already made, and what an import did not
//! understand is never lost.

use std::collections::{HashMap, HashSet};
use std::io::{BufReader, BufWriter, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use bragnan_backups::Reason;
use bragnan_core::error::{Error, ErrorKind};
use bragnan_db::{AuditEntry, Scope, Tx, audit, db_err, sqlx};
use bragnan_queue::{ClaimedJob, Handler, HandlerFuture, JobContext, JobError, NewJob, Queue};
use bragnan_storage::Staged;
use bragnan_vault::crypto::Sealed;
use bragnan_vault::files::FileKey;
use futures_util::StreamExt;
use serde::{Deserialize, Serialize};
use serde_json::json;
use uuid::Uuid;

use super::{
    AgentImport, Choice, Imports, Noted, Part, Platform, Report, archive, digest, dir_of, remove_dir,
    staged_of,
};
use crate::RUN_QUEUE;

pub const RUN_KIND: &str = "agent_import.run";
/// Written once an archive is unpacked whole.
pub(crate) const WHOLE: &str = ".whole";
const KEPT: &str = "kept.file";
/// How often a step that goes on writes where it is.
const TELL_EVERY: Duration = Duration::from_millis(700);
/// How many times a job cut short is taken again, by itself.
pub(super) const TRIES: i32 = 3;

/// The steps, in their order.
pub const STEPS: [&str; 8] = [
    "backup",
    "memory",
    "skills",
    "secrets",
    "files",
    "conversations",
    "projects",
    "check",
];

/// One step of an import, as its window shows it.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[schema(as = AgentImportStep)]
pub struct Step {
    /// `backup`, `memory`, `skills`, `secrets`, `files`, `conversations`, `projects` or `check`.
    pub id: String,
    /// `waiting`, `running`, `done` or `failed`.
    pub state: String,
    pub done: usize,
    /// How many there are to do, 0 when there is nothing.
    pub total: usize,
}

/// What was asked of an import: which secrets, what to leave aside, and what to read afterwards.
#[derive(Debug, Clone, Default, Serialize, Deserialize, utoipa::ToSchema)]
#[schema(as = AgentImportAsked)]
#[serde(default)]
pub struct Asked {
    pub secrets: Vec<Choice>,
    pub digest: digest::Choice,
    /// What stays in the archive.
    pub skip: Vec<Part>,
    /// The folder of Files its own folder is made in; `Imports` when nobody chose one.
    pub folder: Option<Uuid>,
    /// What Bragnan is asked once it is done, in the person's words: it finishes the work (ADR-0233). Nothing: the
    /// person does the rest.
    pub then: Option<String>,
    /// What it does itself instead of what the old assistant used, by their ids (ADR-0239): part of that work.
    pub proposals: Vec<String>,
}

/// The longest request made at the end of an import.
pub const MAX_THEN: usize = 2_000;

#[derive(Debug, Serialize, Deserialize)]
pub(super) struct RunJob {
    pub tenant_id: Uuid,
    pub user_id: Uuid,
    pub import_id: Uuid,
}

// ── The archive ─────────────────────────────────────────────────────────────

/// Keeps the archive as it came, encrypted.
pub(super) async fn keep(x: &Imports, scope: Scope, id: Uuid, staged: &Staged) -> Result<(), Error> {
    let (key, sealed) = FileKey::new(&x.env, scope.tenant_id, id, KEPT)?;
    let to = x.stores.staging_dir().join(format!("import-{id}.sealed"));
    let (from, target) = (staged.path.clone(), to.clone());
    let written = tokio::task::spawn_blocking(move || {
        let mut read = BufReader::new(std::fs::File::open(from)?);
        let mut write = BufWriter::new(std::fs::File::create(target)?);
        key.encrypt(&mut read, &mut write)
    })
    .await
    .map_err(Error::internal)?;
    let kept = async {
        written.map_err(Error::internal)?;
        let file = staged_of(to.clone()).await?;
        let (backend, store) = x.stores.active(x.db.system(), scope.tenant_id).await?;
        let object = format!("{}/kept/{id}", scope.tenant_id);
        store
            .put(&object, &file)
            .await
            .map_err(bragnan_files::backends::store_err)?;
        let mut tx = x.db.scoped(scope).await?;
        sqlx::query(
            "INSERT INTO kept_files (id, tenant_id, user_id, kind, backend_id, object_key, size, sha256,
                                     plain_size, key_version, wrapped_dek, ciphertext)
             VALUES ($1, $2, $3, 'import_archive', $4, $5, $6, $7, $8, $9, $10, $11)",
        )
        .bind(id)
        .bind(scope.tenant_id)
        .bind(scope.user_id)
        .bind(backend)
        .bind(&object)
        .bind(i64::try_from(file.size).unwrap_or(i64::MAX))
        .bind(&file.sha256)
        .bind(i64::try_from(staged.size).unwrap_or(i64::MAX))
        .bind(sealed.key_version as i32)
        .bind(&sealed.wrapped_dek)
        .bind(&sealed.ciphertext)
        .execute(&mut *tx)
        .await
        .map_err(db_err)?;
        tx.commit().await.map_err(db_err)
    }
    .await;
    let _ = tokio::fs::remove_file(&to).await;
    kept
}

/// Deletes the archive of an import; what was imported from it stays.
pub async fn forget_archive(tx: &mut Tx, id: Uuid) -> Result<bool, Error> {
    sqlx::query("DELETE FROM kept_files WHERE id = $1")
        .bind(id)
        .execute(&mut **tx)
        .await
        .map(|r| r.rows_affected() > 0)
        .map_err(db_err)
}

/// Brings the archive back as it came, into `to`.
async fn bring(x: &Imports, scope: Scope, id: Uuid, to: &Path) -> Result<(), Error> {
    type Kept = (Uuid, String, i32, Vec<u8>, Vec<u8>);
    let kept: Option<Kept> = {
        let mut tx = x.db.scoped(scope).await?;
        sqlx::query_as(
            "SELECT backend_id, object_key, key_version, wrapped_dek, ciphertext
             FROM kept_files WHERE id = $1",
        )
        .bind(id)
        .fetch_optional(&mut *tx)
        .await
        .map_err(db_err)?
    };
    let Some((backend, object, version, wrapped_dek, ciphertext)) = kept else {
        return Err(Error::conflict(
            "archive",
            "upload_again",
            "The archive's files are gone: upload it again.",
        ));
    };
    let sealed = Sealed {
        key_version: version as u32,
        wrapped_dek,
        ciphertext,
    };
    let key = FileKey::open(&x.env, scope.tenant_id, id, KEPT, &sealed)?;
    let store = x.stores.open(x.db.system(), backend).await?;
    let closed = to.with_extension("sealed");
    let outcome = async {
        let mut body = store
            .get(&object)
            .await
            .map_err(bragnan_files::backends::store_err)?;
        let mut file = tokio::fs::File::create(&closed).await.map_err(Error::internal)?;
        while let Some(part) = body.next().await {
            tokio::io::AsyncWriteExt::write_all(&mut file, &part.map_err(Error::internal)?)
                .await
                .map_err(Error::internal)?;
        }
        tokio::io::AsyncWriteExt::flush(&mut file)
            .await
            .map_err(Error::internal)?;
        drop(file);
        let (from, to) = (closed.clone(), to.to_path_buf());
        tokio::task::spawn_blocking(move || {
            let mut read = BufReader::new(std::fs::File::open(from).map_err(Error::internal)?);
            let mut write = BufWriter::new(std::fs::File::create(&to).map_err(Error::internal)?);
            key.decrypt(&mut read, &mut write).map_err(Error::internal)?;
            write.flush().map_err(Error::internal)
        })
        .await
        .map_err(Error::internal)?
    }
    .await;
    let _ = tokio::fs::remove_file(&closed).await;
    if outcome.is_err() {
        let _ = tokio::fs::remove_file(to).await;
    }
    outcome
}

/// The archive as it came, to give it back to its owner. The file has no name any more: it goes with its
/// reader.
pub async fn archive_file(x: &Imports, scope: Scope, id: Uuid) -> Result<tokio::fs::File, Error> {
    let to = x
        .stores
        .staging_dir()
        .join(format!("import-{id}-{}.archive", Uuid::now_v7()));
    bring(x, scope, id, &to).await?;
    let file = tokio::fs::File::open(&to).await.map_err(Error::internal);
    let _ = tokio::fs::remove_file(&to).await;
    file
}

/// The unpacked archive: what the preview left, or made again from the archive kept.
pub(crate) async fn unpacked(x: &Imports, scope: Scope, id: Uuid) -> Result<PathBuf, Error> {
    let dir = dir_of(&x.stores, id);
    if tokio::fs::metadata(dir.join(WHOLE)).await.is_ok() {
        return Ok(dir);
    }
    remove_dir(&dir).await;
    let open = x.stores.staging_dir().join(format!("import-{id}.archive"));
    bring(x, scope, id, &open).await?;
    let outcome = async {
        let (from, target) = (open.clone(), dir.clone());
        let out = tokio::task::spawn_blocking(move || archive::unpack(&from, &target))
            .await
            .map_err(Error::internal)??;
        mark_whole(&dir, &out.left).await
    }
    .await;
    let _ = tokio::fs::remove_file(&open).await;
    if outcome.is_err() {
        remove_dir(&dir).await;
    }
    outcome.map(|()| dir)
}

/// Says that everything was unpacked, and what stayed in the archive: a folder without it was cut short.
pub(super) async fn mark_whole(dir: &Path, left: &[Noted]) -> Result<(), Error> {
    let left = serde_json::to_vec(left).map_err(Error::internal)?;
    tokio::fs::write(dir.join(WHOLE), left)
        .await
        .map_err(Error::internal)
}

// ── The work ────────────────────────────────────────────────────────────────

/// An import at work: whose, from where, and what it made already.
pub(super) struct Job<'a> {
    pub x: &'a Imports,
    pub scope: Scope,
    pub id: Uuid,
    pub platform: Platform,
    pub dir: &'a Path,
    /// What an earlier try of this import made, by kind and by its name there.
    before: HashMap<(String, String), Uuid>,
    /// A name found twice in one import is two things.
    given: Mutex<HashSet<(String, String)>>,
    steps: Mutex<(Vec<Step>, Instant)>,
}

impl Job<'_> {
    /// What this import had already made of it, before it was cut short.
    pub fn earlier(&self, kind: &str, key: &str) -> Option<Uuid> {
        let k = (kind.to_owned(), key.chars().take(300).collect());
        let id = self.before.get(&k).copied()?;
        let first = self
            .given
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(k);
        first.then_some(id)
    }

    /// Writes down what it made.
    pub async fn made(&self, kind: &str, object: Uuid, key: &str) -> Result<(), Error> {
        let mut tx = self.x.db.scoped(self.scope).await?;
        super::kept::made(&mut tx, self.scope, self.id, kind, object, Some(key)).await?;
        tx.commit().await.map_err(db_err)
    }

    async fn write(&self, steps: &[Step]) -> Result<(), Error> {
        let mut tx = self.x.db.scoped(self.scope).await?;
        sqlx::query("UPDATE agent_imports SET steps = $2 WHERE id = $1")
            .bind(self.id)
            .bind(serde_json::to_value(steps).map_err(Error::internal)?)
            .execute(&mut *tx)
            .await
            .map_err(db_err)?;
        tx.commit().await.map_err(db_err)
    }

    /// Changes a step and writes it down, now or when enough time went by.
    async fn step(&self, id: &str, now: bool, change: impl FnOnce(&mut Step)) -> Result<(), Error> {
        let steps = {
            let mut s = self.steps.lock().unwrap_or_else(PoisonError::into_inner);
            if let Some(step) = s.0.iter_mut().find(|s| s.id == id) {
                change(step);
            }
            if !now && s.1.elapsed() < TELL_EVERY {
                return Ok(());
            }
            s.1 = Instant::now();
            s.0.clone()
        };
        self.write(&steps).await
    }

    pub async fn begin(&self, id: &str) -> Result<(), Error> {
        self.step(id, true, |s| s.state = "running".into()).await
    }

    pub async fn one_more(&self, id: &str) -> Result<(), Error> {
        self.step(id, false, |s| s.done += 1).await
    }

    pub async fn end(&self, id: &str) -> Result<(), Error> {
        self.step(id, true, |s| {
            s.state = "done".into();
            s.total = s.total.max(s.done);
            s.done = s.total;
        })
        .await
    }

    /// What was under way when it stopped.
    async fn failed(&self) -> Result<(), Error> {
        let steps = {
            let mut s = self.steps.lock().unwrap_or_else(PoisonError::into_inner);
            for step in s.0.iter_mut().filter(|s| s.state == "running") {
                step.state = "failed".into();
            }
            s.0.clone()
        };
        self.write(&steps).await
    }
}

fn waiting(totals: &HashMap<&'static str, usize>) -> Vec<Step> {
    STEPS
        .iter()
        .map(|id| Step {
            id: (*id).to_owned(),
            state: "waiting".into(),
            done: 0,
            total: totals.get(id).copied().unwrap_or(0),
        })
        .collect()
}

/// Starts a previewed import, one that failed, one that was undone, or one that left something or a key aside, with the
/// secrets the person ticked, what stays in the archive, where the files go, and what Bragnan reads and does of it
/// afterwards (ADR-0056, ADR-0233). The worker does it, and passes over what this import had already made.
pub async fn start(x: &Imports, scope: Scope, id: Uuid, asked: &Asked) -> Result<AgentImport, Error> {
    if asked
        .then
        .as_ref()
        .is_some_and(|t| t.trim().is_empty() || t.chars().count() > MAX_THEN)
    {
        return Err(Error::field("then", "invalid"));
    }
    // Ticked without the work that does it, it would never be done.
    if asked.then.is_none() && !asked.proposals.is_empty() {
        return Err(Error::field("then", "required"));
    }
    let mut tx = x.db.scoped(scope).await?;
    if let Some(folder) = asked.folder
        && super::path_of_folder(&mut tx, folder).await?.is_none()
    {
        return Err(Error::field("folder", "invalid"));
    }
    if bragnan_memory::store::private_mode(&mut tx).await? {
        return Err(Error::conflict(
            "memory",
            "remembers_nothing",
            "“Remember nothing for now” is on in Memory. Turn it off to import.",
        ));
    }
    let (status, kept, more): (String, bool, bool) = sqlx::query_as(
        r#"SELECT status, EXISTS (SELECT 1 FROM kept_files a WHERE a.id = i.id),
                coalesce(jsonb_array_length(report->'left_out') > 0, false)
                    -- A key that was left aside, ticked now.
                    OR EXISTS (SELECT 1 FROM jsonb_array_elements(coalesce(report->'secrets', '[]')) s
                               WHERE s->>'outcome' = 'not_chosen' AND s->>'id' = ANY ($2))
         FROM agent_imports i WHERE i.id = $1 FOR UPDATE"#,
    )
    .bind(id)
    .bind(asked.secrets.iter().map(|s| s.id.clone()).collect::<Vec<_>>())
    .fetch_optional(&mut *tx)
    .await
    .map_err(db_err)?
    .ok_or_else(Error::not_found)?;
    bragnan_backups::not_going_back(&mut tx, scope).await?;
    let waits = match status.as_str() {
        "previewed" | "failed" | "undone" => true,
        "done" => more,
        _ => false,
    };
    if !kept || !waits {
        return Err(Error::conflict(
            "archive",
            "upload_again",
            "This import is no longer waiting: upload the archive again.",
        ));
    }
    // Before it is done, what is unticked is no longer chosen; what is left aside may be imported later without them.
    super::better::choose(&mut tx, id, &asked.proposals, status != "done").await?;
    sqlx::query(
        "UPDATE agent_imports SET status = 'running', asked = $2, steps = $3, report = NULL, finished_at = NULL,
                -- Undoing it looks at what was made since the first time it ran.
                started_at = CASE WHEN status IN ('failed', 'done') THEN coalesce(started_at, now()) ELSE now() END,
                backup_id = CASE WHEN status = 'failed' THEN backup_id END,
                undo_backup_id = NULL, undo_error = NULL, undone_at = NULL
         WHERE id = $1",
    )
    .bind(id)
    .bind(serde_json::to_value(asked).map_err(Error::internal)?)
    .bind(serde_json::to_value(waiting(&HashMap::new())).map_err(Error::internal)?)
    .execute(&mut *tx)
    .await
    .map_err(db_err)?;
    let job = NewJob::new(
        RUN_QUEUE,
        RUN_KIND,
        json!({ "tenant_id": scope.tenant_id, "user_id": scope.user_id, "import_id": id }),
    )
    .tenant(scope.tenant_id)
    .max_attempts(TRIES)
    .idempotency_key(format!("{RUN_KIND}:{id}:{}", Uuid::now_v7()));
    Queue::enqueue_in(&mut tx, job).await?;
    let out = super::get(&mut tx, id).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(out)
}

/// Does the whole of an import that [`start`] recorded. What it cannot import is in its report; an error
/// here is one of the server, and a later try goes on from where this one stopped.
pub async fn carry_out(x: &Imports, scope: Scope, id: Uuid) -> Result<(), Error> {
    let (status, asked, saved, unknown): (String, serde_json::Value, Option<Uuid>, bool) = {
        let mut tx = x.db.scoped(scope).await?;
        sqlx::query_as(
            "SELECT status, coalesce(asked, '{}'::jsonb), backup_id, platform = 'other' FROM agent_imports
             WHERE id = $1",
        )
        .bind(id)
        .fetch_optional(&mut *tx)
        .await
        .map_err(db_err)?
        .ok_or_else(Error::not_found)?
    };
    // Done, or taken by an earlier delivery of the same job.
    if status != "running" {
        return Ok(());
    }
    let asked: Asked = serde_json::from_value(asked).map_err(Error::internal)?;
    let dir = unpacked(x, scope, id).await?;
    let mut found = super::scan_dir(dir.clone(), unknown)
        .await?
        .ok_or_else(|| Error::new(ErrorKind::Internal, "the archive is no longer recognized"))?;
    let left_out = super::leave_out(&mut found, &asked.skip);
    let before: Vec<(String, String, Uuid)> = {
        let mut tx = x.db.scoped(scope).await?;
        sqlx::query_as(
            "SELECT kind, source_key, object_id FROM agent_import_items
             WHERE import_id = $1 AND source_key IS NOT NULL ORDER BY created_at",
        )
        .bind(id)
        .fetch_all(&mut *tx)
        .await
        .map_err(db_err)?
    };
    let totals = HashMap::from([
        ("memory", found.docs.len()),
        ("skills", found.skills.len()),
        ("secrets", asked.secrets.len()),
        ("files", found.copy.len()),
        (
            "conversations",
            found.conversations.iter().map(|c| c.plan.all()).sum(),
        ),
        (
            "projects",
            found.kept.automations.len() + found.kept.projects.iter().map(|p| p.tasks.len()).sum::<usize>(),
        ),
        ("check", 0),
    ]);
    let job = Job {
        x,
        scope,
        id,
        platform: found.platform,
        dir: &dir,
        before: before.into_iter().map(|(k, s, o)| ((k, s), o)).collect(),
        given: Mutex::new(HashSet::new()),
        steps: Mutex::new((waiting(&totals), Instant::now())),
    };
    let done = async {
        save(&job, saved).await?;
        super::perform(&job, found, &asked.secrets, left_out, asked.folder).await
    }
    .await;
    let (report, pieces) = match done {
        Ok(d) => d,
        Err(e) => {
            job.failed().await?;
            return Err(e);
        }
    };
    let mut tx = x.db.scoped(scope).await?;
    digest::start(&mut tx, scope, id, job.platform, &asked.digest, pieces).await?;
    finish(&mut tx, scope, id, "done", &report).await?;
    tx.commit().await.map_err(db_err)?;
    remove_dir(&dir).await;
    tracing::info!(import = %id, documents = report.memory_documents + report.documents,
        conversations = report.conversations, files = report.files_copied, tasks = report.tasks,
        automations = report.automations, "agent import finished");
    if let Some(words) = asked.then {
        // What was imported is there whatever becomes of this: its screen offers to ask again.
        if let Err(e) = ask(&x.db, scope, id, words, &[]).await {
            tracing::warn!(import = %id, error = %e.message, "the work after an import did not start");
            // Nobody will do what was ticked with it: it can be ticked again.
            let mut tx = x.db.scoped(scope).await?;
            super::better::choose(&mut tx, id, &[], true).await?;
            tx.commit().await.map_err(db_err)?;
        }
    }
    Ok(())
}

/// Asks Bragnan to look at an import that waits, or to finish the work of one that is done (ADR-0233), in the
/// conversation that already takes care of it, or in one of its own.
pub async fn ask(
    db: &bragnan_db::Db,
    scope: Scope,
    id: Uuid,
    words: String,
    proposals: &[String],
) -> Result<(crate::runs::Run, crate::runs::Message), Error> {
    let then = words.clone();
    let (conversation, was) = {
        let mut tx = db.scoped(scope).await?;
        let (conversation, status): (Option<Uuid>, String) =
            sqlx::query_as("SELECT conversation_id, status FROM agent_imports WHERE id = $1")
                .bind(id)
                .fetch_optional(&mut *tx)
                .await
                .map_err(db_err)?
                .ok_or_else(Error::not_found)?;
        // Before it starts, they are ticked with everything else.
        if status != "done" && !proposals.is_empty() {
            return Err(Error::field("proposals", "invalid"));
        }
        let was = super::better::choose(&mut tx, id, proposals, false).await?;
        tx.commit().await.map_err(db_err)?;
        (conversation, was)
    };
    let started = crate::runs::start(
        db,
        scope,
        crate::runs::StartRun {
            text: words,
            conversation_id: conversation,
            new_topic: conversation.is_none(),
            import: Some(id),
            ..crate::runs::StartRun::default()
        },
    )
    .await;
    let started = match started {
        Ok(s) => s,
        Err(e) => {
            // Nobody will do them: they can be ticked again.
            let mut tx = db.scoped(scope).await?;
            super::better::put_back(&mut tx, id, &was).await?;
            tx.commit().await.map_err(db_err)?;
            return Err(e);
        }
    };
    // Asked by hand after an import that did not ask for it: written with the rest of what was asked.
    let mut tx = db.scoped(scope).await?;
    sqlx::query(
        "UPDATE agent_imports SET asked = jsonb_set(coalesce(asked, '{}'), '{then}', to_jsonb($2::text))
         WHERE id = $1 AND status = 'done'",
    )
    .bind(id)
    .bind(then)
    .execute(&mut *tx)
    .await
    .map_err(db_err)?;
    tx.commit().await.map_err(db_err)?;
    Ok(started)
}

/// Backs up everything the member has, before anything changes: without it, nothing is imported.
async fn save(job: &Job<'_>, saved: Option<Uuid>) -> Result<(), Error> {
    job.begin("backup").await?;
    if saved.is_none() {
        let backup = bragnan_backups::make_now(&job.x.backups(), job.scope, Reason::BeforeImport).await?;
        let mut tx = job.x.db.scoped(job.scope).await?;
        sqlx::query("UPDATE agent_imports SET backup_id = $2 WHERE id = $1")
            .bind(job.id)
            .bind(backup)
            .execute(&mut *tx)
            .await
            .map_err(db_err)?;
        tx.commit().await.map_err(db_err)?;
    }
    job.end("backup").await
}

async fn finish(tx: &mut Tx, scope: Scope, id: Uuid, status: &str, report: &Report) -> Result<(), Error> {
    sqlx::query("UPDATE agent_imports SET status = $2, report = $3, finished_at = now() WHERE id = $1")
        .bind(id)
        .bind(status)
        .bind(serde_json::to_value(report).map_err(Error::internal)?)
        .execute(&mut **tx)
        .await
        .map_err(db_err)?;
    audit(
        tx,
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
                "automations": report.automations,
                "tasks": report.tasks,
            }),
            ..AuditEntry::new("agent_import.run", if status == "done" { "success" } else { "failure" })
        },
    )
    .await
}

/// Ends an import that no try could finish. What it made stays, and it can be started again.
pub async fn give_up(x: &Imports, scope: Scope, id: Uuid, why: &str) -> Result<(), Error> {
    let report = Report {
        error: Some(why.chars().take(300).collect()),
        ..Report::default()
    };
    let mut tx = x.db.scoped(scope).await?;
    finish(&mut tx, scope, id, "failed", &report).await?;
    tx.commit().await.map_err(db_err)?;
    remove_dir(&dir_of(&x.stores, id)).await;
    Ok(())
}

/// The worker's side.
#[derive(Clone)]
pub struct Runner(pub Imports);

impl Handler for Runner {
    fn kind(&self) -> &'static str {
        RUN_KIND
    }

    fn handle(&self, job: ClaimedJob, _ctx: JobContext) -> HandlerFuture {
        let this = Arc::new(self.clone());
        Box::pin(async move {
            let p: RunJob = serde_json::from_value(job.payload.clone())
                .map_err(|e| JobError::Permanent(format!("invalid import payload: {e}")))?;
            let scope = Scope {
                tenant_id: p.tenant_id,
                user_id: p.user_id,
            };
            let Err(e) = carry_out(&this.0, scope, p.import_id).await else {
                return Ok(());
            };
            tracing::warn!(import = %p.import_id, attempt = job.attempts, error = %e.message, "agent import stopped");
            if job.attempts < TRIES {
                return Err(JobError::Retryable(e.message));
            }
            give_up(&this.0, scope, p.import_id, &e.message)
                .await
                .map_err(|e| JobError::Permanent(e.message))?;
            Err(JobError::Permanent(e.message))
        })
    }
}
