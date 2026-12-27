//! What the desktop app shows as the notifications of a computer (ADR-0143). The app asks for it: nothing
//! is delivered, and the choices of the person about push notifications decide, quiet hours included.

use bragnan_core::Error;
use bragnan_db::{Tx, db_err, sqlx};
use serde::Serialize;
use time::{Duration, OffsetDateTime};
use uuid::Uuid;

use crate::deliver::{Plan, STALE_AFTER, link, plan};
use crate::settings::{self, Channel};
use crate::subjects::Delivery;
use crate::{Notification, unread_count};

/// No more at once: a computer that wakes up does not cover its screen.
const MOST: i64 = 20;

#[derive(Debug, Serialize, utoipa::ToSchema)]
#[schema(as = ComputerNotifications)]
pub struct News {
    /// The version of the instance: the app comes with each one, and says when it is behind.
    pub version: &'static str,
    /// Every unread notification of the inbox.
    pub unread: i64,
    /// What to ask from next time. The same notification may come twice, while quiet hours hold another.
    #[serde(with = "time::serde::rfc3339")]
    pub next: OffsetDateTime,
    /// To show now, oldest first.
    pub items: Vec<Shown>,
}

#[derive(Debug, Serialize, utoipa::ToSchema)]
#[schema(as = ComputerNotification)]
pub struct Shown {
    pub id: Uuid,
    pub title: String,
    pub body: Option<String>,
    /// The address in the app, from its root.
    pub path: String,
}

#[derive(sqlx::FromRow)]
struct Row {
    #[sqlx(flatten)]
    n: Notification,
    delivery: Delivery,
}

/// What came after `after` for the caller and may be shown on their computer at `now`.
pub async fn news(tx: &mut Tx, after: OffsetDateTime, now: OffsetDateTime) -> Result<News, Error> {
    let settings = settings::get(tx).await?;
    let timezone: String = sqlx::query_scalar("SELECT timezone FROM users WHERE id = app_user()")
        .fetch_one(&mut **tx)
        .await
        .map_err(db_err)?;
    let mut rows: Vec<Row> = sqlx::query_as(
        "SELECT n.id, n.kind, n.title, n.body, n.subject, n.priority, n.group_key, n.subject_id, n.read_at,
                n.next_reminder_at, n.reminders, n.settled, n.created_at, COALESCE(sj.delivery, 'immediate'::subject_delivery) AS delivery
         FROM notifications n LEFT JOIN subjects sj ON sj.id = n.subject_id
         WHERE n.user_id = app_user() AND n.read_at IS NULL AND n.created_at > $1 AND n.created_at <= $2
         ORDER BY n.created_at DESC, n.id DESC LIMIT $3",
    )
    .bind(after.max(now - STALE_AFTER))
    .bind(now)
    .bind(MOST)
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)?;
    rows.reverse();
    let mut news = News {
        version: env!("CARGO_PKG_VERSION"),
        unread: unread_count(tx).await?,
        next: now,
        items: Vec::new(),
    };
    for Row { n, delivery } in rows {
        // A silent subject stays in the inbox, and one in digest mode has its daily message.
        if delivery != Delivery::Immediate || !settings.wants(Channel::Push, &n.kind) {
            continue;
        }
        match plan(Channel::Push, &settings, n.priority, false, now, &timezone) {
            Some(Plan::Now(at)) if at <= now => news.items.push(Shown {
                id: n.id,
                path: link("", &n.subject),
                title: n.title,
                body: n.body,
            }),
            // Quiet hours: asked again until they end.
            Some(Plan::Now(_)) => news.next = news.next.min(n.created_at - Duration::MICROSECOND),
            Some(Plan::Digest) | None => {}
        }
    }
    Ok(news)
}
