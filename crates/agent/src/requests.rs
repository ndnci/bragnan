//! Every request of a person (ADR-0119): all their topics in one list, and looking for a request by its words,
//! or by what it was about, with the assistant.

use std::sync::{Arc, LazyLock};
use std::time::Duration;

use bragnan_core::error::Error;
use bragnan_db::{Tx, db_err, sqlx};
use bragnan_providers::BoxFuture;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use time::OffsetDateTime;
use uuid::Uuid;

use crate::board::{ASKED, CARD, CardState, LIVE};
use crate::tools::builtin::like_pattern;
use crate::tools::{Effect, Risk, Tool, ToolCtx, ToolDef, ToolError, ToolOutput};
use crate::versions::AGAIN;

pub const FIND_REQUESTS: &str = "find_requests";

/// Where a request that only looks for something looks (`runs.purpose`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Finding {
    /// Among the past requests (ADR-0119).
    Requests,
    /// In all of Bragnan: its screens and settings, and what the person has in it (ADR-0238).
    Everywhere,
}

impl Finding {
    pub fn purpose(self) -> &'static str {
        match self {
            Self::Requests => "find",
            Self::Everywhere => "find_anything",
        }
    }

    pub fn of(purpose: Option<&str>) -> Option<Self> {
        [Self::Requests, Self::Everywhere]
            .into_iter()
            .find(|f| purpose == Some(f.purpose()))
    }

    /// Its only tools: they read what this server holds, and nothing leaves it but what the model needs to answer.
    pub fn tools(self) -> &'static [&'static str] {
        match self {
            Self::Requests => &[FIND_REQUESTS, "search_conversations", "recall"],
            Self::Everywhere => &[
                "about_bragnan",
                "find_settings",
                FIND_REQUESTS,
                "search_conversations",
                "recall",
                "list_tasks",
                "list_goals",
                "list_reminders",
                "list_automations",
                "find_files",
                "list_tables",
                "list_pages",
                "find_rows",
            ],
        }
    }

    pub fn guide(self) -> &'static str {
        match self {
            Self::Requests => FINDING,
            Self::Everywhere => FINDING_ANYTHING,
        }
    }
}

/// How such a request answers: lines a screen can show as results.
const FINDING: &str = "\nThe user is looking for one of their past requests to you. Search for it with \
    find_requests, several times with other words when the first ones find little: synonyms, the other languages \
    they write in, a period when they give one. Then answer with the requests that fit, the best first, ten at \
    most, one per line and nothing else, exactly in this form:\n\
    - [title](/requests/ID): in one short sentence, why it fits, in the user's language\n\
    Use only identifiers that find_requests gave you. When nothing fits, say so in one sentence.";

/// The same for anything there is in Bragnan. The addresses are those of `contracts/app-routes.json`.
const FINDING_ANYTHING: &str = "\nThe user types in the search of Bragnan what they are looking for, in their own words, \
    often because they do not know what it is called. It may be a screen or a setting of Bragnan, something Bragnan \
    can do, or something of their own: a request, a task, a file, a table, an automation, what you remember. Look with \
    the tools that can hold it, about_bragnan and find_settings first when it is something to do or to change, and with \
    other words when the first ones find little: synonyms, English, the other languages they write in. Then answer \
    with what fits, the best first, eight at most, one per line and nothing else, exactly in this form:\n\
    - [title](address): in one short sentence, what they will find or do there, in the user's language\n\
    The address is the one a tool gave you, unchanged. For what has only an identifier, it is /requests/ID, /tasks/ID, \
    /files/ID or /automations/ID; for a memory, /memory. Never make up an address, and never one of another website. \
    Name screens and settings in the user's language. When something is off or missing here, its sentence says so and what \
    to do about it. Do not do what they describe, and do not offer to: they open it themselves. When nothing fits, say so \
    in one sentence.";

/// Words of a search looked for at most.
const MAX_WORDS: usize = 12;
const MAX_PAGE: i64 = 200;
/// An answer is searched this far, in characters.
const SEARCHED: i32 = 50_000;

