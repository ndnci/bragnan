//! Delivery of inbox notifications to the other channels (email, Web Push). Runs in the worker on
//! the system path, every minute:
//!
//! 1. [`dispatch`] decides, once per notification, which channels get it and when: per-kind
//!    settings, quiet hours (in the profile time zone), the daily digest, and priority. Low
//!    priority and stale notifications never interrupt: they stay in the inbox (or the digest).
//! 2. [`send_due`] sends what is due, with a short lease so concurrent workers never send twice,
//!    and retries with backoff (a test is tried once, and says what happened). Before sending it skips what was already read in the app, what was
//!    just sent for the same group, and anything above a per-hour rate per channel.
//! 3. [`send_digests`] sends one email a day with what was set aside for the digest.

use std::sync::Arc;

use bragnan_core::error::{Error, ErrorKind};
use bragnan_db::{db_err, sqlx};
use bragnan_net::Policy;
use bragnan_vault::{Envelope, crypto::Sealed};
use serde_json::{Value, json};
use sqlx::PgPool;
use time::{Duration, OffsetDateTime};
use uuid::Uuid;
use zeroize::Zeroizing;

use crate::Priority;
use crate::email::{Email, Mailer, SendError, SmtpMailer};
use crate::outgoing::Outgoing;
use crate::settings::{self, Channel, Settings};
use crate::test_send::{self, Outcome as DeviceOutcome};
use crate::text::{fill, texts};
use crate::webpush::{self, Outcome, Urgency, Vapid};

/// The worker's job that runs [`run`], every minute and as soon as a test is sent.
pub const JOB_KIND: &str = "notify.deliver";

const VAPID_KEY: &str = "vapid";
const KEY_PURPOSE: &str = "instance.key";
/// A notification older than this when dispatched (e.g. the worker was down) does not interrupt.
const STALE_AFTER: Duration = Duration::hours(12);
/// Do not repeat a notification of the same group on the same channel within this window.
const GROUP_WINDOW: Duration = Duration::minutes(15);
const MAX_PER_HOUR_EMAIL: i64 = 10;
const MAX_PER_HOUR_PUSH: i64 = 30;
const MAX_PER_HOUR_CHAT: i64 = 30;
const MAX_ATTEMPTS: i32 = 4;
const BATCH: i64 = 100;

/// What the worker needs to deliver.
pub struct Channels {
    /// A fixed mailer (tests), used instead of the instance's outgoing email.
    mailer: Option<Arc<dyn Mailer>>,
    /// The instance's outgoing email, read again at each run: a change needs no restart.
    outgoing: Outgoing,
    pub envelope: Envelope,
    /// Base URL for links (`BRAGNAN_PUBLIC_URL`).
    pub public_url: String,
    /// VAPID contact (`BRAGNAN_PUSH_CONTACT`).
    pub push_contact: String,
    /// `PublicOnly` in production; tests send to a local server.
    pub push_policy: Policy,
    /// Telegram and WhatsApp, when the instance has them.
    pub chats: bragnan_channels::Clients,
    /// The mobile app through Expo's push service, when the instance has it (ADR-0033).
    pub mobile: Option<crate::expo::ExpoPush>,
    vapid: tokio::sync::OnceCell<Arc<Vapid>>,
}

impl Channels {
    pub fn new(
        mailer: Option<Arc<dyn Mailer>>,
        envelope: Envelope,
        public_url: String,
        push_contact: String,
    ) -> Self {
        Self {
            mailer,
            outgoing: Outgoing::default(),
            envelope,
            public_url,
            push_contact,
            push_policy: Policy::PublicOnly,
            chats: bragnan_channels::Clients::default(),
            mobile: None,
            vapid: tokio::sync::OnceCell::new(),
        }
    }

    /// Sends email from the instance's outgoing email.
    pub fn with_outgoing(mut self, outgoing: Outgoing) -> Self {
        self.outgoing = outgoing;
        self
    }

    /// What sends email right now; `None` when the instance has no outgoing email.
    async fn mailer(&self, pool: &PgPool) -> Result<Option<Arc<dyn Mailer>>, Error> {
        if self.mailer.is_some() {
            return Ok(self.mailer.clone());
        }
        match self.outgoing.load(pool, &self.envelope).await {
            Ok(account) => Ok(account.map(|a| Arc::new(SmtpMailer::new(a)) as Arc<dyn Mailer>)),
            // A password this key cannot open must not stop the other channels.
            Err(e) => {
                tracing::error!(error = %e, "the outgoing email account cannot be used");
                Ok(None)
            }
        }
    }

    /// Also delivers to paired phones through Expo's push service.
    pub fn with_mobile(mut self, mobile: Option<crate::expo::ExpoPush>) -> Self {
        self.mobile = mobile;
        self
    }

    /// Also delivers to linked chats through these clients.
    pub fn with_chats(mut self, chats: bragnan_channels::Clients) -> Self {
        self.chats = chats;
        self
    }

    async fn vapid(&self, pool: &PgPool) -> Result<Arc<Vapid>, Error> {
        self.vapid
            .get_or_try_init(|| async { load_or_create_vapid(pool, &self.envelope).await.map(Arc::new) })
            .await
            .cloned()
    }
}

