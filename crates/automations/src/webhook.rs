//! Webhooks (T-002, ADR-0264): another service starts an automation.
//!
//! The person says how the service proves that it is the one that calls ([`Scheme`]):
//!
//! - `bragnan`, for a program of one's own: `X-Bragnan-Timestamp`, and `X-Bragnan-Signature: v1=<hex>` over
//!   `"{timestamp}.{body}"`;
//! - `standard`, [Standard Webhooks](https://www.standardwebhooks.com/), which many services follow;
//! - `github` and `stripe`, each in its own way;
//! - `address`, for a service that signs nothing: a secret at the end of the address. Less safe, since whoever reads the
//!   address can call it: the screen says so.
//!
//! Whatever it is:
//!
//! - A signature that says its time must be within 5 minutes of the clock of the server.
//! - The same call starts the automation once. A service that sends it again is told that it arrived, or it would try
//!   again and give up on this address.
//! - The body (at most [`MAX_BODY`]) becomes the input of the run: data for the agent, never instructions.
//! - The secret is shown once when Bragnan makes it, never when the person brought it, and is stored sealed by the vault.
//! - Unknown, paused or other automations and bad signatures get the same answer. Its owner sees what was refused, and
//!   why ([`deliveries`]).

use aws_lc_rs::{
    constant_time, hmac,
    rand::{SecureRandom, SystemRandom},
};
use base64::{
    Engine,
    engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD as B64},
};
use bragnan_core::error::{Error, ErrorKind};
use bragnan_db::{Tx, db_err, sqlx};
use bragnan_vault::{Envelope, Sealed};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};
use sqlx::PgPool;
use time::{Duration, OffsetDateTime};
use uuid::Uuid;
use zeroize::Zeroizing;

pub const MAX_BODY: usize = 256 * 1024;
const TOLERANCE: Duration = Duration::minutes(5);
/// Services send again what they think was lost for up to three days.
const REMEMBERED: Duration = Duration::days(3);
const PURPOSE: &str = "automation.webhook";
/// The last calls kept for the person.
pub const KEPT: i64 = 20;
/// One refused call is noted in this time, whatever how many come: anybody can call a public address.
const REFUSED_EVERY: Duration = Duration::seconds(10);
/// A secret that a person brings.
const SECRET: std::ops::RangeInclusive<usize> = 8..=256;

/// How the caller proves itself.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, sqlx::Type, utoipa::ToSchema,
)]
#[serde(rename_all = "snake_case")]
#[sqlx(type_name = "text", rename_all = "snake_case")]
#[schema(as = WebhookScheme)]
pub enum Scheme {
    #[default]
    Bragnan,
    Standard,
    Github,
    Stripe,
    Address,
}

/// What became of a call.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, sqlx::Type, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
#[sqlx(type_name = "text", rename_all = "snake_case")]
#[schema(as = WebhookOutcome)]
pub enum Outcome {
    Started,
    /// The service only checked the address.
    Ping,
    /// The person tried it.
    Test,
    /// It had already arrived.
    Repeated,
    /// Nothing proves who called.
    Unsigned,
    /// Signed with another secret.
    Signature,
    /// Signed more than 5 minutes ago, or by a clock that is wrong.
    Late,
    TooLarge,
    TooMany,
    /// The automation is not on.
    Paused,
}

#[derive(Debug, Clone, Serialize, sqlx::FromRow, utoipa::ToSchema)]
#[schema(as = WebhookDelivery)]
pub struct Delivery {
    pub id: Uuid,
    pub outcome: Outcome,
    /// What the service says happened, when it says it.
    pub event: Option<String>,
    pub bytes: i32,
    /// The name it was sent to, when it is not the main address of this instance.
    pub host: Option<String>,
    pub run_id: Option<Uuid>,
    #[serde(with = "time::serde::rfc3339")]
    pub received_at: OffsetDateTime,
}

