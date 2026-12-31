//! After a change of main domain (ADR-0265): what still calls the former one, and what an instance has that knew its
//! address.

use bragnan_core::error::Error;
use bragnan_db::{Tx, db_err, sqlx};
use time::OffsetDateTime;
use uuid::Uuid;

/// Something that still calls a domain that is not the main one.
#[derive(Debug, Clone, PartialEq, Eq, sqlx::FromRow)]
pub struct Called {
    /// `chat_slack`, `github`, `devices`…: a word of the code, never what a caller sent.
    pub what: String,
    pub domain: String,
    pub last_at: OffsetDateTime,
}

/// Notes a call to `domain`. System path: the caller is a service or a device, not a person.
pub async fn note(pool: &sqlx::PgPool, domain: &str, what: &str) -> Result<(), Error> {
    sqlx::query(
        "INSERT INTO other_domain_calls (domain_id, what)
         SELECT id, $2 FROM instance_domains WHERE domain = $1 AND status = 'verified'
         ON CONFLICT (domain_id, what) DO UPDATE SET last_at = now()",
    )
    .bind(domain)
    .bind(what)
    .execute(pool)
    .await
    .map_err(db_err)?;
    Ok(())
}

/// What called the other domains, the latest first; administrators (row-level security).
pub async fn called(tx: &mut Tx, main: &str) -> Result<Vec<Called>, Error> {
    sqlx::query_as(
        "SELECT c.what, d.domain, c.last_at FROM other_domain_calls c JOIN instance_domains d ON d.id = c.domain_id
         WHERE d.domain <> $1 ORDER BY c.last_at DESC",
    )
    .bind(main)
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)
}

/// The former main domain whose changes are not all made: the last one, unless an administrator said so and nothing
/// called it since.
pub async fn former(tx: &mut Tx, main: &str) -> Result<Option<(Uuid, String, OffsetDateTime)>, Error> {
    sqlx::query_as(
        "SELECT d.id, d.domain, d.main_until FROM instance_domains d
         WHERE d.main_until IS NOT NULL AND d.domain <> $1
           AND (d.settled_at IS NULL OR EXISTS (SELECT 1 FROM other_domain_calls c
                WHERE c.domain_id = d.id AND c.last_at > d.settled_at))
         ORDER BY d.main_until DESC LIMIT 1",
    )
    .bind(main)
    .fetch_optional(&mut **tx)
    .await
    .map_err(db_err)
}

/// The former main domains that something called in the last week, a day or more after the change and since an
/// administrator said that everything was changed. System path: administrators are told.
pub async fn still_called(pool: &sqlx::PgPool, main: &str) -> Result<Vec<String>, Error> {
    sqlx::query_scalar(
        "SELECT d.domain FROM instance_domains d
         WHERE d.main_until < now() - interval '1 day' AND d.domain <> $1
           AND EXISTS (SELECT 1 FROM other_domain_calls c WHERE c.domain_id = d.id
                AND c.last_at > greatest(d.main_until + interval '1 day', d.settled_at, now() - interval '7 days'))
         ORDER BY d.domain",
    )
    .bind(main)
    .fetch_all(pool)
    .await
    .map_err(db_err)
}

/// Everything that knew the former address was changed.
pub async fn settle(tx: &mut Tx, id: Uuid) -> Result<(), Error> {
    let done =
        sqlx::query("UPDATE instance_domains SET settled_at = now(), updated_at = now() WHERE id = $1")
            .bind(id)
            .execute(&mut **tx)
            .await
            .map_err(db_err)?;
    if done.rows_affected() == 0 {
        return Err(crate::not_found());
    }
    Ok(())
}

/// How many of each thing that knew the address, for everybody: numbers only, since they belong to other people.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, sqlx::FromRow)]
pub struct Counted {
    /// People who sign in with a passkey.
    pub passkeys: i64,
    /// Those of them who have no password and no account of a sign-on provider: they need another way in.
    pub passkeys_alone: i64,
    /// Phones, computers, terminals and browser extensions that are signed in.
    pub devices: i64,
    /// Keys that people's own programs use.
    pub tokens: i64,
    /// Automations that a service starts.
    pub hooks: i64,
    /// People with a key of their own for their bank.
    pub banks: i64,
    /// The company directory sends its people here.
    pub directory: bool,
    /// GitHub was not given the address yet.
    pub github_late: Option<bool>,
}

/// System path.
pub async fn counted(pool: &sqlx::PgPool, github_hook: &str) -> Result<Counted, Error> {
    sqlx::query_as(
        "SELECT
            (SELECT count(DISTINCT p.user_id) FROM user_passkeys p JOIN users u ON u.id = p.user_id
             WHERE u.disabled_at IS NULL) AS passkeys,
            (SELECT count(DISTINCT p.user_id) FROM user_passkeys p JOIN users u ON u.id = p.user_id
             WHERE u.disabled_at IS NULL AND u.password_hash IS NULL
               AND NOT EXISTS (SELECT 1 FROM user_identities i WHERE i.user_id = u.id)) AS passkeys_alone,
            (SELECT count(*) FROM sessions WHERE kind <> 'web' AND revoked_at IS NULL AND expires_at > now()) AS devices,
            (SELECT count(*) FROM api_tokens WHERE revoked_at IS NULL AND expires_at > now()) AS tokens,
            (SELECT count(*) FROM automations a JOIN automation_webhook_keys k ON k.id = a.id
             WHERE a.trigger = 'webhook') AS hooks,
            (SELECT count(*) FROM bank_keys) AS banks,
            EXISTS (SELECT 1 FROM directory_keys) AS directory,
            (SELECT hook_url IS DISTINCT FROM $1 FROM github_apps WHERE webhooks LIMIT 1) AS github_late",
    )
    .bind(github_hook)
    .fetch_one(pool)
    .await
    .map_err(db_err)
}