/// The instance's VAPID public key (the browser's `applicationServerKey`), created on first use.
pub async fn vapid_public_key(pool: &PgPool, env: &Envelope) -> Result<Vec<u8>, Error> {
    let public: Option<Option<Vec<u8>>> =
        sqlx::query_scalar("SELECT public FROM instance_keys WHERE name = $1")
            .bind(VAPID_KEY)
            .fetch_optional(pool)
            .await
            .map_err(db_err)?;
    match public.flatten() {
        Some(p) => Ok(p),
        None => Ok(load_or_create_vapid(pool, env).await?.public_key()),
    }
}

async fn load_or_create_vapid(pool: &PgPool, env: &Envelope) -> Result<Vapid, Error> {
    type KeyRow = (Uuid, i32, Vec<u8>, Vec<u8>);
    let select = || {
        sqlx::query_as::<_, KeyRow>(
            "SELECT id, key_version, wrapped_dek, ciphertext FROM instance_keys WHERE name = $1",
        )
        .bind(VAPID_KEY)
        .fetch_optional(pool)
    };
    if select().await.map_err(db_err)?.is_none() {
        let pkcs8 = Zeroizing::new(Vapid::generate_pkcs8()?);
        let public = Vapid::from_pkcs8(&pkcs8)?.public_key();
        let id = Uuid::new_v4();
        let sealed = env.seal(Uuid::nil(), id, KEY_PURPOSE, &pkcs8)?;
        // Two processes may race on first use: the first insert wins and both read it back.
        sqlx::query(
            "INSERT INTO instance_keys (id, name, public, key_version, wrapped_dek, ciphertext)
             VALUES ($1, $2, $3, $4, $5, $6) ON CONFLICT (name) DO NOTHING",
        )
        .bind(id)
        .bind(VAPID_KEY)
        .bind(public)
        .bind(sealed.key_version as i32)
        .bind(&sealed.wrapped_dek)
        .bind(&sealed.ciphertext)
        .execute(pool)
        .await
        .map_err(db_err)?;
    }
    let (id, version, wrapped_dek, ciphertext) = select()
        .await
        .map_err(db_err)?
        .ok_or_else(|| Error::new(ErrorKind::Internal, "missing VAPID key"))?;
    let sealed = Sealed {
        key_version: version as u32,
        wrapped_dek,
        ciphertext,
    };
    let pkcs8 = env.open(Uuid::nil(), id, KEY_PURPOSE, &sealed)?;
    Vapid::from_pkcs8(&pkcs8)
}

// ── Local time ──────────────────────────────────────────────────────────────

fn zone(tz: &str) -> jiff::tz::TimeZone {
    jiff::tz::TimeZone::get(tz).unwrap_or(jiff::tz::TimeZone::UTC)
}

fn local(now: OffsetDateTime, tz: &str) -> Option<jiff::ZonedDateTime> {
    Some(
        jiff::Timestamp::from_second(now.unix_timestamp())
            .ok()?
            .to_zoned_datetime(zone(tz)),
    )
}

/// When quiet hours (`start`..`end`, minutes after local midnight) are on at `now`, the instant
/// they end; `None` outside quiet hours.
pub fn quiet_until(now: OffsetDateTime, tz: &str, start: i16, end: i16) -> Option<OffsetDateTime> {
    let z = local(now, tz)?;
    let m = i16::from(z.time().hour()) * 60 + i16::from(z.time().minute());
    let inside = if start < end {
        m >= start && m < end
    } else {
        m >= start || m < end
    };
    if !inside {
        return None;
    }
    let end_time = jiff::civil::Time::new((end / 60) as i8, (end % 60) as i8, 0, 0).ok()?;
    let mut date = z.date();
    if m >= end {
        date = date.tomorrow().ok()?;
    }
    let at = date.to_datetime(end_time).to_zoned_datetime(zone(tz)).ok()?;
    OffsetDateTime::from_unix_timestamp(at.timestamp().as_second()).ok()
}

fn local_hour(now: OffsetDateTime, tz: &str) -> i16 {
    local(now, tz).map(|z| i16::from(z.time().hour())).unwrap_or(-1)
}

// ── 1. Dispatch ─────────────────────────────────────────────────────────────

#[derive(sqlx::FromRow)]
struct Pending {
    id: Uuid,
    tenant_id: Uuid,
    user_id: Uuid,
    kind: String,
    priority: Priority,
    created_at: OffsetDateTime,
    timezone: String,
    disabled: bool,
    has_devices: bool,
    email_enabled: bool,
    push_enabled: bool,
    kinds: Value,
    quiet_start: Option<i16>,
    quiet_end: Option<i16>,
    quiet_allow_urgent: bool,
    digest_enabled: bool,
    digest_hour: i16,
    chat_enabled: bool,
    has_chats: bool,
}

/// Coalesced settings columns (defaults when the user never saved settings).
const SETTINGS_SQL: &str = "COALESCE(s.email_enabled, false) AS email_enabled,
    COALESCE(s.push_enabled, true) AS push_enabled, COALESCE(s.kinds, '{}'::jsonb) AS kinds,
    s.quiet_start, s.quiet_end, COALESCE(s.quiet_allow_urgent, true) AS quiet_allow_urgent,
    COALESCE(s.digest_enabled, false) AS digest_enabled, COALESCE(s.digest_hour, 8::smallint) AS digest_hour,
    COALESCE(s.chat_enabled, true) AS chat_enabled";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Plan {
    Now(OffsetDateTime),
    Digest,
}

