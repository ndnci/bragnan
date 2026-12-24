//! What a person's own filing teaches (ADR-0134).
//!
//! A request moved to another topic by hand, or kept where it was when another topic was proposed, says
//! where this person draws the line between two close subjects. The router looks for the corrections
//! that are close to a new request: the arbiter is given them, several that agree decide when it does
//! not answer, and a place already refused for something close is proposed instead of taken.
//!
//! Only the topics are kept here: the words stay in the message, and go with it. The person sees the
//! list, removes what they like from it, and can turn all of it off.

use std::collections::HashSet;

use bragnan_core::error::Error;
use bragnan_core::ids::new_id;
use bragnan_db::{Scope, Tx, db_err, sqlx};
use serde::Serialize;
use time::OffsetDateTime;
use uuid::Uuid;

use crate::embed::to_sql;
use crate::router::Thresholds;

/// The latest ones kept for each person: habits change, and older ones say less.
pub const KEPT: i64 = 500;
/// How many the router looks at for one request.
pub const SHOWN: usize = 4;
/// How much of an earlier request the arbiter reads.
const WORDS_CHARS: i32 = 200;
/// Without vectors: the share of their words two requests have in common.
const CLOSE_WORDS: f32 = 0.5;
const NEAR_WORDS: f32 = 0.2;

/// Where a request had been put, or would have been, when the person decided otherwise.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refused {
    Topic(Uuid),
    /// A topic of its own.
    New,
}

/// One correction, as its owner sees it.
#[derive(Debug, Clone, Serialize, sqlx::FromRow, utoipa::ToSchema)]
#[schema(as = TopicCorrection)]
pub struct Correction {
    pub id: Uuid,
    /// The start of the request.
    pub request: String,
    /// The topic they want for it.
    pub context_id: Uuid,
    pub title: String,
    /// The topic they refused for it, while it exists.
    pub refused_title: Option<String>,
    /// They refused a topic of its own for it.
    pub refused_new: bool,
    #[serde(with = "time::serde::rfc3339")]
    #[schema(value_type = String, format = DateTime)]
    pub created_at: OffsetDateTime,
}

/// A correction close to a new request.
#[derive(Debug, Clone)]
pub struct Near {
    pub request: String,
    pub topic: Uuid,
    pub refused: Option<Refused>,
    pub score: f32,
    /// Close enough to count without a second opinion.
    pub close: bool,
}

/// Remembers where the person wants a request. A second move of the same request replaces the first,
/// but what they had refused stays refused, unless they came back to it.
pub async fn learn(
    tx: &mut Tx,
    scope: Scope,
    message_id: Uuid,
    topic: Uuid,
    refused: Option<Refused>,
) -> Result<(), Error> {
    let (refused_id, refused_new) = match refused {
        Some(Refused::Topic(id)) => (Some(id).filter(|id| *id != topic), false),
        Some(Refused::New) => (None, true),
        None => (None, false),
    };
    sqlx::query(
        "INSERT INTO topic_corrections AS t (id, tenant_id, user_id, message_id, context_id, refused_id, refused_new)
         VALUES ($1, $2, $3, $4, $5, $6, $7)
         ON CONFLICT (message_id) DO UPDATE
            SET context_id = $5, refused_id = nullif(coalesce(t.refused_id, $6), $5), created_at = now()",
    )
    .bind(new_id())
    .bind(scope.tenant_id)
    .bind(scope.user_id)
    .bind(message_id)
    .bind(topic)
    .bind(refused_id)
    .bind(refused_new)
    .execute(&mut **tx)
    .await
    .map_err(db_err)?;
    sqlx::query(
        "DELETE FROM topic_corrections WHERE user_id = app_user() AND id NOT IN (
             SELECT id FROM topic_corrections WHERE user_id = app_user()
             ORDER BY created_at DESC, id DESC LIMIT $1)",
    )
    .bind(KEPT)
    .execute(&mut **tx)
    .await
    .map_err(db_err)?;
    Ok(())
}

/// The request went elsewhere while nothing is learned: what it had taught is no longer true.
pub async fn outdated(tx: &mut Tx, message_id: Uuid, topic: Uuid) -> Result<(), Error> {
    sqlx::query("DELETE FROM topic_corrections WHERE message_id = $1 AND context_id <> $2")
        .bind(message_id)
        .bind(topic)
        .execute(&mut **tx)
        .await
        .map_err(db_err)?;
    Ok(())
}

