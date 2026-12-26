//! Chat links: which chat of a chat app (a Telegram chat, a WhatsApp number…) belongs to which
//! person.
//!
//! A link is made with a one-time code created in the app (8 characters, 15 minutes, used once,
//! only its hash kept), sent from the chat. One chat per channel per person; a chat belongs to
//! one person. Writing `/unlink` in the chat removes the link.
//!
//! An app that only receives notifications (ntfy, Pushover…: [`crate::About::two_way`] false) has
//! nothing to write a code in: the person gives their destination in the app instead
//! ([`add_destination`]). It is sealed like a secret, by the caller, and opened only to send.

use bragnan_core::error::{Error, ErrorKind};
use bragnan_db::{AuditEntry, Db, Scope, Tx, audit, db_err, sqlx};
use serde::Serialize;
use sha2::{Digest, Sha256};
use time::{Duration, OffsetDateTime};
use uuid::Uuid;

use crate::places::Place;
use crate::{Channel, Outgoing};

/// Letters and digits that cannot be mistaken for one another (no I, O, 0, 1).
const ALPHABET: &[u8] = b"ABCDEFGHJKLMNPQRSTUVWXYZ23456789";
pub const CODE_LEN: usize = 8;
pub const CODE_TTL: Duration = Duration::minutes(15);

#[derive(Debug, Clone, Serialize)]
pub struct Link {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub user_id: Uuid,
    pub channel: Channel,
    /// Where to write: the person's own chat, or the group of [`Link::place`].
    pub external_id: String,
    /// The topic or the group it is used in; none in the private chat as a whole ([`crate::places::at`]).
    pub place: Option<Place>,
    pub display_name: String,
    pub approvals: bool,
    pub last_inbound_at: Option<OffsetDateTime>,
    pub created_at: OffsetDateTime,
}

type Row = (
    Uuid,
    Uuid,
    Uuid,
    String,
    String,
    String,
    bool,
    Option<OffsetDateTime>,
    OffsetDateTime,
);

const COLUMNS: &str =
    "id, tenant_id, user_id, channel, external_id, display_name, approvals, last_inbound_at, created_at";

fn from_row(r: Row) -> Option<Link> {
    Some(Link {
        id: r.0,
        tenant_id: r.1,
        user_id: r.2,
        channel: Channel::parse(&r.3)?,
        external_id: r.4,
        place: None,
        display_name: r.5,
        approvals: r.6,
        last_inbound_at: r.7,
        created_at: r.8,
    })
}

impl Link {
    pub fn scope(&self) -> Scope {
        Scope {
            tenant_id: self.tenant_id,
            user_id: self.user_id,
        }
    }

    pub fn place_id(&self) -> Option<Uuid> {
        self.place.as_ref().map(|p| p.id)
    }

    /// The topic to write in.
    pub fn topic(&self) -> Option<&str> {
        self.place.as_ref().and_then(|p| p.topic.as_deref())
    }

    /// The same message, in the topic of this link when it has one and the message is not in another.
    pub(crate) fn placed(&self, out: &Outgoing) -> Outgoing {
        let mut out = out.clone();
        if out.thread.is_none() {
            out.thread = self.topic().map(str::to_owned);
        }
        out
    }

    /// Whether a free-form message may be sent now: always, unless the chat app only allows
    /// answers for a while after the person's last message ([`crate::About::window_hours`]).
    pub fn in_window(&self) -> bool {
        match self.channel.about().window_hours {
            None => true,
            Some(hours) => self.last_inbound_at.is_some_and(|t| {
                OffsetDateTime::now_utc() - t < Duration::hours(hours) - Duration::minutes(5)
            }),
        }
    }
}

fn hash(code: &str) -> Vec<u8> {
    Sha256::digest(code.as_bytes()).to_vec()
}