fn plan(
    channel: Channel,
    s: &Settings,
    priority: Priority,
    stale: bool,
    now: OffsetDateTime,
    tz: &str,
) -> Option<Plan> {
    let urgent = priority == Priority::High;
    let calm = priority == Priority::Low || stale;
    match channel {
        Channel::Email if calm || (s.digest_enabled && !urgent) => s.digest_enabled.then_some(Plan::Digest),
        Channel::Push | Channel::Chat if calm => None,
        _ => {
            let quiet = match (s.quiet_start, s.quiet_end) {
                (Some(a), Some(b)) if !(urgent && s.quiet_allow_urgent) => quiet_until(now, tz, a, b),
                _ => None,
            };
            Some(Plan::Now(quiet.unwrap_or(now)))
        }
    }
}

/// Plans deliveries for notifications not yet dispatched; returns how many were dispatched.
pub async fn dispatch(pool: &PgPool, ch: &Channels, now: OffsetDateTime) -> Result<u64, Error> {
    let has_mailer = ch.mailer(pool).await?.is_some();
    let mut tx = pool.begin().await.map_err(db_err)?;
    let rows: Vec<Pending> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT n.id, n.tenant_id, n.user_id, n.kind, n.priority, n.created_at, u.timezone,
                u.disabled_at IS NOT NULL AS disabled,
                (EXISTS (SELECT 1 FROM push_subscriptions p WHERE p.user_id = n.user_id)
                 OR ($2 AND EXISTS (SELECT 1 FROM mobile_push_tokens m JOIN sessions s ON s.id = m.session_id
                                    WHERE m.user_id = n.user_id AND s.revoked_at IS NULL AND s.expires_at > now())))
                    AS has_devices,
                EXISTS (SELECT 1 FROM chat_links c WHERE c.user_id = n.user_id) AS has_chats,
                {SETTINGS_SQL}
         FROM notifications n
         JOIN users u ON u.id = n.user_id
         LEFT JOIN notification_settings s ON s.user_id = n.user_id
         WHERE n.dispatched_at IS NULL
         ORDER BY n.created_at LIMIT $1 FOR UPDATE OF n SKIP LOCKED"
    )))
    .bind(BATCH)
    .bind(ch.mobile.is_some())
    .fetch_all(&mut *tx)
    .await
    .map_err(db_err)?;
    let mut ids = Vec::with_capacity(rows.len());
    for r in rows {
        ids.push(r.id);
        if r.disabled {
            continue;
        }
        let s = settings::from_row((
            r.email_enabled,
            r.push_enabled,
            r.kinds.clone(),
            r.quiet_start,
            r.quiet_end,
            r.quiet_allow_urgent,
            r.digest_enabled,
            r.digest_hour,
            r.chat_enabled,
        ));
        let stale = now - r.created_at > STALE_AFTER;
        for (channel, available, name) in [
            (Channel::Push, r.has_devices, "push"),
            (Channel::Email, has_mailer, "email"),
            (Channel::Chat, r.has_chats && ch.chats.any(), "chat"),
        ] {
            if !available || !s.wants(channel, &r.kind) {
                continue;
            }
            let Some(p) = plan(channel, &s, r.priority, stale, now, &r.timezone) else {
                continue;
            };
            let (status, at) = match p {
                Plan::Now(at) => ("pending", at),
                Plan::Digest => ("digest", now),
            };
            sqlx::query(
                "INSERT INTO notification_deliveries (id, tenant_id, user_id, notification_id, channel, status, next_attempt_at)
                 VALUES ($1, $2, $3, $4, $5::notification_channel, $6::delivery_status, $7)
                 ON CONFLICT (notification_id, channel) DO NOTHING",
            )
            .bind(Uuid::new_v4())
            .bind(r.tenant_id)
            .bind(r.user_id)
            .bind(r.id)
            .bind(name)
            .bind(status)
            .bind(at)
            .execute(&mut *tx)
            .await
            .map_err(db_err)?;
        }
    }
    if !ids.is_empty() {
        sqlx::query("UPDATE notifications SET dispatched_at = $2 WHERE id = ANY ($1)")
            .bind(&ids)
            .bind(now)
            .execute(&mut *tx)
            .await
            .map_err(db_err)?;
    }
    tx.commit().await.map_err(db_err)?;
    Ok(ids.len() as u64)
}

// ── 2. Send ─────────────────────────────────────────────────────────────────

