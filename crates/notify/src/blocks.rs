//! What is often full (ADR-0142): counted each time someone waits for it, and told to administrators once.

use bragnan_core::access::Capability;
use bragnan_core::blocks::{Blocked, Kind, often};
use bragnan_core::error::Error;
use bragnan_db::{Db, db_err, sqlx};
use time::OffsetDateTime;

use crate::{New, Priority, notify_system, text};

/// Days before administrators hear again of the same limit.
const QUIET_DAYS: i32 = 30;

/// One kind that was full lately.
#[derive(Debug, Clone, PartialEq, Eq, sqlx::FromRow)]
pub struct Met {
    pub kind: String,
    pub since: OffsetDateTime,
    pub times: i32,
    pub last_at: OffsetDateTime,
    pub at_limit: Option<i32>,
    pub recommended: Option<i32>,
}

/// Someone waited for this, or was refused. Nothing that failed here holds the request back.
pub async fn met(db: &Db, blocked: &Blocked) {
    if !blocked.kind.ways().told {
        return;
    }
    if let Err(e) = count(db, blocked).await {
        tracing::warn!(error = %e, kind = blocked.kind.as_str(), "what is full could not be counted");
    }
}

async fn count(db: &Db, blocked: &Blocked) -> Result<(), Error> {
    let number = |n: Option<u32>| n.and_then(|n| i32::try_from(n).ok());
    let times: i32 = sqlx::query_scalar(
        "INSERT INTO blocks_met AS b (kind, at_limit, recommended) VALUES ($1, $2, $3)
         ON CONFLICT (kind) DO UPDATE SET
             times = CASE WHEN b.since < now() - interval '1 day' THEN 1 ELSE b.times + 1 END,
             since = CASE WHEN b.since < now() - interval '1 day' THEN now() ELSE b.since END,
             last_at = now(), at_limit = $2, recommended = $3
         RETURNING times",
    )
    .bind(blocked.kind.as_str())
    .bind(number(blocked.limit))
    .bind(number(blocked.recommended))
    .fetch_one(db.system())
    .await
    .map_err(db_err)?;
    if times < i32::try_from(often()).unwrap_or(i32::MAX) {
        return Ok(());
    }
    // Several workers may see it: the first one tells.
    let mine = sqlx::query(
        "UPDATE blocks_met SET told_at = now()
         WHERE kind = $1 AND (told_at IS NULL OR told_at < now() - make_interval(days => $2))",
    )
    .bind(blocked.kind.as_str())
    .bind(QUIET_DAYS)
    .execute(db.system())
    .await
    .map_err(db_err)?
    .rows_affected()
        > 0;
    if !mine {
        return Ok(());
    }
    for (id, locale) in bragnan_db::who_can(db.system(), Capability::Server, None).await? {
        let t = text::texts(&locale);
        let body = match blocked.kind {
            Kind::SandboxPrograms => t.limit_programs_body,
            Kind::SandboxWorkshops => t.limit_workshops_body,
            _ => t.limit_worker_body,
        };
        notify_system(
            db.system(),
            New {
                user_id: id,
                kind: "instance.limit_reached",
                title: t.limit_reached_title.to_owned(),
                body: Some(body.to_owned()),
                subject: serde_json::json!({ "kind": "health" }),
                priority: Priority::Normal,
                group_key: None,
                dedup_key: None,
            },
        )
        .await?;
    }
    Ok(())
}

/// What was full in the last week, the most often first.
pub async fn lately(db: &Db) -> Result<Vec<Met>, Error> {
    sqlx::query_as(
        "SELECT kind, since, times, last_at, at_limit, recommended FROM blocks_met
         WHERE last_at > now() - interval '7 days' ORDER BY times DESC, kind",
    )
    .fetch_all(db.system())
    .await
    .map_err(db_err)
}
