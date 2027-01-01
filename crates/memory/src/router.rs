//! Context router (M-002, ADR-0116).
//!
//! Decides which topic a new message belongs to:
//! 1. an explicit choice (the person picked a topic), a pinned topic, a `#tag`;
//! 2. a word or two seconds after the previous message, or a few words answering what the assistant
//!    asked: the current topic goes on;
//! 3. an [`Arbiter`] (a short question to the run's model) is given the message, what was just said
//!    and the likeliest topics: the one on screen, the current one, those whose title is written and
//!    those found by hybrid similarity (full-text + vectors). It picks one of them or a new topic;
//! 4. without an answer, the title written in the message, then the scores alone, with thresholds
//!    calibrated per embedding model (`bragnan eval calibrate`): a clear winner is attached, close
//!    candidates are ambiguous (the agent asks when it matters), no reliable link opens a new topic.
//!
//! The topic on screen and "new topic" are what the person had in mind, not orders: a request about
//! something else leaves the first, and one about a topic that exists joins it. What was done is
//! always said, and undone in one click. [`Filing`] says whether it is done, proposed or left alone.
//!
//! What the person moved by hand teaches it (ADR-0134, [`corrections`]): the arbiter is given the
//! corrections close to the request, several that agree decide when it does not answer, and a place
//! refused for something close is proposed instead of taken.

use bragnan_core::config::Filing;
use bragnan_core::error::Error;
use bragnan_db::{Scope, Tx, db_err, sqlx};
use serde::{Deserialize, Serialize};
use serde_json::json;
use time::OffsetDateTime;
use uuid::Uuid;

use bragnan_providers::BoxFuture;

use crate::contexts;
use crate::corrections::{self, Near, Refused};
use crate::embed::{EmbedKind, Embedder, cosine, from_sql, to_sql};

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Thresholds {
    /// Similarity at or above which a context is a reliable match.
    pub attach: f32,
    /// Below this, nothing is related (a new context unless the conversation just moved on).
    pub new_below: f32,
    /// Minimum lead of the best candidate over the second for an unambiguous match.
    pub margin: f32,
    /// A substantial message stays in the current topic only if it scores at least this against
    /// it. 0 keeps every message of a running conversation in its topic (the safe choice when
    /// scores cannot tell topics apart, e.g. words only).
    #[serde(default)]
    pub stay: f32,
}

impl Thresholds {
    /// Defaults per similarity scale. `bragnan eval calibrate` measures better ones on the
    /// instance's embedding model and stores them in `instance_settings.router_calibration`.
    pub fn default_for(model: Option<&str>) -> Self {
        match model {
            None => Self {
                attach: 0.25,
                new_below: 0.08,
                margin: 0.05,
                stay: 0.0,
            }, // lexical rank / (rank + 1)
            Some(m) if m.starts_with("test:hashed-bow") => Self {
                attach: 0.35,
                new_below: 0.15,
                margin: 0.05,
                stay: 0.0,
            },
            Some(m) if m.to_ascii_lowercase().contains("e5") => Self {
                attach: 0.84,
                new_below: 0.78,
                margin: 0.015,
                stay: 0.78,
            },
            // all-MiniLM-L6-v2: related English messages score lower than with E5. Measured with
            // `bragnan eval run --users 1 --calibrate` on seeds 7, 8, 9 and 11 (the same best values).
            Some(m) if m.to_ascii_lowercase().contains("minilm") => Self {
                attach: 0.75,
                new_below: 0.35,
                margin: 0.03,
                stay: 0.175,
            },
            Some(_) => Self {
                attach: 0.75,
                new_below: 0.55,
                margin: 0.03,
                stay: 0.55,
            },
        }
    }
}