/// A new code for `channel`; earlier unused codes of the person for that channel stop working.
pub async fn create_code(
    tx: &mut Tx,
    scope: Scope,
    channel: Channel,
) -> Result<(String, OffsetDateTime), Error> {
    let mut bytes = [0u8; CODE_LEN];
    aws_lc_rs::rand::fill(&mut bytes)
        .map_err(|_| Error::new(ErrorKind::Internal, "No randomness available."))?;
    let code: String = bytes
        .iter()
        .map(|b| ALPHABET[usize::from(*b) % ALPHABET.len()] as char)
        .collect();
    sqlx::query("DELETE FROM chat_link_codes WHERE channel = $1")
        .bind(channel.as_str())
        .execute(&mut **tx)
        .await
        .map_err(db_err)?;
    let expires_at = OffsetDateTime::now_utc() + CODE_TTL;
    sqlx::query(
        "INSERT INTO chat_link_codes (id, tenant_id, user_id, channel, code_hash, expires_at)
         VALUES ($1, $2, $3, $4, $5, $6)",
    )
    .bind(Uuid::now_v7())
    .bind(scope.tenant_id)
    .bind(scope.user_id)
    .bind(channel.as_str())
    .bind(hash(&code))
    .bind(expires_at)
    .execute(&mut **tx)
    .await
    .map_err(db_err)?;
    Ok((code, expires_at))
}

/// The code in a chat message: `/start CODE`, `/link CODE`, `link CODE` or the code alone.
pub fn code_in(text: &str) -> Option<String> {
    let t = text.trim();
    let rest = ["/start", "/link", "link"]
        .iter()
        .find_map(|p| {
            t.get(..p.len())
                .filter(|head| head.eq_ignore_ascii_case(p))
                .map(|_| t[p.len()..].trim())
        })
        .unwrap_or(t);
    let code = rest.to_ascii_uppercase();
    (code.len() == CODE_LEN && code.bytes().all(|b| ALPHABET.contains(&b))).then_some(code)
}

/// Links the chat with the code's owner (system path). `Ok(None)`: unknown, used or expired code.
pub async fn redeem(
    db: &Db,
    channel: Channel,
    code: &str,
    external_id: &str,
    display_name: &str,
) -> Result<Option<Link>, Error> {
    let mut tx = db.system().begin().await.map_err(db_err)?;
    let owner: Option<(Uuid, Uuid)> = sqlx::query_as(
        "UPDATE chat_link_codes SET used_at = now()
         WHERE code_hash = $1 AND channel = $2 AND used_at IS NULL AND expires_at > now()
         RETURNING tenant_id, user_id",
    )
    .bind(hash(code))
    .bind(channel.as_str())
    .fetch_optional(&mut *tx)
    .await
    .map_err(db_err)?;
    let Some((tenant_id, user_id)) = owner else {
        tx.commit().await.map_err(db_err)?;
        return Ok(None);
    };
    let taken: Option<Uuid> =
        sqlx::query_scalar("SELECT user_id FROM chat_links WHERE channel = $1 AND external_id = $2")
            .bind(channel.as_str())
            .bind(external_id)
            .fetch_optional(&mut *tx)
            .await
            .map_err(db_err)?;
    if taken.is_some_and(|u| u != user_id) {
        tx.commit().await.map_err(db_err)?;
        return Err(Error::new(
            ErrorKind::Conflict,
            "This chat is already linked to another account.",
        ));
    }
    // A new chat replaces the person's previous one on this channel.
    sqlx::query("DELETE FROM chat_links WHERE user_id = $1 AND channel = $2")
        .bind(user_id)
        .bind(channel.as_str())
        .execute(&mut *tx)
        .await
        .map_err(db_err)?;
    let row: Row = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "INSERT INTO chat_links (id, tenant_id, user_id, channel, external_id, display_name, last_inbound_at)
         VALUES ($1, $2, $3, $4, $5, $6, now()) RETURNING {COLUMNS}"
    )))
    .bind(Uuid::now_v7())
    .bind(tenant_id)
    .bind(user_id)
    .bind(channel.as_str())
    .bind(external_id)
    .bind(display_name.chars().take(120).collect::<String>())
    .fetch_one(&mut *tx)
    .await
    .map_err(db_err)?;
    let link = from_row(row).ok_or_else(|| Error::new(ErrorKind::Internal, "Unknown chat channel."))?;
    audit(
        &mut tx,
        AuditEntry {
            tenant_id: Some(tenant_id),
            actor_type: "user",
            actor_id: Some(user_id),
            target_type: Some("chat_link"),
            target_id: Some(link.id.to_string()),
            metadata: serde_json::json!({ "channel": channel.as_str() }),
            ..AuditEntry::new("chat.linked", "success")
        },
    )
    .await?;
    tx.commit().await.map_err(db_err)?;
    Ok(Some(link))
}