/// Creates or replaces how an automation is called. `given`: the secret of the service, when it is the one that makes it.
/// Returns the secret, which is shown once.
pub async fn set_key(
    pool: &PgPool,
    env: &Envelope,
    tenant: Uuid,
    automation: Uuid,
    scheme: Scheme,
    given: Option<&str>,
) -> Result<String, Error> {
    let secret = Zeroizing::new(match given.map(str::trim).filter(|s| !s.is_empty()) {
        Some(theirs) => brought(scheme, theirs)?.to_owned(),
        None => made(scheme)?,
    });
    let sealed = env.seal(tenant, automation, PURPOSE, secret.as_bytes())?;
    sqlx::query(
        "INSERT INTO automation_webhook_keys (id, tenant_id, key_version, wrapped_dek, ciphertext, scheme)
         VALUES ($1, $2, $3, $4, $5, $6)
         ON CONFLICT (id) DO UPDATE SET key_version = EXCLUDED.key_version, wrapped_dek = EXCLUDED.wrapped_dek,
             ciphertext = EXCLUDED.ciphertext, scheme = EXCLUDED.scheme, created_at = now()",
    )
    .bind(automation)
    .bind(tenant)
    .bind(sealed.key_version as i32)
    .bind(&sealed.wrapped_dek)
    .bind(&sealed.ciphertext)
    .bind(scheme)
    .execute(pool)
    .await
    .map_err(db_err)?;
    Ok(secret.to_string())
}

fn made(scheme: Scheme) -> Result<String, Error> {
    let mut raw = Zeroizing::new([0u8; 32]);
    SystemRandom::new()
        .fill(raw.as_mut())
        .map_err(|_| Error::new(ErrorKind::Internal, "random generation failed"))?;
    Ok(match scheme {
        // The specification wants the ordinary alphabet.
        Scheme::Standard => format!("whsec_{}", STANDARD.encode(raw.as_ref())),
        // GitHub takes any text; the address needs one that goes in it as it is.
        Scheme::Github | Scheme::Address => B64.encode(raw.as_ref()),
        Scheme::Bragnan | Scheme::Stripe => format!("whsec_{}", B64.encode(raw.as_ref())),
    })
}

fn brought(scheme: Scheme, secret: &str) -> Result<&str, Error> {
    let fits = SECRET.contains(&secret.len()) && secret.chars().all(|c| c.is_ascii_graphic());
    match scheme {
        Scheme::Github | Scheme::Stripe if fits => Ok(secret),
        Scheme::Standard if fits && standard_key(secret).is_some() => Ok(secret),
        // Bragnan makes these two: one that was chosen by a person could be guessed.
        _ => Err(Error::field("secret", "invalid")),
    }
}

fn standard_key(secret: &str) -> Option<Vec<u8>> {
    let key = STANDARD
        .decode(secret.strip_prefix("whsec_").unwrap_or(secret))
        .ok()?;
    (key.len() >= 16).then_some(key)
}

fn mac(key: &[u8], parts: &[&[u8]]) -> hmac::Tag {
    let mut ctx = hmac::Context::with_key(&hmac::Key::new(hmac::HMAC_SHA256, key));
    for part in parts {
        ctx.update(part);
    }
    ctx.sign()
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// Hex HMAC-SHA256 of `"{timestamp}.{body}"` (what a sender computes).
pub fn sign(secret: &str, timestamp: i64, body: &[u8]) -> String {
    hex(mac(secret.as_bytes(), &[timestamp.to_string().as_bytes(), b".", body]).as_ref())
}

fn unhex(s: &str) -> Option<Vec<u8>> {
    if !s.len().is_multiple_of(2) || s.len() > 128 || !s.is_ascii() {
        return None;
    }
    (0..s.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&s[i..i + 2], 16).ok())
        .collect()
}

