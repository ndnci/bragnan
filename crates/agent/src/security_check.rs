//! The security check (ADR-0198): how the instance is set up, seen from what it lets happen. Health shows each check,
//! and once a week administrators are told of what is new.
//!
//! Some findings are choices: an administrator accepts one as it is, and it comes back when what is found changes.
//! Nothing here holds a name, an address or a secret.

use std::collections::HashMap;

use bragnan_core::access::Capability;
use bragnan_core::config::Config;
use bragnan_core::error::Error;
use bragnan_core::features;
use bragnan_db::{AuditEntry, Db, Scope, Tx, audit, db_err, sqlx};
use bragnan_notify::{New, Priority, notify_system, text};
use bragnan_queue::{ClaimedJob, Handler, HandlerFuture, JobContext, JobError};
use serde_json::{Value, json};
use time::OffsetDateTime;

/// The switch of the weekly message; Health has the checks all the same.
pub const FEATURE: &str = "security_check";
pub const KIND: &str = "security.check";

/// An account that shows no sign of life for this long is worth a question.
pub const IDLE_ACCOUNT_DAYS: i32 = 180;
/// The same for a token or a device.
pub const IDLE_ACCESS_DAYS: i32 = 90;

/// The checks an administrator may accept as they are.
pub const CHOICES: [&str; 6] = [
    "admins_sign_in",
    "assistant_freedom",
    "sensitive_features",
    "new_accounts",
    "idle_accounts",
    "backup_secrecy",
];

/// Who runs the instance rather than uses it, in SQL about `roles r`.
const RUNS_IT: &str =
    "r.capabilities && ARRAY['owners','people','roles','models','features','apps','connections','server']";

/// Services where anybody may open an account.
const OPEN_TO_ALL: [&str; 9] = [
    "accounts.google.com",
    "login.microsoftonline.com",
    "login.live.com",
    "appleid.apple.com",
    "gitlab.com",
    "github.com",
    "discord.com",
    "id.twitch.tv",
    "www.facebook.com",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum State {
    Well,
    /// Worth a look.
    Care,
    /// Nothing to look at yet.
    Off,
    /// It could not be read.
    Unknown,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Found {
    pub id: &'static str,
    pub state: State,
    pub facts: Value,
}

fn found(id: &'static str, care: bool, facts: Value) -> Found {
    Found {
        id,
        state: if care { State::Care } else { State::Well },
        facts,
    }
}

/// Every check of the instance.
pub async fn instance(db: &Db, cfg: &Config) -> Vec<Found> {
    let checks = [
        ("admins_sign_in", admins_sign_in(db).await),
        ("assistant_freedom", assistant_freedom(db).await),
        ("sensitive_features", Ok(sensitive_features(cfg))),
        ("new_accounts", Ok(new_accounts(cfg))),
        ("idle_accounts", idle_accounts(db).await),
        ("backup_secrecy", backup_secrecy(db, cfg).await),
    ];
    checks
        .into_iter()
        .map(|(id, read)| {
            read.unwrap_or_else(|e| {
                tracing::warn!(check = id, error = %e, "a security check could not be read");
                Found {
                    id,
                    state: State::Unknown,
                    facts: json!({}),
                }
            })
        })
        .collect()
}

/// Those who run the instance and sign in with a password alone.
async fn admins_sign_in(db: &Db) -> Result<Found, Error> {
    let without: i64 = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
        "SELECT count(*) FROM users u JOIN roles r ON r.id = u.role_id
         WHERE u.disabled_at IS NULL AND {RUNS_IT}
           AND NOT EXISTS (SELECT 1 FROM user_totp t WHERE t.id = u.id AND t.confirmed_at IS NOT NULL)
           AND NOT EXISTS (SELECT 1 FROM user_passkeys p WHERE p.user_id = u.id)"
    )))
    .fetch_one(db.system())
    .await
    .map_err(db_err)?;
    Ok(found(
        "admins_sign_in",
        without > 0,
        json!({ "without": without }),
    ))
}