/// The AAD purpose of a sealed destination (`bragnan_vault::rewrap::ENCRYPTED_TABLES`).
pub const DESTINATION_PURPOSE: &str = "chat.destination";

/// A destination as stored: the key version, the wrapped key and the ciphertext of
/// `bragnan_vault::Sealed`, which this crate does not depend on.
pub struct SealedDestination {
    pub key_version: i32,
    pub wrapped_dek: Vec<u8>,
    pub ciphertext: Vec<u8>,
}

/// The id of a new link, to seal its destination with before [`add_destination`].
pub fn new_link_id() -> Uuid {
    Uuid::now_v7()
}

/// Links the caller with a destination of a one-way app, replacing their previous one there.
/// `id` comes from [`new_link_id`] and is the record the destination was sealed for. The chat's
/// own id is `d:` and the link's id: two people may well send to the same place, and nobody can
/// find out whether someone else uses a destination.
pub async fn add_destination(
    tx: &mut Tx,
    scope: Scope,
    id: Uuid,
    channel: Channel,
    label: &str,
    sealed: SealedDestination,
) -> Result<Link, Error> {
    if channel.about().two_way {
        return Err(Error::new(
            ErrorKind::BadRequest,
            "This chat app links with a code.",
        ));
    }
    sqlx::query("DELETE FROM chat_links WHERE user_id = $1 AND channel = $2")
        .bind(scope.user_id)
        .bind(channel.as_str())
        .execute(&mut **tx)
        .await
        .map_err(db_err)?;
    let row: Row = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "INSERT INTO chat_links (id, tenant_id, user_id, channel, external_id, display_name,
                                 key_version, wrapped_dek, ciphertext)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9) RETURNING {COLUMNS}"
    )))
    .bind(id)
    .bind(scope.tenant_id)
    .bind(scope.user_id)
    .bind(channel.as_str())
    .bind(format!("d:{id}"))
    .bind(label.chars().take(120).collect::<String>())
    .bind(sealed.key_version)
    .bind(sealed.wrapped_dek)
    .bind(sealed.ciphertext)
    .fetch_one(&mut **tx)
    .await
    .map_err(db_err)?;
    let link = from_row(row).ok_or_else(|| Error::new(ErrorKind::Internal, "Unknown chat channel."))?;
    audit(
        tx,
        AuditEntry {
            tenant_id: Some(scope.tenant_id),
            actor_type: "user",
            actor_id: Some(scope.user_id),
            target_type: Some("chat_link"),
            target_id: Some(id.to_string()),
            metadata: serde_json::json!({ "channel": channel.as_str(), "from": "destination" }),
            ..AuditEntry::new("chat.linked", "success")
        },
    )
    .await?;
    Ok(link)
}

/// The sealed destination of a link (system path), when it has one.
pub async fn sealed_destination(db: &Db, id: Uuid) -> Result<Option<SealedDestination>, Error> {
    type Parts = (Option<i32>, Option<Vec<u8>>, Option<Vec<u8>>);
    let row: Option<Parts> =
        sqlx::query_as("SELECT key_version, wrapped_dek, ciphertext FROM chat_links WHERE id = $1")
            .bind(id)
            .fetch_optional(db.system())
            .await
            .map_err(db_err)?;
    Ok(match row {
        Some((Some(key_version), Some(wrapped_dek), Some(ciphertext))) => Some(SealedDestination {
            key_version,
            wrapped_dek,
            ciphertext,
        }),
        _ => None,
    })
}

/// The link of a chat (system path), noting that the person just wrote. A deactivated account's
/// chat is not linked to anything while it stays deactivated.
pub async fn find(db: &Db, channel: Channel, external_id: &str) -> Result<Option<Link>, Error> {
    let row: Option<Row> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "UPDATE chat_links SET last_inbound_at = now() WHERE channel = $1 AND external_id = $2
           AND EXISTS (SELECT 1 FROM users u WHERE u.id = chat_links.user_id AND u.disabled_at IS NULL)
         RETURNING {COLUMNS}"
    )))
    .bind(channel.as_str())
    .bind(external_id)
    .fetch_optional(db.system())
    .await
    .map_err(db_err)?;
    Ok(row.and_then(from_row))
}