/// Thresholds for the model: calibrated if available, else defaults.
pub async fn thresholds(tx: &mut Tx, model: Option<&str>) -> Result<Thresholds, Error> {
    let cal: Option<serde_json::Value> =
        sqlx::query_scalar("SELECT router_calibration FROM instance_settings LIMIT 1")
            .fetch_optional(&mut **tx)
            .await
            .map_err(db_err)?
            .flatten();
    let key = model.unwrap_or("lexical");
    Ok(cal
        .and_then(|c| c.get(key).cloned())
        .and_then(|v| serde_json::from_value(v).ok())
        .unwrap_or_else(|| Thresholds::default_for(model)))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum Decision {
    Explicit,
    Pinned,
    Mention,
    Continuation,
    Similar,
    Ambiguous,
    Recent,
    New,
    /// The scores left it open and the arbiter chose.
    Arbitrated,
    /// Nobody else said, and the person had filed close requests there by hand.
    Learned,
    /// An automation goes on in the topic of its own.
    Automation,
}

/// A topic the arbiter may choose.
#[derive(Debug, Clone, Serialize)]
pub struct Contender {
    pub id: Uuid,
    pub title: String,
    pub summary: Option<String>,
    /// The person's last words in it, the latest first: they say more than a title.
    pub recent: Vec<String>,
}

/// What the arbiter is asked.
#[derive(Debug, Clone, Default)]
pub struct Question {
    pub message: String,
    pub contenders: Vec<Contender>,
    /// The topic of the conversation so far, or of the request on screen.
    pub current: Option<Uuid>,
    /// The end of what the assistant last said in it: "and for two people?" answers something.
    pub last_answer: Option<String>,
    /// The person asked for a new topic.
    pub asked_new: bool,
    /// Close requests the person filed by hand.
    pub corrections: Vec<Near>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    Topic(Uuid),
    New,
}

/// Says which topic a message is about: a model, given the message and a few candidate topics. `None` when it cannot tell (no model, no answer in time, an answer outside the list).
pub trait Arbiter: Send + Sync {
    fn arbitrate<'a>(&'a self, question: &'a Question) -> BoxFuture<'a, Option<Verdict>>;
}

/// Topics the arbiter is shown at most, beside the current one.
pub const CONTENDERS: usize = 5;
/// The person's last messages of each, and how much of them.
const RECENT: i64 = 2;
const RECENT_CHARS: i32 = 160;
/// How much of the assistant's last words.
const ANSWER_CHARS: i32 = 400;

/// Whether the scores leave the choice open: close candidates, or a best candidate in the grey
/// zone between "unrelated" and "a reliable match". Pure, for tests and the evaluation.
pub fn unsure(scored: &[Candidate], th: Thresholds, decision: Decision) -> bool {
    match (decision, scored.first()) {
        (Decision::Ambiguous, _) => true,
        (Decision::New | Decision::Recent, Some(best)) => {
            best.score >= th.new_below && best.score < th.attach
        }
        _ => false,
    }
}

/// What the arbiter's verdict makes of the decision; an answer outside `contenders` is ignored.
pub fn apply_verdict(
    verdict: Option<Verdict>,
    contenders: &[Contender],
    scored: &[Candidate],
) -> Option<(Option<Uuid>, Decision, f32)> {
    let best = scored.first().map_or(0.0, |c| c.score);
    match verdict? {
        Verdict::New => Some((None, Decision::Arbitrated, best)),
        Verdict::Topic(id) if contenders.iter().any(|c| c.id == id) => {
            let score = scored.iter().find(|c| c.id == id).map_or(best, |c| c.score);
            Some((Some(id), Decision::Arbitrated, score))
        }
        Verdict::Topic(_) => None,
    }
}

/// The current topic, those of close corrections, those named in the message, and the best candidates. With `latest`, the places left go
/// to the topics used last: by words alone, a topic is not found by a message in other words or another language.
async fn contenders(
    tx: &mut Tx,
    current: Option<Uuid>,
    taught: &[Near],
    named: &[Uuid],
    scored: &[Candidate],
    latest: bool,
) -> Result<Vec<Contender>, Error> {
    let mut ids: Vec<Uuid> = Vec::new();
    let found = scored.iter().take(CONTENDERS).map(|c| c.id);
    let taught = taught.iter().flat_map(|n| {
        let no = match n.refused {
            Some(Refused::Topic(id)) => Some(id),
            _ => None,
        };
        [Some(n.topic), no].into_iter().flatten()
    });
    for id in current
        .into_iter()
        .chain(taught)
        .chain(named.iter().take(CONTENDERS).copied())
        .chain(found)
    {
        if !ids.contains(&id) {
            ids.push(id);
        }
    }
    if latest && ids.len() <= CONTENDERS {
        let more: Vec<Uuid> = sqlx::query_scalar(
            "SELECT id FROM contexts
              WHERE user_id = app_user() AND merged_into IS NULL AND archived_at IS NULL AND NOT id = ANY($1)
              ORDER BY last_active_at DESC, id LIMIT $2",
        )
        .bind(&ids)
        .bind((CONTENDERS + 1 - ids.len()) as i64)
        .fetch_all(&mut **tx)
        .await
        .map_err(db_err)?;
        ids.extend(more);
    }
    let rows: Vec<(Uuid, String, Option<String>, Vec<String>)> = sqlx::query_as(
        "SELECT c.id, c.title, c.summary,
                ARRAY(SELECT left(m.content, $3) FROM messages m
                       WHERE m.context_id = c.id AND m.role = 'user' AND NOT m.ephemeral
                       ORDER BY m.created_at DESC LIMIT $2)
         FROM contexts c
         WHERE c.id = ANY($1) AND c.user_id = app_user() AND c.merged_into IS NULL AND c.archived_at IS NULL",
    )
    .bind(&ids)
    .bind(RECENT)
    .bind(RECENT_CHARS)
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)?;
    Ok(ids
        .iter()
        .filter_map(|id| rows.iter().find(|r| r.0 == *id))
        .map(|(id, title, summary, recent)| Contender {
            id: *id,
            title: title.clone(),
            summary: summary.clone(),
            recent: recent.clone(),
        })
        .collect())
}