/// The assistant acts without asking for people who do not run the instance, or no longer asks for what always does.
async fn assistant_freedom(db: &Db) -> Result<Found, Error> {
    let (people, rules): (i64, i32) = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT CASE WHEN s.autonomy_others = 'free' THEN
                    (SELECT count(*) FROM users u JOIN roles r ON r.id = u.role_id
                      WHERE u.disabled_at IS NULL AND NOT ({RUNS_IT}))
                ELSE 0 END,
                (NOT s.ask_pay)::int + (NOT s.ask_reveal)::int + (NOT s.ask_erase)::int + (NOT s.ask_outside)::int
                  + (NOT s.ask_open)::int
           FROM instance_settings s LIMIT 1"
    )))
    .fetch_optional(db.system())
    .await
    .map_err(db_err)?
    .unwrap_or_default();
    Ok(found(
        "assistant_freedom",
        people > 0 || rules > 0,
        json!({ "people": people, "rules": rules }),
    ))
}

/// What opens a way in or lets something out, and is on.
fn sensitive_features(cfg: &Config) -> Found {
    let on: Vec<&str> = features::own()
        .filter(|f| f.sensitive && cfg.features.has(&f.id))
        .map(|f| f.id.as_str())
        .collect();
    found(
        "sensitive_features",
        !on.is_empty(),
        json!({ "count": on.len(), "features": on }),
    )
}

/// A first sign-in creates an account, with a service where anybody can have one.
fn new_accounts(cfg: &Config) -> Found {
    // A SAML provider and an LDAP directory only know the people of a company: there is no such thing as one
    // where anybody makes an account.
    let Some(oidc) = cfg.oidc.as_ref().filter(|o| o.create_accounts) else {
        return found("new_accounts", false, json!({ "open": false }));
    };
    let host = url::Url::parse(&oidc.issuer)
        .ok()
        .and_then(|u| u.host_str().map(str::to_lowercase));
    // Microsoft gives each organization an address of its own; `common` and `consumers` are for everybody.
    let own = oidc.issuer.contains("login.microsoftonline.com")
        && !["/common", "/consumers", "/organizations"]
            .iter()
            .any(|all| oidc.issuer.contains(all));
    let open = !own && host.is_some_and(|h| OPEN_TO_ALL.contains(&h.as_str()));
    found("new_accounts", open, json!({ "open": open, "name": oidc.name }))
}

/// Accounts that still open, of people who have not come for months.
async fn idle_accounts(db: &Db) -> Result<Found, Error> {
    let accounts: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM users u
          WHERE u.disabled_at IS NULL AND u.created_at < now() - make_interval(days => $1)
            AND NOT EXISTS (SELECT 1 FROM sessions s
                             WHERE s.user_id = u.id AND s.last_seen_at > now() - make_interval(days => $1))
            AND NOT EXISTS (SELECT 1 FROM api_tokens t
                             WHERE t.user_id = u.id AND t.last_used_at > now() - make_interval(days => $1))
            -- An old session is forgotten long before; a sign-in is not.
            AND NOT EXISTS (SELECT 1 FROM audit_log a
                             WHERE a.tenant_id = u.tenant_id AND a.actor_id = u.id
                               AND a.created_at > now() - make_interval(days => $1))",
    )
    .bind(IDLE_ACCOUNT_DAYS)
    .fetch_one(db.system())
    .await
    .map_err(db_err)?;
    Ok(found(
        "idle_accounts",
        accounts > 0,
        json!({ "accounts": accounts, "days": IDLE_ACCOUNT_DAYS }),
    ))
}

/// The last good backup can be read by whoever finds it.
async fn backup_secrecy(db: &Db, cfg: &Config) -> Result<Found, Error> {
    const ID: &str = "backup_secrecy";
    let (by_host, encrypted): (bool, Option<bool>) = sqlx::query_as(
        "SELECT coalesce((SELECT backups_by_host FROM instance_settings LIMIT 1), false),
                (SELECT encrypted FROM backup_runs WHERE ok ORDER BY at DESC LIMIT 1)",
    )
    .fetch_one(db.system())
    .await
    .map_err(db_err)?;
    Ok(match encrypted.filter(|_| !by_host && !cfg.backups_by_host) {
        Some(encrypted) => found(ID, !encrypted, json!({})),
        None => Found {
            id: ID,
            state: State::Off,
            facts: json!({}),
        },
    })
}