/// A call, as it arrived.
pub struct Call<'a> {
    /// A header, by its name in lower case.
    pub header: &'a (dyn Fn(&str) -> Option<&'a str> + Send + Sync),
    /// The end of the address, after the automation.
    pub token: Option<&'a str>,
    /// The name it was sent to, when it is not the main address of this instance.
    pub host: Option<&'a str>,
    pub body: &'a [u8],
}

impl<'a> Call<'a> {
    fn header(&self, name: &str) -> Option<&'a str> {
        (self.header)(name).map(str::trim).filter(|v| !v.is_empty())
    }
}

/// Whether the call is from who has the secret; what makes it the same call as another one, if it can be told.
fn proven(
    scheme: Scheme,
    secret: &[u8],
    call: &Call<'_>,
    now: OffsetDateTime,
) -> Result<Option<Vec<u8>>, Outcome> {
    let on_time = |said: &str| match said.trim().parse::<i64>() {
        Ok(ts)
            if (now.unix_timestamp().saturating_sub(ts)).unsigned_abs()
                <= TOLERANCE.unsigned_abs().as_secs() =>
        {
            Ok(())
        }
        Ok(_) => Err(Outcome::Late),
        Err(_) => Err(Outcome::Unsigned),
    };
    // Compared in constant time. A header may hold several, while a secret is being replaced.
    let one_of = |wanted: &hmac::Tag, given: &mut dyn Iterator<Item = Option<Vec<u8>>>| {
        let mut any = false;
        for sig in given {
            any = true;
            if sig.is_some_and(|s| constant_time::verify_slices_are_equal(&s, wanted.as_ref()).is_ok()) {
                return Ok(());
            }
        }
        Err(if any {
            Outcome::Signature
        } else {
            Outcome::Unsigned
        })
    };
    let same = |what: &[u8]| Ok(Some(Sha256::digest(what).to_vec()));
    let missing = Outcome::Unsigned;
    match scheme {
        Scheme::Bragnan => {
            let ts = call.header("x-bragnan-timestamp").ok_or(missing)?;
            let sig = call.header("x-bragnan-signature").ok_or(missing)?;
            on_time(ts)?;
            let wanted = mac(secret, &[ts.as_bytes(), b".", call.body]);
            one_of(&wanted, &mut sig.strip_prefix("v1=").map(unhex).into_iter())?;
            same(wanted.as_ref())
        }
        Scheme::Standard => {
            // The services of Svix, where the specification comes from, still use its first names.
            let named = |n: &str| {
                call.header(&format!("webhook-{n}"))
                    .or_else(|| call.header(&format!("svix-{n}")))
            };
            let (id, ts) = (named("id").ok_or(missing)?, named("timestamp").ok_or(missing)?);
            let sigs = named("signature").ok_or(missing)?;
            on_time(ts)?;
            let key = std::str::from_utf8(secret)
                .ok()
                .and_then(standard_key)
                .ok_or(Outcome::Signature)?;
            let wanted = mac(&key, &[id.as_bytes(), b".", ts.as_bytes(), b".", call.body]);
            let given = sigs.split_whitespace().filter_map(|s| s.strip_prefix("v1,"));
            one_of(&wanted, &mut given.map(|s| STANDARD.decode(s).ok()))?;
            // Sent again, it keeps its id.
            same(id.as_bytes())
        }
        Scheme::Github => {
            let sig = call.header("x-hub-signature-256").ok_or(missing)?;
            let wanted = mac(secret, &[call.body]);
            one_of(&wanted, &mut sig.strip_prefix("sha256=").map(unhex).into_iter())?;
            same(wanted.as_ref())
        }
        Scheme::Stripe => {
            let said = call.header("stripe-signature").ok_or(missing)?;
            let of = |name: &'static str| {
                said.split(',').filter_map(move |p| {
                    p.trim()
                        .split_once('=')
                        .filter(|(k, _)| *k == name)
                        .map(|(_, v)| v)
                })
            };
            let ts = of("t").next().ok_or(missing)?;
            on_time(ts)?;
            let wanted = mac(secret, &[ts.as_bytes(), b".", call.body]);
            one_of(&wanted, &mut of("v1").map(unhex))?;
            // Sent again, it is signed again: only the id of the event stays.
            let event = serde_json::from_slice::<Value>(call.body).ok();
            match event.as_ref().and_then(|e| e["id"].as_str()) {
                Some(id) => same(id.as_bytes()),
                None => same(wanted.as_ref()),
            }
        }
        Scheme::Address => {
            let token = call.token.ok_or(missing)?;
            constant_time::verify_slices_are_equal(token.as_bytes(), secret)
                .map_err(|_| Outcome::Signature)?;
            // Two calls that say the same thing may be two things that happened, unless the service numbers them.
            let id = call
                .header("idempotency-key")
                .or_else(|| call.header("webhook-id"));
            Ok(id.map(|id| Sha256::digest(id).to_vec()))
        }
    }
}

