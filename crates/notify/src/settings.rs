//! Per-user notification settings and Web Push devices (scoped: a user only sees their own).

use std::collections::BTreeMap;

use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD as B64};
use bragnan_core::error::{Error, FieldError};

fn fe(field: &str, code: &str) -> FieldError {
    FieldError {
        field: field.into(),
        code: code.into(),
    }
}
use bragnan_db::{Tx, db_err, sqlx};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use time::OffsetDateTime;
use uuid::Uuid;

/// Overrides for one kind; a missing value means "on".
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[schema(as = NotificationKindChannels)]
pub struct KindChannels {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub email: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub push: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub chat: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[schema(as = NotificationSettings)]
pub struct Settings {
    pub email_enabled: bool,
    pub push_enabled: bool,
    /// Linked chats of chat apps, when the person has any.
    #[serde(default = "on")]
    pub chat_enabled: bool,
    #[serde(default)]
    pub kinds: BTreeMap<String, KindChannels>,
    /// Quiet hours, minutes after local midnight in the profile time zone (both or neither).
    pub quiet_start: Option<i16>,
    pub quiet_end: Option<i16>,
    /// High-priority notifications still arrive during quiet hours.
    pub quiet_allow_urgent: bool,
    /// Normal notifications go to one email a day instead of one email each.
    pub digest_enabled: bool,
    /// Local hour of the digest email.
    pub digest_hour: i16,
    /// What was decided or seen elsewhere is read by itself in the inbox (`crate::follow`).
    #[serde(default = "on")]
    pub follow: bool,
    /// What waits for a decision of the person is said again until they decide it (`crate::reminders`).
    #[serde(default = "on")]
    pub reminders: bool,
    /// Minutes before the first reminder: 15, 30, 60, 120 or 240. The following ones wait longer.
    #[serde(default = "first")]
    pub reminder_first_min: i16,
    /// How many times one thing is said again, 1 to 4.
    #[serde(default = "times")]
    pub reminder_count: i16,
}

fn on() -> bool {
    true
}

fn first() -> i16 {
    60
}

fn times() -> i16 {
    crate::reminders::MOST
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            email_enabled: false,
            push_enabled: true,
            chat_enabled: true,
            kinds: BTreeMap::new(),
            quiet_start: None,
            quiet_end: None,
            quiet_allow_urgent: true,
            digest_enabled: false,
            digest_hour: 8,
            follow: true,
            reminders: true,
            reminder_first_min: first(),
            reminder_count: times(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Channel {
    Email,
    Push,
    Chat,
}

impl Settings {
    /// Whether `kind` goes to `channel` (the channel is on and the kind is not turned off for it).
    pub fn wants(&self, channel: Channel, kind: &str) -> bool {
        let over = self.kinds.get(kind);
        match channel {
            Channel::Email => self.email_enabled && over.and_then(|k| k.email) != Some(false),
            Channel::Push => self.push_enabled && over.and_then(|k| k.push) != Some(false),
            Channel::Chat => self.chat_enabled && over.and_then(|k| k.chat) != Some(false),
        }
    }

    fn validate(&self) -> Result<(), Error> {
        let mut errors = Vec::new();
        match (self.quiet_start, self.quiet_end) {
            (None, None) => {}
            (Some(s), Some(e)) if (0..1440).contains(&s) && (0..1440).contains(&e) && s != e => {}
            _ => errors.push(fe("quiet_start", "invalid")),
        }
        if !(0..24).contains(&self.digest_hour) {
            errors.push(fe("digest_hour", "invalid"));
        }
        if !crate::reminders::FIRST.contains(&self.reminder_first_min) {
            errors.push(fe("reminder_first_min", "invalid"));
        }
        if !(1..=crate::reminders::MOST).contains(&self.reminder_count) {
            errors.push(fe("reminder_count", "invalid"));
        }
        if self.kinds.len() > 50 || self.kinds.keys().any(|k| !crate::valid_kind(k)) {
            errors.push(fe("kinds", "invalid"));
        }
        if errors.is_empty() {
            Ok(())
        } else {
            Err(Error::validation(errors))
        }
    }
}

pub(crate) type Row = (
    bool,
    bool,
    serde_json::Value,
    Option<i16>,
    Option<i16>,
    bool,
    bool,
    i16,
    bool,
    bool,
    bool,
    i16,
    i16,
);

pub(crate) fn from_row(r: Row) -> Settings {
    Settings {
        email_enabled: r.0,
        push_enabled: r.1,
        kinds: serde_json::from_value(r.2).unwrap_or_default(),
        quiet_start: r.3,
        quiet_end: r.4,
        quiet_allow_urgent: r.5,
        digest_enabled: r.6,
        digest_hour: r.7,
        chat_enabled: r.8,
        follow: r.9,
        reminders: r.10,
        reminder_first_min: r.11,
        reminder_count: r.12,
    }
}

pub(crate) const COLUMNS: &str = "email_enabled, push_enabled, kinds, quiet_start, quiet_end, quiet_allow_urgent, digest_enabled, digest_hour, chat_enabled, follow, reminders, reminder_first_min, reminder_count";

/// The caller's settings (defaults when never saved).
pub async fn get(tx: &mut Tx) -> Result<Settings, Error> {
    let row: Option<Row> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {COLUMNS} FROM notification_settings WHERE user_id = app_user()"
    )))
    .fetch_optional(&mut **tx)
    .await
    .map_err(db_err)?;
    Ok(row.map(from_row).unwrap_or_default())
}

