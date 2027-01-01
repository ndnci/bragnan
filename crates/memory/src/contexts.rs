//! Contexts: the topics, projects and threads the user's single conversation is made of.
//!
//! The user talks to one agent in one stream; in the background each message is attached to a
//! context (see [`crate::router`]). Contexts can be renamed, pinned, archived, merged and split, and
//! every such change, automatic or manual, is recorded in `context_events` so the history stays
//! transparent.

use bragnan_core::error::{Error, ErrorKind};
use bragnan_core::ids::new_id;
use bragnan_db::{Scope, Tx, db_err, sqlx};
use serde::Serialize;
use serde_json::{Value, json};
use time::OffsetDateTime;
use uuid::Uuid;

/// Words kept per context for lexical routing.
pub const KEYWORDS_CHARS: usize = 6000;

#[derive(Debug, Clone, Serialize, sqlx::FromRow, utoipa::ToSchema)]
pub struct Context {
    pub id: Uuid,
    pub workspace_id: Uuid,
    pub kind: String,
    pub title: String,
    pub summary: Option<String>,
    pub summary_stale: bool,
    pub pinned: bool,
    pub merged_into: Option<Uuid>,
    pub message_count: i32,
    pub memory_count: i64,
    /// The assistant follows instructions, or a model, of its own in it (ADR-0257).
    pub guided: bool,
    #[serde(with = "time::serde::rfc3339::option")]
    pub archived_at: Option<OffsetDateTime>,
    #[serde(with = "time::serde::rfc3339")]
    pub last_active_at: OffsetDateTime,
    #[serde(with = "time::serde::rfc3339")]
    pub created_at: OffsetDateTime,
}

const COLUMNS: &str = "c.id, c.workspace_id, c.kind::text AS kind, c.title, c.summary, c.summary_stale, c.pinned,
    c.merged_into, c.message_count,
    (SELECT count(*) FROM memory_items m WHERE m.context_id = c.id AND m.superseded_at IS NULL) AS memory_count,
    EXISTS (SELECT 1 FROM topic_guidance g WHERE g.context_id = c.id) AS guided,
    c.archived_at, c.last_active_at, c.created_at";

#[derive(Debug, Clone, Serialize, sqlx::FromRow, utoipa::ToSchema)]
pub struct ContextEvent {
    pub id: Uuid,
    pub context_id: Uuid,
    pub kind: String,
    pub actor: String,
    #[schema(value_type = Object)]
    pub details: Value,
    #[serde(with = "time::serde::rfc3339")]
    pub created_at: OffsetDateTime,
}

pub const KINDS: [&str; 5] = ["topic", "project", "person", "task", "session"];

fn clean_title(title: &str) -> Result<String, Error> {
    let t: String = title.split_whitespace().collect::<Vec<_>>().join(" ");
    if t.is_empty() {
        return Err(Error::field("title", "required"));
    }
    if t.chars().count() > 200 {
        return Err(Error::field("title", "too_long"));
    }
    Ok(t)
}

/// A short title from the first words of a message.
pub fn title_from(text: &str) -> String {
    let words: Vec<&str> = text
        .split_whitespace()
        .map(|w| w.trim_matches(|c: char| !c.is_alphanumeric() && c != '\'' && c != '-'))
        .filter(|w| !w.is_empty())
        .take(7)
        .collect();
    let mut t = words.join(" ");
    if t.is_empty() {
        t = "New topic".into();
    }
    let mut chars = t.chars();
    match chars.next() {
        // Georgian starts nothing with a capital: one alone is a mistake that few fonts draw.
        Some('\u{10d0}'..='\u{10ff}') | None => t,
        Some(f) => f.to_uppercase().collect::<String>() + chars.as_str(),
    }
}

pub async fn record(
    tx: &mut Tx,
    scope: Scope,
    context_id: Uuid,
    kind: &str,
    actor: &str,
    details: Value,
) -> Result<(), Error> {
    sqlx::query(
        "INSERT INTO context_events (id, tenant_id, user_id, context_id, kind, actor, details)
         VALUES ($1, $2, $3, $4, $5, $6, $7)",
    )
    .bind(new_id())
    .bind(scope.tenant_id)
    .bind(scope.user_id)
    .bind(context_id)
    .bind(kind)
    .bind(actor)
    .bind(details)
    .execute(&mut **tx)
    .await
    .map_err(db_err)?;
    Ok(())
}