/// What the service says happened.
fn event_of(call: &Call<'_>, said: &Value) -> Option<String> {
    let named = ["x-github-event", "x-gitlab-event", "x-event-type", "x-event-key"]
        .iter()
        .find_map(|n| call.header(n));
    named
        .or_else(|| {
            ["type", "event", "event_type"]
                .iter()
                .find_map(|k| said[*k].as_str())
        })
        .map(|e| e.chars().filter(|c| !c.is_control()).take(80).collect::<String>())
        .filter(|e| !e.is_empty())
}

/// What a body says: JSON is kept as JSON, a form becomes an object, anything else is text.
fn read(body: &[u8], kind: &str) -> Value {
    if let Ok(v) = serde_json::from_slice::<Value>(body) {
        return clean(v);
    }
    if kind.starts_with("application/x-www-form-urlencoded") {
        let fields: Map<String, Value> = url::form_urlencoded::parse(body)
            .map(|(k, v)| {
                // GitHub and Slack put their JSON in one field.
                let inner = v
                    .starts_with(['{', '['])
                    .then(|| serde_json::from_str(&v).ok())
                    .flatten();
                (
                    k.into_owned(),
                    inner.unwrap_or_else(|| Value::String(v.into_owned())),
                )
            })
            .collect();
        return clean(Value::Object(fields));
    }
    clean(Value::String(
        String::from_utf8_lossy(body).chars().take(16_000).collect(),
    ))
}