/// The settings of someone, from the system's side.
pub(crate) async fn of(conn: &mut sqlx::PgConnection, user_id: Uuid) -> Result<Settings, Error> {
    let row: Option<Row> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {COLUMNS} FROM notification_settings WHERE user_id = $1"
    )))
    .bind(user_id)
    .fetch_optional(conn)
    .await
    .map_err(db_err)?;
    Ok(row.map(from_row).unwrap_or_default())
}

pub async fn put(tx: &mut Tx, s: &Settings) -> Result<Settings, Error> {
    s.validate()?;
    // Only overrides that turn something off are worth keeping.
    let kinds: BTreeMap<&String, &KindChannels> = s
        .kinds
        .iter()
        .filter(|(_, v)| v.email.is_some() || v.push.is_some() || v.chat.is_some())
        .collect();
    sqlx::query(
        "INSERT INTO notification_settings
            (user_id, tenant_id, email_enabled, push_enabled, kinds, quiet_start, quiet_end,
             quiet_allow_urgent, digest_enabled, digest_hour, chat_enabled, follow,
             reminders, reminder_first_min, reminder_count)
         VALUES (app_user(), app_tenant(), $1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13)
         ON CONFLICT (user_id) DO UPDATE SET
            email_enabled = EXCLUDED.email_enabled, push_enabled = EXCLUDED.push_enabled,
            kinds = EXCLUDED.kinds, quiet_start = EXCLUDED.quiet_start, quiet_end = EXCLUDED.quiet_end,
            quiet_allow_urgent = EXCLUDED.quiet_allow_urgent, digest_enabled = EXCLUDED.digest_enabled,
            digest_hour = EXCLUDED.digest_hour, chat_enabled = EXCLUDED.chat_enabled,
            follow = EXCLUDED.follow, reminders = EXCLUDED.reminders,
            reminder_first_min = EXCLUDED.reminder_first_min, reminder_count = EXCLUDED.reminder_count,
            updated_at = now()",
    )
    .bind(s.email_enabled)
    .bind(s.push_enabled)
    .bind(serde_json::to_value(&kinds).map_err(Error::internal)?)
    .bind(s.quiet_start)
    .bind(s.quiet_end)
    .bind(s.quiet_allow_urgent)
    .bind(s.digest_enabled)
    .bind(s.digest_hour)
    .bind(s.chat_enabled)
    .bind(s.follow)
    .bind(s.reminders)
    .bind(s.reminder_first_min)
    .bind(s.reminder_count)
    .execute(&mut **tx)
    .await
    .map_err(db_err)?;
    // What already waits follows the new choice at once: nothing is said again any more.
    if !s.reminders {
        sqlx::query(
            "UPDATE notifications SET next_reminder_at = NULL
              WHERE user_id = app_user() AND next_reminder_at IS NOT NULL",
        )
        .execute(&mut **tx)
        .await
        .map_err(db_err)?;
    }
    get(tx).await
}

