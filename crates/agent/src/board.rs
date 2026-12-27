//! The board (ADR-0094): the requests worth keeping in sight, as one card per topic, beside the
//! sphere. A question added to a topic joins its card; a card that waits for the person or still
//! works is always there; one that ended leaves some time after it was read, or when it is put
//! away. Nothing is deleted: the requests stay in the history and in Activity.

use std::collections::HashSet;

use bragnan_core::error::{Error, ErrorKind};
use bragnan_db::{Tx, db_err, sqlx};
use serde::Serialize;
use serde_json::Value;
use time::OffsetDateTime;
use uuid::Uuid;

use crate::events;
use crate::private::Private;
use crate::versions::{self, AGAIN, Among};

/// Cards given at once: those at work first, then the latest.
pub const PAGE: i64 = 40;
/// Cards given at most, to who goes down the list.
const MAX_CARDS: i64 = 400;
/// A time to keep the cards that never ends (`cards_hours`).
pub const FOREVER: i32 = 0;
/// Steps a card tells, the last ones.
const MAX_STEPS: usize = 40;
/// An answer nobody read leaves the board after this many days, unless cards are kept longer.
const UNREAD_DAYS: i32 = 30;
/// Requests of a topic listed at most, the latest ones.
const MAX_REQUESTS: i64 = 200;

/// The topic of a request, or its conversation until it is filed (always, in private mode).
pub(crate) const CARD: &str = "coalesce(r.context_id, r.conversation_id)";
/// What the person asked themselves, and what went on from there towards their goal: not helpers, automations or
/// other apps.
pub(crate) const ASKED: &str =
    "r.parent_run_id IS NULL AND r.trigger IN ('user', 'channel', 'request', 'goal')
    AND (NOT r.compared OR r.chosen_at IS NOT NULL)";
pub(crate) const LIVE: &str = "r.status IN ('queued', 'running', 'waiting_user', 'paused')";

/// Where a card is at.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum CardState {
    Queued,
    Running,
    /// It needs the person: an action to approve, the browser to take over, more at a limit.
    Waiting,
    Paused,
    /// It failed or stopped before its end: the person decides what comes next.
    Blocked,
    /// The person stopped it.
    Stopped,
    /// Answered, and not read yet.
    Unread,
    Done,
}

impl CardState {
    pub const ALL: [CardState; 8] = [
        CardState::Queued,
        CardState::Running,
        CardState::Waiting,
        CardState::Paused,
        CardState::Blocked,
        CardState::Stopped,
        CardState::Unread,
        CardState::Done,
    ];

    pub fn parse(s: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|state| state.as_str() == s)
    }

    pub fn as_str(self) -> &'static str {
        match self {
            CardState::Queued => "queued",
            CardState::Running => "running",
            CardState::Waiting => "waiting",
            CardState::Paused => "paused",
            CardState::Blocked => "blocked",
            CardState::Stopped => "stopped",
            CardState::Unread => "unread",
            CardState::Done => "done",
        }
    }

    fn of(status: &str, stopped_early: bool, gives_way: bool, seen: bool) -> Self {
        match status {
            // It lets an urgent request go first (ADR-0172): its turn comes by itself.
            "paused" if gives_way => CardState::Queued,
            "queued" => CardState::Queued,
            "running" => CardState::Running,
            "waiting_user" => CardState::Waiting,
            // Paused at a limit, it waits for the person to give it more (ADR-0098).
            "paused" if stopped_early => CardState::Waiting,
            "paused" => CardState::Paused,
            "cancelled" => CardState::Stopped,
            "failed" => CardState::Blocked,
            _ if stopped_early => CardState::Blocked,
            _ if seen => CardState::Done,
            _ => CardState::Unread,
        }
    }
}