/// The end of the assistant's last answer in a topic.
async fn last_answer(tx: &mut Tx, topic: Uuid) -> Result<Option<String>, Error> {
    sqlx::query_scalar(
        "SELECT right(content, $2) FROM messages
         WHERE context_id = $1 AND role = 'agent' AND NOT ephemeral ORDER BY created_at DESC LIMIT 1",
    )
    .bind(topic)
    .bind(ANSWER_CHARS)
    .fetch_optional(&mut **tx)
    .await
    .map_err(db_err)
}

/// Whether a message can only go on with what was just said: a word or two ("yes", "go on"), or a few
/// that answer the assistant's question. "And my car?" is neither.
pub fn goes_on(text: &str, last_answer: Option<&str>) -> bool {
    let words = text.split_whitespace().count();
    let asks = |t: &str| {
        t.trim_end_matches(|c: char| !c.is_alphanumeric() && c != '?' && c != '？')
            .ends_with(['?', '？'])
    };
    !asks(text) && (words <= 2 || (words <= 6 && last_answer.is_some_and(asks)))
}

#[derive(Debug, Clone, Serialize)]
pub struct Candidate {
    pub id: Uuid,
    pub title: String,
    pub score: f32,
}

/// A topic, as it is said to the person.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Named {
    pub id: Uuid,
    pub title: String,
}

/// What the router would have done, where it only proposes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Proposed {
    /// `None`: a topic of its own.
    pub context_id: Option<Uuid>,
    pub title: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct Routed {
    pub context_id: Uuid,
    pub title: String,
    /// The topic it would have stayed in, when it was moved out of it.
    pub from: Option<Named>,
    pub proposed: Option<Proposed>,
    pub decision: Decision,
    pub confidence: f32,
    pub created: bool,
    /// The best candidates considered (for transparency and for asking).
    pub candidates: Vec<Candidate>,
    /// Ambiguous and consequential: the agent should ask which topic is meant.
    pub ask: bool,
    /// The person had filed a close request there by hand.
    pub learned: bool,
    /// It joined a topic there was, by itself. Not when it goes on with the one it was in, whoever said so
    /// and however long after: an answer to a question of the assistant has nothing to be told.
    pub joined: bool,
}

/// What a request nobody wrote belongs to, such as an automation: it has one topic, named after it.
#[derive(Debug, Clone, Default)]
pub struct Own {
    pub title: String,
    /// The topic it has already.
    pub topic: Option<Uuid>,
}

#[derive(Debug, Clone, Default)]
pub struct RouteInput {
    pub message_id: Uuid,
    pub conversation_id: Uuid,
    pub text: String,
    pub explicit_context: Option<Uuid>,
    /// It comes from an automation. Its `text` says what the automation is for, never what it found this time.
    pub own: Option<Own>,
    /// The topic of the request on screen: it stays there unless it is about something else.
    pub near: Option<Uuid>,
    /// The person asked for a new topic: one that exists is chosen only when it is the same subject.
    pub asked_new: bool,
    /// Someone wrote it to their assistant: worth a question to the arbiter each time. Otherwise (an
    /// automation) it is asked only where the scores hesitate.
    pub person: bool,
    pub filing: Filing,
    /// Whether what the person moved by hand counts: they can turn it off.
    pub learn: bool,
    /// The request may act on something (send, delete, buy...): ambiguity is worth a question.
    pub consequential: bool,
}

/// The topic of the person's last request, in whatever conversation, when it was a moment ago: a
/// message sent alone may still go on with it. The arbiter is told; nothing else follows from it.
async fn lately(tx: &mut Tx, input: &RouteInput) -> Result<Option<Uuid>, Error> {
    sqlx::query_scalar(
        "SELECT m.context_id FROM messages m JOIN runs r ON r.id = m.run_id AND r.trigger IN ('user', 'channel')
         WHERE m.user_id = app_user() AND m.role = 'user' AND m.id <> $1 AND m.context_id IS NOT NULL
           AND m.created_at > now() - interval '30 minutes'
         ORDER BY m.created_at DESC LIMIT 1",
    )
    .bind(input.message_id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(db_err)
}

/// Seconds since the previous user message of the conversation, and its context.
async fn previous(tx: &mut Tx, input: &RouteInput) -> Result<Option<(Uuid, i64)>, Error> {
    let row: Option<(Option<Uuid>, OffsetDateTime)> = sqlx::query_as(
        "SELECT context_id, created_at FROM messages
         WHERE conversation_id = $1 AND id <> $2 AND role = 'user'
         ORDER BY created_at DESC LIMIT 1",
    )
    .bind(input.conversation_id)
    .bind(input.message_id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(db_err)?;
    Ok(row.and_then(|(c, at)| c.map(|c| (c, (OffsetDateTime::now_utc() - at).whole_seconds()))))
}

/// The one topic a `#tag` names: an order, unlike a title that happens to be in a sentence.
fn tagged(text: &str, titles: &[(Uuid, String)]) -> Option<Uuid> {
    let tags: Vec<&str> = text.split_whitespace().filter(|w| w.starts_with('#')).collect();
    match mentioned(&tags.join(" # "), titles)[..] {
        [only] => Some(only.0),
        _ => None,
    }
}

/// Context titles mentioned in the text: `#tag` (spaces as `-` or `_`) or the exact title as a
/// phrase (titles of at least 4 characters).
pub fn mentioned<'a>(text: &str, titles: &'a [(Uuid, String)]) -> Vec<&'a (Uuid, String)> {
    let lower = text.to_lowercase();
    let tags: Vec<String> = lower
        .split_whitespace()
        .filter_map(|w| w.strip_prefix('#'))
        .map(|t| {
            t.trim_matches(|c: char| !c.is_alphanumeric())
                .replace(['-', '_'], " ")
        })
        .filter(|t| !t.is_empty())
        .collect();
    let bounded = |hay: &str, needle: &str| {
        hay.match_indices(needle).any(|(i, _)| {
            let before = hay[..i].chars().next_back().is_none_or(|c| !c.is_alphanumeric());
            let after = hay[i + needle.len()..]
                .chars()
                .next()
                .is_none_or(|c| !c.is_alphanumeric());
            before && after
        })
    };
    titles
        .iter()
        .filter(|(_, title)| {
            let t = title.to_lowercase();
            tags.contains(&t) || (t.chars().count() >= 4 && bounded(&lower, &t))
        })
        .collect()
}