#[derive(sqlx::FromRow)]
struct Due {
    id: Uuid,
    channel: String,
    attempts: i32,
    user_id: Uuid,
    notification_id: Uuid,
    kind: String,
    title: String,
    body: Option<String>,
    subject: Value,
    priority: Priority,
    group_key: Option<String>,
    read: bool,
    email: String,
    locale: String,
    disabled: bool,
    email_enabled: bool,
    push_enabled: bool,
    kinds: Value,
    chat_enabled: bool,
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct SendStats {
    pub sent: u64,
    pub skipped: u64,
    pub retried: u64,
    pub failed: u64,
}

enum Result_ {
    Sent,
    Skipped(&'static str),
    Retry(&'static str),
    Failed(&'static str),
}

fn valid_app_id(id: &str) -> bool {
    let labels: Vec<&str> = id.split('.').collect();
    (2..=8).contains(&labels.len())
        && labels.iter().all(|l| {
            !l.is_empty()
                && l.len() <= 63
                && l.chars()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
        })
}

/// Where a notification leads in the web app.
pub fn link(public_url: &str, subject: &Value) -> String {
    match (subject["kind"].as_str(), subject["id"].as_str()) {
        (Some("task"), Some(id)) if Uuid::parse_str(id).is_ok() => format!("{public_url}/?task={id}"),
        (Some("automation"), Some(id)) if Uuid::parse_str(id).is_ok() => {
            format!("{public_url}/?automation={id}")
        }
        (Some("file"), Some(id)) if Uuid::parse_str(id).is_ok() => format!("{public_url}/?file={id}"),
        // App ids are reverse domains: lowercase letters, digits, hyphens and dots only.
        (Some("app"), Some(id)) if valid_app_id(id) => format!("{public_url}/?app={id}"),
        _ => format!("{public_url}/"),
    }
}

/// Sends due deliveries (at most one batch).
pub async fn send_due(pool: &PgPool, ch: &Channels, now: OffsetDateTime) -> Result<SendStats, Error> {
    let claimed: Vec<Uuid> = sqlx::query_scalar(
        "UPDATE notification_deliveries SET lease_until = $1 + interval '2 minutes', attempts = attempts + 1
         WHERE id IN (SELECT id FROM notification_deliveries
                      WHERE status = 'pending' AND next_attempt_at <= $1 AND (lease_until IS NULL OR lease_until < $1)
                      ORDER BY next_attempt_at LIMIT $2 FOR UPDATE SKIP LOCKED)
         RETURNING id",
    )
    .bind(now)
    .bind(BATCH)
    .fetch_all(pool)
    .await
    .map_err(db_err)?;
    let mut stats = SendStats::default();
    if claimed.is_empty() {
        return Ok(stats);
    }
    let mailer = ch.mailer(pool).await?;
    let rows: Vec<Due> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT d.id, d.channel::text AS channel, d.attempts, d.user_id, n.id AS notification_id, n.kind,
                n.title, n.body, n.subject, n.priority, n.group_key, n.read_at IS NOT NULL AS read,
                u.email::text AS email, u.locale, u.disabled_at IS NOT NULL AS disabled, {SETTINGS_SQL}
         FROM notification_deliveries d
         JOIN notifications n ON n.id = d.notification_id
         JOIN users u ON u.id = d.user_id
         LEFT JOIN notification_settings s ON s.user_id = d.user_id
         WHERE d.id = ANY ($1) ORDER BY d.next_attempt_at"
    )))
    .bind(&claimed)
    .fetch_all(pool)
    .await
    .map_err(db_err)?;