#[derive(Debug, Clone, Serialize, sqlx::FromRow)]
pub struct CardStep {
    #[serde(skip)]
    pub run_id: Uuid,
    pub id: Uuid,
    pub kind: String,
    pub title: String,
    pub tool: Option<String>,
    pub status: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct Card {
    pub id: Uuid,
    pub context_id: Option<Uuid>,
    pub title: String,
    pub run_id: Uuid,
    pub conversation_id: Uuid,
    pub question: String,
    pub status: String,
    pub state: CardState,
    pub plan: Option<Value>,
    pub steps: Vec<CardStep>,
    /// How many requests the topic holds. The versions of one message count once.
    pub requests: i64,
    pub created_at: OffsetDateTime,
    pub finished_at: Option<OffsetDateTime>,
    /// When the topic was last asked about: the cards are in this order.
    pub asked_at: OffsetDateTime,
    /// A private conversation (ADR-0118): how it is private, and when its last message was sent.
    pub private: Option<(Private, OffsetDateTime)>,
}

#[derive(sqlx::FromRow)]
struct Row {
    card: Uuid,
    context_id: Option<Uuid>,
    title: Option<String>,
    run_id: Uuid,
    conversation_id: Uuid,
    question: String,
    status: String,
    stop_reason: Option<String>,
    gives_way: bool,
    seen: bool,
    plan: Option<Value>,
    requests: i64,
    created_at: OffsetDateTime,
    finished_at: Option<OffsetDateTime>,
    asked_at: OffsetDateTime,
    private: Option<String>,
    last_at: OffsetDateTime,
}

/// Which cards of the list: those after a moment, once the first ones were given.
#[derive(Debug, Clone, Copy)]
pub struct Part {
    /// Only topics last asked about before this, and not at work: those come first, whenever they were asked.
    pub before: Option<OffsetDateTime>,
    pub limit: i64,
    /// The private conversations that are still there too.
    pub private: bool,
}

impl Part {
    pub const FIRST: Part = Part {
        before: None,
        limit: PAGE,
        private: false,
    };
}

/// The spaces the person is in.
pub async fn spaces(tx: &mut Tx) -> Result<HashSet<Uuid>, Error> {
    let ids: Vec<Uuid> = sqlx::query_scalar("SELECT unnest(app_workspaces())")
        .fetch_all(&mut **tx)
        .await
        .map_err(db_err)?;
    Ok(ids.into_iter().collect())
}

/// The cards of the signed-in person, the topic asked about last first. A card shows the request of
/// its topic that matters now: the one that waits for them, else the one at work, else the last.
/// `keep_hours`: how long one that ended stays once read, [`FOREVER`] until it is put away.
pub async fn cards(tx: &mut Tx, keep_hours: i32, part: Part) -> Result<Vec<Card>, Error> {
    let rows = sqlx::query_as::<_, Row>(sqlx::AssertSqlSafe(format!(
        "WITH mine AS (
           SELECT {CARD} AS card, r.id, r.created_at, r.chosen_at, {LIVE} AS live, r.put_away_at, r.finished_at,
                  r.status::text AS status,
                  -- What came by a messaging app was read there.
                  coalesce(r.seen_at, CASE WHEN r.trigger = 'channel' THEN r.finished_at END) AS seen_at
           FROM runs r JOIN conversations v ON v.id = r.conversation_id AND v.archived_at IS NULL
                  -- Looking for a request leaves nothing to come back to (ADR-0119).
                  AND (v.private IS NULL OR ($5 AND v.forget_at IS NULL AND r.purpose IS NULL
                       AND r.interprets IS NULL AND v.space_id IS NULL))
           WHERE r.user_id = app_user() AND {ASKED} AND r.input_message_id IS NOT NULL
             AND ({LIVE} OR $2 = {FOREVER}
                  OR r.created_at > now() - greatest(make_interval(days => $1), make_interval(hours => $2)))
         ), shown AS (
           SELECT card, max(created_at) AS asked_at FROM mine GROUP BY card
           HAVING bool_or(live OR (put_away_at IS NULL AND (seen_at IS NULL OR $2 = {FOREVER}
                    OR greatest(seen_at, finished_at) > now() - make_interval(hours => $2))))
              AND ($4::timestamptz IS NULL OR (NOT bool_or(live) AND max(created_at) < $4))
           ORDER BY bool_or(live) DESC, max(created_at) DESC LIMIT $3
         ), lead AS (
           SELECT DISTINCT ON (card) card, id, asked_at, seen_at IS NOT NULL AS seen
           FROM shown JOIN mine USING (card)
           -- The last one, or the version of a message the person went back to since (ADR-0199).
           ORDER BY card, live DESC, status = 'waiting_user' DESC, greatest(created_at, chosen_at) DESC
         )
         SELECT l.card, r.context_id, c.title, r.id AS run_id, r.conversation_id,
                left(m.content, 300) AS question, r.status::text AS status, r.stop_reason,
                (r.gives_way_to IS NOT NULL OR r.waits_for IS NOT NULL) AS gives_way, l.seen, r.plan,
                CASE WHEN r.context_id IS NULL
                  THEN (SELECT count(*) FROM runs r WHERE r.conversation_id = l.card
                          AND r.context_id IS NULL AND {ASKED} AND NOT {AGAIN})
                  ELSE (SELECT count(*) FROM runs r WHERE r.context_id = l.card AND {ASKED} AND NOT {AGAIN})
                END AS requests,
                r.created_at, r.finished_at, l.asked_at, v.private, v.updated_at AS last_at
         FROM lead l JOIN runs r ON r.id = l.id JOIN conversations v ON v.id = r.conversation_id
         JOIN messages m ON m.id = r.input_message_id
         LEFT JOIN contexts c ON c.id = r.context_id
         ORDER BY l.asked_at DESC"
    )))
    .bind(UNREAD_DAYS)
    .bind(keep_hours)
    .bind(part.limit.clamp(1, MAX_CARDS))
    .bind(part.before)
    .bind(part.private)
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)?;
    let ids: Vec<Uuid> = rows.iter().map(|r| r.run_id).collect();
    let steps = sqlx::query_as::<_, CardStep>(
        "SELECT run_id, id, kind, title, tool, status::text AS status FROM run_steps
         WHERE run_id = ANY ($1) AND kind <> 'model' ORDER BY created_at, id",
    )
    .bind(&ids)
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)?;
    Ok(rows
        .into_iter()
        .map(|r| {
            let mut own: Vec<CardStep> = steps.iter().filter(|s| s.run_id == r.run_id).cloned().collect();
            own.drain(..own.len().saturating_sub(MAX_STEPS));
            Card {
                id: r.card,
                context_id: r.context_id,
                title: r
                    .title
                    .unwrap_or_else(|| bragnan_memory::contexts::title_from(&r.question)),
                run_id: r.run_id,
                conversation_id: r.conversation_id,
                state: CardState::of(&r.status, r.stop_reason.is_some(), r.gives_way, r.seen),
                question: r.question,
                status: r.status,
                plan: r.plan,
                steps: own,
                requests: r.requests,
                created_at: r.created_at,
                finished_at: r.finished_at,
                asked_at: r.asked_at,
                private: r
                    .private
                    .as_deref()
                    .and_then(Private::parse)
                    .map(|how| (how, r.last_at)),
            }
        })
        .collect())
}

