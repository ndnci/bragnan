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
//! 4. [`remind`] says again what still waits for a decision, a few times (ADR-0224).
//! 5. [`send_subject_digests`] sends one message a day per subject the person put in digest mode
//!    (ADR-0068). A silent subject's messages stay in the inbox; chat messages of one subject sent
//!    together go out as one WhatsApp message, and to the subject's own Telegram topic.

use std::collections::BTreeMap;
use std::sync::Arc;

use bragnan_core::{
    app_links,
    error::{Error, ErrorKind},
};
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
use crate::follow::{Follow, rule};
use crate::outgoing::Outgoing;
use crate::reminders;
use crate::settings::{self, Channel, Settings};
use crate::subjects::Delivery;
use crate::test_send::{self, Outcome as DeviceOutcome};
use crate::text::{fill, texts, theme_name};
use crate::webpush::{self, Outcome, Urgency, Vapid};

/// The worker's job that runs [`run`], every minute and as soon as a test is sent.
pub const JOB_KIND: &str = "notify.deliver";

const VAPID_KEY: &str = "vapid";
const KEY_PURPOSE: &str = "instance.key";
/// A notification older than this when dispatched (e.g. the worker was down) does not interrupt.
pub(crate) const STALE_AFTER: Duration = Duration::hours(12);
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
    /// The chat apps the instance has set up.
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
    delivery: Delivery,
    reminders: bool,
    reminder_first_min: i16,
    reminder_count: i16,
}

/// Coalesced settings columns (defaults when the user never saved settings).
const SETTINGS_SQL: &str = "COALESCE(s.email_enabled, false) AS email_enabled,
    COALESCE(s.push_enabled, true) AS push_enabled, COALESCE(s.kinds, '{}'::jsonb) AS kinds,
    s.quiet_start, s.quiet_end, COALESCE(s.quiet_allow_urgent, true) AS quiet_allow_urgent,
    COALESCE(s.digest_enabled, false) AS digest_enabled, COALESCE(s.digest_hour, 8::smallint) AS digest_hour,
    COALESCE(s.chat_enabled, true) AS chat_enabled, COALESCE(s.reminders, true) AS reminders,
    COALESCE(s.reminder_first_min, 60::smallint) AS reminder_first_min,
    COALESCE(s.reminder_count, 4::smallint) AS reminder_count";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Plan {
    Now(OffsetDateTime),
    Digest,
}