/// Without what says nothing to the agent (empty fields, the dozens of API addresses GitHub sends with each thing), which
/// would push out what matters, nor the zero character, which PostgreSQL refuses.
fn clean(v: Value) -> Value {
    match v {
        Value::String(s) if s.contains('\0') => Value::String(s.replace('\0', "")),
        Value::Array(all) => Value::Array(all.into_iter().map(clean).collect()),
        Value::Object(fields) => Value::Object(
            fields
                .into_iter()
                .filter(|(k, v)| {
                    let empty =
                        v.is_null() || v.as_str() == Some("") || v.as_array().is_some_and(Vec::is_empty);
                    let address = k.ends_with("_url")
                        && k != "html_url"
                        && v.as_str().is_some_and(|s| s.contains("://api."));
                    !empty && !address
                })
                .map(|(k, v)| (k.replace('\0', ""), clean(v)))
                .collect(),
        ),
        other => other,
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Rejected {
    /// Unknown, paused or not a webhook automation, bad or stale signature: one answer for all.
    Unauthorized,
    /// The same signature again, from a program that signs as Bragnan says.
    Replayed,
    TooLarge,
    RateLimited,
}

struct Known {
    tenant: Uuid,
    user: Uuid,
    automation: Uuid,
}

struct Noted<'a> {
    outcome: Outcome,
    event: Option<&'a str>,
    bytes: usize,
    host: Option<&'a str>,
    run: Option<Uuid>,
}

async fn note(tx: &mut Tx, k: &Known, n: Noted<'_>, now: OffsetDateTime) -> Result<(), Error> {
    let refused = !matches!(
        n.outcome,
        Outcome::Started | Outcome::Ping | Outcome::Test | Outcome::Repeated
    );
    sqlx::query(
        "INSERT INTO webhook_deliveries (id, tenant_id, automation_id, outcome, event, bytes, host, run_id, received_at, user_id)
         SELECT $1, $2, $3, $4, $5, $6, $7, $8, $9, $12
         WHERE NOT $10 OR NOT EXISTS (SELECT 1 FROM webhook_deliveries d WHERE d.automation_id = $3
             AND d.outcome = $4 AND d.received_at > $11)",
    )
    .bind(Uuid::now_v7())
    .bind(k.tenant)
    .bind(k.automation)
    .bind(n.outcome)
    .bind(n.event)
    .bind(i32::try_from(n.bytes).unwrap_or(i32::MAX))
    .bind(n.host.map(|h| h.chars().take(253).collect::<String>()))
    .bind(n.run)
    .bind(now)
    .bind(refused)
    .bind(now - REFUSED_EVERY)
    .bind(k.user)
    .execute(&mut **tx)
    .await
    .map_err(db_err)?;
    sqlx::query(
        "DELETE FROM webhook_deliveries WHERE automation_id = $1 AND id NOT IN
            (SELECT id FROM webhook_deliveries WHERE automation_id = $1 ORDER BY received_at DESC, id DESC LIMIT $2)",
    )
    .bind(k.automation)
    .bind(KEPT)
    .execute(&mut **tx)
    .await
    .map_err(db_err)?;
    Ok(())
}

/// Queues a run with what the service said; nothing when it already started as many as it may this hour.
async fn start(
    tx: &mut Tx,
    k: &Known,
    said: Value,
    event: Option<&str>,
    same: Option<&[u8]>,
    now: OffsetDateTime,
) -> Result<Option<Uuid>, Error> {
    let last_hour: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM automation_runs WHERE automation_id = $1 AND trigger = 'webhook' AND scheduled_for > $2",
    )
    .bind(k.automation)
    .bind(now - Duration::hours(1))
    .fetch_one(&mut **tx)
    .await
    .map_err(db_err)?;
    if last_hour >= crate::MAX_RUNS_PER_HOUR {
        return Ok(None);
    }
    let id = Uuid::now_v7();
    let mut input = json!({ "webhook": said });
    if let Some(event) = event {
        input["event"] = event.into();
    }
    sqlx::query(
        "INSERT INTO automation_runs (id, tenant_id, automation_id, user_id, trigger, scheduled_for, next_attempt_at, dedup_key, input)
         VALUES ($1, $2, $3, $4, 'webhook', $5, $5, $6, $7)",
    )
    .bind(id)
    .bind(k.tenant)
    .bind(k.automation)
    .bind(k.user)
    .bind(now)
    .bind(match same {
        Some(digest) => format!("webhook:{}", B64.encode(digest)),
        None => format!("webhook:{id}"),
    })
    .bind(input)
    .execute(&mut **tx)
    .await
    .map_err(db_err)?;
    Ok(Some(id))
}

