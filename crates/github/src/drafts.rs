//! App drafts on GitHub (ADR-0078): a draft linked to a repository and a branch the person can
//! push to; each new revision becomes one commit whose tree is exactly the draft's files. A branch
//! that moved on GitHub since the last push is left alone until the person pushes on top of it.

use std::collections::BTreeMap;

use bragnan_core::error::{Error, ErrorKind};
use bragnan_db::{AuditEntry, Db, Scope, Tx, audit, db_err};
use bragnan_vault::Envelope;
use serde::Serialize;
use serde_json::json;
use time::{Duration, OffsetDateTime};
use uuid::Uuid;

use crate::repos::{self, Ctx};
use crate::{Failure, Settings, valid_branch, valid_repository};

/// A draft's link to GitHub, as its owner sees it.
#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
#[schema(as = GithubDraftLink)]
pub struct Link {
    pub repository: String,
    pub branch: String,
    pub html_url: String,
    /// `ok`, `diverged` (the branch moved on GitHub) or `failed` (see `error`).
    pub state: String,
    pub error: Option<String>,
    /// The draft revision last pushed.
    pub pushed_revision: Option<i32>,
    #[serde(with = "time::serde::rfc3339::option")]
    #[schema(value_type = Option<String>, format = DateTime)]
    pub pushed_at: Option<OffsetDateTime>,
}

#[derive(sqlx::FromRow)]
struct Row {
    repository: String,
    branch: String,
    pushed_revision: Option<i32>,
    pushed_sha: Option<String>,
    state: String,
    error: Option<String>,
    attempts: i32,
    pushed_at: Option<OffsetDateTime>,
}

impl Row {
    fn link(&self, settings: &Settings) -> Link {
        Link {
            html_url: format!("{}/{}/tree/{}", settings.web_url, self.repository, self.branch),
            repository: self.repository.clone(),
            branch: self.branch.clone(),
            state: self.state.clone(),
            error: self.error.clone(),
            pushed_revision: self.pushed_revision,
            pushed_at: self.pushed_at,
        }
    }
}

/// What a push needs of a draft.
#[derive(sqlx::FromRow)]
struct Draft {
    revision: i32,
    files: sqlx::types::Json<BTreeMap<String, String>>,
    app_id: Option<String>,
    version: Option<String>,
}

async fn row(tx: &mut Tx, draft: Uuid) -> Result<Option<Row>, Error> {
    sqlx::query_as(
        "SELECT repository, branch, pushed_revision, pushed_sha, state, error, attempts, pushed_at
         FROM github_draft_links WHERE draft_id = $1",
    )
    .bind(draft)
    .fetch_optional(&mut **tx)
    .await
    .map_err(db_err)
}

pub async fn get(tx: &mut Tx, settings: &Settings, draft: Uuid) -> Result<Option<Link>, Error> {
    Ok(row(tx, draft).await?.map(|r| r.link(settings)))
}

/// Links a draft to a repository the person can push to, then pushes it.
pub async fn link(
    db: &Db,
    env: &Envelope,
    settings: &Settings,
    scope: Scope,
    draft: Uuid,
    repository: &str,
    branch: Option<&str>,
) -> Result<Link, Error> {
    if !valid_repository(repository) {
        return Err(Error::field("repository", "invalid"));
    }
    if branch.is_some_and(|b| !valid_branch(b)) {
        return Err(Error::field("branch", "invalid"));
    }
    let mut tx = db.scoped(scope).await?;
    let exists: bool = sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM app_drafts WHERE id = $1)")
        .bind(draft)
        .fetch_one(&mut *tx)
        .await
        .map_err(db_err)?;
    tx.commit().await.map_err(db_err)?;
    if !exists {
        return Err(Error::not_found());
    }
    let ctx = Ctx {
        db,
        env,
        settings,
        scope,
    };
    let repo = repos::repository(&ctx, repository).await?;
    if !repo.can_push {
        return Err(Error::field("repository", "read_only"));
    }
    let branch = branch.map_or_else(|| repo.default_branch.clone(), str::to_owned);
    let mut tx = db.scoped(scope).await?;
    sqlx::query(
        "INSERT INTO github_draft_links (draft_id, tenant_id, user_id, repository, repository_id, branch)
         VALUES ($1, $2, $3, $4, $5, $6)
         ON CONFLICT (draft_id) DO UPDATE SET repository = EXCLUDED.repository, repository_id = EXCLUDED.repository_id,
             branch = EXCLUDED.branch, pushed_revision = NULL, pushed_sha = NULL, state = 'ok', error = NULL,
             attempts = 0, attempted_revision = NULL, next_attempt_at = NULL, pushed_at = NULL",
    )
    .bind(draft)
    .bind(scope.tenant_id)
    .bind(scope.user_id)
    .bind(&repo.full_name)
    .bind(repo.id)
    .bind(&branch)
    .execute(&mut *tx)
    .await
    .map_err(db_err)?;
    audit(
        &mut tx,
        AuditEntry {
            tenant_id: Some(scope.tenant_id),
            actor_type: "user",
            actor_id: Some(scope.user_id),
            target_type: Some("app_draft"),
            target_id: Some(draft.to_string()),
            metadata: json!({ "repository": repo.full_name, "branch": branch }),
            ..AuditEntry::new("github.draft_linked", "success")
        },
    )
    .await?;
    tx.commit().await.map_err(db_err)?;
    push(db, env, settings, scope, draft, false).await
}