/// A browser that receives Web Push. The endpoint is a bearer capability: only its host is shown.
#[derive(Debug, Clone, Serialize, sqlx::FromRow, utoipa::ToSchema)]
pub struct PushDevice {
    pub id: Uuid,
    pub label: Option<String>,
    pub service: String,
    /// The first 32 hexadecimal digits of the SHA-256 of a browser's endpoint, so that a browser
    /// recognizes itself; none for a phone.
    pub fingerprint: Option<String>,
    #[serde(with = "time::serde::rfc3339")]
    pub created_at: OffsetDateTime,
    #[serde(with = "time::serde::rfc3339::option")]
    pub last_success_at: Option<OffsetDateTime>,
}

fn fingerprint(endpoint: &str) -> String {
    let digest = Sha256::digest(endpoint.as_bytes());
    digest[..16].iter().map(|b| format!("{b:02x}")).collect()
}

/// Registers this browser for the caller (replacing anyone else's subscription on it).
pub async fn subscribe(
    tx: &mut Tx,
    endpoint: &str,
    p256dh: &str,
    auth: &str,
    label: Option<&str>,
) -> Result<Uuid, Error> {
    let url = bragnan_net::validate_url(endpoint).map_err(|_| Error::field("endpoint", "invalid"))?;
    if url.scheme() != "https" || endpoint.len() > 1000 {
        return Err(Error::field("endpoint", "invalid"));
    }
    let p256dh = B64
        .decode(p256dh.trim_end_matches('='))
        .ok()
        .filter(|k| k.len() == 65 && k[0] == 4)
        .ok_or_else(|| Error::field("p256dh", "invalid"))?;
    let auth = B64
        .decode(auth.trim_end_matches('='))
        .ok()
        .filter(|k| k.len() == 16)
        .ok_or_else(|| Error::field("auth", "invalid"))?;
    let label = label
        .map(|l| crate::clip(l.trim(), 120))
        .filter(|l| !l.is_empty());
    sqlx::query_scalar("SELECT app_push_subscribe($1, $2, $3, $4)")
        .bind(url.as_str())
        .bind(p256dh)
        .bind(auth)
        .bind(label)
        .fetch_one(&mut **tx)
        .await
        .map_err(db_err)
}

pub async fn devices(tx: &mut Tx) -> Result<Vec<PushDevice>, Error> {
    type DeviceRow = (
        Uuid,
        Option<String>,
        String,
        OffsetDateTime,
        Option<OffsetDateTime>,
    );
    // Browsers (Web Push, named by their push service's host) and paired phones (Expo).
    let rows: Vec<DeviceRow> = sqlx::query_as(
        "SELECT id, label, endpoint, created_at, last_success_at FROM push_subscriptions
         WHERE user_id = app_user()
         UNION ALL
         SELECT id, label, 'expo:' || platform, created_at, last_success_at FROM mobile_push_tokens
         WHERE user_id = app_user()
         ORDER BY 4 DESC",
    )
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)?;
    Ok(rows
        .into_iter()
        .map(|(id, label, endpoint, created_at, last_success_at)| PushDevice {
            id,
            label,
            fingerprint: (!endpoint.starts_with("expo:")).then(|| fingerprint(&endpoint)),
            service: match endpoint.strip_prefix("expo:") {
                Some(platform) => format!("Expo ({platform})"),
                None => bragnan_net::Url::parse(&endpoint)
                    .ok()
                    .and_then(|u| u.host_str().map(str::to_owned))
                    .unwrap_or_default(),
            },
            created_at,
            last_success_at,
        })
        .collect())
}