/// Two topics became one: what drew a line between them says nothing any more, the rest follows.
pub async fn merged(tx: &mut Tx, from: Uuid, into: Uuid) -> Result<(), Error> {
    for sql in [
        "DELETE FROM topic_corrections
          WHERE (context_id = $1 AND refused_id = $2) OR (context_id = $2 AND refused_id = $1)",
        "UPDATE topic_corrections SET context_id = $2 WHERE context_id = $1",
        "UPDATE topic_corrections SET refused_id = $2 WHERE refused_id = $1",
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

pub async fn list(tx: &mut Tx) -> Result<Vec<Correction>, Error> {
    sqlx::query_as(
        "SELECT t.id, left(m.content, $1) AS request, c.id AS context_id, c.title,
                r.title AS refused_title, t.refused_new, t.created_at
           FROM topic_corrections t
           JOIN messages m ON m.id = t.message_id
           JOIN contexts c ON c.id = t.context_id
           LEFT JOIN contexts r ON r.id = t.refused_id
          WHERE t.user_id = app_user()
          ORDER BY t.created_at DESC, t.id DESC LIMIT $2",
    )
    .bind(WORDS_CHARS)
    .bind(KEPT)
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)
}

/// Forgets one of them, or all of them. The requests stay where they are.
pub async fn forget(tx: &mut Tx, one: Option<Uuid>) -> Result<u64, Error> {
    let gone =
        sqlx::query("DELETE FROM topic_corrections WHERE user_id = app_user() AND ($1 IS NULL OR id = $1)")
            .bind(one)
            .execute(&mut **tx)
            .await
            .map_err(db_err)?
            .rows_affected();
    Ok(gone)
}

/// The corrections closest to a request, the closest first: by meaning where both have a vector of the
/// same model, else by the words they have in common.
pub(crate) async fn near(
    tx: &mut Tx,
    vector: Option<&(String, Vec<f32>)>,
    th: Thresholds,
    text: &str,
    config: &str,
) -> Result<Vec<Near>, Error> {
    #[derive(sqlx::FromRow)]
    struct Row {
        request: String,
        context_id: Uuid,
        refused_id: Option<Uuid>,
        refused_new: bool,
        likeness: Option<f32>,
        words: Vec<String>,
    }
    let dim = vector.map_or(1, |(_, v)| v.len());
    let rows: Vec<Row> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT left(m.content, $1) AS request, t.context_id, t.refused_id, t.refused_new,
                (1 - (e.embedding::vector({dim}) <=> $2::vector({dim})))::real AS likeness,
                tsvector_to_array(to_tsvector($3::regconfig, left(m.content, 2000))) AS words
           FROM topic_corrections t
           JOIN messages m ON m.id = t.message_id
           JOIN contexts c ON c.id = t.context_id AND c.merged_into IS NULL AND c.archived_at IS NULL
           LEFT JOIN embeddings e ON e.target_kind = 'message' AND e.target_id = m.id
                AND e.model = $4 AND e.dim = {dim}
          WHERE t.user_id = app_user()
          ORDER BY t.created_at DESC, t.id DESC"
    )))
    .bind(WORDS_CHARS)
    .bind(vector.map(|(_, v)| to_sql(v)))
    .bind(config)
    .bind(vector.map(|(model, _)| model.as_str()))
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)?;
    if rows.is_empty() {
        return Ok(Vec::new());
    }
    let mine: Vec<String> =
        sqlx::query_scalar("SELECT tsvector_to_array(to_tsvector($1::regconfig, left($2, 2000)))")
            .bind(config)
            .bind(text)
            .fetch_one(&mut **tx)
            .await
            .map_err(db_err)?;
    let mut found: Vec<Near> = rows
        .into_iter()
        .filter_map(|r| {
            let (score, close, near) = match r.likeness {
                Some(s) => (s, s >= th.attach, s >= th.new_below),
                None => {
                    let s = shared(&mine, &r.words);
                    (s, s >= CLOSE_WORDS, s >= NEAR_WORDS)
                }
            };
            let refused = match (r.refused_id, r.refused_new) {
                (Some(id), _) => Some(Refused::Topic(id)),
                (None, true) => Some(Refused::New),
                (None, false) => None,
            };
            near.then_some(Near {
                request: r.request,
                topic: r.context_id,
                refused,
                score,
                close,
            })
        })
        .collect();
    // Stable: of two as close as each other, the latest is first.
    found.sort_by(|a, b| b.close.cmp(&a.close).then(b.score.total_cmp(&a.score)));
    found.truncate(SHOWN);
    Ok(found)
}

