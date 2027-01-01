//! Private requests (ADR-0118): conversations that leave nothing behind. Nothing is learned from them, they
//! are in no search and no list but the cards beside the sphere, and they are deleted whole some time after
//! their last message.

use bragnan_core::Error;
use bragnan_core::error::ErrorKind;
use bragnan_db::{Db, Scope, Tx, sqlx};
use serde::{Deserialize, Serialize};
use time::OffsetDateTime;
use uuid::Uuid;

use crate::tools::files::READ_FILE;
use crate::tools::web::WEB_SEARCH;

fn db_err(e: sqlx::Error) -> Error {
    Error::internal(e)
}

/// What a private request may use of the person.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum Private {
    /// What is known of the person is read, and nothing is written.
    WithMemory,
    /// The model knows what it is, and nothing about the person.
    Blank,
}

impl Private {
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "with_memory" => Some(Self::WithMemory),
            "blank" => Some(Self::Blank),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::WithMemory => "with_memory",
            Self::Blank => "blank",
        }
    }

    /// Whether a tool is offered. Blank names what stays, so that a tool added later is not offered by
    /// oversight; `attached`: files came with the message.
    pub fn offers(self, tool: &str, attached: bool) -> bool {
        match self {
            Self::WithMemory => !LEARNS.contains(&tool),
            Self::Blank => IMPERSONAL.contains(&tool) || (attached && tool == READ_FILE),
        }
    }
}

/// The tools that write down something about the person or what they do.
pub const LEARNS: &[&str] = &[
    "remember",
    "forget_memory",
    "save_person",
    "rename_topic",
    crate::tools::memory::INSTRUCT,
    "save_skill",
    "improve_skill",
];

/// The tools that know nothing of the person: the web, a browser, calculations, pictures.
pub const IMPERSONAL: &[&str] = &[
    "update_plan",
    "delegate",
    "research_mode",
    "share_progress",
    "find_tools",
    "view_help",
    WEB_SEARCH,
    "web_read",
    "paper_search",
    "find_places",
    "browser_open",
    "browser_read",
    "browser_act",
    "browser_tabs",
    "browser_screenshot",
    "browser_handover",
    "browser_close",
    "run_code",
    "run_code_online",
    "create_image",
    "create_video",
    "create_audio",
];

/// How a conversation is private, if it is.
pub async fn of(tx: &mut Tx, conversation_id: Uuid) -> Result<Option<Private>, Error> {
    let private: Option<Option<String>> =
        sqlx::query_scalar("SELECT private FROM conversations WHERE id = $1")
            .bind(conversation_id)
            .fetch_optional(&mut **tx)
            .await
            .map_err(db_err)?;
    Ok(private.flatten().as_deref().and_then(Private::parse))
}

/// A private conversation that is still there.
#[derive(Debug, Clone, Serialize, sqlx::FromRow)]
pub struct Kept {
    pub conversation_id: Uuid,
    pub private: String,
    /// Its last request, to open it again.
    pub run_id: Option<Uuid>,
    /// When its last message was sent: the time before it goes counts from there.
    pub last_at: OffsetDateTime,
}

/// The person's private conversations that were not deleted yet, the last one first.
pub async fn kept(tx: &mut Tx) -> Result<Vec<Kept>, Error> {
    sqlx::query_as(
        "SELECT v.id AS conversation_id, v.private, v.updated_at AS last_at,
                (SELECT r.id FROM runs r WHERE r.conversation_id = v.id AND r.parent_run_id IS NULL
                  ORDER BY r.created_at DESC LIMIT 1) AS run_id
         FROM conversations v
         -- What was asked in a group about a shared space is there, before everybody (ADR-0221).
         WHERE v.user_id = app_user() AND v.private IS NOT NULL AND v.forget_at IS NULL AND v.space_id IS NULL
           -- Looking for a request leaves nothing to come back to (ADR-0119), nor does a talk between two people (ADR-0201).
           AND NOT EXISTS (SELECT 1 FROM runs r WHERE r.conversation_id = v.id
                            AND (r.purpose IS NOT NULL OR r.interprets IS NOT NULL))
         ORDER BY v.updated_at DESC LIMIT 200",
    )
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)
}

/// The person wants one gone now, or all of them. What still works is stopped, and goes once it has.
pub async fn forget(db: &Db, scope: Scope, conversation_id: Option<Uuid>) -> Result<u64, Error> {
    let mut tx = db.scoped(scope).await?;
    let gone: Vec<Uuid> = sqlx::query_scalar(
        "UPDATE conversations SET forget_at = now()
         WHERE user_id = app_user() AND private IS NOT NULL AND forget_at IS NULL
           AND CASE WHEN $1::uuid IS NULL THEN space_id IS NULL ELSE id = $1 END RETURNING id",
    )
    .bind(conversation_id)
    .fetch_all(&mut *tx)
    .await
    .map_err(db_err)?;
    if gone.is_empty() && conversation_id.is_some() {
        return Err(Error::not_found());
    }
    let working: Vec<Uuid> = sqlx::query_scalar(
        "SELECT id FROM runs WHERE conversation_id = ANY ($1) AND parent_run_id IS NULL
           AND status NOT IN ('succeeded', 'failed', 'cancelled')",
    )
    .bind(&gone)
    .fetch_all(&mut *tx)
    .await
    .map_err(db_err)?;
    tx.commit().await.map_err(db_err)?;
    for run in working {
        match crate::runs::cancel(db, scope, run).await {
            // It ended meanwhile.
            Err(e) if e.kind == ErrorKind::Conflict => {}
            done => {
                done?;
            }
        }
    }
    sweep(db, None).await?;
    Ok(gone.len() as u64)
}