/// Ranks candidates from lexical and vector scores; pure, for tests and the evaluation.
///
/// Staying in the current topic needs evidence: the message must still relate to it (its score
/// reaches `stay`). Short follow-ups ("and the oven?") never get here: they continue the
/// current topic before scoring. A substantial message that relates to nothing opens a new topic,
/// even mid-conversation.
pub fn decide(
    scored: &[Candidate],
    th: Thresholds,
    previous: Option<(Uuid, i64)>,
    consequential: bool,
) -> (Option<Uuid>, Decision, f32, bool) {
    let recent_prev = previous.filter(|(_, gap)| *gap < 30 * 60).map(|(c, _)| c);
    let prev_score = recent_prev
        .and_then(|p| scored.iter().find(|c| c.id == p))
        .map_or(0.0, |c| c.score);
    let best = scored.first();
    let second = scored.get(1).map(|c| c.score).unwrap_or(0.0);
    match best {
        Some(b) if b.score >= th.attach && b.score - second >= th.margin => {
            (Some(b.id), Decision::Similar, b.score, false)
        }
        Some(b) if b.score >= th.attach => {
            // Close call: stay in the current topic if it is one of the contenders.
            let pick = match recent_prev {
                Some(p) if scored.iter().take(2).any(|c| c.id == p) => p,
                _ => b.id,
            };
            (Some(pick), Decision::Ambiguous, b.score, consequential)
        }
        Some(b) => match recent_prev {
            Some(p) if prev_score >= th.stay => (Some(p), Decision::Recent, prev_score, false),
            _ => (None, Decision::New, b.score, false),
        },
        None => match recent_prev {
            Some(p) if th.stay <= 0.0 => (Some(p), Decision::Recent, 0.0, false),
            _ => (None, Decision::New, 0.0, false),
        },
    }
}

/// The model whose thresholds judge the scores: the embedder only when its vectors were used.
/// When it did not answer, the scores are lexical and the lexical thresholds apply (with the
/// embedder's, every message opened a topic of its own).
fn judged_by<'a>(method: Option<&'static str>, embedder: Option<&'a dyn Embedder>) -> Option<&'a str> {
    method.and(embedder.map(|e| e.model()))
}

/// The vector of the text to route, with its model; `None` without an embedder, or when it did not answer.
async fn vector_of(embedder: Option<&dyn Embedder>, text: &str) -> Option<(String, Vec<f32>)> {
    let e = embedder?;
    match e.embed(vec![text.to_string()], EmbedKind::Query).await {
        Ok(mut v) => v.pop().map(|v| (e.model().to_string(), v)),
        Err(err) => {
            tracing::warn!(error = %err.message, "routing embedding failed; lexical routing");
            None
        }
    }
}

