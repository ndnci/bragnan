//! Commands by email: unread messages in the account's inbox are accepted only from a listed
//! sender whose domain the receiving server authenticated (see [`crate::auth`]), once each
//! (Message-ID), and only when recent. Every decision is recorded; accepted ones are turned into
//! agent runs by the worker.

use bragnan_core::error::Error;
use bragnan_db::{Db, Scope, db_err, sqlx, tries};
use bragnan_vault::Envelope;
use time::OffsetDateTime;
use uuid::Uuid;

use crate::imap::{Query, Session};
use crate::{Settings, accounts, auth, parse};

/// Messages older than this are not acted on (and not looked at).
pub const MAX_AGE_DAYS: i64 = 3;
/// Messages looked at per account and check.
pub const BATCH: usize = 20;
/// Longest request given to the agent.
pub const MAX_REQUEST: usize = 4000;
/// Decisions are kept this long.
pub const KEEP_DAYS: i64 = 90;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Accepted {
    /// The `mail_commands` row, to attach the run to.
    pub id: Uuid,
    pub sender: String,
    pub subject: String,
    /// What the agent is asked: the subject and the text.
    pub request: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Refused {
    pub sender: String,
    pub reason: &'static str,
}

#[derive(Debug, Default)]
pub struct Outcome {
    pub accepted: Vec<Accepted>,
    pub refused: Vec<Refused>,
}

/// Decides about one raw message (pure: no network, no database).
pub fn decide(
    raw: &[u8],
    senders: &[String],
    authserv_id: &str,
    now: OffsetDateTime,
) -> (Option<parse::Message>, Result<(), &'static str>) {
    let Some(m) = parse::message(raw) else {
        return (None, Err("unreadable"));
    };
    let Some(sender) = m.from_address.clone() else {
        return (Some(m), Err("unreadable"));
    };
    if !senders.iter().any(|s| s.eq_ignore_ascii_case(&sender)) {
        return (Some(m), Err("unknown_sender"));
    }
    let fresh = m
        .date
        .as_deref()
        .and_then(|d| OffsetDateTime::parse(d, &time::format_description::well_known::Rfc3339).ok())
        .is_some_and(|d| d > now - time::Duration::days(MAX_AGE_DAYS) && d < now + time::Duration::hours(1));
    if !fresh {
        return (Some(m), Err("too_old"));
    }
    let domain = sender.rsplit_once('@').map(|(_, d)| d).unwrap_or_default();
    let fields = parse::header_values(raw, "Authentication-Results");
    if let Err(r) = auth::check(&fields, authserv_id, domain) {
        return (Some(m), Err(r.code()));
    }
    (Some(m), Ok(()))
}

fn request_text(m: &parse::Message) -> String {
    let body = m.text.trim();
    let text = if m.subject.trim().is_empty() {
        body.to_owned()
    } else if body.is_empty() {
        m.subject.trim().to_owned()
    } else {
        format!("{}\n\n{body}", m.subject.trim())
    };
    text.chars().take(MAX_REQUEST).collect()
}

/// The accounts that refuse are tried less and less (ADR-0127).
fn tried(account: Uuid) -> String {
    format!("mail:{account}")
}

/// Looks at the unread messages of one account. Messages already decided are skipped; every
/// message looked at is marked read.
pub async fn poll(
    db: &Db,
    env: &Envelope,
    settings: &Settings,
    scope: Scope,
    account_id: Uuid,
) -> Result<Outcome, Error> {
    let mut tx = db.scoped(scope).await?;
    let account = accounts::get(&mut tx, account_id).await?;
    let creds = accounts::credentials(db, env, settings, scope, &account).await?;
    sqlx::query("UPDATE mail_accounts SET commands_checked_at = now() WHERE id = $1")
        .bind(account_id)
        .execute(&mut *tx)
        .await
        .map_err(db_err)?;
    sqlx::query(
        "DELETE FROM mail_commands WHERE account_id = $1 AND received_at < now() - make_interval(days => $2)",
    )
    .bind(account_id)
    .bind(i32::try_from(KEEP_DAYS).unwrap_or(90))
    .execute(&mut *tx)
    .await
    .map_err(db_err)?;
    tx.commit().await.map_err(db_err)?;
    let mut out = Outcome::default();
    let (Some(authserv), true) = (account.authserv_id.clone(), account.commands_enabled) else {
        return Ok(out);
    };

    let mut session = match Session::open(&account.imap(), &creds, settings).await {
        Ok(s) => s,
        Err(e) => {
            let mut tx = db.scoped(scope).await?;
            let code = e
                .fields
                .first()
                .map(|f| f.code.clone())
                .unwrap_or_else(|| "protocol".into());
            accounts::set_status(&mut tx, account_id, &code, None).await?;
            tx.commit().await.map_err(db_err)?;
            tries::failed(db.system(), &tried(account_id), &code, tries::PATIENT).await?;
            return Err(e);
        }
    };
    if account.status != "ok" {
        let mut tx = db.scoped(scope).await?;
        accounts::set_status(&mut tx, account_id, "ok", None).await?;
        tx.commit().await.map_err(db_err)?;
        tries::worked(db.system(), &tried(account_id)).await?;
    }
    let query = Query {
        since: Some(crate::imap::days_ago(MAX_AGE_DAYS)),
        unread_only: true,
        ..Default::default()
    };
    let found = session.search(&query, BATCH).await;
    let found = match found {
        Ok(f) => f,
        Err(e) => {
            session.logout().await;
            return Err(e);
        }
    };
    let now = OffsetDateTime::now_utc();
    for summary in found {
        let raw = match session.fetch(&summary.folder, summary.uid).await {
            Ok(r) => r,
            Err(_) => continue,
        };
        let (message, verdict) = decide(&raw, &account.command_senders, &authserv, now);
        let message_id = message
            .as_ref()
            .and_then(|m| m.message_id.clone())
            .unwrap_or_else(|| format!("uid-{}@{}", summary.uid, account.id));
        let sender = message
            .as_ref()
            .and_then(|m| m.from_address.clone())
            .unwrap_or_default();
        let subject: String = message.as_ref().map(|m| m.subject.clone()).unwrap_or_default();
        let id = Uuid::now_v7();
        let mut tx = db.scoped(scope).await?;
        let inserted: Option<Uuid> = sqlx::query_scalar(
            "INSERT INTO mail_commands (id, tenant_id, user_id, account_id, message_id, sender, subject, status, reason)
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9)
             ON CONFLICT (account_id, message_id) DO NOTHING RETURNING id",
        )
        .bind(id)
        .bind(scope.tenant_id)
        .bind(scope.user_id)
        .bind(account_id)
        .bind(message_id.chars().take(300).collect::<String>())
        .bind(sender.chars().take(254).collect::<String>())
        .bind(subject.chars().take(300).collect::<String>())
        .bind(if verdict.is_ok() { "accepted" } else { "refused" })
        .bind(verdict.err())
        .fetch_optional(&mut *tx)
        .await
        .map_err(db_err)?;
        tx.commit().await.map_err(db_err)?;
        let _ = session.mark_seen(&summary.folder, summary.uid).await;
        if inserted.is_none() {
            // Seen before (a replay, or a second copy): never acted on twice.
            continue;
        }
        match (verdict, message) {
            (Ok(()), Some(m)) => out.accepted.push(Accepted {
                id,
                sender,
                subject,
                request: request_text(&m),
            }),
            (Err(reason), _) => out.refused.push(Refused { sender, reason }),
            (Ok(()), None) => {}
        }
    }
    session.logout().await;
    Ok(out)
}