/// A link by id (system path).
pub async fn by_id(db: &Db, id: Uuid) -> Result<Option<Link>, Error> {
    let row: Option<Row> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {COLUMNS} FROM chat_links WHERE id = $1"
    )))
    .bind(id)
    .fetch_optional(db.system())
    .await
    .map_err(db_err)?;
    Ok(row.and_then(from_row))
}

/// Every chat of a person (system path, for notifications).
pub async fn of_user(db: &Db, user_id: Uuid) -> Result<Vec<Link>, Error> {
    let rows: Vec<Row> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {COLUMNS} FROM chat_links WHERE user_id = $1 ORDER BY channel"
    )))
    .bind(user_id)
    .fetch_all(db.system())
    .await
    .map_err(db_err)?;
    Ok(rows.into_iter().filter_map(from_row).collect())
}

/// Removes a chat's link from the chat itself (system path); whether there was one.
pub async fn unlink_chat(db: &Db, channel: Channel, external_id: &str) -> Result<bool, Error> {
    let mut tx = db.system().begin().await.map_err(db_err)?;
    let gone: Option<(Uuid, Uuid, Uuid)> = sqlx::query_as(
        "DELETE FROM chat_links WHERE channel = $1 AND external_id = $2 RETURNING id, tenant_id, user_id",
    )
    .bind(channel.as_str())
    .bind(external_id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(db_err)?;
    if let Some((id, tenant_id, user_id)) = gone {
        audit(
            &mut tx,
            AuditEntry {
                tenant_id: Some(tenant_id),
                actor_type: "user",
                actor_id: Some(user_id),
                target_type: Some("chat_link"),
                target_id: Some(id.to_string()),
                metadata: serde_json::json!({ "channel": channel.as_str(), "from": "chat" }),
                ..AuditEntry::new("chat.unlinked", "success")
            },
        )
        .await?;
    }
    tx.commit().await.map_err(db_err)?;
    Ok(gone.is_some())
}

/// The caller's links.
pub async fn list(tx: &mut Tx) -> Result<Vec<Link>, Error> {
    let rows: Vec<Row> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {COLUMNS} FROM chat_links ORDER BY channel"
    )))
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)?;
    Ok(rows.into_iter().filter_map(from_row).collect())
}

/// Whether the agent may ask for approvals in that chat. Never in a one-way app: nobody can answer.
pub async fn set_approvals(tx: &mut Tx, id: Uuid, approvals: bool) -> Result<Link, Error> {
    let one_way: Vec<&str> = crate::ALL
        .iter()
        .filter(|c| !c.about().two_way)
        .map(|c| c.as_str())
        .collect();
    let row: Option<Row> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "UPDATE chat_links SET approvals = $2 WHERE id = $1 AND NOT ($2 AND channel = ANY($3))
         RETURNING {COLUMNS}"
    )))
    .bind(id)
    .bind(approvals)
    .bind(&one_way)
    .fetch_optional(&mut **tx)
    .await
    .map_err(db_err)?;
    row.and_then(from_row).ok_or_else(Error::not_found)
}

pub async fn delete(tx: &mut Tx, scope: Scope, id: Uuid) -> Result<Link, Error> {
    let row: Option<Row> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "DELETE FROM chat_links WHERE id = $1 RETURNING {COLUMNS}"
    )))
    .bind(id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(db_err)?;
    let link = row.and_then(from_row).ok_or_else(Error::not_found)?;
    audit(
        tx,
        AuditEntry {
            tenant_id: Some(scope.tenant_id),
            actor_type: "user",
            actor_id: Some(scope.user_id),
            target_type: Some("chat_link"),
            target_id: Some(id.to_string()),
            metadata: serde_json::json!({ "channel": link.channel.as_str() }),
            ..AuditEntry::new("chat.unlinked", "success")
        },
    )
    .await?;
    Ok(link)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codes_are_found_in_chat_messages() {
        assert_eq!(code_in("/start ABCD2345"), Some("ABCD2345".into()));
        assert_eq!(code_in("link abcd2345"), Some("ABCD2345".into()));
        assert_eq!(code_in("  /LINK  ABCD2345 "), Some("ABCD2345".into()));
        assert_eq!(code_in("ABCD2345"), Some("ABCD2345".into()));
        // 0, 1, I and O are not in codes; length must match.
        for bad in ["/start ABCD2340", "ABCD234", "ABCD23456", "hello there", "/start"] {
            assert_eq!(code_in(bad), None, "{bad}");
        }
    }
}