async fn score(
    tx: &mut Tx,
    vector: Option<&(String, Vec<f32>)>,
    text: &str,
    config: &str,
) -> Result<(Vec<Candidate>, Option<&'static str>), Error> {
    let lexical: Vec<(Uuid, String, f32)> = sqlx::query_as(
        "WITH q AS (SELECT
             (SELECT coalesce(string_agg(quote_literal(l), ' | '), '')::tsquery
                FROM unnest(tsvector_to_array(to_tsvector($2::regconfig, $1))) l)
          || (SELECT coalesce(string_agg(quote_literal(l), ' | '), '')::tsquery
                FROM unnest(tsvector_to_array(to_tsvector('simple', $1))) l) AS query)
         SELECT c.id, c.title, ts_rank_cd(c.tsv, q.query, 32)::real
         FROM contexts c, q
         WHERE c.user_id = app_user() AND c.merged_into IS NULL AND c.archived_at IS NULL
           AND numnode(q.query) > 0 AND c.tsv @@ q.query
         ORDER BY 3 DESC, c.id LIMIT 10",
    )
    .bind(text)
    .bind(config)
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)?;

    let Some((model, v)) = vector else {
        let out = lexical
            .into_iter()
            .map(|(id, title, score)| Candidate { id, title, score })
            .collect();
        return Ok((out, None));
    };
    let dim = v.len();
    // Compared one by one, never through the approximate index: it filters after it has searched,
    // among everybody's vectors, and can miss the right topic. A person has few topics.
    let rows: Vec<(Uuid, String, String)> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "WITH mine AS MATERIALIZED (
             SELECT c.id, c.title, e.embedding FROM contexts c
               JOIN embeddings e ON e.target_id = c.id AND e.target_kind = 'context'
              WHERE c.user_id = app_user() AND c.merged_into IS NULL AND c.archived_at IS NULL
                AND e.model = $1 AND e.dim = {dim})
         SELECT id, title, embedding::text FROM mine
         ORDER BY embedding::vector({dim}) <=> $2::vector({dim}), id LIMIT 10"
    )))
    .bind(model)
    .bind(to_sql(v))
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)?;
    let mut out: Vec<Candidate> = rows
        .into_iter()
        .map(|(id, title, emb)| Candidate {
            id,
            title,
            score: cosine(v, &from_sql(&emb)),
        })
        .collect();
    // Lexical evidence breaks ties between close vector scores.
    for c in out.iter_mut() {
        if let Some((_, _, l)) = lexical.iter().find(|(id, _, _)| *id == c.id) {
            c.score += 0.02 * l;
        }
    }
    // A context matched lexically but without a vector yet still competes on its lexical score.
    for (id, title, l) in lexical {
        if !out.iter().any(|c| c.id == id) {
            out.push(Candidate {
                id,
                title,
                score: l.min(Thresholds::default_for(None).attach),
            });
        }
    }
    out.sort_by(|a, b| b.score.total_cmp(&a.score));
    Ok((out, Some("vector")))
}