/// Removes a device by id, or by endpoint (when the browser turns notifications off or signs out).
pub async fn unsubscribe(tx: &mut Tx, id: Option<Uuid>, endpoint: Option<&str>) -> Result<bool, Error> {
    let r = sqlx::query(
        "DELETE FROM push_subscriptions WHERE user_id = app_user()
           AND ($1::uuid IS NULL OR id = $1) AND ($2::text IS NULL OR endpoint = $2)
           AND ($1::uuid IS NOT NULL OR $2::text IS NOT NULL)",
    )
    .bind(id)
    .bind(endpoint)
    .execute(&mut **tx)
    .await
    .map_err(db_err)?;
    let phones = match id {
        Some(id) => sqlx::query("DELETE FROM mobile_push_tokens WHERE user_id = app_user() AND id = $1")
            .bind(id)
            .execute(&mut **tx)
            .await
            .map_err(db_err)?
            .rows_affected(),
        None => 0,
    };
    Ok(r.rows_affected() + phones > 0)
}

/// Registers the phone of the caller's mobile device session for content-free pushes, replacing
/// any earlier registration of this token or session (ADR-0033).
pub async fn register_phone(
    tx: &mut Tx,
    session_id: Uuid,
    token: &str,
    platform: &str,
    label: Option<&str>,
) -> Result<Uuid, Error> {
    let token = token.trim();
    let valid = token
        .strip_prefix("ExponentPushToken[")
        .or_else(|| token.strip_prefix("ExpoPushToken["))
        .and_then(|t| t.strip_suffix(']'))
        .is_some_and(|t| {
            (10..=200).contains(&t.len())
                && t.chars()
                    .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
        });
    if !valid {
        return Err(Error::field("token", "invalid"));
    }
    if !matches!(platform, "ios" | "android") {
        return Err(Error::field("platform", "invalid"));
    }
    let label = label
        .map(|l| crate::clip(l.trim(), 120))
        .filter(|l| !l.is_empty());
    sqlx::query_scalar("SELECT app_mobile_push_register($1, $2, $3, $4)")
        .bind(session_id)
        .bind(token)
        .bind(platform)
        .bind(label)
        .fetch_one(&mut **tx)
        .await
        .map_err(db_err)
}

/// Stops pushes to the caller's phone (notifications turned off in the app, or signing out).
pub async fn forget_phone(tx: &mut Tx, session_id: Uuid) -> Result<(), Error> {
    sqlx::query("DELETE FROM mobile_push_tokens WHERE user_id = app_user() AND session_id = $1")
        .bind(session_id)
        .execute(&mut **tx)
        .await
        .map_err(db_err)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_overrides_mean_on() {
        let mut s = Settings {
            email_enabled: true,
            ..Settings::default()
        };
        assert!(s.wants(Channel::Email, "task.reminder"));
        s.kinds.insert(
            "task.reminder".into(),
            KindChannels {
                email: Some(false),
                push: None,
                chat: Some(false),
            },
        );
        assert!(!s.wants(Channel::Email, "task.reminder"));
        assert!(s.wants(Channel::Push, "task.reminder"));
        assert!(!s.wants(Channel::Chat, "task.reminder"));
        assert!(s.wants(Channel::Chat, "task.done"));
        s.push_enabled = false;
        assert!(!s.wants(Channel::Push, "task.assigned"));
    }

    #[test]
    fn validation() {
        let ok = Settings {
            quiet_start: Some(22 * 60),
            quiet_end: Some(7 * 60),
            ..Settings::default()
        };
        assert!(ok.validate().is_ok());
        let half = Settings {
            quiet_start: Some(60),
            ..Settings::default()
        };
        assert!(half.validate().is_err());
        for (first, count, fine) in [
            (15, 1, true),
            (240, 4, true),
            (45, 2, false),
            (60, 5, false),
            (60, 0, false),
        ] {
            let s = Settings {
                reminder_first_min: first,
                reminder_count: count,
                ..Settings::default()
            };
            assert_eq!(s.validate().is_ok(), fine, "{first} {count}");
        }
        let mut bad_kind = Settings::default();
        bad_kind.kinds.insert("Nope".into(), KindChannels::default());
        assert!(bad_kind.validate().is_err());
    }
}