    for d in rows {
        let channel = match d.channel.as_str() {
            "email" => Channel::Email,
            "chat" => Channel::Chat,
            _ => Channel::Push,
        };
        let mut outcomes = Vec::new();
        let result = deliver_one(pool, ch, mailer.as_deref(), &d, channel, now, &mut outcomes).await?;
        // Someone waits for the truth about a test: it is not tried again later.
        let result = match result {
            Result_::Retry(r) if d.kind == test_send::KIND => Result_::Failed(r),
            r => r,
        };
        let (status, reason, next) = match result {
            Result_::Sent => {
                stats.sent += 1;
                ("sent", None, now)
            }
            Result_::Skipped(r) => {
                stats.skipped += 1;
                ("skipped", Some(r), now)
            }
            Result_::Failed(r) => {
                stats.failed += 1;
                ("failed", Some(r), now)
            }
            Result_::Retry(r) if d.attempts >= MAX_ATTEMPTS => {
                stats.failed += 1;
                ("failed", Some(r), now)
            }
            Result_::Retry(r) => {
                stats.retried += 1;
                let wait = match d.attempts {
                    1 => Duration::minutes(1),
                    2 => Duration::minutes(5),
                    _ => Duration::minutes(30),
                };
                ("pending", Some(r), now + wait)
            }
        };
        sqlx::query(
            "UPDATE notification_deliveries SET status = $2::delivery_status, reason = $3, next_attempt_at = $4,
                    lease_until = NULL, sent_at = CASE WHEN $2 = 'sent' THEN $5 ELSE sent_at END,
                    outcomes = $6
             WHERE id = $1",
        )
        .bind(d.id)
        .bind(status)
        .bind(reason)
        .bind(next)
        .bind(now)
        .bind(serde_json::to_value(&outcomes).map_err(Error::internal)?)
        .execute(pool)
        .await
        .map_err(db_err)?;
    }
    Ok(stats)
}

async fn deliver_one(
    pool: &PgPool,
    ch: &Channels,
    mailer: Option<&dyn Mailer>,
    d: &Due,
    channel: Channel,
    now: OffsetDateTime,
    outcomes: &mut Vec<DeviceOutcome>,
) -> Result<Result_, Error> {
    if d.disabled {
        return Ok(Result_::Skipped("disabled"));
    }
    if d.read && d.kind != test_send::KIND {
        return Ok(Result_::Skipped("read"));
    }
    let s = settings::from_row((
        d.email_enabled,
        d.push_enabled,
        d.kinds.clone(),
        None,
        None,
        true,
        false,
        8,
        d.chat_enabled,
    ));
    if !s.wants(channel, &d.kind) {
        return Ok(Result_::Skipped("disabled"));
    }
    if let Some(group) = &d.group_key {
        let recent: bool = sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM notification_deliveries d JOIN notifications n ON n.id = d.notification_id
             WHERE d.user_id = $1 AND d.channel = $2::notification_channel AND d.status = 'sent'
               AND d.sent_at > $4 AND n.group_key = $3 AND n.id <> $5)",
        )
        .bind(d.user_id)
        .bind(&d.channel)
        .bind(group)
        .bind(now - GROUP_WINDOW)
        .bind(d.notification_id)
        .fetch_one(pool)
        .await
        .map_err(db_err)?;
        if recent {
            return Ok(Result_::Skipped("grouped"));
        }
    }
    let sent_last_hour: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM notification_deliveries
         WHERE user_id = $1 AND channel = $2::notification_channel AND status = 'sent' AND sent_at > $3",
    )
    .bind(d.user_id)
    .bind(&d.channel)
    .bind(now - Duration::hours(1))
    .fetch_one(pool)
    .await
    .map_err(db_err)?;
    let limit = match channel {
        Channel::Email => MAX_PER_HOUR_EMAIL,
        Channel::Push => MAX_PER_HOUR_PUSH,
        Channel::Chat => MAX_PER_HOUR_CHAT,
    };
    if sent_last_hour >= limit {
        return Ok(Result_::Skipped("rate_limited"));
    }
    let url = link(&ch.public_url, &d.subject);
    match channel {
        Channel::Email => {
            let Some(mailer) = mailer else {
                return Ok(Result_::Skipped("unavailable"));
            };
            let t = texts(&d.locale);
            let mut text = String::new();
            if let Some(b) = &d.body {
                text.push_str(b);
                text.push_str("\n\n");
            }
            text.push_str(&fill(t.open_link, &[("url", &url)]));
            text.push_str("\n\n-- \n");
            text.push_str(t.email_footer);
            let email = Email {
                to: d.email.clone(),
                subject: d.title.clone(),
                text,
            };
            Ok(match mailer.send(&email).await {
                Ok(()) => Result_::Sent,
                Err(SendError::Retry(r)) => Result_::Retry(r),
                Err(SendError::Failed(r)) => Result_::Failed(r),
            })
        }
        Channel::Push => push_to_devices(pool, ch, d, &url, outcomes).await,
        Channel::Chat => to_chats(pool, ch, d, &url, outcomes).await,
    }
}

/// Sends to the person's linked chats. WhatsApp outside its 24-hour window gets the approved
/// template when one is set up, otherwise nothing (the notification stays in the inbox).
async fn to_chats(
    pool: &PgPool,
    ch: &Channels,
    d: &Due,
    url: &str,
    outcomes: &mut Vec<DeviceOutcome>,
) -> Result<Result_, Error> {
    let links: Vec<(Uuid, Uuid, String, String, Option<OffsetDateTime>)> = sqlx::query_as(
        "SELECT id, tenant_id, channel, external_id, last_inbound_at FROM chat_links WHERE user_id = $1",
    )
    .bind(d.user_id)
    .fetch_all(pool)
    .await
    .map_err(db_err)?;
    let mut text = d.title.clone();
    if let Some(b) = &d.body {
        text.push_str("\n\n");
        text.push_str(b);
    }
    text.push_str("\n\n");
    text.push_str(url);
    let (mut sent, mut retry) = (0, None);
    for (id, tenant_id, channel, external_id, last_inbound_at) in links {
        let Some(channel) = bragnan_channels::Channel::parse(&channel) else {
            continue;
        };
        let link = bragnan_channels::links::Link {
            id,
            tenant_id,
            user_id: d.user_id,
            channel,
            external_id,
            display_name: String::new(),
            approvals: false,
            last_inbound_at,
            created_at: OffsetDateTime::UNIX_EPOCH,
        };
        let result = match (&ch.chats.whatsapp, channel) {
            (Some(w), bragnan_channels::Channel::Whatsapp) if !link.in_window() => {
                if !w.has_template() {
                    outcomes.push(chat_outcome(&link, Some("window_closed")));
                    continue;
                }
                w.send_template(&link.external_id, &d.title).await.map(Some)
            }
            _ if !ch.chats.has(channel) => continue,
            _ => {
                ch.chats
                    .send(&link, &bragnan_channels::Outgoing::text(text.clone()))
                    .await
            }
        };
        match result {
            Ok(_) => {
                sent += 1;
                outcomes.push(chat_outcome(&link, None));
            }
            Err(e) if matches!(e.kind, ErrorKind::Unavailable | ErrorKind::RateLimited) => {
                retry = Some("unavailable");
                outcomes.push(chat_outcome(&link, Some("unreachable")));
            }
            Err(e) => {
                outcomes.push(chat_outcome(&link, Some("rejected")));
                tracing::info!(channel = channel.as_str(), error = %e.message, "chat notification refused")
            }
        }
    }
    Ok(match (sent, retry) {
        (n, _) if n > 0 => Result_::Sent,
        (_, Some(r)) => Result_::Retry(r),
        _ => Result_::Skipped("unavailable"),
    })
}