/// Routes the message and attaches it. Creates a context when none fits.
pub async fn route(
    tx: &mut Tx,
    scope: Scope,
    embedder: Option<&dyn Embedder>,
    arbiter: Option<&dyn Arbiter>,
    input: &RouteInput,
) -> Result<Routed, Error> {
    let workspace_id: Uuid = sqlx::query_scalar("SELECT workspace_id FROM conversations WHERE id = $1")
        .bind(input.conversation_id)
        .fetch_one(&mut **tx)
        .await
        .map_err(db_err)?;
    let locale = crate::store::user_locale(tx).await?;
    let config = crate::store::text_config(&input.text, &locale);

    let titles: Vec<(Uuid, String)> = sqlx::query_as(
        "SELECT id, title FROM contexts WHERE user_id = app_user() AND merged_into IS NULL
         ORDER BY last_active_at DESC LIMIT 500",
    )
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)?;
    let title_of = |id: Uuid| titles.iter().find(|t| t.0 == id).map(|t| t.1.clone());
    let prev = previous(tx, input).await?;
    // What it goes on with if nothing says otherwise. The topic on screen counts as one spoken of now.
    let near = input.near.filter(|id| title_of(*id).is_some());
    let prev = near.map(|id| (id, 0)).or(prev).filter(|_| !input.asked_new);
    let current = prev.filter(|(_, gap)| *gap < 30 * 60).map(|(id, _)| id);

    let fixed: Option<(Uuid, Decision)> = if let Some(c) = input.explicit_context {
        Some((c, Decision::Explicit))
    } else if let Some(c) = input
        .own
        .as_ref()
        .and_then(|o| o.topic)
        .filter(|id| title_of(*id).is_some())
    {
        Some((c, Decision::Automation))
    } else {
        let pinned: Option<Uuid> = sqlx::query_scalar(
            "SELECT id FROM contexts WHERE pinned AND merged_into IS NULL AND user_id = app_user()
               AND id = coalesce($2, (SELECT context_id FROM conversations WHERE id = $1))",
        )
        .bind(input.conversation_id)
        .bind(near)
        .fetch_optional(&mut **tx)
        .await
        .map_err(db_err)?
        .filter(|_| !input.asked_new);
        pinned
            .map(|p| (p, Decision::Pinned))
            .or_else(|| tagged(&input.text, &titles).map(|c| (c, Decision::Mention)))
    };
    // Where it goes when nothing is filed by itself: with what is on screen, else on its own.
    let alone = || match current {
        Some(c) => (Some(c), Decision::Recent, 1.0, false, Vec::new()),
        None => (None, Decision::New, 1.0, false, Vec::new()),
    };
    let mut near: Vec<Near> = Vec::new();
    let ((mut chosen, mut decision, confidence, mut ask, candidates), judged) = match fixed {
        Some((c, d)) => ((Some(c), d, 1.0, false, Vec::new()), false),
        None if input.filing == Filing::Off => (alone(), false),
        None => {
            let said = match current {
                Some(c) => last_answer(tx, c).await?,
                None => None,
            };
            match prev.filter(|(_, gap)| *gap < 5 * 60 && goes_on(&input.text, said.as_deref())) {
                Some((p, _)) => ((Some(p), Decision::Continuation, 0.9, false, Vec::new()), false),
                None => {
                    let vector = vector_of(embedder, &input.text).await;
                    let (scored, method) = score(tx, vector.as_ref(), &input.text, config).await?;
                    let th = thresholds(tx, judged_by(method, embedder)).await?;
                    if input.learn {
                        near = corrections::near(tx, vector.as_ref(), th, &input.text, config).await?;
                    }
                    let named: Vec<Uuid> = mentioned(&input.text, &titles).iter().map(|t| t.0).collect();
                    let (mut c, mut d, mut conf, mut ask) = decide(&scored, th, prev, input.consequential);
                    // The person wants a new one: a few words in common are not enough to join another.
                    if input.asked_new {
                        (c, d, ask) = (None, Decision::New, false);
                    }
                    if let [only] = named[..] {
                        (c, d, conf, ask) = (Some(only), Decision::Mention, 1.0, false);
                    }
                    let open = unsure(&scored, th, d);
                    // What the person did by hand, when the arbiter says nothing: a habit, or a hint where
                    // the scores hesitate.
                    let taught = corrections::habit(&near)
                        .or_else(|| corrections::hint(&near).filter(|_| open))
                        .filter(|_| d != Decision::Mention && !input.asked_new);
                    if let Some(topic) = taught {
                        let sure = near.first().map_or(conf, |n| n.score);
                        (c, d, conf, ask) = (Some(topic), Decision::Learned, sure, false);
                    }
                    if let Some(arbiter) = arbiter.filter(|_| input.person || open) {
                        let about = match current {
                            Some(c) => Some(c),
                            None if input.person && !input.asked_new => lately(tx, input).await?,
                            None => None,
                        };
                        let last_answer = match about {
                            Some(c) if current.is_none() => last_answer(tx, c).await?,
                            _ => said,
                        };
                        let question = Question {
                            message: input.text.clone(),
                            contenders: contenders(tx, about, &near, &named, &scored, input.person).await?,
                            current: about,
                            last_answer,
                            asked_new: input.asked_new,
                            corrections: near.clone(),
                        };
                        // Nothing to choose from: the first topic, or the first after all were archived.
                        let verdict = if question.contenders.is_empty() {
                            None
                        } else {
                            arbiter.arbitrate(&question).await
                        };
                        if let Some((chosen, decision, score)) =
                            apply_verdict(verdict, &question.contenders, &scored)
                        {
                            (c, d, conf, ask) = (chosen, decision, score, false);
                        } else if let (true, None, Some(on_screen)) = (input.person, method, current)
                            && !matches!(d, Decision::Mention | Decision::Learned)
                        {
                            // No answer in time, and only words in common to judge by: "times" or "month" is no
                            // reason to leave what the person is looking at.
                            (c, d, conf, ask) = (Some(on_screen), Decision::Recent, 0.0, false);
                        }
                    }
                    // Named in the message: they mean that one, whatever was moved before.
                    if c.is_some_and(|c| named.contains(&c)) {
                        near.retain(|n| Some(n.topic) == c);
                    }
                    ((c, d, conf, ask, scored.into_iter().take(3).collect()), true)
                }
            }
        }
    };
    // Where it only proposes, the request goes where it would have gone, and the person is told.
    let mut proposed = None;
    // So it does with a place the person refused for something close. With nothing on screen, a topic of its
    // own is where it goes anyway: the topic they had chosen is what is proposed.
    let doubt = judged && corrections::refused(&near, chosen);
    let place = chosen.or_else(|| corrections::hint(&near).filter(|_| doubt && current.is_none()));
    if judged && (doubt || input.filing == Filing::Propose) && place != current {
        proposed = Some(Proposed {
            context_id: place,
            title: place
                .and_then(title_of)
                .unwrap_or_else(|| contexts::title_from(&input.text)),
        });
        (chosen, decision, _, ask, _) = alone();
    }
    let from = current
        .filter(|c| judged && chosen != Some(*c))
        .and_then(|id| title_of(id).map(|title| Named { id, title }));

    let (context_id, created) = match chosen {
        Some(c) => (c, false),
        None => {
            let ctx = contexts::create(
                tx,
                scope,
                workspace_id,
                &match &input.own {
                    Some(own) => own.title.clone(),
                    None => contexts::title_from(&input.text),
                },
                "topic",
                config,
                "system",
            )
            .await?;
            (ctx.id, true)
        }
    };
    let actor = if decision == Decision::Explicit {
        "user"
    } else {
        "system"
    };
    contexts::attach_message(
        tx,
        scope,
        input.message_id,
        context_id,
        actor,
        json!({ "decision": decision, "confidence": confidence, "candidates": candidates, "from": from }),
    )
    .await?;
    sqlx::query(
        "UPDATE conversations SET context_id = $2 WHERE id = $1
           AND (context_id IS NULL OR NOT EXISTS (SELECT 1 FROM contexts c WHERE c.id = conversations.context_id AND c.pinned))",
    )
    .bind(input.conversation_id)
    .bind(context_id)
    .execute(&mut **tx)
    .await
    .map_err(db_err)?;
    let title: String = sqlx::query_scalar("SELECT title FROM contexts WHERE id = $1")
        .bind(context_id)
        .fetch_one(&mut **tx)
        .await
        .map_err(db_err)?;
    let learned = near.iter().any(|n| n.close && n.topic == context_id);
    let joined = input.person
        && !created
        && from.is_none()
        && prev.is_none_or(|(id, _)| id != context_id)
        && !matches!(
            decision,
            Decision::Explicit | Decision::Pinned | Decision::Continuation | Decision::Recent
        );
    Ok(Routed {
        context_id,
        title,
        from,
        proposed,
        learned,
        joined,
        decision,
        confidence,
        created,
        candidates,
        ask,
    })
}