/// Verifies a call and queues a run: its id, or nothing when there was nothing to start (a check of the address, a call that
/// had already arrived).
pub async fn receive(
    pool: &PgPool,
    env: &Envelope,
    automation: Uuid,
    call: &Call<'_>,
    now: OffsetDateTime,
) -> Result<Result<Option<Uuid>, Rejected>, Error> {
    type Row = (Uuid, Uuid, i32, Vec<u8>, Vec<u8>, Scheme, bool);
    let row: Option<Row> = sqlx::query_as(
        "SELECT a.tenant_id, a.user_id, k.key_version, k.wrapped_dek, k.ciphertext, k.scheme,
                a.status = 'active' AND u.disabled_at IS NULL
         FROM automations a JOIN automation_webhook_keys k ON k.id = a.id JOIN users u ON u.id = a.user_id
         WHERE a.id = $1 AND a.trigger = 'webhook'",
    )
    .bind(automation)
    .fetch_optional(pool)
    .await
    .map_err(db_err)?;
    let Some((tenant, user, version, wrapped_dek, ciphertext, scheme, on)) = row else {
        return Ok(Err(Rejected::Unauthorized));
    };
    let known = Known {
        tenant,
        user,
        automation,
    };
    let bytes = call.body.len();
    let noted = |outcome, event, run| Noted {
        outcome,
        event,
        bytes,
        host: call.host,
        run,
    };
    let mut tx = pool.begin().await.map_err(db_err)?;
    let proof = if bytes > MAX_BODY {
        Err(Outcome::TooLarge)
    } else {
        let sealed = Sealed {
            key_version: version as u32,
            wrapped_dek,
            ciphertext,
        };
        let secret = env.open(tenant, automation, PURPOSE, &sealed)?;
        proven(scheme, &secret, call, now)
    };
    let same = match proof {
        Ok(_) if !on => Err(Outcome::Paused),
        other => other,
    };
    let same = match same {
        Ok(same) => same,
        Err(outcome) => {
            note(&mut tx, &known, noted(outcome, None, None), now).await?;
            tx.commit().await.map_err(db_err)?;
            return Ok(Err(match outcome {
                Outcome::TooLarge => Rejected::TooLarge,
                _ => Rejected::Unauthorized,
            }));
        }
    };
    let said = read(call.body, call.header("content-type").unwrap_or_default());
    let event = event_of(call, &said);
    let event = event.as_deref();
    if scheme == Scheme::Github && event == Some("ping") {
        note(&mut tx, &known, noted(Outcome::Ping, event, None), now).await?;
        tx.commit().await.map_err(db_err)?;
        return Ok(Ok(None));
    }
    if let Some(digest) = &same {
        sqlx::query("DELETE FROM webhook_receipts WHERE automation_id = $1 AND received_at < $2")
            .bind(automation)
            .bind(now - REMEMBERED)
            .execute(&mut *tx)
            .await
            .map_err(db_err)?;
        let fresh = sqlx::query(
            "INSERT INTO webhook_receipts (automation_id, digest, received_at) VALUES ($1, $2, $3) ON CONFLICT DO NOTHING",
        )
        .bind(automation)
        .bind(digest)
        .bind(now)
        .execute(&mut *tx)
        .await
        .map_err(db_err)?;
        if fresh.rows_affected() == 0 {
            note(&mut tx, &known, noted(Outcome::Repeated, event, None), now).await?;
            tx.commit().await.map_err(db_err)?;
            return Ok(if scheme == Scheme::Bragnan {
                Err(Rejected::Replayed)
            } else {
                Ok(None)
            });
        }
    }
    let Some(run) = start(&mut tx, &known, said, event, same.as_deref(), now).await? else {
        // Not remembered as received: the service may send it again later.
        tx.rollback().await.map_err(db_err)?;
        let mut tx = pool.begin().await.map_err(db_err)?;
        note(&mut tx, &known, noted(Outcome::TooMany, event, None), now).await?;
        tx.commit().await.map_err(db_err)?;
        return Ok(Err(Rejected::RateLimited));
    };
    note(&mut tx, &known, noted(Outcome::Started, event, Some(run)), now).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(Ok(Some(run)))
}