pub async fn unlink(db: &Db, scope: Scope, draft: Uuid) -> Result<(), Error> {
    let mut tx = db.scoped(scope).await?;
    let r = sqlx::query("DELETE FROM github_draft_links WHERE draft_id = $1")
        .bind(draft)
        .execute(&mut *tx)
        .await
        .map_err(db_err)?;
    if r.rows_affected() == 0 {
        return Err(Error::not_found());
    }
    tx.commit().await.map_err(db_err)?;
    Ok(())
}

/// Records a failed push of `revision`. Without `next`, it waits for a new revision (or the person).
async fn failed(
    tx: &mut Tx,
    draft: Uuid,
    revision: i32,
    state: &str,
    error: Option<&str>,
    next: Option<OffsetDateTime>,
) -> Result<(), Error> {
    sqlx::query(
        "UPDATE github_draft_links SET state = $2, error = $3, attempts = attempts + 1,
             attempted_revision = $4, next_attempt_at = COALESCE($5, 'infinity'::timestamptz) WHERE draft_id = $1",
    )
    .bind(draft)
    .bind(state)
    .bind(error)
    .bind(revision)
    .bind(next)
    .execute(&mut **tx)
    .await
    .map_err(db_err)?;
    Ok(())
}

fn backoff(attempts: i32) -> Duration {
    Duration::minutes(2i64.saturating_pow(attempts.clamp(0, 9) as u32).min(360))
}

/// Pushes the draft's current revision now. `anyway`: on top of a branch that moved on GitHub.
/// The outcome is kept on the link; an error is also returned.
pub async fn push(
    db: &Db,
    env: &Envelope,
    settings: &Settings,
    scope: Scope,
    draft: Uuid,
    anyway: bool,
) -> Result<Link, Error> {
    let mut tx = db.scoped(scope).await?;
    let link = row(&mut tx, draft).await?.ok_or_else(Error::not_found)?;
    let Draft {
        revision,
        files,
        app_id,
        version,
    } = sqlx::query_as("SELECT revision, files, app_id, version FROM app_drafts WHERE id = $1")
        .bind(draft)
        .fetch_optional(&mut *tx)
        .await
        .map_err(db_err)?
        .ok_or_else(Error::not_found)?;
    tx.commit().await.map_err(db_err)?;
    if files.0.is_empty() {
        return Err(Error::new(ErrorKind::Validation, "The draft has no files yet."));
    }
    // A repository may be public, and its history keeps what it was given: a secret never goes.
    let leaks = bragnan_apps::drafts::secret_lines_in(&files.0);
    if !leaks.is_empty() {
        let message = format!(
            "These lines look like secrets, so the draft is not sent to GitHub: {}. Remove them; an app asks the people who install it for its secrets.",
            leaks.join(", ")
        );
        let mut tx = db.scoped(scope).await?;
        // Waits for a new revision.
        failed(&mut tx, draft, revision, "failed", Some("secrets"), None).await?;
        tx.commit().await.map_err(db_err)?;
        return Err(Error::new(ErrorKind::Validation, message));
    }
    let files: Vec<(String, String)> = files.0.into_iter().collect();
    let ctx = Ctx {
        db,
        env,
        settings,
        scope,
    };
    let message = match (app_id, version) {
        (Some(app), Some(v)) => format!("{app} {v}, revision {revision}"),
        (Some(app), None) => format!("{app}, revision {revision}"),
        _ => format!("Revision {revision}"),
    };
    let outcome = repos::snapshot(
        &ctx,
        &link.repository,
        &link.branch,
        &message,
        &files,
        link.pushed_sha.as_deref(),
        anyway,
    )
    .await;
    let mut tx = db.scoped(scope).await?;
    let result = match &outcome {
        Ok(sha) => {
            sqlx::query(
                "UPDATE github_draft_links SET pushed_revision = $2, pushed_sha = $3, state = 'ok', error = NULL,
                     attempts = 0, attempted_revision = NULL, next_attempt_at = NULL, pushed_at = now()
                 WHERE draft_id = $1",
            )
            .bind(draft)
            .bind(revision)
            .bind(sha)
            .execute(&mut *tx)
            .await
            .map_err(db_err)?;
            Ok(())
        }
        Err(e) => {
            let code = code_of(e);
            let (state, next) = match code {
                "diverged" => ("diverged", None),
                // Waits for the person: a new connection, or a repository they can push to.
                "needs_reconnect" | "not_connected" | "not_configured" | "forbidden" | "not_found" => {
                    ("failed", Some(OffsetDateTime::now_utc() + Duration::hours(6)))
                }
                _ => (
                    "failed",
                    Some(OffsetDateTime::now_utc() + backoff(link.attempts + 1)),
                ),
            };
            failed(
                &mut tx,
                draft,
                revision,
                state,
                (state == "failed").then_some(code),
                next,
            )
            .await?;
            Err(())
        }
    };
    let link = row(&mut tx, draft).await?.ok_or_else(Error::not_found)?;
    tx.commit().await.map_err(db_err)?;
    match (result, outcome) {
        (Err(()), Err(e)) => Err(e),
        _ => Ok(link.link(settings)),
    }
}