/// Routes a text that is not a message, such as an imported document (ADR-0056), by the same
/// rules after the conversation ones: a context it names, else hybrid similarity, else a new
/// context (named after `title`). The decision is recorded on the context; the caller keeps
/// where the text went.
pub async fn route_text(
    tx: &mut Tx,
    scope: Scope,
    embedder: Option<&dyn Embedder>,
    workspace_id: Uuid,
    title: &str,
    text: &str,
) -> Result<Routed, Error> {
    let locale = crate::store::user_locale(tx).await?;
    let config = crate::store::text_config(text, &locale);
    let titles: Vec<(Uuid, String)> = sqlx::query_as(
        "SELECT id, title FROM contexts WHERE user_id = app_user() AND merged_into IS NULL
         ORDER BY last_active_at DESC LIMIT 500",
    )
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)?;
    let hits = mentioned(text, &titles);
    let (chosen, decision, confidence, candidates) = if hits.len() == 1 {
        (Some(hits[0].0), Decision::Mention, 1.0, Vec::new())
    } else {
        let vector = vector_of(embedder, text).await;
        let (scored, method) = score(tx, vector.as_ref(), text, config).await?;
        let th = thresholds(tx, judged_by(method, embedder)).await?;
        let (c, d, conf, _) = decide(&scored, th, None, false);
        (c, d, conf, scored.into_iter().take(3).collect())
    };
    let (context_id, created) = match chosen {
        Some(c) => (c, false),
        None => {
            let ctx = contexts::create(
                tx,
                scope,
                workspace_id,
                &contexts::title_from(title),
                "topic",
                config,
                "system",
            )
            .await?;
            (ctx.id, true)
        }
    };
    contexts::record(
        tx,
        scope,
        context_id,
        "document_routed",
        "system",
        json!({ "title": title, "decision": decision, "confidence": confidence, "candidates": candidates }),
    )
    .await?;
    let title: String = sqlx::query_scalar("SELECT title FROM contexts WHERE id = $1")
        .bind(context_id)
        .fetch_one(&mut **tx)
        .await
        .map_err(db_err)?;
    Ok(Routed {
        context_id,
        title,
        from: None,
        proposed: None,
        decision,
        confidence,
        created,
        candidates,
        ask: false,
        learned: false,
        joined: false,
    })
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]
    use super::*;

    #[test]
    fn every_catalog_model_has_its_own_thresholds() {
        let generic = Thresholds::default_for(Some("some-other-model"));
        for m in &crate::local_models::Catalog::builtin().models {
            let t = Thresholds::default_for(Some(&format!("local:{}@{}", m.id, m.version)));
            assert_ne!(t, generic, "{} uses the generic thresholds", m.id);
        }
    }

    fn c(n: u128, score: f32) -> Candidate {
        Candidate {
            id: Uuid::from_u128(n),
            title: format!("c{n}"),
            score,
        }
    }

    const TH: Thresholds = Thresholds {
        attach: 0.8,
        new_below: 0.6,
        margin: 0.05,
        stay: 0.6,
    };

    #[test]
    fn clear_winner_is_attached() {
        let (id, d, _, ask) = decide(&[c(1, 0.9), c(2, 0.7)], TH, None, true);
        assert_eq!((id, d, ask), (Some(Uuid::from_u128(1)), Decision::Similar, false));
    }

    #[test]
    fn close_call_prefers_current_topic_and_asks_when_consequential() {
        let prev = Some((Uuid::from_u128(2), 60));
        let (id, d, _, ask) = decide(&[c(1, 0.86), c(2, 0.84)], TH, prev, true);
        assert_eq!(
            (id, d, ask),
            (Some(Uuid::from_u128(2)), Decision::Ambiguous, true)
        );
        let (_, _, _, ask) = decide(&[c(1, 0.86), c(2, 0.84)], TH, prev, false);
        assert!(!ask);
    }

    #[test]
    fn staying_in_the_current_topic_needs_evidence() {
        let prev = Some((Uuid::from_u128(5), 120));
        // Weakly related to the current topic: stay.
        let (id, d, _, _) = decide(&[c(1, 0.7), c(5, 0.65)], TH, prev, false);
        assert_eq!((id, d), (Some(Uuid::from_u128(5)), Decision::Recent));
        // Unrelated to everything, the current topic included: a new topic, even mid-conversation.
        let (id, d, _, _) = decide(&[c(1, 0.3), c(5, 0.2)], TH, prev, false);
        assert_eq!((id, d), (None, Decision::New));
        let (id, d, _, _) = decide(&[], TH, prev, false);
        assert_eq!((id, d), (None, Decision::New));
        let (id, d, _, _) = decide(&[c(1, 0.3)], TH, None, false);
        assert_eq!((id, d), (None, Decision::New));
        // With `stay` at 0 a running conversation keeps its topic.
        let always = Thresholds { stay: 0.0, ..TH };
        let (id, d, _, _) = decide(&[], always, prev, false);
        assert_eq!((id, d), (Some(Uuid::from_u128(5)), Decision::Recent));
    }

    #[test]
    fn mentions_by_tag_or_title() {
        let titles = vec![
            (Uuid::from_u128(1), "Kitchen renovation".to_string()),
            (Uuid::from_u128(2), "Tax".to_string()),
            (Uuid::from_u128(3), "Lisbon trip".to_string()),
        ];
        let ids = |t: &str| {
            mentioned(t, &titles)
                .iter()
                .map(|x| x.0.as_u128())
                .collect::<Vec<_>>()
        };
        assert_eq!(ids("about the kitchen renovation, the tiles"), vec![1]);
        assert_eq!(ids("#lisbon-trip flights?"), vec![3]);
        // Short titles need a tag; words inside other words do not count.
        assert!(ids("taxis are expensive").is_empty());
        assert_eq!(ids("#tax deadline"), vec![2]);
    }

    #[test]
    fn only_a_tag_is_an_order() {
        let titles = vec![
            (Uuid::from_u128(1), "Car".to_string()),
            (Uuid::from_u128(3), "Lisbon trip".to_string()),
        ];
        assert_eq!(tagged("#lisbon-trip flights?", &titles), Some(Uuid::from_u128(3)));
        assert_eq!(tagged("rent something for the Lisbon trip", &titles), None);
        assert_eq!(tagged("#car or #lisbon-trip", &titles), None);
    }

    #[test]
    fn few_words_go_on_only_when_they_cannot_be_about_something_else() {
        let asked = Some("Which dates suit you?");
        for (text, last, on) in [
            ("yes", None, true),
            ("go on", None, true),
            ("the second week of July", asked, true),
            ("the second week of July", Some("Here are three hotels."), false),
            ("and my car?", asked, false),
            ("Why?", None, false),
            ("change the tyres of my car next week", asked, false),
        ] {
            assert_eq!(goes_on(text, last), on, "{text}");
        }
    }

    #[test]
    fn the_arbiter_is_asked_only_when_the_scores_leave_it_open() {
        // Close candidates above `attach`.
        let close = [c(1, 0.9), c(2, 0.88)];
        let (_, d, _, _) = decide(&close, TH, None, false);
        assert!(unsure(&close, TH, d));
        // A clear winner, and nothing related at all, are not questions.
        let clear = [c(1, 0.95), c(2, 0.5)];
        let (_, d, _, _) = decide(&clear, TH, None, false);
        assert!(!unsure(&clear, TH, d));
        let unrelated = [c(1, 0.3)];
        let (_, d, _, _) = decide(&unrelated, TH, None, false);
        assert!(!unsure(&unrelated, TH, d));
        // Too weak to trust, too strong to ignore.
        let grey = [c(1, 0.7)];
        let (_, d, _, _) = decide(&grey, TH, None, false);
        assert_eq!(d, Decision::New);
        assert!(unsure(&grey, TH, d));
        // Explicit choices and mentions never get here.
        assert!(!unsure(&grey, TH, Decision::Mention));
    }

    #[test]
    fn the_verdict_is_kept_only_within_the_contenders() {
        let scored = [c(1, 0.9), c(2, 0.88)];
        let shown: Vec<Contender> = scored
            .iter()
            .map(|x| Contender {
                id: x.id,
                title: x.title.clone(),
                summary: None,
                recent: Vec::new(),
            })
            .collect();
        let two = Uuid::from_u128(2);
        assert_eq!(
            apply_verdict(Some(Verdict::Topic(two)), &shown, &scored),
            Some((Some(two), Decision::Arbitrated, 0.88))
        );
        assert_eq!(
            apply_verdict(Some(Verdict::New), &shown, &scored),
            Some((None, Decision::Arbitrated, 0.9))
        );
        // A topic it was not shown, or no answer: the router's own choice stays.
        assert_eq!(
            apply_verdict(Some(Verdict::Topic(Uuid::from_u128(9))), &shown, &scored),
            None
        );
        assert_eq!(apply_verdict(None, &shown, &scored), None);
    }
}