pub(crate) fn plan(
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
                COALESCE(sj.delivery, 'immediate'::subject_delivery) AS delivery,
                {SETTINGS_SQL}
         FROM notifications n
         JOIN users u ON u.id = n.user_id
         LEFT JOIN notification_settings s ON s.user_id = n.user_id
         LEFT JOIN subjects sj ON sj.id = n.subject_id
         WHERE n.dispatched_at IS NULL
         ORDER BY n.created_at LIMIT $1 FOR UPDATE OF n SKIP LOCKED"
    )))
    .bind(BATCH)
    .bind(ch.mobile.is_some())
    .fetch_all(&mut *tx)
    .await
    .map_err(db_err)?;
    let mut ids = Vec::with_capacity(rows.len());
    // What waits for a decision, and when it is said again.
    let (mut waiting, mut again) = (Vec::new(), Vec::new());
    for r in rows {
        ids.push(r.id);
        // A silent subject stays in the inbox.
        if r.disabled || r.delivery == Delivery::Silent {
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
            true,
            r.reminders,
            r.reminder_first_min,
            r.reminder_count,
        ));
        let stale = now - r.created_at > STALE_AFTER;
        // One in a daily digest is said there: it interrupts nobody, then or later.
        if s.reminders
            && r.delivery == Delivery::Immediate
            && r.priority != Priority::Low
            && !stale
            && rule(&r.kind) == Some(Follow::Settled)
            && let Some(wait) = reminders::after(s.reminder_first_min, s.reminder_count, 0)
        {
            waiting.push(r.id);
            again.push(r.created_at + wait);
        }
        for (channel, available, name) in [
            (Channel::Push, r.has_devices, "push"),
            (Channel::Email, has_mailer, "email"),
            (Channel::Chat, r.has_chats && ch.chats.any(), "chat"),
        ] {
            if !available || !s.wants(channel, &r.kind) {
                continue;
            }
            // A subject in digest mode keeps everything for its daily message.
            let (status, at, subject_digest) = if r.delivery == Delivery::Digest {
                ("digest", now, true)
            } else {
                match plan(channel, &s, r.priority, stale, now, &r.timezone) {
                    None => continue,
                    Some(Plan::Now(at)) => ("pending", at, false),
                    Some(Plan::Digest) => ("digest", now, false),
                }
            };
            sqlx::query(
                "INSERT INTO notification_deliveries
                    (id, tenant_id, user_id, notification_id, channel, status, next_attempt_at, subject_digest)
                 VALUES ($1, $2, $3, $4, $5::notification_channel, $6::delivery_status, $7, $8)
                 ON CONFLICT (notification_id, channel) DO NOTHING",
            )
            .bind(Uuid::new_v4())
            .bind(r.tenant_id)
            .bind(r.user_id)
            .bind(r.id)
            .bind(name)
            .bind(status)
            .bind(at)
            .bind(subject_digest)
            .execute(&mut *tx)
            .await
            .map_err(db_err)?;
        }
    }
    if !waiting.is_empty() {
        // Already read, it still waits: opening it is not an answer. One answered before it was sent does not.
        sqlx::query(
            "UPDATE notifications n SET next_reminder_at = w.at
               FROM unnest($1::uuid[], $2::timestamptz[]) AS w (id, at) WHERE n.id = w.id AND NOT n.settled",
        )
        .bind(&waiting)
        .bind(&again)
        .execute(&mut *tx)
        .await
        .map_err(db_err)?;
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
    subject_id: Option<Uuid>,
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct SendStats {
    pub sent: u64,
    pub skipped: u64,
    pub retried: u64,
    pub failed: u64,
}

#[derive(Clone, Copy)]
enum Result_ {
    Sent,
    Skipped(&'static str),
    Retry(&'static str),
    Failed(&'static str),
}

/// Where a notification leads in the web app: its subject's own address, or the app itself when the
/// subject has none or is not what it should be.
pub fn link(public_url: &str, subject: &Value) -> String {
    let id = subject["id"].as_str().unwrap_or_default();
    let uuid = Uuid::parse_str(id).ok();
    let path = match subject["kind"].as_str() {
        Some("task") => uuid.map(app_links::task),
        Some("goal") => Some(app_links::GOALS.to_owned()),
        Some("call") => Some(app_links::CALLS.to_owned()),
        // A run that a limit stopped is gone on with in its request.
        Some("automation") => subject["run"]
            .as_str()
            .and_then(|r| Uuid::parse_str(r).ok())
            .map(app_links::request)
            .or_else(|| uuid.map(app_links::automation)),
        Some("run") => uuid.map(app_links::request),
        // What waits for an answer is in its request, with the buttons.
        Some("approval") => subject["run_id"]
            .as_str()
            .and_then(|r| Uuid::parse_str(r).ok())
            .map(app_links::request),
        Some("file") => uuid.map(app_links::file),
        Some("page") => uuid.map(app_links::page),
        Some("home") => uuid.map(app_links::home),
        Some("thread") => uuid.map(app_links::thread),
        Some("person") => uuid.map(app_links::person),
        Some("skill") => uuid.map(app_links::skill),
        Some("catalog_skill") => app_links::catalog_skill(id),
        Some("app_draft") => uuid.map(app_links::app_draft),
        Some("inbox_subject") => uuid.map(app_links::inbox_subject),
        Some("app") => app_links::app(id),
        // Submissions to an instance's own registry are reviewed in Apps.
        Some("app_submission") => Some("/apps".to_owned()),
        Some("settings") => app_links::section(id).map(str::to_owned),
        Some("health") => Some("/health".to_owned()),
        Some("memory") => Some("/memory".to_owned()),
        _ => None,
    };
    format!("{public_url}{}", path.as_deref().unwrap_or("/"))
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
                n.title, n.body, n.subject, n.priority, n.group_key, n.read_at IS NOT NULL AS read, n.subject_id,
                u.email::text AS email, u.locale, u.disabled_at IS NOT NULL AS disabled, {SETTINGS_SQL}
         FROM notification_deliveries d
         JOIN notifications n ON n.id = d.notification_id
         JOIN users u ON u.id = d.user_id
         LEFT JOIN notification_settings s ON s.user_id = d.user_id
         WHERE d.id = ANY ($1) ORDER BY d.next_attempt_at, n.created_at, n.id"
    )))
    .bind(&claimed)
    .fetch_all(pool)
    .await
    .map_err(db_err)?;

    // Chat messages wait to be sent together, per person and subject.
    let mut chats: BTreeMap<(Uuid, Option<Uuid>, bool), Vec<Due>> = BTreeMap::new();
    for d in rows {
        let channel = match d.channel.as_str() {
            "email" => Channel::Email,
            "chat" => Channel::Chat,
            _ => Channel::Push,
        };
        if let Some(skip) = skip_reason(pool, &d, channel, now).await? {
            finish(pool, &d, skip, now, &[], &mut stats).await?;
            continue;
        }
        if channel == Channel::Chat {
            // A test goes on its own, so what it reports is about it alone.
            let test = d.kind == test_send::NOTIFICATION;
            chats.entry((d.user_id, d.subject_id, test)).or_default().push(d);
            continue;
        }
        let mut outcomes = Vec::new();
        let result = deliver_one(pool, ch, mailer.as_deref(), &d, channel, &mut outcomes).await?;
        finish(pool, &d, result, now, &outcomes, &mut stats).await?;
    }
    for ((user_id, subject_id, _), items) in chats {
        let locale = items[0].locale.clone();
        let subject = subject_info(pool, subject_id, &locale).await?;
        let lines: Vec<Item> = items
            .iter()
            .map(|d| Item {
                kind: d.kind.clone(),
                title: d.title.clone(),
                body: d.body.clone(),
                link: link(&ch.public_url, &d.subject),
            })
            .collect();
        let mut outcomes = Vec::new();
        let result = to_chats(
            pool,
            ch,
            user_id,
            &locale,
            subject.as_ref(),
            &lines,
            false,
            &mut outcomes,
        )
        .await?;
        // Every message of the batch went out in the same send.
        for d in &items {
            finish(pool, d, result, now, &outcomes, &mut stats).await?;
        }
    }
    Ok(stats)
}

/// Records how one delivery ended, and what each device or chat answered.
async fn finish(
    pool: &PgPool,
    d: &Due,
    result: Result_,
    now: OffsetDateTime,
    outcomes: &[DeviceOutcome],
    stats: &mut SendStats,
) -> Result<(), Error> {
    // Someone waits for the truth about a test: it is not tried again later.
    let result = match result {
        Result_::Retry(r) if d.kind == test_send::NOTIFICATION => Result_::Failed(r),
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
    .bind(serde_json::to_value(outcomes).map_err(Error::internal)?)
    .execute(pool)
    .await
    .map_err(db_err)?;
    Ok(())
}

/// Why a delivery is not sent (read already, turned off, just sent for its group, too many in
/// the last hour); `None` when it may go.
async fn skip_reason(
    pool: &PgPool,
    d: &Due,
    channel: Channel,
    now: OffsetDateTime,
) -> Result<Option<Result_>, Error> {
    if d.disabled {
        return Ok(Some(Result_::Skipped("disabled")));
    }
    // Someone waits for the truth about a test: it goes even once read.
    if d.read && d.kind != test_send::NOTIFICATION {
        return Ok(Some(Result_::Skipped("read")));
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
        true,
        false,
        60,
        1,
    ));
    if !s.wants(channel, &d.kind) {
        return Ok(Some(Result_::Skipped("disabled")));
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
            return Ok(Some(Result_::Skipped("grouped")));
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
        return Ok(Some(Result_::Skipped("rate_limited")));
    }
    Ok(None)
}

async fn deliver_one(
    pool: &PgPool,
    ch: &Channels,
    mailer: Option<&dyn Mailer>,
    d: &Due,
    channel: Channel,
    outcomes: &mut Vec<DeviceOutcome>,
) -> Result<Result_, Error> {
    let url = link(&ch.public_url, &d.subject);
    match channel {
        Channel::Email => {
            let Some(mailer) = mailer else {
                return Ok(Result_::Skipped("unavailable"));
            };
            let t = texts(&d.locale);
            let mut text = String::new();
            if let Some(b) = &d.body {
                text.push_str(&crate::plain(&d.kind, b, true));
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
        Channel::Push => {
            let body = d.body.as_deref().map(|b| crate::plain(&d.kind, b, false));
            push_to_devices(
                pool,
                ch,
                &PushMsg {
                    user_id: d.user_id,
                    notification_id: Some(d.notification_id),
                    subject_id: d.subject_id,
                    kind: &d.kind,
                    title: &d.title,
                    body: body.as_deref(),
                    url: &url,
                    tag: d.group_key.clone(),
                    priority: d.priority,
                    locale: &d.locale,
                },
                outcomes,
            )
            .await
        }
        // Chat deliveries are sent together per subject by `send_due`.
        Channel::Chat => Ok(Result_::Skipped("unavailable")),
    }
}

/// One message of a chat delivery.
struct Item {
    kind: String,
    title: String,
    body: Option<String>,
    link: String,
}

/// A subject's id and its name in the person's language.
struct SubjectInfo {
    id: Uuid,
    name: String,
}

/// The link that opens a subject in the inbox.
pub fn subject_link(public_url: &str, id: Uuid) -> String {
    format!("{public_url}{}", app_links::inbox_subject(id))
}

async fn subject_info(pool: &PgPool, id: Option<Uuid>, locale: &str) -> Result<Option<SubjectInfo>, Error> {
    let Some(id) = id else {
        return Ok(None);
    };
    let row: Option<(String, Option<String>)> = sqlx::query_as(
        "SELECT s.key, COALESCE(a.name, s.name) FROM subjects s
         LEFT JOIN automations a ON a.id::text = substr(s.key, 12) AND s.key LIKE 'automation:%'
         WHERE s.id = $1",
    )
    .bind(id)
    .fetch_optional(pool)
    .await
    .map_err(db_err)?;
    Ok(row.map(|(key, name)| SubjectInfo {
        id,
        name: match (key.starts_with("automation:"), name) {
            (true, Some(n)) => n,
            (true, None) => theme_name(locale, "general").to_owned(),
            (false, _) => theme_name(locale, &key).to_owned(),
        },
    }))
}

impl Item {
    /// The title, unless the message is shown under a subject of that name and has something else to say.
    fn title_under(&self, subject: Option<&SubjectInfo>) -> Option<&str> {
        let said = subject.is_some_and(|s| s.name.trim() == self.title.trim()) && self.body.is_some();
        (!said).then_some(self.title.as_str())
    }
}

/// One message in full: its title, its text and where to open it. What the assistant wrote keeps its marks,
/// which each chat app shows its own way.
fn one_text(i: &Item, subject: Option<&SubjectInfo>) -> bragnan_channels::Outgoing {
    let title = i.title_under(subject);
    let written = crate::is_markdown(&i.kind);
    let title = title.map(|t| if written { escaped(t) } else { t.to_owned() });
    let parts: Vec<&str> = [title.as_deref(), i.body.as_deref(), Some(&i.link)]
        .into_iter()
        .flatten()
        .collect();
    let text = parts.join("\n\n");
    if written {
        bragnan_channels::Outgoing::markdown(text)
    } else {
        bragnan_channels::Outgoing::text(text)
    }
}

/// Words that are not Markdown, for a text that is.
fn escaped(words: &str) -> String {
    let mut out = String::with_capacity(words.len());
    for c in words.chars() {
        if c.is_ascii_punctuation() {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

/// Several messages as one: a line each, then where to read them all.
fn list_text(items: &[Item], subject: Option<&SubjectInfo>, link: &str) -> String {
    format!("{}\n\n{link}", lines(items, subject))
}

/// A line for each message.
fn lines(items: &[Item], subject: Option<&SubjectInfo>) -> String {
    let mut text = String::new();
    for i in items.iter().take(DIGEST_MAX_LINES) {
        let body = i.body.as_deref().map(|b| in_a_line(&i.kind, b));
        let parts: Vec<&str> = [i.title_under(subject), body.as_deref()]
            .into_iter()
            .flatten()
            .collect();
        text.push_str("• ");
        text.push_str(&parts.join(" — "));
        text.push('\n');
    }
    if items.len() > DIGEST_MAX_LINES {
        text.push_str(&format!("… +{}", items.len() - DIGEST_MAX_LINES));
    }
    text.truncate(text.trim_end().len());
    text
}

/// The start of a message, on one line.
fn in_a_line(kind: &str, body: &str) -> String {
    let words = crate::plain(kind, body, false);
    crate::clip(&words.split_whitespace().collect::<Vec<_>>().join(" "), 160)
}

fn count_text(locale: &str, n: usize) -> String {
    let t = texts(locale);
    if n == 1 {
        t.one_new.to_owned()
    } else {
        fill(t.many_new, &[("n", &n.to_string())])
    }
}

/// The thread of a subject in one linked chat (a Telegram topic), made on first use. `None` when
/// the chat app refuses (a bot without topics, an older API): the message then starts with the
/// subject's name in bold.
async fn thread_for(
    pool: &PgPool,
    app: &dyn bragnan_channels::ChatChannel,
    link: &bragnan_channels::links::Link,
    subject: &SubjectInfo,
) -> Result<Option<String>, Error> {
    let known: Option<String> = sqlx::query_scalar(
        "SELECT thread_id FROM chat_subject_threads WHERE link_id = $1 AND subject_id = $2",
    )
    .bind(link.id)
    .bind(subject.id)
    .fetch_optional(pool)
    .await
    .map_err(db_err)?;
    if known.is_some() {
        return Ok(known);
    }
    let Ok(thread) = app.create_topic(&link.external_id, &subject.name).await else {
        return Ok(None);
    };
    sqlx::query(
        "INSERT INTO chat_subject_threads (link_id, subject_id, tenant_id, thread_id) VALUES ($1, $2, $3, $4)
         ON CONFLICT (link_id, subject_id) DO NOTHING",
    )
    .bind(link.id)
    .bind(subject.id)
    .bind(link.tenant_id)
    .bind(&thread)
    .execute(pool)
    .await
    .map_err(db_err)?;
    Ok(Some(thread))
}

/// Sends to one chat, in the subject's thread when the chat app has threads, otherwise under the
/// subject's name in bold. A thread the person deleted is forgotten and the message goes to the
/// chat itself.
async fn to_chat(
    pool: &PgPool,
    app: &dyn bragnan_channels::ChatChannel,
    link: &bragnan_channels::links::Link,
    subject: Option<&SubjectInfo>,
    message: bragnan_channels::Outgoing,
) -> Result<String, Error> {
    let thread = match subject {
        Some(s) if app.topics().await => thread_for(pool, app, link, s).await?,
        _ => None,
    };
    let headed = |out: bragnan_channels::Outgoing| match subject {
        Some(s) => out.headed(&s.name),
        None => out,
    };
    let Some(thread) = thread else {
        return app.send(&link.external_id, &headed(message)).await;
    };
    let out = message.clone().in_thread(Some(thread));
    match app.send(&link.external_id, &out).await {
        Err(e) if e.kind == ErrorKind::BadRequest => {
            if let Some(s) = subject {
                sqlx::query("DELETE FROM chat_subject_threads WHERE link_id = $1 AND subject_id = $2")
                    .bind(link.id)
                    .bind(s.id)
                    .execute(pool)
                    .await
                    .map_err(db_err)?;
            }
            app.send(&link.external_id, &headed(message)).await
        }
        r => r,
    }
}

/// A chat link as notifications read it: with the sealed destination of a one-way app.
type ChatLinkRow = (
    Uuid,
    Uuid,
    String,
    String,
    Option<OffsetDateTime>,
    Option<i32>,
    Option<Vec<u8>>,
    Option<Vec<u8>>,
);

/// Sends messages of one subject to the person's linked chats: one message each (in the
/// subject's thread where there are threads), or one message for all of them under the subject's
/// name where each message counts ([`bragnan_channels::About::batches`], WhatsApp), and
/// `together` (a digest) makes one message everywhere. Outside a chat app's reply window, the
/// approved template goes when one is set up, otherwise nothing (the messages stay in the inbox).
/// What each chat answered goes into `outcomes`.
#[allow(clippy::too_many_arguments)]
async fn to_chats(
    pool: &PgPool,
    ch: &Channels,
    user_id: Uuid,
    locale: &str,
    subject: Option<&SubjectInfo>,
    items: &[Item],
    together: bool,
    outcomes: &mut Vec<DeviceOutcome>,
) -> Result<Result_, Error> {
    if items.is_empty() {
        return Ok(Result_::Skipped("empty"));
    }
    let links: Vec<ChatLinkRow> = sqlx::query_as(
        "SELECT id, tenant_id, channel, external_id, last_inbound_at, key_version, wrapped_dek, ciphertext
         FROM chat_links WHERE user_id = $1",
    )
    .bind(user_id)
    .fetch_all(pool)
    .await
    .map_err(db_err)?;
    let all_link = subject.map_or_else(
        || format!("{}/", ch.public_url),
        |s| subject_link(&ch.public_url, s.id),
    );
    let combined = || {
        if items.len() == 1 && !together {
            one_text(&items[0], subject)
        } else {
            bragnan_channels::Outgoing::text(list_text(items, subject, &all_link))
        }
    };
    let (mut sent, mut retry) = (0, None);
    for (id, tenant_id, channel, external_id, last_inbound_at, key_version, wrapped_dek, ciphertext) in links
    {
        let Some(channel) = bragnan_channels::Channel::parse(&channel) else {
            continue;
        };
        let Some(app) = ch.chats.get(channel) else {
            continue;
        };
        // A one-way app sends to the destination the person gave, sealed until now.
        let external_id = match (key_version, wrapped_dek, ciphertext) {
            (Some(v), Some(wrapped_dek), Some(ciphertext)) => {
                let sealed = Sealed {
                    key_version: u32::try_from(v).unwrap_or_default(),
                    wrapped_dek,
                    ciphertext,
                };
                let opened = ch
                    .envelope
                    .open(
                        tenant_id,
                        id,
                        bragnan_channels::links::DESTINATION_PURPOSE,
                        &sealed,
                    )
                    .ok()
                    .and_then(|plain| String::from_utf8(plain.to_vec()).ok());
                let Some(to) = opened else {
                    tracing::warn!(channel = channel.as_str(), link = %id, "chat destination could not be opened");
                    continue;
                };
                to
            }
            _ => external_id,
        };
        let link = bragnan_channels::links::Link {
            id,
            tenant_id,
            user_id,
            channel,
            external_id,
            // A notice goes to the private chat, never to a group.
            place: None,
            display_name: String::new(),
            approvals: false,
            last_inbound_at,
            created_at: OffsetDateTime::UNIX_EPOCH,
        };
        let results: Vec<Result<String, Error>> = if !link.in_window() {
            if !app.can_send_late() {
                outcomes.push(chat_outcome(&link, Some("window_closed")));
                continue;
            }
            let what = if items.len() == 1 {
                items[0].title.clone()
            } else {
                count_text(locale, items.len())
            };
            let line = match subject {
                Some(s) => format!("{}: {what}", s.name),
                None => what,
            };
            vec![app.send_late(&link.external_id, &line).await]
        } else {
            let messages: Vec<bragnan_channels::Outgoing> = if together || channel.about().batches {
                vec![combined()]
            } else {
                items.iter().map(|i| one_text(i, subject)).collect()
            };
            let mut out = Vec::with_capacity(messages.len());
            for message in messages {
                out.push(to_chat(pool, app.as_ref(), &link, subject, message).await);
            }
            out
        };
        // One outcome per chat: delivered when any of its messages went.
        let mut reason = None;
        let mut delivered = false;
        for result in results {
            match result {
                Ok(_) => delivered = true,
                Err(e) if matches!(e.kind, ErrorKind::Unavailable | ErrorKind::RateLimited) => {
                    retry = Some("unavailable");
                    reason = Some("unreachable");
                }
                Err(e) => {
                    reason = reason.or(Some("rejected"));
                    tracing::info!(channel = channel.as_str(), error = %e.message, "chat notification refused")
                }
            }
        }
        if delivered {
            sent += 1;
            outcomes.push(chat_outcome(&link, None));
        } else {
            outcomes.push(chat_outcome(&link, reason.or(Some("rejected"))));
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
        name: Some(link.channel.title().into()),
        delivered: reason.is_none(),
        reason: reason.map(str::to_owned),
        status: None,
        removed: false,
    }
}

/// A push to all of a person's browsers and phones.
struct PushMsg<'a> {
    user_id: Uuid,
    notification_id: Option<Uuid>,
    subject_id: Option<Uuid>,
    kind: &'a str,
    title: &'a str,
    body: Option<&'a str>,
    url: &'a str,
    /// Replaces an earlier push with the same tag on the device.
    tag: Option<String>,
    priority: Priority,
    locale: &'a str,
}

type Device = (Uuid, String, Vec<u8>, Vec<u8>, i32, Option<String>);

async fn push_to_devices(
    pool: &PgPool,
    ch: &Channels,
    d: &PushMsg<'_>,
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
                let tag = d
                    .tag
                    .clone()
                    .or_else(|| d.notification_id.map(|n| n.to_string()))
                    .or_else(|| d.subject_id.map(|s| format!("subject:{s}")));
                let payload = json!({
                    "id": d.notification_id,
                    "subject": d.subject_id,
                    "kind": d.kind,
                    "title": d.title,
                    "body": d.body.map(|b| crate::clip(b, 300)),
                    "url": d.url,
                    "tag": tag,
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
                            topic: d.tag.as_deref().map(webpush::topic),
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
        let t = texts(d.locale);
        for (id, token, failures, label) in phones {
            let answer = crate::expo::send(
                mobile,
                &crate::expo::Message {
                    token: &token,
                    title: t.mobile_title,
                    body: t.mobile_body,
                    instance_id: instance.unwrap_or_default(),
                    notification_id: d.notification_id,
                    subject_id: d.subject_id,
                    urgency,
                    collapse: d.tag.as_deref().map(webpush::topic),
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
         WHERE d.status = 'digest' AND NOT d.subject_digest AND NOT EXISTS (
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
           AND EXISTS (SELECT 1 FROM notification_deliveries d WHERE d.user_id = s.user_id AND d.status = 'digest'
                       AND NOT d.subject_digest)",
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
        let items: Vec<(Uuid, String, Option<String>, bool, String)> = sqlx::query_as(
            "SELECT d.id, n.title, n.body, n.read_at IS NOT NULL, n.kind FROM notification_deliveries d
             JOIN notifications n ON n.id = d.notification_id
             WHERE d.user_id = $1 AND d.status = 'digest' AND NOT d.subject_digest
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
            for (_, title, body, _, kind) in unread.iter().take(DIGEST_MAX_LINES) {
                text.push_str("• ");
                text.push_str(title);
                if let Some(b) = body {
                    text.push_str(" — ");
                    text.push_str(&in_a_line(kind, b));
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

// ── 4. Reminders (ADR-0224) ─────────────────────────────────────────────────

/// Says again what still waits for a decision, one message for each person on each of their channels;
/// returns how many went. A message that could not go is not tried again: the following reminder is.
pub async fn remind(pool: &PgPool, ch: &Channels, now: OffsetDateTime) -> Result<u64, Error> {
    let people = reminders::due(pool, now).await?;
    if people.is_empty() {
        return Ok(0);
    }
    let mailer = ch.mailer(pool).await?;
    let mut sent = 0;
    for p in people {
        let t = texts(&p.locale);
        for channel in [Channel::Push, Channel::Email, Channel::Chat] {
            // The daily digest is all that this person wants by email.
            if channel == Channel::Email && (mailer.is_none() || p.settings.digest_enabled) {
                continue;
            }
            let about: Vec<&reminders::Waiting> = p
                .items
                .iter()
                .filter(|w| p.settings.wants(channel, &w.kind))
                .collect();
            let Some(first) = about.first() else {
                continue;
            };
            let title = match about.len() {
                1 => fill(t.reminder_one, &[("title", &first.title)]),
                n => fill(t.reminder_many, &[("n", &n.to_string())]),
            };
            let url = match about.len() {
                1 => link(&ch.public_url, &first.subject),
                _ => format!("{}{}", ch.public_url, app_links::INBOX),
            };
            let items: Vec<Item> = about
                .iter()
                .map(|w| Item {
                    kind: w.kind.clone(),
                    title: w.title.clone(),
                    body: w.body.clone(),
                    link: link(&ch.public_url, &w.subject),
                })
                .collect();
            let mut body = match items.as_slice() {
                [one] => one
                    .body
                    .as_deref()
                    .map(|b| crate::plain(&one.kind, b, true))
                    .unwrap_or_default(),
                many => lines(many, None),
            };
            if about.len() == 1 && first.last {
                body.push_str(if body.is_empty() { "" } else { "\n\n" });
                body.push_str(t.reminder_last);
            }
            let result = match channel {
                Channel::Push => {
                    push_to_devices(
                        pool,
                        ch,
                        &PushMsg {
                            user_id: p.user_id,
                            notification_id: (about.len() == 1).then_some(first.id),
                            subject_id: None,
                            kind: "waiting.reminder",
                            title: &title,
                            body: Some(body.as_str()).filter(|b| !b.is_empty()),
                            url: &url,
                            tag: Some("reminder".to_owned()),
                            priority: Priority::Normal,
                            locale: &p.locale,
                        },
                        &mut Vec::new(),
                    )
                    .await?
                }
                Channel::Chat => {
                    let one = Item {
                        kind: "waiting.reminder".into(),
                        title,
                        body: Some(body).filter(|b| !b.is_empty()),
                        link: url,
                    };
                    to_chats(
                        pool,
                        ch,
                        p.user_id,
                        &p.locale,
                        None,
                        &[one],
                        false,
                        &mut Vec::new(),
                    )
                    .await?
                }
                Channel::Email => {
                    let Some(mailer) = &mailer else { continue };
                    body.push_str("\n\n");
                    body.push_str(&fill(t.open_link, &[("url", &url)]));
                    body.push_str("\n\n-- \n");
                    body.push_str(t.email_footer);
                    let email = Email {
                        to: p.email.clone(),
                        subject: title,
                        text: body.trim_start().to_owned(),
                    };
                    match mailer.send(&email).await {
                        Ok(()) => Result_::Sent,
                        Err(SendError::Retry(r) | SendError::Failed(r)) => Result_::Failed(r),
                    }
                }
            };
            match result {
                Result_::Sent => sent += 1,
                Result_::Skipped(_) => {}
                Result_::Retry(reason) | Result_::Failed(reason) => {
                    tracing::info!(reason, ?channel, "a reminder could not go");
                }
            }
        }
    }
    Ok(sent)
}

// ── 5. Subject digests (ADR-0068) ───────────────────────────────────────────

/// The latest time the subject's digest was due: today at `hour` (local time) once it passed,
/// otherwise yesterday at `hour`.
pub fn digest_due(now: OffsetDateTime, tz: &str, hour: i16) -> Option<OffsetDateTime> {
    let z = local(now, tz)?;
    let mut date = z.date();
    if i16::from(z.time().hour()) < hour {
        date = date.yesterday().ok()?;
    }
    let at = date
        .to_datetime(jiff::civil::Time::new(i8::try_from(hour).ok()?, 0, 0, 0).ok()?)
        .to_zoned_datetime(zone(tz))
        .ok()?;
    OffsetDateTime::from_unix_timestamp(at.timestamp().as_second()).ok()
}

#[derive(sqlx::FromRow)]
struct DigestSubject {
    id: Uuid,
    user_id: Uuid,
    digest_hour: i16,
    timezone: String,
    locale: String,
    email: String,
    quiet_start: Option<i16>,
    quiet_end: Option<i16>,
}

/// Sends each digest subject's daily message: everything set aside before its digest hour, in
/// one chat message, one push and one email (each where the person receives notifications).
/// Waits for the end of quiet hours. Idempotent: a subject is handled under a row lock and its
/// messages leave the digest in the same transaction, so a second pass finds nothing to send.
/// Returns how many digest messages were sent.
pub async fn send_subject_digests(pool: &PgPool, ch: &Channels, now: OffsetDateTime) -> Result<u64, Error> {
    // A subject no longer in digest mode: its set-aside messages go now, or nowhere when silent.
    sqlx::query(
        "UPDATE notification_deliveries d SET status = 'skipped', reason = 'silent'
         FROM notifications n JOIN subjects s ON s.id = n.subject_id
         WHERE n.id = d.notification_id AND d.status = 'digest' AND d.subject_digest AND s.delivery = 'silent'",
    )
    .execute(pool)
    .await
    .map_err(db_err)?;
    sqlx::query(
        "UPDATE notification_deliveries d SET status = 'pending', subject_digest = false, next_attempt_at = $1
         FROM notifications n JOIN subjects s ON s.id = n.subject_id
         WHERE n.id = d.notification_id AND d.status = 'digest' AND d.subject_digest AND s.delivery = 'immediate'",
    )
    .bind(now)
    .execute(pool)
    .await
    .map_err(db_err)?;
    let subjects: Vec<DigestSubject> = sqlx::query_as(
        "SELECT s.id, s.user_id, s.digest_hour, u.timezone, u.locale, u.email::text AS email,
                ns.quiet_start, ns.quiet_end
         FROM subjects s JOIN users u ON u.id = s.user_id
         LEFT JOIN notification_settings ns ON ns.user_id = s.user_id
         WHERE s.delivery = 'digest' AND u.disabled_at IS NULL
           AND EXISTS (SELECT 1 FROM notification_deliveries d JOIN notifications n ON n.id = d.notification_id
                       WHERE n.subject_id = s.id AND d.status = 'digest' AND d.subject_digest)
         LIMIT 500",
    )
    .fetch_all(pool)
    .await
    .map_err(db_err)?;
    let mut sent = 0;
    for sj in subjects {
        let Some(due) = digest_due(now, &sj.timezone, sj.digest_hour) else {
            continue;
        };
        if let (Some(a), Some(b)) = (sj.quiet_start, sj.quiet_end)
            && quiet_until(now, &sj.timezone, a, b).is_some()
        {
            continue;
        }
        let mut tx = pool.begin().await.map_err(db_err)?;
        let locked: Option<Uuid> = sqlx::query_scalar(
            "SELECT id FROM subjects WHERE id = $1 AND delivery = 'digest' FOR UPDATE SKIP LOCKED",
        )
        .bind(sj.id)
        .fetch_optional(&mut *tx)
        .await
        .map_err(db_err)?;
        if locked.is_none() {
            continue;
        }
        type Row = (Uuid, String, String, Option<String>, Value, bool, String);
        let rows: Vec<Row> = sqlx::query_as(
            "SELECT d.id, d.channel::text, n.title, n.body, n.subject, n.read_at IS NOT NULL, n.kind
             FROM notification_deliveries d JOIN notifications n ON n.id = d.notification_id
             WHERE n.subject_id = $1 AND d.status = 'digest' AND d.subject_digest AND n.created_at <= $2
             ORDER BY n.created_at, n.id FOR UPDATE OF d SKIP LOCKED",
        )
        .bind(sj.id)
        .bind(due)
        .fetch_all(&mut *tx)
        .await
        .map_err(db_err)?;
        if rows.is_empty() {
            continue;
        }
        let read: Vec<Uuid> = rows.iter().filter(|r| r.5).map(|r| r.0).collect();
        sqlx::query(
            "UPDATE notification_deliveries SET status = 'skipped', reason = 'read' WHERE id = ANY ($1)",
        )
        .bind(&read)
        .execute(&mut *tx)
        .await
        .map_err(db_err)?;
        let mut by_channel: BTreeMap<String, Vec<(Uuid, Item)>> = BTreeMap::new();
        for (id, channel, title, body, about, is_read, kind) in rows {
            if !is_read {
                by_channel.entry(channel).or_default().push((
                    id,
                    Item {
                        kind,
                        title,
                        body,
                        link: link(&ch.public_url, &about),
                    },
                ));
            }
        }
        let Some(info) = subject_info(pool, Some(sj.id), &sj.locale).await? else {
            continue;
        };
        let url = subject_link(&ch.public_url, sj.id);
        let mailer = match by_channel.contains_key("email") {
            true => ch.mailer(pool).await?,
            false => None,
        };
        for (channel, list) in by_channel {
            let (ids, items): (Vec<Uuid>, Vec<Item>) = list.into_iter().unzip();
            let count = count_text(&sj.locale, items.len());
            let mut outcomes = Vec::new();
            let result = match channel.as_str() {
                "chat" => {
                    to_chats(
                        pool,
                        ch,
                        sj.user_id,
                        &sj.locale,
                        Some(&info),
                        &items,
                        true,
                        &mut outcomes,
                    )
                    .await?
                }
                "push" => {
                    push_to_devices(
                        pool,
                        ch,
                        &PushMsg {
                            user_id: sj.user_id,
                            notification_id: None,
                            subject_id: Some(sj.id),
                            kind: "subject.digest",
                            title: &info.name,
                            body: Some(&count),
                            url: &url,
                            tag: Some(format!("subject:{}", sj.id)),
                            priority: Priority::Normal,
                            locale: &sj.locale,
                        },
                        &mut outcomes,
                    )
                    .await?
                }
                _ => match &mailer {
                    None => Result_::Skipped("unavailable"),
                    Some(mailer) => {
                        let t = texts(&sj.locale);
                        let mut text = fill(t.subject_digest_intro, &[("subject", &info.name)]);
                        text.push_str("\n\n");
                        text.push_str(&list_text(&items, Some(&info), &url));
                        text.push_str("\n\n-- \n");
                        text.push_str(t.email_footer);
                        let email = Email {
                            to: sj.email.clone(),
                            subject: format!("{}: {count}", info.name),
                            text,
                        };
                        match mailer.send(&email).await {
                            Ok(()) => Result_::Sent,
                            Err(SendError::Retry(r)) => Result_::Retry(r),
                            Err(SendError::Failed(r)) => Result_::Failed(r),
                        }
                    }
                },
            };
            let (status, reason) = match result {
                Result_::Sent => {
                    sent += 1;
                    ("sent", None)
                }
                Result_::Skipped(r) => ("skipped", Some(r)),
                Result_::Failed(r) => ("failed", Some(r)),
                // Left in the digest: tried again at the next pass.
                Result_::Retry(_) => continue,
            };
            sqlx::query(
                "UPDATE notification_deliveries SET status = $2::delivery_status, reason = $3,
                        sent_at = CASE WHEN $2 = 'sent' THEN $4 ELSE sent_at END, outcomes = $5
                 WHERE id = ANY ($1)",
            )
            .bind(&ids)
            .bind(status)
            .bind(reason)
            .bind(now)
            .bind(serde_json::to_value(&outcomes).map_err(Error::internal)?)
            .execute(&mut *tx)
            .await
            .map_err(db_err)?;
        }
        sqlx::query("UPDATE subjects SET last_digest_at = $2 WHERE id = $1")
            .bind(sj.id)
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
    total.sent += remind(pool, ch, now).await?;
    total.sent += send_digests(pool, ch, now).await?;
    total.sent += send_subject_digests(pool, ch, now).await?;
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
    fn a_digest_is_due_at_its_last_hour_in_local_time() {
        // 19:30 in Paris (UTC+2): the 18:00 digest of today is due.
        let evening = datetime!(2027-07-01 17:30 UTC);
        assert_eq!(
            digest_due(evening, "Europe/Paris", 18),
            Some(datetime!(2027-07-01 16:00 UTC))
        );
        // 09:00 in Paris: still yesterday's.
        let morning = datetime!(2027-07-02 07:00 UTC);
        assert_eq!(
            digest_due(morning, "Europe/Paris", 18),
            Some(datetime!(2027-07-01 16:00 UTC))
        );
        assert_eq!(
            digest_due(morning, "Europe/Paris", 8),
            Some(datetime!(2027-07-02 06:00 UTC))
        );
    }

    #[test]
    fn several_messages_read_as_one() {
        let item = |kind: &str, title: &str, body: Option<&str>| Item {
            kind: kind.into(),
            title: title.into(),
            body: body.map(str::to_owned),
            link: "https://b.example/".into(),
        };
        let items = vec![
            item(
                "task.reminder",
                "Applied at Acme",
                Some("Backend developer,\nremote"),
            ),
            item("task.reminder", "Applied at Orchard", None),
        ];
        assert_eq!(
            list_text(&items, None, "https://b.example/inbox/1"),
            "• Applied at Acme — Backend developer, remote\n• Applied at Orchard\n\nhttps://b.example/inbox/1"
        );
        let one = one_text(&items[0], None);
        assert_eq!(
            one.text,
            "Applied at Acme\n\nBackend developer,\nremote\n\nhttps://b.example/"
        );
        assert!(!one.markdown);

        // What the assistant wrote keeps its marks where they are shown, and loses them in a line; the name of
        // its subject is not said twice.
        let watch = SubjectInfo {
            id: Uuid::nil(),
            name: "Watch *everything*".into(),
        };
        let found = item(
            "automation.result",
            "Watch *everything*",
            Some("## Today\n\n**Two** [posts](https://p.example/1)."),
        );
        let one = one_text(&found, Some(&watch));
        assert_eq!(
            one.text,
            "## Today\n\n**Two** [posts](https://p.example/1).\n\nhttps://b.example/"
        );
        assert!(one.markdown);
        let alone = one_text(&found, None).text;
        assert!(alone.starts_with("Watch \\*everything\\*\n\n## Today"), "{alone}");
        let found = [found];
        assert_eq!(lines(&found, Some(&watch)), "• Today Two posts.");
        assert_eq!(lines(&found, None), "• Watch *everything* — Today Two posts.");
        assert_eq!(
            crate::plain("automation.result", found[0].body.as_deref().unwrap(), true),
            "Today\n\nTwo posts (https://p.example/1)."
        );
        // Without a text of its own, a message keeps its title.
        let bare = [item("automation.result", "Watch *everything*", None)];
        assert_eq!(lines(&bare, Some(&watch)), "• Watch *everything*");
        assert_eq!(count_text("fr", 3), "3 nouveaux messages");
        assert_eq!(count_text("en", 1), "1 new message");
    }

    #[test]
    fn links_only_point_into_the_app() {
        let id = Uuid::new_v4();
        assert_eq!(
            link(
                "https://b.example",
                &json!({"kind": "task", "id": id.to_string()})
            ),
            format!("https://b.example/tasks/{id}")
        );
        assert_eq!(
            link(
                "https://b.example",
                &json!({"kind": "approval", "id": "a", "run_id": id.to_string()})
            ),
            format!("https://b.example/requests/{id}")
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
            format!("https://b.example/automations/{id}")
        );
        assert_eq!(
            link(
                "https://b.example",
                &json!({"kind": "file", "id": id.to_string()})
            ),
            format!("https://b.example/files/{id}")
        );
        assert_eq!(
            link(
                "https://b.example",
                &json!({"kind": "app", "id": "org.example.weather"})
            ),
            "https://b.example/apps/org.example.weather"
        );
        assert_eq!(
            link(
                "https://b.example",
                &json!({"kind": "app", "id": "x&next=//evil"})
            ),
            "https://b.example/"
        );
        assert_eq!(link("https://b.example", &json!({})), "https://b.example/");
        assert_eq!(
            link(
                "https://b.example",
                &json!({"kind": "person", "id": id.to_string()})
            ),
            format!("https://b.example/memory/people/{id}")
        );
        assert_eq!(
            link(
                "https://b.example",
                &json!({"kind": "skill", "id": id.to_string()})
            ),
            format!("https://b.example/skills/{id}")
        );
        assert_eq!(
            link(
                "https://b.example",
                &json!({"kind": "catalog_skill", "id": "org.example.notes"})
            ),
            "https://b.example/skills/catalog/org.example.notes"
        );
        assert_eq!(
            link("https://b.example", &json!({"kind": "settings", "id": "updates"})),
            "https://b.example/admin/updates"
        );
        assert_eq!(
            link("https://b.example", &json!({"kind": "health"})),
            "https://b.example/health"
        );
        assert_eq!(
            link("https://b.example", &json!({"kind": "settings", "id": "nowhere"})),
            "https://b.example/"
        );
    }
}