/// The answer of a request was read: it and the ones before it in its topic are read. One still at
/// work has no answer to read yet: nothing changes.
pub async fn seen(tx: &mut Tx, run_id: Uuid) -> Result<(), Error> {
    let changed = sqlx::query(sqlx::AssertSqlSafe(format!(
        "UPDATE runs r SET seen_at = now()
         FROM (SELECT {CARD} AS card, r.created_at, r.finished_at FROM runs r WHERE r.id = $1) this
         WHERE {CARD} = this.card AND r.user_id = app_user() AND r.created_at <= this.created_at
           AND this.finished_at IS NOT NULL AND r.finished_at IS NOT NULL AND r.seen_at IS NULL"
    )))
    .bind(run_id)
    .execute(&mut **tx)
    .await
    .map_err(db_err)?
    .rows_affected();
    if changed > 0 {
        events::touch(tx, run_id).await?;
    }
    Ok(())
}

/// Takes a card off the board. One that still works or waits for the person stays.
pub async fn put_away(tx: &mut Tx, card: Uuid) -> Result<(), Error> {
    let live: Option<bool> = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
        "SELECT bool_or({LIVE}) FROM runs r WHERE {CARD} = $1 AND r.user_id = app_user() AND {ASKED}"
    )))
    .bind(card)
    .fetch_one(&mut **tx)
    .await
    .map_err(db_err)?;
    match live {
        None => return Err(Error::not_found()),
        Some(true) => {
            return Err(Error::new(
                ErrorKind::Conflict,
                "This request is not over yet: stop it first.",
            ));
        }
        Some(false) => {}
    }
    let changed: Vec<Uuid> = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
        "UPDATE runs r SET put_away_at = now(), seen_at = coalesce(r.seen_at, now())
         WHERE {CARD} = $1 AND r.user_id = app_user() AND r.put_away_at IS NULL RETURNING r.id"
    )))
    .bind(card)
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)?;
    if let Some(run) = changed.first() {
        events::touch(tx, *run).await?;
    }
    Ok(())
}