/// Accounts whose commands are due for a check, oldest check first (system path, all tenants).
/// A deactivated person's mailbox is not read.
pub async fn due(db: &Db, limit: i64) -> Result<Vec<(Scope, Uuid)>, Error> {
    let rows: Vec<(Uuid, Uuid, Uuid)> = sqlx::query_as(
        "SELECT a.tenant_id, a.user_id, a.id FROM mail_accounts a JOIN users u ON u.id = a.user_id
         WHERE a.commands_enabled AND u.disabled_at IS NULL
           -- One that refused waits, unless its settings changed or it was checked by hand since.
           AND NOT EXISTS (SELECT 1 FROM tries t WHERE t.key = 'mail:' || a.id AND t.version = $2
                           AND (t.next_at IS NULL OR t.next_at > now())
                           AND t.last_at > a.updated_at AND a.status <> 'ok')
         ORDER BY a.commands_checked_at NULLS FIRST LIMIT $1",
    )
    .bind(limit)
    .bind(tries::VERSION)
    .fetch_all(db.system())
    .await
    .map_err(db_err)?;
    Ok(rows
        .into_iter()
        .map(|(tenant_id, user_id, id)| (Scope { tenant_id, user_id }, id))
        .collect())
}

/// Links an accepted command to the run it started.
pub async fn attach_run(db: &Db, scope: Scope, command: Uuid, run: Uuid) -> Result<(), Error> {
    let mut tx = db.scoped(scope).await?;
    sqlx::query("UPDATE mail_commands SET run_id = $2 WHERE id = $1")
        .bind(command)
        .bind(run)
        .execute(&mut *tx)
        .await
        .map_err(db_err)?;
    tx.commit().await.map_err(db_err)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn raw(from: &str, ar: &str, date: &str) -> Vec<u8> {
        format!(
            "Authentication-Results: {ar}\r\nFrom: Ada <{from}>\r\nTo: agent@example.test\r\nSubject: Groceries\r\n\
             Message-ID: <c1@example.org>\r\nDate: {date}\r\n\r\nAdd milk to my list.\r\n"
        )
        .into_bytes()
    }

    #[test]
    fn only_listed_authenticated_recent_senders_are_accepted() {
        let now = OffsetDateTime::now_utc();
        let date = (now - time::Duration::hours(1))
            .format(&time::format_description::well_known::Rfc2822)
            .unwrap_or_default();
        let senders = vec!["ada@example.org".to_owned()];
        let good = raw(
            "ada@example.org",
            "mx.test; dmarc=pass header.from=example.org",
            &date,
        );
        let (m, v) = decide(&good, &senders, "mx.test", now);
        assert_eq!(v, Ok(()));
        assert_eq!(
            request_text(&m.unwrap_or_else(|| panic!("parsed"))),
            "Groceries\n\nAdd milk to my list."
        );

        let spoofed = raw(
            "ada@example.org",
            "mx.test; dmarc=fail header.from=example.org",
            &date,
        );
        assert_eq!(
            decide(&spoofed, &senders, "mx.test", now).1,
            Err("not_authenticated")
        );
        let stranger = raw(
            "eve@example.org",
            "mx.test; dmarc=pass header.from=example.org",
            &date,
        );
        assert_eq!(
            decide(&stranger, &senders, "mx.test", now).1,
            Err("unknown_sender")
        );
        let old = raw(
            "ada@example.org",
            "mx.test; dmarc=pass header.from=example.org",
            "Mon, 1 Jan 2024 10:00:00 +0000",
        );
        assert_eq!(decide(&old, &senders, "mx.test", now).1, Err("too_old"));
        assert_eq!(decide(b"\x00\x01", &senders, "mx.test", now).1, Err("unreadable"));
    }
}