pub async fn get(tx: &mut Tx, id: Uuid) -> Result<Context, Error> {
    sqlx::query_as::<_, Context>(sqlx::AssertSqlSafe(format!(
        "SELECT {COLUMNS} FROM contexts c WHERE c.id = $1"
    )))
    .bind(id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(db_err)?
    .ok_or_else(Error::not_found)
}

pub async fn list(tx: &mut Tx, include_archived: bool, limit: i64) -> Result<Vec<Context>, Error> {
    sqlx::query_as::<_, Context>(sqlx::AssertSqlSafe(format!(
        "SELECT {COLUMNS} FROM contexts c
         WHERE c.merged_into IS NULL AND ($1 OR c.archived_at IS NULL)
         ORDER BY c.pinned DESC, c.last_active_at DESC LIMIT $2"
    )))
    .bind(include_archived)
    .bind(limit.clamp(1, 500))
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)
}

pub async fn create(
    tx: &mut Tx,
    scope: Scope,
    workspace_id: Uuid,
    title: &str,
    kind: &str,
    lang: &str,
    actor: &str,
) -> Result<Context, Error> {
    let title = clean_title(title)?;
    if !KINDS.contains(&kind) {
        return Err(Error::field("kind", "invalid"));
    }
    let id = new_id();
    sqlx::query(
        "INSERT INTO contexts (id, tenant_id, workspace_id, user_id, kind, title, lang)
         VALUES ($1, $2, $3, $4, $5::context_kind, $6, $7::regconfig)",
    )
    .bind(id)
    .bind(scope.tenant_id)
    .bind(workspace_id)
    .bind(scope.user_id)
    .bind(kind)
    .bind(&title)
    .bind(lang)
    .execute(&mut **tx)
    .await
    .map_err(db_err)?;
    record(tx, scope, id, "created", actor, json!({ "title": title })).await?;
    get(tx, id).await
}

#[derive(Debug, Clone, Default)]
pub struct ContextPatch {
    pub title: Option<String>,
    pub kind: Option<String>,
    pub pinned: Option<bool>,
    pub archived: Option<bool>,
    pub summary: Option<Option<String>>,
}

/// Changes a context, asked by its owner on screen (`user`) or through their assistant (`agent`).
pub async fn update(
    tx: &mut Tx,
    scope: Scope,
    id: Uuid,
    p: ContextPatch,
    actor: &str,
) -> Result<Context, Error> {
    let cur = get(tx, id).await?;
    if cur.merged_into.is_some() {
        return Err(Error::new(
            ErrorKind::Conflict,
            "This topic was merged into another one.",
        ));
    }
    let title = p.title.as_deref().map(clean_title).transpose()?;
    if let Some(k) = &p.kind
        && !KINDS.contains(&k.as_str())
    {
        return Err(Error::field("kind", "invalid"));
    }
    if let Some(Some(s)) = &p.summary
        && s.chars().count() > 4000
    {
        return Err(Error::field("summary", "too_long"));
    }
    sqlx::query(
        "UPDATE contexts SET title = coalesce($2, title), kind = coalesce($3::context_kind, kind),
                pinned = coalesce($4, pinned),
                archived_at = CASE WHEN $5 IS NULL THEN archived_at WHEN $5 THEN coalesce(archived_at, now()) ELSE NULL END,
                summary = CASE WHEN $6 THEN $7 ELSE summary END,
                summary_stale = CASE WHEN $6 THEN false ELSE summary_stale END,
                updated_at = now()
         WHERE id = $1",
    )
    .bind(id)
    .bind(&title)
    .bind(&p.kind)
    .bind(p.pinned)
    .bind(p.archived)
    .bind(p.summary.is_some())
    .bind(p.summary.clone().flatten())
    .execute(&mut **tx)
    .await
    .map_err(db_err)?;
    if let Some(t) = title.filter(|t| *t != cur.title) {
        record(
            tx,
            scope,
            id,
            "renamed",
            actor,
            json!({ "from": cur.title, "to": t }),
        )
        .await?;
    }
    if let Some(a) = p.archived
        && a != cur.archived_at.is_some()
    {
        record(
            tx,
            scope,
            id,
            if a { "archived" } else { "restored" },
            actor,
            json!({}),
        )
        .await?;
    }
    get(tx, id).await
}

