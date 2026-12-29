//! Subjects (ADR-0068): every notification is filed under one subject, an automation or a theme,
//! by a database trigger on insert. The person reads the inbox subject by subject and chooses,
//! per subject, how its messages reach them: at once, in one daily digest, or silently.

use bragnan_core::error::Error;
use bragnan_db::{Tx, db_err, sqlx};
use serde::{Deserialize, Serialize};
use time::OffsetDateTime;
use uuid::Uuid;

/// How a subject's messages reach the person outside the inbox.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, sqlx::Type, utoipa::ToSchema,
)]
#[sqlx(type_name = "subject_delivery", rename_all = "snake_case")]
#[serde(rename_all = "snake_case")]
#[schema(as = SubjectDelivery)]
pub enum Delivery {
    /// Each message as it comes (quiet hours still apply).
    #[default]
    Immediate,
    /// One message a day at the subject's digest hour, with everything new.
    Digest,
    /// Kept in the inbox only: no push, chat or email.
    Silent,
}

/// The themes every person has, besides one subject per automation that sent something.
pub const THEMES: &[&str] = &[
    "approvals",
    "reminders",
    "tasks",
    "people",
    "files",
    "apps",
    "github",
    "system",
    "general",
];

#[derive(Debug, Clone, Serialize, sqlx::FromRow, utoipa::ToSchema)]
#[schema(as = Subject)]
pub struct Subject {
    pub id: Uuid,
    /// A theme (`approvals`, `reminders`, …) or `automation:<id>`.
    pub key: String,
    /// The automation's name (automation subjects only; themes are named by the interface).
    pub name: Option<String>,
    /// The automation, while it exists.
    pub automation_id: Option<Uuid>,
    /// `automation` or `alert`, while the automation exists.
    pub purpose: Option<String>,
    pub delivery: Delivery,
    pub digest_hour: i16,
    pub unread: i64,
    pub total: i64,
    #[serde(with = "time::serde::rfc3339::option")]
    pub last_at: Option<OffsetDateTime>,
    pub last_title: Option<String>,
    /// The start of the latest message's text, for a preview line: its words, without any mark.
    pub last_body: Option<String>,
    #[serde(skip)]
    last_kind: Option<String>,
}

const SELECT: &str = "SELECT s.id, s.key, COALESCE(a.name, s.name) AS name, a.id AS automation_id, a.purpose,
        s.delivery, s.digest_hour,
        (SELECT count(*) FROM notifications n WHERE n.subject_id = s.id AND n.read_at IS NULL) AS unread,
        (SELECT count(*) FROM notifications n WHERE n.subject_id = s.id) AS total,
        l.created_at AS last_at, l.title AS last_title, left(l.body, 400) AS last_body, l.kind AS last_kind
    FROM subjects s
    LEFT JOIN automations a ON a.id::text = substr(s.key, 12) AND s.key LIKE 'automation:%'
    LEFT JOIN LATERAL (SELECT n.kind, n.title, n.body, n.created_at FROM notifications n WHERE n.subject_id = s.id
                       ORDER BY n.created_at DESC LIMIT 1) l ON true
    WHERE s.user_id = app_user()";

/// The preview line, as it is read.
fn previewed(mut s: Subject) -> Subject {
    if let (Some(kind), Some(body)) = (&s.last_kind, &s.last_body) {
        s.last_body = Some(crate::clip(crate::plain(kind, body, false).trim(), 200));
    }
    s
}

/// The caller's subjects that hold messages (and Reminders once a reminder is set), the most
/// recent first.
pub async fn list(tx: &mut Tx) -> Result<Vec<Subject>, Error> {
    let all: Vec<Subject> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "{SELECT} AND (EXISTS (SELECT 1 FROM notifications n WHERE n.subject_id = s.id) OR s.key = 'reminders')
         ORDER BY l.created_at DESC NULLS LAST, s.id LIMIT 300"
    )))
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)?;
    Ok(all.into_iter().map(previewed).collect())
}

/// One of the caller's subjects (not found for anyone else's).
pub async fn get(tx: &mut Tx, id: Uuid) -> Result<Subject, Error> {
    sqlx::query_as(sqlx::AssertSqlSafe(format!("{SELECT} AND s.id = $1")))
        .bind(id)
        .fetch_optional(&mut **tx)
        .await
        .map_err(db_err)?
        .map(previewed)
        .ok_or_else(Error::not_found)
}

/// Changes how a subject's messages arrive. Messages already set aside for a digest follow the
/// new choice at the next delivery pass.
pub async fn set_delivery(
    tx: &mut Tx,
    id: Uuid,
    delivery: Delivery,
    digest_hour: Option<i16>,
) -> Result<Subject, Error> {
    if digest_hour.is_some_and(|h| !(0..24).contains(&h)) {
        return Err(Error::field("digest_hour", "invalid"));
    }
    let r = sqlx::query(
        "UPDATE subjects SET delivery = $2, digest_hour = COALESCE($3, digest_hour), updated_at = now()
         WHERE id = $1 AND user_id = app_user()",
    )
    .bind(id)
    .bind(delivery)
    .bind(digest_hour)
    .execute(&mut **tx)
    .await
    .map_err(db_err)?;
    if r.rows_affected() == 0 {
        return Err(Error::not_found());
    }
    get(tx, id).await
}

/// Marks every message of one subject read, and says none of them again; returns how many changed.
pub async fn mark_read(tx: &mut Tx, id: Uuid) -> Result<u64, Error> {
    get(tx, id).await?;
    let r = sqlx::query(
        "UPDATE notifications SET read_at = now()
         WHERE user_id = app_user() AND subject_id = $1 AND read_at IS NULL",
    )
    .bind(id)
    .execute(&mut **tx)
    .await
    .map_err(db_err)?;
    sqlx::query(
        "UPDATE notifications SET next_reminder_at = NULL
          WHERE user_id = app_user() AND subject_id = $1 AND next_reminder_at IS NOT NULL",
    )
    .bind(id)
    .execute(&mut **tx)
    .await
    .map_err(db_err)?;
    Ok(r.rows_affected())
}
