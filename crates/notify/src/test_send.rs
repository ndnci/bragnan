//! "Send a test": whether anything can reach the person, the test itself, and what became of it
//! on each channel and device. The worker delivers it like any other notification
//! ([`crate::deliver`]), so a test that arrives proves the whole way.

use bragnan_core::error::Error;
use bragnan_db::{Tx, db_err, sqlx};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::settings::Settings;
use crate::text::texts;

pub const NOTIFICATION: &str = "system.test";

/// What the instance can deliver with.
#[derive(Debug, Clone, Copy)]
pub struct Available {
    pub email: bool,
    pub chat: bool,
    pub mobile_push: bool,
}

/// Whether a channel can reach the person, or what is missing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
#[schema(as = NotificationReadiness)]
pub enum Readiness {
    Ready,
    /// The person turned the channel off (or never turned it on).
    Off,
    /// Push is on, but no browser or phone of theirs is registered.
    NoDevice,
    /// Chats are on, but none is linked.
    NoChat,
    /// The instance is not set up for this channel.
    NotConfigured,
}

#[derive(Debug, Clone, Copy, Serialize, utoipa::ToSchema)]
#[schema(as = NotificationReach)]
pub struct Reach {
    pub push: Readiness,
    pub email: Readiness,
    pub chat: Readiness,
}

impl Reach {
    /// The channels that can reach the person, by their database name.
    pub fn ready(&self) -> Vec<&'static str> {
        [("push", self.push), ("email", self.email), ("chat", self.chat)]
            .into_iter()
            .filter(|(_, r)| *r == Readiness::Ready)
            .map(|(name, _)| name)
            .collect()
    }
}

/// What can reach the caller right now.
pub async fn reach(tx: &mut Tx, s: &Settings, available: Available) -> Result<Reach, Error> {
    let (device, chat): (bool, bool) = sqlx::query_as(
        "SELECT EXISTS (SELECT 1 FROM push_subscriptions WHERE user_id = app_user())
                OR ($1 AND EXISTS (SELECT 1 FROM mobile_push_tokens m JOIN sessions s ON s.id = m.session_id
                                   WHERE m.user_id = app_user() AND s.revoked_at IS NULL AND s.expires_at > now())),
                EXISTS (SELECT 1 FROM chat_links WHERE user_id = app_user())",
    )
    .bind(available.mobile_push)
    .fetch_one(&mut **tx)
    .await
    .map_err(db_err)?;
    let one = |configured: bool, on: bool, missing: Option<Readiness>| match (configured, on, missing) {
        (false, ..) => Readiness::NotConfigured,
        (_, false, _) => Readiness::Off,
        (.., Some(missing)) => missing,
        _ => Readiness::Ready,
    };
    Ok(Reach {
        push: one(true, s.push_enabled, (!device).then_some(Readiness::NoDevice)),
        email: one(available.email, s.email_enabled, None),
        chat: one(
            available.chat,
            s.chat_enabled,
            (!chat).then_some(Readiness::NoChat),
        ),
    })
}

/// Sends a test to the caller through every channel that can reach them; refused (field
/// `channels`, code `no_channel`) when none can. The caller wakes the worker after the commit.
pub async fn send(tx: &mut Tx, reach: &Reach) -> Result<Uuid, Error> {
    let channels = reach.ready();
    if channels.is_empty() {
        return Err(Error::field("channels", "no_channel"));
    }
    let locale: String = sqlx::query_scalar("SELECT locale FROM users WHERE id = app_user()")
        .fetch_one(&mut **tx)
        .await
        .map_err(db_err)?;
    let t = texts(&locale);
    sqlx::query_scalar("SELECT app_notify_test($1, $2, $3::notification_channel[])")
        .bind(t.test_title)
        .bind(t.test_body)
        .bind(channels)
        .fetch_one(&mut **tx)
        .await
        .map_err(db_err)
}

/// What happened on one device, chat or mailbox.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[schema(as = DeliveryOutcome)]
pub struct Outcome {
    /// The device or chat, for a channel that has several.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<Uuid>,
    /// Its name, e.g. "Firefox · Linux" or "Telegram".
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// The service took the message: the push service, the mail server or the chat app.
    pub delivered: bool,
    /// Why not, as a stable code (`expired`, `unauthorized`, `unreachable`, `auth_failed`…).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    /// The HTTP status a push service refused with.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status: Option<u16>,
    /// The device was forgotten: notifications have to be turned on there again.
    #[serde(default)]
    pub removed: bool,
}

/// One channel of a notification.
#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
#[schema(as = NotificationDelivery)]
pub struct Delivery {
    /// `push`, `email` or `chat`.
    pub channel: String,
    /// `pending`, `digest`, `sent`, `failed` or `skipped`.
    pub status: String,
    /// Why it failed or was skipped, when that is about the whole channel.
    pub reason: Option<String>,
    pub outcomes: Vec<Outcome>,
}

/// How far the delivery of one of the caller's notifications is.
pub async fn deliveries(tx: &mut Tx, notification: Uuid) -> Result<Vec<Delivery>, Error> {
    let mine: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM notifications WHERE id = $1 AND user_id = app_user())",
    )
    .bind(notification)
    .fetch_one(&mut **tx)
    .await
    .map_err(db_err)?;
    if !mine {
        return Err(Error::not_found());
    }
    let rows: Vec<(String, String, Option<String>, serde_json::Value)> = sqlx::query_as(
        "SELECT channel::text, status::text, reason, outcomes FROM notification_deliveries
         WHERE notification_id = $1 ORDER BY channel",
    )
    .bind(notification)
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)?;
    Ok(rows
        .into_iter()
        .map(|(channel, status, reason, outcomes)| Delivery {
            channel,
            status,
            reason,
            outcomes: serde_json::from_value(outcomes).unwrap_or_default(),
        })
        .collect())
}