/// The person tries it: starts a run as if a service had called with `body`. Whose automation it is was checked before.
pub async fn try_out(
    pool: &PgPool,
    tenant: Uuid,
    user: Uuid,
    automation: Uuid,
    body: Option<&str>,
    now: OffsetDateTime,
) -> Result<Uuid, Error> {
    let body = body.map(str::trim).filter(|b| !b.is_empty());
    if body.is_some_and(|b| b.len() > MAX_BODY) {
        return Err(Error::field("body", "too_long"));
    }
    let said = match body {
        Some(b) => read(b.as_bytes(), ""),
        None => json!({ "type": "test", "message": "A test sent from Bragnan: nothing really happened." }),
    };
    let known = Known {
        tenant,
        user,
        automation,
    };
    let event = said["type"].as_str().map(str::to_owned);
    let mut tx = pool.begin().await.map_err(db_err)?;
    let run = start(&mut tx, &known, said, event.as_deref(), None, now)
        .await?
        .ok_or_else(|| {
            Error::new(
                ErrorKind::RateLimited,
                "Too many calls for this automation this hour.",
            )
        })?;
    let noted = Noted {
        outcome: Outcome::Test,
        event: event.as_deref(),
        bytes: body.map_or(0, str::len),
        host: None,
        run: Some(run),
    };
    note(&mut tx, &known, noted, now).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(run)
}

