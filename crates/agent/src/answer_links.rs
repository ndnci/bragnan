//! Links that show an answer, or the whole conversation it is in, to someone without an account (ADR-0158).
//!
//! - What a link shows is a copy, made when the link is: the questions and the answers, in their words. Neither the
//!   steps, nor the files, nor what is asked later. A request that is deleted leaves every copy (a trigger on `runs`).
//! - Only the SHA-256 of its token is stored: the token is shown once. Stopping a link deletes it with its copy.
//! - It opens as long as the person who made it is here and may share this way.

use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD as B64};
use bragnan_core::error::{Error, ErrorKind, FieldError};
use bragnan_db::{Tx, db_err, sqlx};
use bragnan_views::Words;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use sqlx::{PgPool, types::Json};
use time::{Duration, OffsetDateTime};
use uuid::Uuid;

use crate::{board::ASKED, runs, versions};

const TOKEN_PREFIX: &str = "bal_";
/// The longest a link opens.
pub const MAX_DAYS: i64 = 90;
/// The last ones of a conversation that is longer.
pub const MAX_EXCHANGES: i64 = 100;
/// Links of a person that open, at once.
const MAX_LINKS: i64 = 200;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Exchange {
    pub question: String,
    pub answer: String,
}

/// A link, for the person who made it.
#[derive(Debug, Clone, sqlx::FromRow)]
pub struct Link {
    pub id: Uuid,
    pub run_id: Uuid,
    pub title: String,
    /// How many questions and answers it shows.
    pub exchanges: i32,
    /// How many times it was opened.
    pub opened: i32,
    pub expires_at: OffsetDateTime,
    pub created_at: OffsetDateTime,
}

/// What someone who has a link sees.
#[derive(Debug, Clone, sqlx::FromRow)]
pub struct Shown {
    pub title: String,
    /// The language it was made in.
    pub locale: String,
    pub exchanges: Json<Vec<Exchange>>,
    pub expires_at: OffsetDateTime,
    pub created_at: OffsetDateTime,
}

#[derive(Debug, Clone, Copy)]
pub struct NewLink {
    /// The whole conversation, rather than this answer alone.
    pub whole: bool,
    pub expires_in_hours: i64,
}

fn hash(token: &str) -> Vec<u8> {
    Sha256::digest(token.as_bytes()).to_vec()
}

const COLUMNS: &str =
    "id, run_id, title, jsonb_array_length(exchanges) AS exchanges, opened, expires_at, created_at";

/// Makes a link to the answer of the request `run`; its token is given once.
pub async fn create(
    tx: &mut Tx,
    run: Uuid,
    new: NewLink,
    words: &Words,
    now: OffsetDateTime,
) -> Result<(Link, String), Error> {
    if !(1..=MAX_DAYS * 24).contains(&new.expires_in_hours) {
        return Err(Error::field("expires_in_hours", "out_of_range"));
    }
    let run = runs::get(tx, run).await?;
    // What is not kept is not shown to others either: the copy would outlive it.
    let (private, locale): (bool, String) = sqlx::query_as(
        "SELECT c.private IS NOT NULL OR i.ephemeral, u.locale
         FROM runs r JOIN conversations c ON c.id = r.conversation_id JOIN messages i ON i.id = r.input_message_id
         JOIN users u ON u.id = r.user_id
         WHERE r.id = $1 AND r.user_id = app_user()",
    )
    .bind(run.id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(db_err)?
    .ok_or_else(Error::not_found)?;
    if private {
        return Err(refused(
            "private",
            "A private conversation is not shared by link.",
        ));
    }
    let open: i64 = sqlx::query_scalar("SELECT count(*) FROM answer_links WHERE expires_at > $1")
        .bind(now)
        .fetch_one(&mut **tx)
        .await
        .map_err(db_err)?;
    if open >= MAX_LINKS {
        return Err(refused("too_many_links", "Stop a link you no longer need first."));
    }
    // Of a message asked again in other words, the version this answer is in (ADR-0199).
    let path = versions::path(tx, run.branch_id).await?;
    let mut exchanges: Vec<(Uuid, String, String)> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT r.id, q.content, a.content
         FROM runs r
         JOIN messages q ON q.id = r.input_message_id
         JOIN conversations c ON c.id = r.conversation_id
         JOIN LATERAL (SELECT m.content FROM messages m WHERE m.run_id = r.id AND m.role = 'agent'
                       ORDER BY m.created_at DESC LIMIT 1) a ON true
         WHERE r.user_id = app_user() AND r.status = 'succeeded' AND a.content <> ''
           AND (r.id = $1 OR ($2 AND {ASKED} AND c.private IS NULL AND NOT q.ephemeral
                AND CASE WHEN $3::uuid IS NULL THEN r.conversation_id = $4 AND r.context_id IS NULL
                         ELSE r.context_id = $3 END
                AND EXISTS (SELECT 1 FROM unnest($6::uuid[], $7::timestamptz[]) AS p(branch, until)
                            WHERE p.branch = coalesce(r.branch_id, '00000000-0000-0000-0000-000000000000')
                              AND (p.until IS NULL OR r.created_at < p.until))))
         ORDER BY r.created_at DESC, r.id DESC LIMIT $5"
    )))
    .bind(run.id)
    .bind(new.whole)
    .bind(run.context_id)
    .bind(run.conversation_id)
    .bind(if new.whole { MAX_EXCHANGES } else { 1 })
    .bind(path.branches)
    .bind(path.until)
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)?;
    if exchanges.is_empty() {
        return Err(refused("no_answer", "There is no answer to share yet."));
    }
    exchanges.reverse();
    let title: Option<String> = if new.whole {
        sqlx::query_scalar("SELECT title FROM contexts WHERE id = $1")
            .bind(run.context_id)
            .fetch_optional(&mut **tx)
            .await
            .map_err(db_err)?
    } else {
        None
    };
    let title = title.unwrap_or_else(|| bragnan_memory::contexts::title_from(&exchanges[0].1));
    let (of, shown): (Vec<Uuid>, Vec<Exchange>) = exchanges
        .into_iter()
        .map(|(id, question, answer)| {
            let answer = bragnan_views::still(&answer, words, &locale);
            (id, Exchange { question, answer })
        })
        .unzip();
    let mut secret = [0u8; 32];
    getrandom::fill(&mut secret).map_err(|_| Error::new(ErrorKind::Internal, "random generation failed"))?;
    let token = format!("{TOKEN_PREFIX}{}", B64.encode(secret));
    let link: Link = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "INSERT INTO answer_links (id, tenant_id, created_by, run_id, token_hash, title, locale, exchanges, run_ids, expires_at)
         VALUES ($1, app_tenant(), app_user(), $2, $3, $4, $5, $6, $7, $8) RETURNING {COLUMNS}"
    )))
    .bind(Uuid::now_v7())
    .bind(run.id)
    .bind(hash(&token))
    .bind(&title)
    .bind(&locale)
    .bind(Json(&shown))
    .bind(&of)
    .bind(now + Duration::hours(new.expires_in_hours))
    .fetch_one(&mut **tx)
    .await
    .map_err(db_err)?;
    Ok((link, token))
}