/// The share of their words two texts have in common.
pub fn shared(a: &[String], b: &[String]) -> f32 {
    let (a, b): (HashSet<_>, HashSet<_>) = (a.iter().collect(), b.iter().collect());
    let all = a.union(&b).count();
    if all == 0 {
        return 0.0;
    }
    a.intersection(&b).count() as f32 / all as f32
}

/// What the close corrections say when nothing else decides: a habit is the same topic chosen at least twice,
/// and no other one.
pub fn habit(near: &[Near]) -> Option<Uuid> {
    let mut close = near.iter().filter(|n| n.close).map(|n| n.topic);
    let first = close.next()?;
    let rest: Vec<Uuid> = close.collect();
    (!rest.is_empty() && rest.iter().all(|t| *t == first)).then_some(first)
}

/// The topic of the closest one: a hint, for when the scores hesitate.
pub fn hint(near: &[Near]) -> Option<Uuid> {
    near.first().filter(|n| n.close).map(|n| n.topic)
}

/// Whether the person already refused this place (`None`: a topic of its own) for something close, and never
/// chose it for something close.
pub fn refused(near: &[Near], place: Option<Uuid>) -> bool {
    let mut close = near.iter().filter(|n| n.close).peekable();
    let said_no = close.peek().is_some_and(|n| match (n.refused, place) {
        (Some(Refused::Topic(no)), Some(to)) => no == to,
        (Some(Refused::New), None) => true,
        _ => false,
    });
    said_no && !close.any(|n| Some(n.topic) == place)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn id(n: u128) -> Uuid {
        Uuid::from_u128(n)
    }

    fn close(topic: u128, refused: Option<Refused>) -> Near {
        Near {
            request: String::new(),
            topic: id(topic),
            refused,
            score: 0.9,
            close: true,
        }
    }

    fn far(topic: u128) -> Near {
        Near {
            close: false,
            score: 0.3,
            ..close(topic, None)
        }
    }

    #[test]
    fn a_habit_takes_two_that_agree() {
        assert_eq!(habit(&[]), None);
        assert_eq!(habit(&[close(1, None)]), None, "one alone is a hint");
        assert_eq!(hint(&[close(1, None)]), Some(id(1)));
        assert_eq!(habit(&[close(1, None), close(1, None)]), Some(id(1)));
        assert_eq!(habit(&[close(1, None), close(1, None), close(2, None)]), None);
        assert_eq!(habit(&[close(1, None), far(1)]), None);
        assert_eq!(hint(&[far(1)]), None);
    }

    #[test]
    fn a_place_refused_for_something_close_stays_refused() {
        let no = |t| Some(Refused::Topic(id(t)));
        let near = [close(1, no(2))];
        assert!(refused(&near, Some(id(2))));
        assert!(!refused(&near, Some(id(1))));
        assert!(!refused(&near, Some(id(3))));
        assert!(!refused(&near, None));
        assert!(refused(&[close(1, Some(Refused::New))], None));
        // Chosen since for something close: the line is elsewhere.
        assert!(!refused(&[close(1, no(2)), close(2, no(1))], Some(id(2))));
        // Too far to say anything.
        let away = Near {
            refused: no(2),
            ..far(1)
        };
        assert!(!refused(&[away], Some(id(2))));
    }

    #[test]
    fn words_in_common() {
        let words = |t: &str| t.split(' ').map(str::to_owned).collect::<Vec<_>>();
        assert!((shared(&words("cat eats fish"), &words("cat eats meat")) - 0.5).abs() < f32::EPSILON);
        assert!(shared(&[], &[]).abs() < f32::EPSILON);
    }
}