/// Where a request is at, in SQL, as [`CardState`] says it (a test compares both).
const STATE: &str = "CASE r.status::text
      WHEN 'queued' THEN 'queued' WHEN 'running' THEN 'running' WHEN 'waiting_user' THEN 'waiting'
      WHEN 'paused' THEN CASE WHEN r.gives_way_to IS NOT NULL OR r.waits_for IS NOT NULL THEN 'queued'
                              WHEN r.stop_reason IS NULL THEN 'paused' ELSE 'waiting' END
      WHEN 'cancelled' THEN 'stopped' WHEN 'failed' THEN 'blocked'
      ELSE CASE WHEN r.stop_reason IS NOT NULL THEN 'blocked'
                WHEN r.seen_at IS NULL AND r.trigger <> 'channel' THEN 'unread' ELSE 'done' END END";
/// Requests a list may show: not those of private conversations, nor of what was put in the archive.
const LISTED: &str = "v.archived_at IS NULL AND v.private IS NULL AND r.input_message_id IS NOT NULL";

/// How the topics are sorted.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
#[schema(as = TopicSort)]
pub enum Sort {
    #[default]
    LastAsked,
    FirstAsked,
    Title,
    Requests,
    Tokens,
    Cost,
}

#[derive(Debug, Clone, Default)]
pub struct TopicsQuery {
    /// Only topics whose title or questions contain these words.
    pub search: Option<String>,
    /// Only topics at one of these states; all of them when empty.
    pub states: Vec<CardState>,
    pub sort: Sort,
    pub ascending: bool,
    pub offset: i64,
    pub limit: i64,
}

/// A topic, with the request that matters now: the one that waits for the person, else the one at work, else
/// the last.
#[derive(Debug, Clone, Serialize, sqlx::FromRow)]
pub struct Topic {
    pub id: Uuid,
    pub context_id: Option<Uuid>,
    pub title: String,
    pub run_id: Uuid,
    pub conversation_id: Uuid,
    pub question: String,
    pub state: String,
    pub requests: i64,
    /// Read and written by the models, helpers included.
    pub tokens: i64,
    /// What they cost, in millionths of the instance currency unit.
    pub cost_micros: i64,
    pub first_at: OffsetDateTime,
    pub asked_at: OffsetDateTime,
}

#[derive(Debug, Clone, Serialize)]
pub struct Topics {
    /// How many there are in all.
    pub total: i64,
    pub topics: Vec<Topic>,
}

/// The words of a search, each to be found whole or inside a longer one.
fn patterns(search: Option<&str>) -> Vec<String> {
    search
        .unwrap_or_default()
        .split_whitespace()
        .take(MAX_WORDS)
        .map(like_pattern)
        .collect()
}