/// The stable code of a push failure: the failures whose message is their own, then the kind.
fn code_of(e: &Error) -> &'static str {
    for f in [
        Failure::Diverged,
        Failure::NeedsReconnect,
        Failure::NotConnected,
        Failure::NotConfigured,
    ] {
        let code = f.code();
        if Error::from(f).message == e.message {
            return code;
        }
    }
    match e.kind {
        ErrorKind::NotFound => "not_found",
        ErrorKind::Forbidden => "forbidden",
        ErrorKind::Validation => "rejected",
        ErrorKind::PayloadTooLarge => "too_large",
        _ => "unreachable",
    }
}

/// Pushes the drafts whose revision moved since their last push (the worker, every minute).
pub async fn push_due(db: &Db, env: &Envelope, settings: &Settings, limit: i64) -> Result<usize, Error> {
    let due: Vec<(Uuid, Uuid, Uuid)> = sqlx::query_as(
        "SELECT l.draft_id, l.tenant_id, l.user_id FROM github_draft_links l JOIN app_drafts d ON d.id = l.draft_id
         WHERE l.pushed_revision IS DISTINCT FROM d.revision AND l.state <> 'diverged'
           AND (l.next_attempt_at IS NULL OR l.next_attempt_at <= now()
                OR l.attempted_revision IS DISTINCT FROM d.revision)
         ORDER BY l.next_attempt_at NULLS FIRST LIMIT $1",
    )
    .bind(limit)
    .fetch_all(db.system())
    .await
    .map_err(db_err)?;
    let mut pushed = 0;
    for (draft, tenant_id, user_id) in due {
        let scope = Scope { tenant_id, user_id };
        match push(db, env, settings, scope, draft, false).await {
            Ok(_) => pushed += 1,
            Err(e) => {
                tracing::debug!(draft = %draft, error = %e, "an app draft could not be pushed to GitHub")
            }
        }
    }
    Ok(pushed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn failures_keep_stable_codes() {
        for (f, code) in [
            (Failure::Diverged, "diverged"),
            (Failure::NeedsReconnect, "needs_reconnect"),
            (Failure::NotConnected, "not_connected"),
            (Failure::NotConfigured, "not_configured"),
            (Failure::NotFound, "not_found"),
            (Failure::Forbidden, "forbidden"),
            (Failure::Rejected("x".into()), "rejected"),
            (Failure::Unreachable, "unreachable"),
        ] {
            assert_eq!(code_of(&Error::from(f)), code);
        }
        assert!(backoff(1) < backoff(5));
        assert_eq!(backoff(20), Duration::minutes(360));
    }
}