fn chat_outcome(link: &bragnan_channels::links::Link, reason: Option<&str>) -> DeviceOutcome {
    DeviceOutcome {
        id: Some(link.id),
        name: Some(match link.channel {
            bragnan_channels::Channel::Telegram => "Telegram".into(),
            bragnan_channels::Channel::Whatsapp => "WhatsApp".into(),
        }),
        delivered: reason.is_none(),
        reason: reason.map(str::to_owned),
        status: None,
        removed: false,
    }
}

type Device = (Uuid, String, Vec<u8>, Vec<u8>, i32, Option<String>);

async fn push_to_devices(
    pool: &PgPool,
    ch: &Channels,
    d: &Due,
    url: &str,
    outcomes: &mut Vec<DeviceOutcome>,
) -> Result<Result_, Error> {
    let devices: Vec<Device> = sqlx::query_as(
        "SELECT id, endpoint, p256dh, auth, failures, label FROM push_subscriptions WHERE user_id = $1",
    )
    .bind(d.user_id)
    .fetch_all(pool)
    .await
    .map_err(db_err)?;
    // Phones whose device session is still valid.
    let phones: Vec<(Uuid, String, i32, Option<String>)> = match &ch.mobile {
        Some(_) => sqlx::query_as(
            "SELECT m.id, m.token, m.failures, m.label FROM mobile_push_tokens m JOIN sessions s ON s.id = m.session_id
             WHERE m.user_id = $1 AND s.revoked_at IS NULL AND s.expires_at > now()",
        )
        .bind(d.user_id)
        .fetch_all(pool)
        .await
        .map_err(db_err)?,
        None => Vec::new(),
    };
    if devices.is_empty() && phones.is_empty() {
        return Ok(Result_::Skipped("no_device"));
    }
    let urgency = match d.priority {
        Priority::High => Urgency::High,
        Priority::Normal => Urgency::Normal,
        Priority::Low => Urgency::Low,
    };
    let mut tally = Tally::default();
    if !devices.is_empty() {
        match ch.vapid(pool).await {
            Ok(vapid) => {
                let payload = json!({
                    "id": d.notification_id,
                    "kind": d.kind,
                    "title": d.title,
                    "body": d.body.as_deref().map(|b| crate::clip(b, 300)),
                    "url": url,
                    "tag": d.group_key.clone().unwrap_or_else(|| d.notification_id.to_string()),
                })
                .to_string();
                for (id, endpoint, p256dh, auth, failures, label) in devices {
                    let answer = webpush::send(
                        &vapid,
                        &ch.push_contact,
                        ch.push_policy,
                        &webpush::Message {
                            endpoint: &endpoint,
                            p256dh: &p256dh,
                            auth: &auth,
                            payload: payload.as_bytes(),
                            urgency,
                            topic: d.group_key.as_deref().map(webpush::topic),
                            ttl_secs: 24 * 3600,
                        },
                    )
                    .await;
                    outcomes.push(
                        record(
                            pool,
                            "push_subscriptions",
                            id,
                            label,
                            failures,
                            answer,
                            &mut tally,
                        )
                        .await?,
                    );
                }
            }
            Err(_) => tally.retry = Some("vapid"),
        }
    }
    if let (Some(mobile), false) = (&ch.mobile, phones.is_empty()) {
        let instance: Option<Uuid> =
            sqlx::query_scalar("SELECT id FROM instance_keys WHERE name = 'instance.identity'")
                .fetch_optional(pool)
                .await
                .map_err(db_err)?;
        let t = texts(&d.locale);
        for (id, token, failures, label) in phones {
            let answer = crate::expo::send(
                mobile,
                &crate::expo::Message {
                    token: &token,
                    title: t.mobile_title,
                    body: t.mobile_body,
                    instance_id: instance.unwrap_or_default(),
                    notification_id: d.notification_id,
                    urgency,
                    collapse: d.group_key.as_deref().map(webpush::topic),
                },
            )
            .await;
            outcomes.push(
                record(
                    pool,
                    "mobile_push_tokens",
                    id,
                    label,
                    failures,
                    answer,
                    &mut tally,
                )
                .await?,
            );
        }
    }
    Ok(match tally {
        Tally { delivered: true, .. } => Result_::Sent,
        Tally { retry: Some(r), .. } => Result_::Retry(r),
        _ => Result_::Failed("no_device_accepted"),
    })
}

/// What the devices of one delivery answered, together.
#[derive(Default)]
struct Tally {
    delivered: bool,
    retry: Option<&'static str>,
}