/// A request of a topic, to go from one to the next.
#[derive(Debug, Clone, Serialize, sqlx::FromRow)]
pub struct TopicRequest {
    /// When its message was asked in several wordings: the request of each version, itself among them, the first one
    /// first. Empty otherwise.
    #[sqlx(skip)]
    pub versions: Vec<Uuid>,
    pub run_id: Uuid,
    pub conversation_id: Uuid,
    pub question: String,
    pub status: String,
    pub created_at: OffsetDateTime,
}

#[derive(Debug, Clone, Serialize)]
pub struct Topic {
    pub context_id: Option<Uuid>,
    pub title: String,
    pub requests: Vec<TopicRequest>,
    /// There are older ones than these.
    pub more: bool,
}

/// The topic of a request and what was asked in it, oldest first: the latest ones, or those asked before the
/// request `before`. Of a message asked again in other words, the version the topic is at (ADR-0199), unless the request
/// is in another one: then that one.
pub async fn topic(tx: &mut Tx, run_id: Uuid, before: Option<Uuid>) -> Result<Topic, Error> {
    let run = crate::runs::get(tx, run_id).await?;
    let among = match run.context_id {
        Some(topic) => Among::Topic(topic),
        None => Among::Conversation(run.conversation_id),
    };
    let at = versions::at(tx, among, None).await?.flatten();
    let mut path = versions::path(tx, at).await?;
    if !path.holds(run.branch_id, run.created_at) {
        path = versions::path(tx, run.branch_id).await?;
    }
    let mut requests = sqlx::query_as::<_, TopicRequest>(sqlx::AssertSqlSafe(format!(
        "SELECT r.id AS run_id, r.conversation_id, left(m.content, 300) AS question, r.status::text AS status,
                r.created_at
         FROM runs r JOIN messages m ON m.id = r.input_message_id
         WHERE CASE WHEN $1::uuid IS NULL THEN r.conversation_id = $2 AND r.context_id IS NULL
                    ELSE r.context_id = $1 END
           AND r.user_id = app_user() AND ({ASKED} OR r.id = $7)
           AND ($4::uuid IS NULL OR (r.created_at, r.id) < (SELECT b.created_at, b.id FROM runs b WHERE b.id = $4))
           AND EXISTS (SELECT 1 FROM unnest($5::uuid[], $6::timestamptz[]) AS p(branch, until)
                       WHERE p.branch = coalesce(r.branch_id, '00000000-0000-0000-0000-000000000000')
                         AND (p.until IS NULL OR r.created_at < p.until))
         ORDER BY r.created_at DESC, r.id DESC LIMIT $3"
    )))
    .bind(run.context_id)
    .bind(run.conversation_id)
    .bind(MAX_REQUESTS + 1)
    .bind(before)
    .bind(path.branches)
    .bind(path.until)
    .bind(run_id)
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)?;
    let most = MAX_REQUESTS as usize;
    let more = requests.len() > most;
    requests.truncate(most);
    requests.reverse();
    let ids: Vec<Uuid> = requests.iter().map(|r| r.run_id).collect();
    let mut several = versions::of(tx, &ids).await?;
    for r in &mut requests {
        r.versions = several.remove(&r.run_id).unwrap_or_default();
    }
    let title: Option<String> = sqlx::query_scalar("SELECT title FROM contexts WHERE id = $1")
        .bind(run.context_id)
        .fetch_optional(&mut **tx)
        .await
        .map_err(db_err)?;
    let title = title.unwrap_or_else(|| {
        let first = requests.first().map_or("", |r| r.question.as_str());
        bragnan_memory::contexts::title_from(first)
    });
    Ok(Topic {
        context_id: run.context_id,
        title,
        requests,
        more,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn where_a_card_is_at() {
        let at = |status, early, seen| CardState::of(status, early, false, seen).as_str();
        assert_eq!(at("queued", false, false), "queued");
        assert_eq!(at("running", false, false), "running");
        assert_eq!(at("waiting_user", false, false), "waiting");
        assert_eq!(at("paused", false, false), "paused");
        assert_eq!(at("paused", true, false), "waiting");
        assert_eq!(CardState::of("paused", false, true, false), CardState::Queued);
        assert_eq!(at("succeeded", false, false), "unread");
        assert_eq!(at("succeeded", false, true), "done");
        // Stopped before its end or failed: read or not, something is left to decide.
        assert_eq!(at("succeeded", true, true), "blocked");
        assert_eq!(at("failed", false, true), "blocked");
        assert_eq!(at("cancelled", false, false), "stopped");
    }
}