/// Gives a context a better title than `from`, unless somebody renamed it meanwhile. Returns whether
/// it changed.
pub async fn name(tx: &mut Tx, scope: Scope, id: Uuid, from: &str, to: &str) -> Result<bool, Error> {
    retitle(tx, scope, id, from, to, json!({ "from": from, "to": to })).await
}

/// The same, after a look at night (ADR-0297): that topic is then left alone for [`LEFT_ALONE_DAYS`] days.
pub async fn correct_title(tx: &mut Tx, scope: Scope, id: Uuid, from: &str, to: &str) -> Result<bool, Error> {
    let details = json!({ "from": from, "to": to, "by": "night" });
    retitle(tx, scope, id, from, to, details).await
}

async fn retitle(
    tx: &mut Tx,
    scope: Scope,
    id: Uuid,
    from: &str,
    to: &str,
    details: Value,
) -> Result<bool, Error> {
    let to = clean_title(to)?;
    let changed = sqlx::query(
        "UPDATE contexts SET title = $3, updated_at = now()
         WHERE id = $1 AND title = $2 AND title <> $3 AND merged_into IS NULL",
    )
    .bind(id)
    .bind(from)
    .bind(&to)
    .execute(&mut **tx)
    .await
    .map_err(db_err)?
    .rows_affected()
        > 0;
    if changed {
        record(tx, scope, id, "renamed", "system", details).await?;
    }
    Ok(changed)
}

/// A title that changes every night says nothing any more.
pub const LEFT_ALONE_DAYS: i32 = 30;
/// Topics of one look, and requests told of each.
const LOOKED_AT: i64 = 20;
const SAID: i64 = 6;

/// A topic the assistant named by itself, and what its requests say, the latest first.
#[derive(Debug, Clone, sqlx::FromRow)]
pub struct Named {
    pub id: Uuid,
    pub title: String,
    pub said: Vec<String>,
}

/// The topics used since `since` whose title nobody chose. A request of an automation counts by the name of the automation:
/// what its program found that day is not what it is about. A topic that has the name of an automation is right.
pub async fn named_by_itself(tx: &mut Tx, since: OffsetDateTime) -> Result<Vec<Named>, Error> {
    sqlx::query_as(
        "SELECT c.id, c.title,
                ARRAY(SELECT s.said FROM (
                        SELECT coalesce(a.name, left(m.content, 400)) AS said, max(m.created_at) AS at
                          FROM messages m LEFT JOIN runs r ON r.id = m.run_id LEFT JOIN automations a ON a.id = r.automation_id
                         WHERE m.context_id = c.id AND m.role = 'user' AND NOT m.ephemeral
                         GROUP BY 1 ORDER BY 2 DESC LIMIT $3) s ORDER BY s.at DESC) AS said
           FROM contexts c
          WHERE c.user_id = app_user() AND c.kind = 'topic' AND c.merged_into IS NULL AND c.archived_at IS NULL
            AND c.last_active_at > $1 AND c.message_count > 1
            AND EXISTS (SELECT 1 FROM context_events e WHERE e.context_id = c.id AND e.kind = 'created' AND e.actor = 'system')
            AND NOT EXISTS (SELECT 1 FROM context_events e WHERE e.context_id = c.id AND e.kind = 'renamed'
                  AND (e.actor <> 'system' OR (e.details->>'by' = 'night' AND e.created_at > now() - make_interval(days => $4))))
            AND NOT EXISTS (SELECT 1 FROM automations a WHERE a.user_id = app_user() AND a.name = c.title)
          ORDER BY c.last_active_at DESC LIMIT $2",
    )
    .bind(since)
    .bind(LOOKED_AT)
    .bind(SAID)
    .bind(LEFT_ALONE_DAYS)
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)
}

