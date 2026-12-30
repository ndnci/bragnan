//! What waits for a decision of the person is said again until they decide it, a few times and never without
//! an end (ADR-0224): after an hour, four, a day and three, unless they chose otherwise. Only the kinds
//! that an answer settles ([`crate::follow::Follow::Settled`]) are; the moment one is decided, wherever that
//! happens, nothing more is said about it.
//!
//! A reminder is a message on the person's devices, by email and in their chats, as they chose for that kind; it
//! adds nothing to the inbox, where the notification still is. What is due for one person goes together, with what
//! would be a little later, and never right after they were told of something else that waits (ADR-0268).

use bragnan_core::error::Error;
use bragnan_db::{Tx, db_err, sqlx};
use sqlx::PgPool;
use time::{Duration, OffsetDateTime};
use uuid::Uuid;

/// Minutes before the first one, as people choose them.
pub const FIRST: [i16; 5] = [15, 30, 60, 120, 240];
/// The most times one thing is said again, and when, in times the first wait after the notification.
pub const MOST: i16 = 4;
const AFTER: [i32; 4] = [1, 4, 24, 72];
/// The last one comes within a week, however long the first wait is.
const LONGEST: Duration = Duration::days(7);
/// The clock of the worker and the one of the database are not exactly the same.
const SOON: Duration = Duration::minutes(1);
/// People reminded in one go; the others are in the following minute.
const PEOPLE: i64 = 50;

/// How long after the notification reminder number `n` (from 0) goes; `None`: there is no such one.
pub fn after(first_min: i16, count: i16, n: i16) -> Option<Duration> {
    if n >= count {
        return None;
    }
    let times = AFTER.get(usize::try_from(n).ok()?)?;
    Some((Duration::minutes(i64::from(first_min)) * *times).min(LONGEST))
}

/// One thing that still waits, to say again.
#[derive(Debug, Clone, sqlx::FromRow)]
pub(crate) struct Waiting {
    pub id: Uuid,
    pub kind: String,
    pub title: String,
    pub body: Option<String>,
    pub subject: serde_json::Value,
    #[sqlx(default)]
    pub last: bool,
}

/// Someone to remind, with all that is due for them.
#[derive(Debug)]
pub(crate) struct Reminded {
    pub user_id: Uuid,
    pub email: String,
    pub locale: String,
    pub settings: crate::settings::Settings,
    pub items: Vec<Waiting>,
}

#[derive(sqlx::FromRow)]
struct Person {
    user_id: Uuid,
    email: String,
    locale: String,
    timezone: String,
    disabled: bool,
}