/// The last calls, the newest first; whoever reads them sees those of their own automations.
pub async fn deliveries(tx: &mut Tx, automation: Uuid) -> Result<Vec<Delivery>, Error> {
    sqlx::query_as(
        "SELECT id, outcome, event, bytes, host, run_id, received_at FROM webhook_deliveries
         WHERE automation_id = $1 ORDER BY received_at DESC, id DESC",
    )
    .bind(automation)
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    const NOW: i64 = 1_800_000_000;

    fn check(
        scheme: Scheme,
        secret: &str,
        headers: &[(&str, &str)],
        token: Option<&str>,
        body: &[u8],
    ) -> Result<bool, Outcome> {
        let owned: Vec<(String, String)> = headers.iter().map(|(k, v)| ((*k).into(), (*v).into())).collect();
        let header = |n: &str| owned.iter().find(|(k, _)| k == n).map(|(_, v)| v.as_str());
        let call = Call {
            header: &header,
            token,
            host: None,
            body,
        };
        let now = OffsetDateTime::from_unix_timestamp(NOW).unwrap();
        proven(scheme, secret.as_bytes(), &call, now).map(|same| same.is_some())
    }

    #[test]
    fn signatures_are_hex_hmac_of_timestamp_and_body() {
        let a = sign("whsec_x", NOW, b"{\"a\":1}");
        assert_eq!(a.len(), 64);
        assert_ne!(a, sign("whsec_x", NOW + 1, b"{\"a\":1}"));
        assert_ne!(a, sign("whsec_y", NOW, b"{\"a\":1}"));
        assert_eq!(unhex(&a).map(|v| v.len()), Some(32));
        assert_eq!(unhex("zz"), None);
        assert_eq!(unhex("é"), None);
    }

    #[test]
    fn github_signs_as_its_documentation_shows() {
        // The example of docs.github.com, "Validating webhook deliveries".
        let sig = "sha256=757107ea0eb2509fc211221cce984b8a37570b6d7586c22c46f4379c8b043e17";
        let secret = "It's a Secret to Everybody";
        let of = |sig: &str| {
            check(
                Scheme::Github,
                secret,
                &[("x-hub-signature-256", sig)],
                None,
                b"Hello, World!",
            )
        };
        assert_eq!(of(sig), Ok(true));
        assert_eq!(of(&sig.replace("757", "758")), Err(Outcome::Signature));
        assert_eq!(
            check(Scheme::Github, secret, &[], None, b"Hello, World!"),
            Err(Outcome::Unsigned)
        );
    }

    #[test]
    fn standard_webhooks_are_read_with_either_name_and_any_of_their_signatures() {
        let secret = made(Scheme::Standard).unwrap();
        let ts = NOW.to_string();
        let sig = |ts: &str| {
            let key = standard_key(&secret).unwrap();
            format!(
                "v1,{}",
                STANDARD.encode(mac(&key, &[b"msg_1", b".", ts.as_bytes(), b".", b"{}"]))
            )
        };
        let two = format!("v1,{} {}", STANDARD.encode([0; 32]), sig(&ts));
        for of in ["webhook", "svix"] {
            let (id, at, signed) = (
                format!("{of}-id"),
                format!("{of}-timestamp"),
                format!("{of}-signature"),
            );
            let headers = [
                (id.as_str(), "msg_1"),
                (at.as_str(), ts.as_str()),
                (signed.as_str(), two.as_str()),
            ];
            assert_eq!(check(Scheme::Standard, &secret, &headers, None, b"{}"), Ok(true));
            assert_eq!(
                check(Scheme::Standard, &secret, &headers, None, b"{ }"),
                Err(Outcome::Signature)
            );
        }
        let old = (NOW - 301).to_string();
        let late = sig(&old);
        let headers = [
            ("webhook-id", "msg_1"),
            ("webhook-timestamp", old.as_str()),
            ("webhook-signature", late.as_str()),
        ];
        assert_eq!(
            check(Scheme::Standard, &secret, &headers, None, b"{}"),
            Err(Outcome::Late)
        );
    }

    #[test]
    fn stripe_may_sign_twice_while_its_secret_changes() {
        let body = br#"{"id":"evt_1","type":"invoice.paid"}"#;
        let good = sign("whsec_stripe", NOW, body);
        let headers = [(
            "stripe-signature",
            format!("t={NOW},v1={},v1={good},v0=00", "0".repeat(64)),
        )];
        let headers = [(headers[0].0, headers[0].1.as_str())];
        assert_eq!(
            check(Scheme::Stripe, "whsec_stripe", &headers, None, body),
            Ok(true)
        );
        assert_eq!(
            check(Scheme::Stripe, "whsec_other", &headers, None, body),
            Err(Outcome::Signature)
        );
    }

    #[test]
    fn a_secret_address_is_enough_only_where_it_was_chosen() {
        assert_eq!(
            check(Scheme::Address, "s3cret", &[], Some("s3cret"), b""),
            Ok(false)
        );
        assert_eq!(
            check(
                Scheme::Address,
                "s3cret",
                &[("webhook-id", "1")],
                Some("s3cret"),
                b""
            ),
            Ok(true)
        );
        assert_eq!(
            check(Scheme::Address, "s3cret", &[], Some("s3cre"), b""),
            Err(Outcome::Signature)
        );
        assert_eq!(
            check(Scheme::Address, "s3cret", &[], None, b""),
            Err(Outcome::Unsigned)
        );
        assert_eq!(
            check(Scheme::Github, "s3cret", &[], Some("s3cret"), b""),
            Err(Outcome::Unsigned)
        );
    }

    #[test]
    fn a_secret_is_brought_only_where_the_service_makes_it() {
        assert!(brought(Scheme::Stripe, "whsec_1234").is_ok());
        assert!(brought(Scheme::Github, "short").is_err());
        assert!(brought(Scheme::Github, "with a space in it").is_err());
        assert!(brought(Scheme::Standard, "whsec_not base64").is_err());
        assert!(brought(Scheme::Standard, &made(Scheme::Standard).unwrap()).is_ok());
        assert!(brought(Scheme::Address, "chosen-by-me").is_err());
        assert!(brought(Scheme::Bragnan, "chosen-by-me").is_err());
    }

    #[test]
    fn a_body_is_read_for_what_it_says() {
        assert_eq!(read(b"plain \0text", ""), json!("plain text"));
        let form = "application/x-www-form-urlencoded; charset=utf-8";
        assert_eq!(
            read(b"payload=%7B%22ref%22%3A%22main%22%7D&n=1", form),
            json!({"payload": {"ref": "main"}, "n": "1"})
        );
        let github = br#"{"html_url":"https://github.com/a/b","keys_url":"https://api.github.com/a{/k}","none":null,"many":[]}"#;
        assert_eq!(read(github, ""), json!({"html_url": "https://github.com/a/b"}));
    }
}