/// Removes a topic the assistant opened by itself, once the only request it was opened for left it:
/// nobody chose it, and nothing is in it.
pub async fn drop_if_empty(tx: &mut Tx, id: Uuid) -> Result<bool, Error> {
    let gone = sqlx::query(
        "DELETE FROM contexts c WHERE c.id = $1 AND NOT c.pinned AND c.merged_into IS NULL
           AND EXISTS (SELECT 1 FROM context_events e WHERE e.context_id = c.id AND e.kind = 'created' AND e.actor = 'system')
           AND NOT EXISTS (SELECT 1 FROM context_events e WHERE e.context_id = c.id AND e.kind = 'renamed' AND e.actor <> 'system')
           AND NOT EXISTS (SELECT 1 FROM contexts x WHERE x.merged_into = c.id)
           AND NOT EXISTS (SELECT 1 FROM messages x WHERE x.context_id = c.id)
           AND NOT EXISTS (SELECT 1 FROM runs x WHERE x.context_id = c.id)
           AND NOT EXISTS (SELECT 1 FROM memory_items x WHERE x.context_id = c.id)
           AND NOT EXISTS (SELECT 1 FROM sources x WHERE x.context_id = c.id)
           AND NOT EXISTS (SELECT 1 FROM entities x WHERE x.context_id = c.id)",
    )
    .bind(id)
    .execute(&mut **tx)
    .await
    .map_err(db_err)?
    .rows_affected();
    Ok(gone > 0)
}

/// Appends `text` to the context's routing words, keeping the most recent ones.
pub fn append_words(existing: &str, text: &str) -> String {
    let mut s = format!("{existing} {text}");
    if s.len() > KEYWORDS_CHARS {
        let mut cut = s.len() - KEYWORDS_CHARS;
        while !s.is_char_boundary(cut) {
            cut += 1;
        }
        // Start at a word boundary.
        let rest = &s[cut..];
        let skip = rest.find(' ').map(|i| i + 1).unwrap_or(0);
        s = rest[skip..].to_string();
    }
    s.trim().to_string()
}

/// Attaches a message to a context: counters, activity and routing words follow.
pub async fn attach_message(
    tx: &mut Tx,
    scope: Scope,
    message_id: Uuid,
    context_id: Uuid,
    actor: &str,
    details: Value,
) -> Result<(), Error> {
    let row: Option<(Option<Uuid>, String, String, bool)> =
        sqlx::query_as("SELECT context_id, content, role::text, ephemeral FROM messages WHERE id = $1")
            .bind(message_id)
            .fetch_optional(&mut **tx)
            .await
            .map_err(db_err)?;
    let Some((previous, content, role, ephemeral)) = row else {
        return Err(Error::not_found());
    };
    let target = get(tx, context_id).await?;
    if target.merged_into.is_some() {
        return Err(Error::new(
            ErrorKind::Conflict,
            "This topic was merged into another one.",
        ));
    }
    if previous == Some(context_id) {
        return Ok(());
    }
    sqlx::query("UPDATE messages SET context_id = $2 WHERE id = $1")
        .bind(message_id)
        .bind(context_id)
        .execute(&mut **tx)
        .await
        .map_err(db_err)?;
    // Only the user's own words describe the topic; private-mode messages are never kept.
    let words = if role == "user" && !ephemeral {
        content.chars().take(2000).collect::<String>()
    } else {
        String::new()
    };
    let keywords: String = sqlx::query_scalar("SELECT keywords FROM contexts WHERE id = $1")
        .bind(context_id)
        .fetch_one(&mut **tx)
        .await
        .map_err(db_err)?;
    sqlx::query(
        "UPDATE contexts SET message_count = message_count + 1, last_active_at = now(), keywords = $2,
                archived_at = NULL, updated_at = now()
         WHERE id = $1",
    )
    .bind(context_id)
    .bind(append_words(&keywords, &words))
    .execute(&mut **tx)
    .await
    .map_err(db_err)?;
    if let Some(p) = previous {
        sqlx::query("UPDATE contexts SET message_count = greatest(message_count - 1, 0) WHERE id = $1")
            .bind(p)
            .execute(&mut **tx)
            .await
            .map_err(db_err)?;
        rebuild_keywords(tx, p).await?;
    }
    let kind = if previous.is_some() || actor == "user" {
        "attached"
    } else {
        "routed"
    };
    let mut details = details;
    details["message_id"] = json!(message_id);
    if let Some(p) = previous {
        details["from_context_id"] = json!(p);
    }
    record(tx, scope, context_id, kind, actor, details).await?;
    Ok(())
}