/// Every topic of the signed-in person, whatever their cards beside the sphere show.
pub async fn topics(tx: &mut Tx, q: &TopicsQuery) -> Result<Topics, Error> {
    let sort = match q.sort {
        Sort::LastAsked => "asked_at",
        Sort::FirstAsked => "first_at",
        Sort::Title => "lower(title)",
        Sort::Requests => "requests",
        Sort::Tokens => "tokens",
        Sort::Cost => "cost_micros",
    };
    let way = if q.ascending { "ASC" } else { "DESC" };
    #[derive(sqlx::FromRow)]
    struct Row {
        #[sqlx(flatten)]
        topic: Topic,
        total: i64,
    }
    let of = |offset: i64, limit: i64| {
        sqlx::query_as::<_, Row>(sqlx::AssertSqlSafe(format!(
            "WITH mine AS (
               SELECT {CARD} AS id, r.context_id, r.id AS run_id, r.conversation_id, r.created_at, m.content,
                      {LIVE} AS live, r.status = 'waiting_user' AS waits, {STATE} AS state,
                      {AGAIN} AS again,
                      r.tokens_in + r.tokens_out + coalesce(h.tokens, 0) AS tokens,
                      r.cost_micros + coalesce(h.cost, 0) AS cost
               FROM runs r JOIN conversations v ON v.id = r.conversation_id
                    JOIN messages m ON m.id = r.input_message_id
                    -- Its helpers worked for it.
                    LEFT JOIN (SELECT parent_run_id, sum(tokens_in + tokens_out) AS tokens, sum(cost_micros) AS cost
                               FROM runs WHERE user_id = app_user() AND parent_run_id IS NOT NULL
                               GROUP BY parent_run_id) h ON h.parent_run_id = r.id
               WHERE r.user_id = app_user() AND {ASKED} AND {LISTED}
             ), told AS (
               SELECT id, count(*) FILTER (WHERE NOT again) AS requests, min(created_at) AS first_at, max(created_at) AS asked_at,
                      sum(tokens)::bigint AS tokens, sum(cost)::bigint AS cost_micros
               FROM mine GROUP BY id
             ), lead AS (
               SELECT DISTINCT ON (id) * FROM mine ORDER BY id, live DESC, waits DESC, created_at DESC
             ), topic AS (
               SELECT l.id, l.context_id,
                      coalesce(c.title, left(regexp_replace(l.content, '\\s+', ' ', 'g'), 80)) AS title,
                      l.run_id, l.conversation_id, left(l.content, 300) AS question, l.state,
                      t.requests, t.tokens, t.cost_micros, t.first_at, t.asked_at
               FROM lead l JOIN told t USING (id) LEFT JOIN contexts c ON c.id = l.context_id
             )
             SELECT *, count(*) OVER () AS total FROM topic t
             WHERE (cardinality($1::text[]) = 0 OR t.state = ANY ($1))
               AND NOT EXISTS (
                 SELECT 1 FROM unnest($2::text[]) p
                 WHERE NOT (t.title ILIKE p ESCAPE '\\' OR EXISTS (
                         SELECT 1 FROM mine q WHERE q.id = t.id AND q.content ILIKE p ESCAPE '\\')))
             ORDER BY {sort} {way}, id LIMIT $3 OFFSET $4"
        )))
        .bind(q.states.iter().map(|s| s.as_str().to_owned()).collect::<Vec<_>>())
        .bind(patterns(q.search.as_deref()))
        .bind(limit)
        .bind(offset)
    };
    let rows = of(q.offset.max(0), q.limit.clamp(1, MAX_PAGE))
        .fetch_all(&mut **tx)
        .await
        .map_err(db_err)?;
    // Past the end there is no line to say how many there are.
    let total = match rows.first() {
        Some(r) => r.total,
        None if q.offset > 0 => of(0, 1)
            .fetch_optional(&mut **tx)
            .await
            .map_err(db_err)?
            .map_or(0, |r| r.total),
        None => 0,
    };
    Ok(Topics {
        total,
        topics: rows.into_iter().map(|r| r.topic).collect(),
    })
}

#[derive(Debug, Clone, Default)]
pub struct Search {
    /// Every word has to be in the question, the answer or the title of the topic.
    pub words: String,
    /// Asked from this moment on.
    pub since: Option<OffsetDateTime>,
    /// Asked before this moment; also the way to the next page.
    pub before: Option<OffsetDateTime>,
    pub limit: i64,
}

/// A request found.
#[derive(Debug, Clone, Serialize, sqlx::FromRow)]
pub struct Found {
    pub run_id: Uuid,
    pub conversation_id: Uuid,
    pub context_id: Option<Uuid>,
    /// The title of its topic.
    pub title: Option<String>,
    pub question: String,
    pub state: String,
    /// The part of the answer, or of the question, around the first word found.
    pub excerpt: String,
    pub created_at: OffsetDateTime,
}

const FOUND: &str =
    "r.id AS run_id, r.conversation_id, r.context_id, c.title, left(m.content, 300) AS question";
const FROM: &str = "runs r JOIN conversations v ON v.id = r.conversation_id
      JOIN messages m ON m.id = r.input_message_id LEFT JOIN contexts c ON c.id = r.context_id
      LEFT JOIN LATERAL (SELECT left(a.content, 50000) AS content FROM messages a
                          WHERE a.run_id = r.id AND a.role = 'agent' ORDER BY a.created_at DESC LIMIT 1) a ON true";