fn refused(code: &'static str, message: &'static str) -> Error {
    Error {
        fields: vec![FieldError {
            field: "link".into(),
            code: code.into(),
        }],
        ..Error::new(ErrorKind::Conflict, message)
    }
}

/// The links of the person that open, the latest first; those of one request with `run`.
pub async fn list(tx: &mut Tx, run: Option<Uuid>, now: OffsetDateTime) -> Result<Vec<Link>, Error> {
    sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {COLUMNS} FROM answer_links
         WHERE created_by = app_user() AND expires_at > $1 AND ($2::uuid IS NULL OR run_id = $2)
         ORDER BY created_at DESC LIMIT {MAX_LINKS}"
    )))
    .bind(now)
    .bind(run)
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)
}

/// Stops a link: it opens nothing any more, and its copy is gone.
pub async fn stop(tx: &mut Tx, link: Uuid) -> Result<(), Error> {
    let n = sqlx::query("DELETE FROM answer_links WHERE id = $1 AND created_by = app_user()")
        .bind(link)
        .execute(&mut **tx)
        .await
        .map_err(db_err)?
        .rows_affected();
    if n == 0 { Err(Error::not_found()) } else { Ok(()) }
}

/// What the link of `token` shows, to anyone. An unknown one, one that expired and one whose maker may no longer
/// share this way all answer "not found".
pub async fn open(pool: &PgPool, token: &str, now: OffsetDateTime) -> Result<Shown, Error> {
    if !token.starts_with(TOKEN_PREFIX) || token.len() > 100 {
        return Err(Error::not_found());
    }
    sqlx::query_as(
        "UPDATE answer_links l SET opened = opened + 1
         WHERE token_hash = $1 AND expires_at > $2
           AND EXISTS (SELECT 1 FROM users u JOIN roles r ON r.id = u.role_id
                        WHERE u.id = l.created_by AND u.disabled_at IS NULL
                          AND 'share_links' = ANY (r.capabilities))
         RETURNING title, locale, exchanges, expires_at, created_at",
    )
    .bind(hash(token))
    .bind(now)
    .fetch_optional(pool)
    .await
    .map_err(db_err)?
    .ok_or_else(Error::not_found)
}

/// Deletes the links that no longer open, with their copies.
pub async fn sweep(pool: &PgPool) -> Result<u64, Error> {
    Ok(sqlx::query("DELETE FROM answer_links WHERE expires_at < now()")
        .execute(pool)
        .await
        .map_err(db_err)?
        .rows_affected())
}