/// Deletes the private conversations the person wants gone, and those whose last message is older than
/// `hours`. One that still works is left for the next time.
pub async fn sweep(db: &Db, hours: Option<u32>) -> Result<u64, Error> {
    let mut tx = db.system().begin().await.map_err(db_err)?;
    let gone: Vec<Uuid> = sqlx::query_scalar(
        "SELECT v.id FROM conversations v
         WHERE v.private IS NOT NULL
           -- What was written in a conversation of a space stays as long as it does (ADR-0271).
           AND (v.forget_at <= now() OR (v.thread_id IS NULL AND v.updated_at < now() - make_interval(hours => $1)))
           AND NOT EXISTS (SELECT 1 FROM runs r WHERE r.conversation_id = v.id
                             AND r.status IN ('queued', 'running'))
         ORDER BY v.id LIMIT 500 FOR UPDATE SKIP LOCKED",
    )
    .bind(hours.map(|h| h.min(24 * 365) as i32))
    .fetch_all(&mut *tx)
    .await
    .map_err(db_err)?;
    if gone.is_empty() {
        return Ok(0);
    }
    let runs: Vec<Uuid> = sqlx::query_scalar("SELECT id FROM runs WHERE conversation_id = ANY ($1)")
        .bind(&gone)
        .fetch_all(&mut *tx)
        .await
        .map_err(db_err)?;
    delete_runs(&mut tx, &runs).await?;
    sqlx::query("DELETE FROM conversations WHERE id = ANY ($1)")
        .bind(&gone)
        .execute(&mut *tx)
        .await
        .map_err(db_err)?;
    tx.commit().await.map_err(db_err)?;
    Ok(gone.len() as u64)
}

/// Deletes what was written while the account was in private mode more than `days` ago: the requests with
/// their steps and events, which hold the same words as the messages.
pub async fn sweep_mode(db: &Db, days: i32) -> Result<u64, Error> {
    let mut tx = db.system().begin().await.map_err(db_err)?;
    let found: Vec<(Uuid, Uuid)> = sqlx::query_as(
        "SELECT r.id, r.conversation_id FROM runs r JOIN messages m ON m.id = r.input_message_id
         WHERE m.ephemeral AND m.created_at < now() - make_interval(days => $1)
           AND r.status NOT IN ('queued', 'running')
           AND NOT EXISTS (SELECT 1 FROM conversations v WHERE v.id = r.conversation_id AND v.thread_id IS NOT NULL)
         LIMIT 2000",
    )
    .bind(days)
    .fetch_all(&mut *tx)
    .await
    .map_err(db_err)?;
    let (runs, conversations): (Vec<Uuid>, Vec<Uuid>) = found.into_iter().unzip();
    delete_runs(&mut tx, &runs).await?;
    let messages = sqlx::query(
        "DELETE FROM messages m WHERE m.ephemeral AND m.created_at < now() - make_interval(days => $1)
           AND NOT EXISTS (SELECT 1 FROM runs r WHERE r.input_message_id = m.id OR r.id = m.run_id)",
    )
    .bind(days)
    .execute(&mut *tx)
    .await
    .map_err(db_err)?
    .rows_affected();
    // The title of a conversation is what was asked first: one with nothing left goes too.
    sqlx::query(
        "DELETE FROM conversations v WHERE v.id = ANY ($1)
           AND NOT EXISTS (SELECT 1 FROM messages m WHERE m.conversation_id = v.id)
           AND NOT EXISTS (SELECT 1 FROM runs r WHERE r.conversation_id = v.id)",
    )
    .bind(&conversations)
    .execute(&mut *tx)
    .await
    .map_err(db_err)?;
    tx.commit().await.map_err(db_err)?;
    Ok(messages)
}

/// Requests with all that hangs on them. What they cost stays, without them: budgets count it.
pub(crate) async fn delete_runs(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    runs: &[Uuid],
) -> Result<(), Error> {
    if runs.is_empty() {
        return Ok(());
    }
    // A notification quotes what was asked, and only says in its subject what it is about.
    let texts: Vec<String> = runs.iter().map(Uuid::to_string).collect();
    sqlx::query(
        "DELETE FROM notifications
         WHERE subject->>'run_id' = ANY ($1) OR (subject->>'kind' = 'run' AND subject->>'id' = ANY ($1))",
    )
    .bind(&texts)
    .execute(&mut **tx)
    .await
    .map_err(db_err)?;
    sqlx::query("DELETE FROM runs WHERE id = ANY ($1)")
        .bind(runs)
        .execute(&mut **tx)
        .await
        .map_err(db_err)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blank_offers_nothing_that_knows_the_person() {
        for tool in [
            "recall",
            "search_conversations",
            "find_files",
            "mail_search",
            "calendar_list_events",
            "find_contact",
            "read_bank",
            "read_health",
            "find_credentials",
            "list_tasks",
            "use_skill",
            "about_bragnan",
            "get_current_time",
            "an_app__its_tool",
            "read_file",
            "linked_files",
            "read_comments",
        ] {
            assert!(!Private::Blank.offers(tool, false), "{tool}");
        }
        assert!(Private::Blank.offers("read_file", true));
        assert!(Private::Blank.offers("web_search", false));
        assert!(Private::WithMemory.offers("recall", false));
        assert!(!Private::WithMemory.offers("remember", false));
    }

    #[test]
    fn its_names_come_back() {
        for p in [Private::WithMemory, Private::Blank] {
            assert_eq!(Private::parse(p.as_str()), Some(p));
        }
        assert_eq!(Private::parse("none"), None);
    }
}