/// The requests that hold every word, the last asked first.
pub async fn search(tx: &mut Tx, s: &Search) -> Result<Vec<Found>, Error> {
    let words: Vec<String> = s
        .words
        .split_whitespace()
        .take(MAX_WORDS)
        .map(str::to_owned)
        .collect();
    if words.is_empty() {
        return Ok(Vec::new());
    }
    let mut found = sqlx::query_as::<_, Found>(sqlx::AssertSqlSafe(format!(
        "SELECT {FOUND}, {STATE} AS state, r.created_at,
                CASE WHEN a.content ILIKE ($1::text[])[1] ESCAPE '\\' THEN a.content ELSE left(m.content, $5) END AS excerpt
         FROM {FROM}
         WHERE r.user_id = app_user() AND {ASKED} AND {LISTED}
           AND ($2::timestamptz IS NULL OR r.created_at >= $2)
           AND ($3::timestamptz IS NULL OR r.created_at < $3)
           AND NOT EXISTS (SELECT 1 FROM unnest($1::text[]) p
                 WHERE NOT (m.content ILIKE p ESCAPE '\\' OR coalesce(a.content, '') ILIKE p ESCAPE '\\'
                            OR coalesce(c.title, '') ILIKE p ESCAPE '\\'))
         ORDER BY r.created_at DESC LIMIT $4"
    )))
    .bind(patterns(Some(&s.words)))
    .bind(s.since)
    .bind(s.before)
    .bind(s.limit.clamp(1, 100))
    .bind(SEARCHED)
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)?;
    for f in &mut found {
        f.excerpt = around(&f.excerpt, &words);
    }
    Ok(found)
}

/// The requests that messages belong to, in the order of the messages.
async fn of_messages(
    tx: &mut Tx,
    messages: &[Uuid],
    since: Option<OffsetDateTime>,
    before: Option<OffsetDateTime>,
) -> Result<Vec<Found>, Error> {
    let mut found = sqlx::query_as::<_, Found>(sqlx::AssertSqlSafe(format!(
        "SELECT * FROM (
           SELECT DISTINCT ON (r.id) {FOUND}, {STATE} AS state, r.created_at, left(h.content, 2000) AS excerpt,
                  o.at
           FROM unnest($1::uuid[]) WITH ORDINALITY AS o(id, at) JOIN messages h ON h.id = o.id
                JOIN {FROM} ON r.id = h.run_id
           WHERE r.user_id = app_user() AND {ASKED} AND {LISTED}
             AND ($2::timestamptz IS NULL OR r.created_at >= $2)
             AND ($3::timestamptz IS NULL OR r.created_at < $3)
           ORDER BY r.id, o.at) found ORDER BY at"
    )))
    .bind(messages)
    .bind(since)
    .bind(before)
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)?;
    for f in &mut found {
        f.excerpt = around(&f.excerpt, &[]);
    }
    Ok(found)
}

/// A line of the text around the first of the words it holds, on one line.
fn around(text: &str, words: &[String]) -> String {
    const BEFORE: usize = 60;
    const LENGTH: usize = 240;
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let chars: Vec<char> = text.chars().collect();
    let low: Vec<char> = chars
        .iter()
        .map(|c| c.to_lowercase().next().unwrap_or(*c))
        .collect();
    let at = words
        .iter()
        .filter_map(|w| {
            let w: Vec<char> = w.chars().map(|c| c.to_lowercase().next().unwrap_or(c)).collect();
            low.windows(w.len().max(1)).position(|p| p == w)
        })
        .min()
        .unwrap_or(0);
    // From the beginning of a word, when there is one near.
    let from = at.saturating_sub(BEFORE);
    let start = if from == 0 {
        0
    } else {
        (from..at).find(|i| chars[i - 1] == ' ').unwrap_or(from)
    };
    let end = (start + LENGTH).min(chars.len());
    let line: String = chars[start..end].iter().collect();
    format!(
        "{}{}{}",
        if start > 0 { "…" } else { "" },
        line.trim(),
        if end < chars.len() { "…" } else { "" }
    )
}

// ── find_requests ────────────────────────────────────────────────────────────

pub fn all() -> Vec<Arc<dyn Tool>> {
    vec![Arc::new(FindRequests)]
}

struct FindRequests;