/// Recomputes the routing words from the context's remaining user messages.
pub async fn rebuild_keywords(tx: &mut Tx, id: Uuid) -> Result<(), Error> {
    let texts: Vec<String> = sqlx::query_scalar(
        "SELECT left(content, 2000) FROM messages
         WHERE context_id = $1 AND role = 'user' AND NOT ephemeral ORDER BY created_at DESC LIMIT 40",
    )
    .bind(id)
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)?;
    let mut words = String::new();
    for t in texts.iter().rev() {
        words = append_words(&words, t);
    }
    let count: i64 = sqlx::query_scalar("SELECT count(*) FROM messages WHERE context_id = $1")
        .bind(id)
        .fetch_one(&mut **tx)
        .await
        .map_err(db_err)?;
    sqlx::query("UPDATE contexts SET keywords = $2, message_count = $3, updated_at = now() WHERE id = $1")
        .bind(id)
        .bind(words)
        .bind(count as i32)
        .execute(&mut **tx)
        .await
        .map_err(db_err)?;
    Ok(())
}

/// Moves everything from `from` into `into`; `from` stays as a pointer for history.
pub async fn merge(tx: &mut Tx, scope: Scope, from: Uuid, into: Uuid) -> Result<Context, Error> {
    if from == into {
        return Err(Error::field("into", "self"));
    }
    let a = get(tx, from).await?;
    let b = get(tx, into).await?;
    if a.merged_into.is_some() || b.merged_into.is_some() {
        return Err(Error::new(
            ErrorKind::Conflict,
            "One of these topics was already merged.",
        ));
    }
    for sql in [
        "UPDATE messages SET context_id = $2 WHERE context_id = $1",
        "UPDATE memory_items SET context_id = $2 WHERE context_id = $1",
        "UPDATE sources SET context_id = $2 WHERE context_id = $1",
        "UPDATE entities SET context_id = $2 WHERE context_id = $1",
        "UPDATE conversations SET context_id = $2 WHERE context_id = $1",
        // The cards of the home screen follow the requests.
        "UPDATE runs SET context_id = $2 WHERE context_id = $1",
    ] {
        sqlx::query(sql)
            .bind(from)
            .bind(into)
            .execute(&mut **tx)
            .await
            .map_err(db_err)?;
    }
    crate::corrections::merged(tx, from, into).await?;
    guidance_follows(tx, from, into).await?;
    sqlx::query(
        "UPDATE contexts SET merged_into = $2, message_count = 0, keywords = '', archived_at = now(), updated_at = now()
         WHERE id = $1",
    )
    .bind(from)
    .bind(into)
    .execute(&mut **tx)
    .await
    .map_err(db_err)?;
    sqlx::query(
        "UPDATE contexts SET summary_stale = true, last_active_at = greatest(last_active_at, $2), updated_at = now()
         WHERE id = $1",
    )
    .bind(into)
    .bind(a.last_active_at)
    .execute(&mut **tx)
    .await
    .map_err(db_err)?;
    rebuild_keywords(tx, into).await?;
    record(
        tx,
        scope,
        from,
        "merged",
        "user",
        json!({ "into": into, "into_title": b.title }),
    )
    .await?;
    record(
        tx,
        scope,
        into,
        "merged",
        "user",
        json!({ "from": from, "from_title": a.title }),
    )
    .await?;
    get(tx, into).await
}

/// What the assistant follows in a topic (ADR-0257) goes with it into the other one. Where both have instructions, both are
/// kept, one after the other, when there is room; those of the topic that stays come first, and its other settings hold.
async fn guidance_follows(tx: &mut Tx, from: Uuid, into: Uuid) -> Result<(), Error> {
    for sql in [
        "UPDATE topic_guidance SET context_id = $2, updated_at = now()
         WHERE context_id = $1 AND NOT EXISTS (SELECT 1 FROM topic_guidance WHERE context_id = $2)",
        "UPDATE topic_guidance b SET words = btrim(b.words || E'\\n\\n' || a.words, E'\\n'), updated_at = now()
         FROM topic_guidance a
         WHERE a.context_id = $1 AND b.context_id = $2 AND a.words <> '' AND a.words <> b.words
           AND char_length(a.words) + char_length(b.words) + 2 <= 4000",
    ] {
        sqlx::query(sql)
            .bind(from)
            .bind(into)
            .execute(&mut **tx)
            .await
            .map_err(db_err)?;
    }
    Ok(())
}