// ── What was decided ────────────────────────────────────────────────────────

/// When each check was accepted as it is now.
pub async fn accepted(db: &Db, checks: &[Found]) -> Result<HashMap<&'static str, OffsetDateTime>, Error> {
    let rows: Vec<(String, Value, OffsetDateTime)> = sqlx::query_as(
        "SELECT id, accepted, accepted_at FROM security_checks WHERE accepted IS NOT NULL AND accepted_at IS NOT NULL",
    )
    .fetch_all(db.system())
    .await
    .map_err(db_err)?;
    Ok(checks
        .iter()
        .filter_map(|c| {
            let (.., at) = rows
                .iter()
                .find(|(id, facts, _)| id == c.id && *facts == c.facts)?;
            Some((c.id, *at))
        })
        .collect())
}

/// Leaves a check as it is, or takes that back. For who looks after the server.
pub async fn accept(db: &Db, cfg: &Config, scope: Scope, id: &str, yes: bool) -> Result<(), Error> {
    let id = CHOICES
        .into_iter()
        .find(|c| *c == id)
        .ok_or_else(Error::not_found)?;
    let mut tx = db.scoped(scope).await?;
    if !bragnan_db::can(&mut tx, Capability::Server).await? {
        return Err(Capability::Server.refusal());
    }
    if yes {
        let checks = instance(db, cfg).await;
        let Some(now) = checks.iter().find(|c| c.id == id && c.state == State::Care) else {
            return Err(Error::new(
                bragnan_core::ErrorKind::Conflict,
                "There is nothing to accept here any more.",
            ));
        };
        sqlx::query(
            "INSERT INTO security_checks (id, accepted, accepted_by, accepted_at) VALUES ($1, $2, $3, now())
             ON CONFLICT (id) DO UPDATE SET accepted = $2, accepted_by = $3, accepted_at = now()",
        )
        .bind(id)
        .bind(&now.facts)
        .bind(scope.user_id)
        .execute(db.system())
        .await
        .map_err(db_err)?;
    } else {
        sqlx::query(
            "UPDATE security_checks SET accepted = NULL, accepted_by = NULL, accepted_at = NULL WHERE id = $1",
        )
        .bind(id)
        .execute(db.system())
        .await
        .map_err(db_err)?;
    }
    audit(
        &mut tx,
        AuditEntry {
            tenant_id: Some(scope.tenant_id),
            actor_type: "user",
            actor_id: Some(scope.user_id),
            target_type: Some("security_check"),
            target_id: Some(id.to_owned()),
            metadata: json!({ "accepted": yes }),
            ..AuditEntry::new("health.security.accepted", "success")
        },
    )
    .await?;
    tx.commit().await.map_err(db_err)
}

// ── One's own access ────────────────────────────────────────────────────────

/// The caller's tokens and devices that nothing used for months: how many of each.
pub async fn idle_access(tx: &mut Tx) -> Result<(i64, i64), Error> {
    sqlx::query_as(
        "SELECT (SELECT count(*) FROM api_tokens
                  WHERE user_id = app_user() AND revoked_at IS NULL AND expires_at > now()
                    AND coalesce(last_used_at, created_at) < now() - make_interval(days => $1)),
                (SELECT count(*) FROM sessions
                  WHERE user_id = app_user() AND revoked_at IS NULL AND expires_at > now()
                    AND device_session_id IS NULL AND last_seen_at < now() - make_interval(days => $1)
                    -- Its window may have been used since.
                    AND NOT EXISTS (SELECT 1 FROM sessions w WHERE w.device_session_id = sessions.id
                                       AND w.last_seen_at >= now() - make_interval(days => $1)))",
    )
    .bind(IDLE_ACCESS_DAYS)
    .fetch_one(&mut **tx)
    .await
    .map_err(db_err)
}