static FIND_REQUESTS_DEF: LazyLock<ToolDef> = LazyLock::new(|| ToolDef {
    name: FIND_REQUESTS,
    title: "Find past requests",
    description: "Finds the requests the user made to you, by words and by meaning, over any period: what \
                  they asked, its topic, its state, its date and the link that opens it. For \"what did I ask \
                  you about…\", \"find the request where…\". Give the link as [title](/requests/ID).",
    parameters: json!({
        "type": "object",
        "properties": {
            "query": { "type": "string", "minLength": 1, "maxLength": 200, "description": "A few words." },
            "since": { "type": "string", "format": "date", "description": "Asked on this day or later." },
            "until": { "type": "string", "format": "date", "description": "Asked on this day or before." },
            "limit": { "type": "integer", "minimum": 1, "maximum": 30 }
        },
        "required": ["query"],
        "additionalProperties": false
    }),
    effect: Effect::Read,
    risk: Risk::Low,
    timeout: Duration::from_secs(15),
    internal: false,
    core: false,
});

/// The start of a day, in UTC: a search does not need better.
fn day(args: &Value, key: &str) -> Result<Option<OffsetDateTime>, ToolError> {
    let Some(text) = args.get(key).and_then(Value::as_str).filter(|s| !s.is_empty()) else {
        return Ok(None);
    };
    time::Date::parse(text, &time::format_description::well_known::Iso8601::DATE)
        .map(|d| Some(d.midnight().assume_utc()))
        .map_err(|_| ToolError::Invalid(format!("{key} must be a date such as 2026-03-31.")))
}

impl Tool for FindRequests {
    fn def(&self) -> &ToolDef {
        &FIND_REQUESTS_DEF
    }

    fn call(&self, ctx: ToolCtx, args: Value) -> BoxFuture<'_, Result<ToolOutput, ToolError>> {
        Box::pin(async move {
            let words = args
                .get("query")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .trim()
                .to_owned();
            let limit = args
                .get("limit")
                .and_then(Value::as_i64)
                .unwrap_or(12)
                .clamp(1, 30);
            let since = day(&args, "since")?;
            let before = day(&args, "until")?.map(|d| d + time::Duration::days(1));
            let mut tx = ctx.db.scoped(ctx.scope).await?;
            let mut found = search(
                &mut tx,
                &Search {
                    words: words.clone(),
                    since,
                    before,
                    limit,
                },
            )
            .await?;
            // Then what says the same with other words.
            let near = bragnan_memory::search::messages(
                &mut tx,
                ctx.embedder.as_deref(),
                &words,
                Some(ctx.run_id),
                40,
            )
            .await?;
            let ids: Vec<Uuid> = near.iter().map(|m| m.id).collect();
            for f in of_messages(&mut tx, &ids, since, before).await? {
                if found.len() < limit as usize && !found.iter().any(|g| g.run_id == f.run_id) {
                    found.push(f);
                }
            }
            tx.commit().await.map_err(db_err)?;
            found.retain(|f| f.run_id != ctx.run_id);
            let lines: Vec<String> = found
                .iter()
                .map(|f| {
                    format!(
                        "- /requests/{} ({}, {}{}): {}\n  {}",
                        f.run_id,
                        f.created_at.date(),
                        f.state,
                        f.title
                            .as_deref()
                            .map(|t| format!(", topic “{t}”"))
                            .unwrap_or_default(),
                        around(&f.question, &[]),
                        f.excerpt
                    )
                })
                .collect();
            Ok(ToolOutput {
                content: if lines.is_empty() {
                    format!("No past request is about “{words}”.")
                } else {
                    lines.join("\n")
                },
                summary: said!("Looked for past requests: {n} found.", n = lines.len()),
                subject: None,
            })
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_excerpt_is_cut_around_the_word_found() {
        let long = format!(
            "{} The Tyres\nof the car {}",
            "word ".repeat(60),
            "more ".repeat(60)
        );
        let cut = around(&long, &["tyres".into()]);
        assert!(cut.contains("The Tyres of the car"), "{cut}");
        assert!(cut.starts_with('…') && cut.ends_with('…'));
        assert!(cut.chars().count() <= 242);
        // Never from the middle of a word.
        let cut = around(&format!("{} tyres", "abcdefgh ".repeat(20)), &["tyres".into()]);
        assert!(cut.starts_with("…abcdefgh "), "{cut}");
        assert_eq!(around("İ, Été", &["été".into()]), "İ, Été");
        assert_eq!(around("short", &["absent".into()]), "short");
        assert_eq!(around("", &["a".into()]), "");
    }
}