/// Moves the given messages (and what was learned from them) into a new context.
pub async fn split(
    tx: &mut Tx,
    scope: Scope,
    from: Uuid,
    message_ids: &[Uuid],
    title: &str,
) -> Result<Context, Error> {
    if message_ids.is_empty() || message_ids.len() > 1000 {
        return Err(Error::field("message_ids", "length"));
    }
    let src = get(tx, from).await?;
    let count: i64 =
        sqlx::query_scalar("SELECT count(*) FROM messages WHERE id = ANY($1) AND context_id = $2")
            .bind(message_ids)
            .bind(from)
            .fetch_one(&mut **tx)
            .await
            .map_err(db_err)?;
    if count as usize != message_ids.len() {
        return Err(Error::field("message_ids", "invalid"));
    }
    let lang: String = sqlx::query_scalar("SELECT lang::text FROM contexts WHERE id = $1")
        .bind(from)
        .fetch_one(&mut **tx)
        .await
        .map_err(db_err)?;
    let new = create(tx, scope, src.workspace_id, title, &src.kind, &lang, "user").await?;
    sqlx::query("UPDATE messages SET context_id = $2 WHERE id = ANY($1)")
        .bind(message_ids)
        .bind(new.id)
        .execute(&mut **tx)
        .await
        .map_err(db_err)?;
    for sql in [
        "UPDATE memory_items SET context_id = $2 WHERE message_id = ANY($1) AND context_id = $3",
        "UPDATE runs SET context_id = $2 WHERE input_message_id = ANY($1) AND context_id = $3",
    ] {
        sqlx::query(sql)
            .bind(message_ids)
            .bind(new.id)
            .bind(from)
            .execute(&mut **tx)
            .await
            .map_err(db_err)?;
    }
    rebuild_keywords(tx, from).await?;
    rebuild_keywords(tx, new.id).await?;
    sqlx::query("UPDATE contexts SET summary_stale = true, last_active_at = $2 WHERE id = $1")
        .bind(new.id)
        .bind(src.last_active_at)
        .execute(&mut **tx)
        .await
        .map_err(db_err)?;
    sqlx::query("UPDATE contexts SET summary_stale = true WHERE id = $1")
        .bind(from)
        .execute(&mut **tx)
        .await
        .map_err(db_err)?;
    record(
        tx,
        scope,
        from,
        "split",
        "user",
        json!({ "into": new.id, "messages": message_ids.len() }),
    )
    .await?;
    record(
        tx,
        scope,
        new.id,
        "split",
        "user",
        json!({ "from": from, "from_title": src.title }),
    )
    .await?;
    get(tx, new.id).await
}

pub async fn events(tx: &mut Tx, id: Uuid, limit: i64) -> Result<Vec<ContextEvent>, Error> {
    sqlx::query_as::<_, ContextEvent>(
        "SELECT id, context_id, kind, actor, details, created_at FROM context_events
         WHERE context_id = $1 ORDER BY created_at DESC LIMIT $2",
    )
    .bind(id)
    .bind(limit.clamp(1, 500))
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)
}

#[derive(Debug, Clone, Serialize, sqlx::FromRow, utoipa::ToSchema)]
pub struct ContextMessage {
    pub id: Uuid,
    pub role: String,
    pub content: String,
    #[serde(with = "time::serde::rfc3339")]
    pub created_at: OffsetDateTime,
}

pub async fn messages(tx: &mut Tx, id: Uuid, limit: i64) -> Result<Vec<ContextMessage>, Error> {
    let mut rows = sqlx::query_as::<_, ContextMessage>(
        "SELECT id, role::text AS role, content, created_at FROM messages
         WHERE context_id = $1 ORDER BY created_at DESC LIMIT $2",
    )
    .bind(id)
    .bind(limit.clamp(1, 500))
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)?;
    rows.reverse();
    Ok(rows)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]
    use super::*;

    #[test]
    fn titles_from_first_words() {
        assert_eq!(
            title_from("  plan my trip to Lisbon in may with Anna please"),
            "Plan my trip to Lisbon in may"
        );
        assert_eq!(title_from("?!"), "New topic");
        // No capital in a Georgian sentence.
        assert_eq!(
            title_from("\u{10d1}\u{10d0}\u{10e6}\u{10d8}?"),
            "\u{10d1}\u{10d0}\u{10e6}\u{10d8}"
        );
    }

    #[test]
    fn routing_words_stay_bounded_and_recent() {
        let mut w = String::new();
        for i in 0..2000 {
            w = append_words(&w, &format!("word{i}"));
        }
        assert!(w.len() <= KEYWORDS_CHARS);
        assert!(w.ends_with("word1999"));
        assert!(w.starts_with("word"));
    }
}