/// Takes what is due, and writes when each one is said again before anything is sent: a worker that stops
/// here loses a message, it never repeats one. Quiet hours put it off to their end.
pub(crate) async fn due(pool: &PgPool, now: OffsetDateTime) -> Result<Vec<Reminded>, Error> {
    let mut tx = pool.begin().await.map_err(db_err)?;
    let people: Vec<Person> = sqlx::query_as(
        "SELECT u.id AS user_id, u.email::text AS email, u.locale, u.timezone, u.disabled_at IS NOT NULL AS disabled
           FROM users u
          WHERE u.id IN (SELECT n.user_id FROM notifications n WHERE n.next_reminder_at <= $1
                          GROUP BY n.user_id ORDER BY min(n.next_reminder_at) LIMIT $2)
            FOR UPDATE OF u SKIP LOCKED",
    )
    .bind(now)
    .bind(PEOPLE)
    .fetch_all(&mut *tx)
    .await
    .map_err(db_err)?;
    let mut out = Vec::new();
    for p in people {
        let settings = crate::settings::of(&mut tx, p.user_id).await?;
        // Turned off since: nothing more is due.
        if p.disabled || !settings.reminders {
            sqlx::query(
                "UPDATE notifications SET next_reminder_at = NULL
                  WHERE user_id = $1 AND next_reminder_at IS NOT NULL",
            )
            .bind(p.user_id)
            .execute(&mut *tx)
            .await
            .map_err(db_err)?;
            continue;
        }
        let quiet = match (settings.quiet_start, settings.quiet_end) {
            (Some(a), Some(b)) => crate::deliver::quiet_until(now, &p.timezone, a, b),
            _ => None,
        };
        if let Some(end) = quiet {
            sqlx::query(
                "UPDATE notifications SET next_reminder_at = $2 WHERE user_id = $1 AND next_reminder_at < $2",
            )
            .bind(p.user_id)
            .bind(end)
            .execute(&mut *tx)
            .await
            .map_err(db_err)?;
            continue;
        }
        let first = Duration::minutes(i64::from(settings.reminder_first_min));
        // What would be said again before the following message could go is said now.
        let rows: Vec<(Uuid, OffsetDateTime, i16)> = sqlx::query_as(
            "SELECT id, created_at, reminders FROM notifications
              WHERE user_id = $1 AND next_reminder_at <= $2 ORDER BY created_at, id FOR UPDATE",
        )
        .bind(p.user_id)
        .bind(now + first + SOON)
        .fetch_all(&mut *tx)
        .await
        .map_err(db_err)?;
        // Told a moment ago of something else that waits: one message about all of it, when that one is due. Put off
        // once: what is late by more than that is said, whatever came since.
        let (late, new): (Vec<_>, Vec<_>) = rows
            .iter()
            .partition(|(_, created_at, _)| *created_at + first <= now + SOON);
        let newest = new.iter().map(|(_, created_at, _)| *created_at + first).min();
        let waited = |(_, created_at, said): &&(Uuid, OffsetDateTime, i16)| {
            after(settings.reminder_first_min, settings.reminder_count, *said)
                .is_none_or(|wait| *created_at + wait + first <= now)
        };
        if let Some(then) = newest.filter(|_| !late.iter().any(waited)) {
            let ids: Vec<Uuid> = late.iter().map(|(id, ..)| *id).collect();
            sqlx::query("UPDATE notifications SET next_reminder_at = $2 WHERE id = ANY ($1)")
                .bind(ids)
                .bind(then)
                .execute(&mut *tx)
                .await
                .map_err(db_err)?;
            continue;
        }
        let mut items = Vec::with_capacity(late.len());
        for (id, created_at, said) in late.into_iter().copied() {
            let again = after(settings.reminder_first_min, settings.reminder_count, said + 1)
                // Put off by quiet hours or by a worker that was stopped, two never come close together.
                .map(|wait| (created_at + wait).max(now + first));
            let mut item: Waiting = sqlx::query_as(
                "UPDATE notifications SET reminders = reminders + 1, next_reminder_at = $2 WHERE id = $1
                 RETURNING id, kind, title, body, subject",
            )
            .bind(id)
            .bind(again)
            .fetch_one(&mut *tx)
            .await
            .map_err(db_err)?;
            item.last = again.is_none();
            items.push(item);
        }
        out.push(Reminded {
            user_id: p.user_id,
            email: p.email,
            locale: p.locale,
            settings,
            items,
        });
    }
    tx.commit().await.map_err(db_err)?;
    Ok(out)
}

/// The caller wants no more reminders of one thing, or wants them again: from now, as if it had just been
/// told. Only what still waits for a decision can be said again.
pub async fn set(tx: &mut Tx, id: Uuid, on: bool) -> Result<(), Error> {
    let first = crate::settings::get(tx).await?.reminder_first_min;
    let done = sqlx::query(
        "UPDATE notifications
            SET next_reminder_at = CASE WHEN $2 THEN now() + make_interval(mins => $3) END,
                reminders = CASE WHEN $2 THEN 0 ELSE reminders END
          WHERE id = $1 AND user_id = app_user() AND kind = ANY ($4) AND NOT ($2 AND settled)",
    )
    .bind(id)
    .bind(on)
    .bind(i32::from(first))
    .bind(crate::follow::wait_for_an_answer())
    .execute(&mut **tx)
    .await
    .map_err(db_err)?
    .rows_affected();
    if done == 0 {
        return Err(Error::not_found());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn they_come_less_and_less_often_and_end() {
        let minutes = |first, count| -> Vec<i64> {
            (0..10)
                .map_while(|n| after(first, count, n))
                .map(Duration::whole_minutes)
                .collect()
        };
        assert_eq!(minutes(60, MOST), [60, 240, 24 * 60, 72 * 60]);
        assert_eq!(minutes(60, 1), [60]);
        assert_eq!(minutes(15, 2), [15, 60]);
        // The last one comes within a week.
        assert_eq!(minutes(240, MOST), [240, 960, 4 * 24 * 60, 7 * 24 * 60]);
        // Whatever is written in the database, there are four at most.
        assert_eq!(minutes(60, 100).len(), 4);
        assert_eq!(after(60, MOST, -1), None);
    }
}