/// Keeps a device's record up to date after one send: a device gone, or failing five times in a
/// row, is forgotten. Returns what to say about it.
async fn record(
    pool: &PgPool,
    table: &'static str,
    id: Uuid,
    label: Option<String>,
    failures: i32,
    (outcome, status): (Outcome, Option<u16>),
    tally: &mut Tally,
) -> Result<DeviceOutcome, Error> {
    let reason = match outcome {
        Outcome::Delivered => None,
        Outcome::Gone => Some("expired"),
        Outcome::Failed(r) | Outcome::Retry(r) => Some(r),
    };
    let removed = match outcome {
        Outcome::Gone => true,
        Outcome::Failed(_) => failures + 1 >= 5,
        _ => false,
    };
    tally.delivered |= reason.is_none();
    if let Outcome::Retry(r) = outcome {
        tally.retry = Some(r);
    }
    let sql = if removed {
        format!("DELETE FROM {table} WHERE id = $1")
    } else if reason.is_none() {
        format!("UPDATE {table} SET failures = 0, last_success_at = now() WHERE id = $1")
    } else {
        format!("UPDATE {table} SET failures = failures + 1 WHERE id = $1")
    };
    sqlx::query(sqlx::AssertSqlSafe(sql))
        .bind(id)
        .execute(pool)
        .await
        .map_err(db_err)?;
    Ok(DeviceOutcome {
        id: Some(id),
        name: label,
        delivered: reason.is_none(),
        reason: reason.map(str::to_owned),
        status: status.filter(|_| reason.is_some()),
        removed,
    })
}

// ── 3. Digest ───────────────────────────────────────────────────────────────

const DIGEST_MAX_LINES: usize = 50;

/// Sends the daily digest to users whose digest hour has come; returns how many were sent.
pub async fn send_digests(pool: &PgPool, ch: &Channels, now: OffsetDateTime) -> Result<u64, Error> {
    // Set-aside deliveries of people who turned the digest (or email) off are dropped.
    sqlx::query(
        "UPDATE notification_deliveries d SET status = 'skipped', reason = 'disabled'
         WHERE d.status = 'digest' AND NOT EXISTS (
            SELECT 1 FROM notification_settings s WHERE s.user_id = d.user_id AND s.digest_enabled AND s.email_enabled)",
    )
    .execute(pool)
    .await
    .map_err(db_err)?;
    let Some(mailer) = ch.mailer(pool).await? else {
        return Ok(0);
    };
    type Candidate = (Uuid, String, String, String, i16, Option<OffsetDateTime>);
    let users: Vec<Candidate> = sqlx::query_as(
        "SELECT s.user_id, u.email::text, u.locale, u.timezone, s.digest_hour, s.last_digest_at
         FROM notification_settings s JOIN users u ON u.id = s.user_id
         WHERE s.digest_enabled AND s.email_enabled AND u.disabled_at IS NULL
           AND EXISTS (SELECT 1 FROM notification_deliveries d WHERE d.user_id = s.user_id AND d.status = 'digest')",
    )
    .fetch_all(pool)
    .await
    .map_err(db_err)?;
    let mut sent = 0;
    for (user_id, email, locale, tz, hour, last) in users {
        if local_hour(now, &tz) != hour || last.is_some_and(|l| now - l < Duration::hours(20)) {
            continue;
        }
        let mut tx = pool.begin().await.map_err(db_err)?;
        let items: Vec<(Uuid, String, Option<String>, bool)> = sqlx::query_as(
            "SELECT d.id, n.title, n.body, n.read_at IS NOT NULL FROM notification_deliveries d
             JOIN notifications n ON n.id = d.notification_id
             WHERE d.user_id = $1 AND d.status = 'digest'
             ORDER BY n.created_at FOR UPDATE OF d SKIP LOCKED",
        )
        .bind(user_id)
        .fetch_all(&mut *tx)
        .await
        .map_err(db_err)?;
        let (read, unread): (Vec<_>, Vec<_>) = items.into_iter().partition(|i| i.3);
        let read_ids: Vec<Uuid> = read.iter().map(|i| i.0).collect();
        sqlx::query(
            "UPDATE notification_deliveries SET status = 'skipped', reason = 'read' WHERE id = ANY ($1)",
        )
        .bind(&read_ids)
        .execute(&mut *tx)
        .await
        .map_err(db_err)?;
        if !unread.is_empty() {
            let t = texts(&locale);
            let mut text = format!("{}\n\n", t.digest_intro);
            for (_, title, body, _) in unread.iter().take(DIGEST_MAX_LINES) {
                text.push_str("• ");
                text.push_str(title);
                if let Some(b) = body {
                    text.push_str(" — ");
                    text.push_str(&crate::clip(b, 160));
                }
                text.push('\n');
            }
            if unread.len() > DIGEST_MAX_LINES {
                text.push_str(&format!("… +{}\n", unread.len() - DIGEST_MAX_LINES));
            }
            text.push('\n');
            text.push_str(&fill(t.open_link, &[("url", &format!("{}/", ch.public_url))]));
            text.push_str("\n\n-- \n");
            text.push_str(t.email_footer);
            let n = unread.len().to_string();
            let result = mailer
                .send(&Email {
                    to: email,
                    subject: fill(t.digest_subject, &[("n", &n)]),
                    text,
                })
                .await;
            let ids: Vec<Uuid> = unread.iter().map(|i| i.0).collect();
            match result {
                // Left as is: retried at the next run within the digest hour.
                Err(SendError::Retry(_)) => {
                    tx.rollback().await.map_err(db_err)?;
                    continue;
                }
                Err(SendError::Failed(r)) => {
                    sqlx::query(
                        "UPDATE notification_deliveries SET status = 'failed', reason = $2 WHERE id = ANY ($1)",
                    )
                    .bind(&ids)
                    .bind(r)
                    .execute(&mut *tx)
                    .await
                    .map_err(db_err)?;
                }
                Ok(()) => {
                    sqlx::query(
                        "UPDATE notification_deliveries SET status = 'sent', sent_at = $2 WHERE id = ANY ($1)",
                    )
                    .bind(&ids)
                    .bind(now)
                    .execute(&mut *tx)
                    .await
                    .map_err(db_err)?;
                    sent += 1;
                }
            }
        }
        sqlx::query("UPDATE notification_settings SET last_digest_at = $2 WHERE user_id = $1")
            .bind(user_id)
            .bind(now)
            .execute(&mut *tx)
            .await
            .map_err(db_err)?;
        tx.commit().await.map_err(db_err)?;
    }
    Ok(sent)
}