/// Closes them all. The session that asks was just used: it is never one of them.
pub async fn close_idle_access(db: &Db, scope: Scope) -> Result<(u64, u64), Error> {
    let mut tx = db.scoped(scope).await?;
    let tokens = sqlx::query(
        "UPDATE api_tokens SET revoked_at = now()
          WHERE user_id = app_user() AND revoked_at IS NULL AND expires_at > now()
            AND coalesce(last_used_at, created_at) < now() - make_interval(days => $1)",
    )
    .bind(IDLE_ACCESS_DAYS)
    .execute(&mut *tx)
    .await
    .map_err(db_err)?
    .rows_affected();
    // With what goes with a device: its window, and the orders it follows.
    let devices = sqlx::query(
        "WITH idle AS (SELECT id FROM sessions
                        WHERE user_id = app_user() AND revoked_at IS NULL AND expires_at > now()
                          AND device_session_id IS NULL
                          AND last_seen_at < now() - make_interval(days => $1)
                          AND NOT EXISTS (SELECT 1 FROM sessions w WHERE w.device_session_id = sessions.id
                                             AND w.last_seen_at >= now() - make_interval(days => $1))),
              its AS (UPDATE sessions SET revoked_at = now()
                       WHERE device_session_id IN (SELECT id FROM idle) AND revoked_at IS NULL)
         UPDATE sessions SET revoked_at = now() WHERE id IN (SELECT id FROM idle)",
    )
    .bind(IDLE_ACCESS_DAYS)
    .execute(&mut *tx)
    .await
    .map_err(db_err)?
    .rows_affected();
    audit(
        &mut tx,
        AuditEntry {
            tenant_id: Some(scope.tenant_id),
            actor_type: "user",
            actor_id: Some(scope.user_id),
            metadata: json!({ "tokens": tokens, "devices": devices }),
            ..AuditEntry::new("auth.idle_access.closed", "success")
        },
    )
    .await?;
    tx.commit().await.map_err(db_err)?;
    Ok((tokens, devices))
}

// ── Once a week ─────────────────────────────────────────────────────────────

/// Tells administrators of what needs care and that they were not told of yet. Returns how many there are.
pub async fn tell(db: &Db, cfg: &Config) -> Result<usize, Error> {
    let checks = instance(db, cfg).await;
    let accepted = accepted(db, &checks).await?;
    let mut new = 0;
    for c in &checks {
        let care = c.state == State::Care && !accepted.contains_key(c.id);
        if !care {
            // Put right: if it comes back, it is said again.
            if c.state == State::Well {
                sqlx::query("UPDATE security_checks SET told = NULL WHERE id = $1 AND told IS NOT NULL")
                    .bind(c.id)
                    .execute(db.system())
                    .await
                    .map_err(db_err)?;
            }
            continue;
        }
        let changed = sqlx::query(
            "INSERT INTO security_checks (id, told) VALUES ($1, $2)
             ON CONFLICT (id) DO UPDATE SET told = $2 WHERE security_checks.told IS DISTINCT FROM $2",
        )
        .bind(c.id)
        .bind(&c.facts)
        .execute(db.system())
        .await
        .map_err(db_err)?
        .rows_affected();
        new += usize::try_from(changed).unwrap_or(0);
    }
    if new == 0 {
        return Ok(0);
    }
    let day = OffsetDateTime::now_utc().date();
    for (id, locale) in bragnan_db::who_can(db.system(), Capability::Server, None).await? {
        let words = text::texts(&locale);
        notify_system(
            db.system(),
            New {
                user_id: id,
                kind: "instance.security",
                title: words.security_check_title.to_owned(),
                body: Some(text::fill(
                    words.security_check_body,
                    &[("count", &new.to_string())],
                )),
                subject: json!({ "kind": "health" }),
                priority: Priority::Normal,
                group_key: None,
                dedup_key: Some(format!("security:{day}")),
            },
        )
        .await?;
    }
    Ok(new)
}

pub struct Week {
    pub on: bool,
    pub config: std::sync::Arc<Config>,
}

impl Handler for Week {
    fn kind(&self) -> &'static str {
        KIND
    }

    fn handle(&self, _job: ClaimedJob, ctx: JobContext) -> HandlerFuture {
        let (on, config) = (self.on, self.config.clone());
        Box::pin(async move {
            if on {
                tell(ctx.db(), &config)
                    .await
                    .map_err(|e| JobError::Retryable(e.message))?;
            }
            Ok(())
        })
    }
}