/// One full pass: dispatch, send, digests.
pub async fn run(pool: &PgPool, ch: &Channels) -> Result<SendStats, Error> {
    let now = OffsetDateTime::now_utc();
    // Bounded: a backlog is worked off over several runs.
    for _ in 0..10 {
        if dispatch(pool, ch, now).await? < BATCH as u64 {
            break;
        }
    }
    let mut total = SendStats::default();
    for _ in 0..5 {
        let s = send_due(pool, ch, now).await?;
        total.sent += s.sent;
        total.skipped += s.skipped;
        total.retried += s.retried;
        total.failed += s.failed;
        if s.sent + s.skipped + s.retried + s.failed < BATCH as u64 {
            break;
        }
    }
    total.sent += send_digests(pool, ch, now).await?;
    Ok(total)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use time::macros::datetime;

    #[test]
    fn quiet_hours_wrap_midnight_in_local_time() {
        // 23:30 in Paris (summer, UTC+2) with quiet hours 22:00–07:00 → ends 07:00 next day.
        let now = datetime!(2027-07-01 21:30 UTC);
        let until = quiet_until(now, "Europe/Paris", 22 * 60, 7 * 60).unwrap();
        assert_eq!(until, datetime!(2027-07-02 05:00 UTC));
        // 06:00 local, still quiet, ends the same morning.
        let early = datetime!(2027-07-02 04:00 UTC);
        assert_eq!(
            quiet_until(early, "Europe/Paris", 22 * 60, 7 * 60).unwrap(),
            until
        );
        // Noon local: not quiet.
        assert!(quiet_until(datetime!(2027-07-02 10:00 UTC), "Europe/Paris", 22 * 60, 7 * 60).is_none());
        // A daytime window (13:00–14:00).
        let lunch = quiet_until(datetime!(2027-07-02 11:15 UTC), "Europe/Paris", 13 * 60, 14 * 60).unwrap();
        assert_eq!(lunch, datetime!(2027-07-02 12:00 UTC));
    }

    #[test]
    fn plans_follow_priority_digest_and_quiet_hours() {
        let now = datetime!(2027-07-01 21:30 UTC);
        let mut s = Settings {
            email_enabled: true,
            quiet_start: Some(22 * 60),
            quiet_end: Some(7 * 60),
            ..Settings::default()
        };
        let tz = "Europe/Paris";
        let morning = datetime!(2027-07-02 05:00 UTC);
        assert_eq!(
            plan(Channel::Push, &s, Priority::Normal, false, now, tz),
            Some(Plan::Now(morning))
        );
        assert_eq!(
            plan(Channel::Push, &s, Priority::High, false, now, tz),
            Some(Plan::Now(now))
        );
        assert_eq!(plan(Channel::Push, &s, Priority::Low, false, now, tz), None);
        assert_eq!(plan(Channel::Push, &s, Priority::Normal, true, now, tz), None);
        assert_eq!(plan(Channel::Email, &s, Priority::Low, false, now, tz), None);
        s.digest_enabled = true;
        assert_eq!(
            plan(Channel::Email, &s, Priority::Normal, false, now, tz),
            Some(Plan::Digest)
        );
        assert_eq!(
            plan(Channel::Email, &s, Priority::High, false, now, tz),
            Some(Plan::Now(now))
        );
        s.quiet_allow_urgent = false;
        assert_eq!(
            plan(Channel::Email, &s, Priority::High, false, now, tz),
            Some(Plan::Now(morning))
        );
    }

    #[test]
    fn links_only_point_into_the_app() {
        let id = Uuid::new_v4();
        assert_eq!(
            link(
                "https://b.example",
                &json!({"kind": "task", "id": id.to_string()})
            ),
            format!("https://b.example/?task={id}")
        );
        assert_eq!(
            link("https://b.example", &json!({"kind": "task", "id": "../x"})),
            "https://b.example/"
        );
        assert_eq!(
            link(
                "https://b.example",
                &json!({"kind": "automation", "id": id.to_string()})
            ),
            format!("https://b.example/?automation={id}")
        );
        assert_eq!(
            link(
                "https://b.example",
                &json!({"kind": "file", "id": id.to_string()})
            ),
            format!("https://b.example/?file={id}")
        );
        assert_eq!(
            link(
                "https://b.example",
                &json!({"kind": "app", "id": "org.example.weather"})
            ),
            "https://b.example/?app=org.example.weather"
        );
        assert_eq!(
            link(
                "https://b.example",
                &json!({"kind": "app", "id": "x&next=//evil"})
            ),
            "https://b.example/"
        );
        assert_eq!(link("https://b.example", &json!({})), "https://b.example/");
    }
}
