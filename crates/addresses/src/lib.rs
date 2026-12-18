//! Addresses on the instance's own domain (ADR-0074).
//!
//! Relaynest does the mail: it keeps the domain, sends through the provider an administrator
//! chose, receives, and stores messages. Bragnan drives it through its API, without its web
//! interface, and keeps which address belongs to whom (`own_addresses`, row-level security), so a
//! person reaches their own addresses and messages and nobody else's. Messages are content from
//! outside: they reach the assistant framed as data.

pub mod dns;
pub mod relaynest;

use bragnan_core::config::Config;
use bragnan_core::error::{Error, ErrorKind};
use bragnan_db::{Tx, db_err, sqlx};
use serde::Serialize;
use serde_json::Value;
use time::OffsetDateTime;
use uuid::Uuid;

pub use relaynest::{CallError, Relaynest};

/// At most this many aliases, and as many temporary addresses at once, per person.
pub const MAX_ALIASES: i64 = 10;
pub const MAX_TEMPORARY: i64 = 10;
/// A temporary address lasts from an hour to 30 days.
pub const MAX_HOURS: i64 = 24 * 30;

/// Names receivers and providers expect to reach the domain's administrators.
const RESERVED: [&str; 12] = [
    "abuse",
    "admin",
    "administrator",
    "hostmaster",
    "mailer-daemon",
    "no-reply",
    "noreply",
    "postmaster",
    "root",
    "security",
    "webmaster",
    "www",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, serde::Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
#[schema(as = OwnAddressKind)]
pub enum Kind {
    /// The person's address: the one that sends, and the mailbox the others deliver to.
    Main,
    Alias,
    /// Receives until it expires, then nothing.
    Temporary,
}

impl Kind {
    fn as_str(self) -> &'static str {
        match self {
            Self::Main => "main",
            Self::Alias => "alias",
            Self::Temporary => "temporary",
        }
    }

    fn parse(s: &str) -> Self {
        match s {
            "main" => Self::Main,
            "temporary" => Self::Temporary,
            _ => Self::Alias,
        }
    }
}

/// One of a person's addresses.
#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
#[schema(as = OwnAddress)]
pub struct Address {
    pub id: Uuid,
    pub kind: Kind,
    pub address: String,
    pub note: Option<String>,
    #[serde(with = "time::serde::rfc3339::option")]
    #[schema(value_type = Option<String>, format = DateTime)]
    pub expires_at: Option<OffsetDateTime>,
    #[serde(with = "time::serde::rfc3339")]
    #[schema(value_type = String, format = DateTime)]
    pub created_at: OffsetDateTime,
}

struct Row {
    id: Uuid,
    kind: String,
    address: String,
    relaynest_id: Uuid,
    mailbox_id: Uuid,
    identity_id: Uuid,
    note: Option<String>,
    expires_at: Option<OffsetDateTime>,
    created_at: OffsetDateTime,
}

impl Row {
    fn view(&self) -> Address {
        Address {
            id: self.id,
            kind: Kind::parse(&self.kind),
            address: self.address.clone(),
            note: self.note.clone(),
            expires_at: self.expires_at,
            created_at: self.created_at,
        }
    }
}

type RowTuple = (
    Uuid,
    String,
    String,
    Uuid,
    Uuid,
    Uuid,
    Option<String>,
    Option<OffsetDateTime>,
    OffsetDateTime,
);

fn row(t: RowTuple) -> Row {
    Row {
        id: t.0,
        kind: t.1,
        address: t.2,
        relaynest_id: t.3,
        mailbox_id: t.4,
        identity_id: t.5,
        note: t.6,
        expires_at: t.7,
        created_at: t.8,
    }
}

macro_rules! columns {
    () => {
        "id, kind, address, relaynest_id, mailbox_id, identity_id, note, expires_at, created_at"
    };
}

/// The person's addresses (row-level security keeps it to theirs), expired ones forgotten first:
/// Relaynest removes them on its side.
async fn rows(tx: &mut Tx) -> Result<Vec<Row>, Error> {
    sqlx::query("DELETE FROM own_addresses WHERE expires_at <= now()")
        .execute(&mut **tx)
        .await
        .map_err(db_err)?;
    let all: Vec<RowTuple> = sqlx::query_as(concat!(
        "SELECT ",
        columns!(),
        " FROM own_addresses ORDER BY kind <> 'main', created_at"
    ))
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)?;
    Ok(all.into_iter().map(row).collect())
}

/// The domain an administrator set up, if any: (Relaynest's provider, domain id, name).
pub async fn domain(tx: &mut Tx) -> Result<Option<(Uuid, Uuid, String)>, Error> {
    let r: (Option<Uuid>, Option<Uuid>, Option<String>) = sqlx::query_as(
        "SELECT relaynest_provider_id, relaynest_domain_id, relaynest_domain FROM instance_settings",
    )
    .fetch_one(&mut **tx)
    .await
    .map_err(db_err)?;
    Ok(match r {
        (Some(p), Some(d), Some(n)) => Some((p, d, n)),
        _ => None,
    })
}

/// Relaynest's error, for a person or an administrator. `field` names the form field a refusal
/// is about.
pub fn refusal(e: CallError, field: &str) -> Error {
    match e {
        CallError::Unavailable => Error::new(
            ErrorKind::Unavailable,
            "The email service does not answer. It may be starting: try again in a minute.",
        ),
        CallError::Refused { status: 404, .. } => Error::new(ErrorKind::NotFound, "Not found."),
        CallError::Refused { code, .. } => {
            let mapped = match code.as_str() {
                "address_in_use" | "domain_exists" | "mailbox_exists" => "taken",
                "domain_existing_mx" => "existing_mx",
                "provider_cannot_receive" => "cannot_receive",
                "validation_failed" | "address_invalid" | "domain_invalid" | "provider_config_invalid" => {
                    "invalid"
                }
                "provider_target_blocked" => "blocked",
                _ => "refused",
            };
            tracing::info!(%code, "Relaynest refused a request");
            Error::field(field, mapped)
        }
    }
}

/// Whether `local` can be the part before the @.
pub fn valid_local_part(local: &str) -> bool {
    let b = local.as_bytes();
    (1..=64).contains(&b.len())
        && b.iter()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, b'.' | b'-' | b'_'))
        && b[0].is_ascii_alphanumeric()
        && b[b.len() - 1].is_ascii_alphanumeric()
        && !local.contains("..")
        && !RESERVED.contains(&local)
}

/// A local part nobody would guess, for a temporary address.
fn random_local_part() -> String {
    // No l, o, 0 or 1, which are read wrongly. cspell:disable-next-line
    const ALPHABET: &[u8] = b"abcdefghijkmnpqrstuvwxyz23456789";
    bragnan_core::token::random_bytes::<12>()
        .iter()
        .map(|b| char::from(ALPHABET[usize::from(*b) % ALPHABET.len()]))
        .collect()
}

/// What a person asks for.
#[derive(Debug, Clone, serde::Deserialize, utoipa::ToSchema)]
#[schema(as = NewOwnAddress)]
pub struct NewAddress {
    pub kind: Kind,
    /// Before the @, for the main address and aliases; chosen at random for a temporary address.
    pub local_part: Option<String>,
    /// How long a temporary address receives, in hours (1 to 720).
    pub hours: Option<i64>,
    /// A word to remember what it is for.
    pub note: Option<String>,
}

/// A message, as a person sees it in their list.
#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
#[schema(as = OwnMessage)]
pub struct Message {
    pub id: Uuid,
    /// inbound or outbound.
    pub direction: String,
    pub status: String,
    pub from: Option<String>,
    pub from_name: Option<String>,
    pub to: Vec<String>,
    pub subject: Option<String>,
    pub snippet: Option<String>,
    pub has_attachments: bool,
    pub is_read: bool,
    /// When it arrived or left, RFC 3339.
    pub at: String,
}

impl From<relaynest::Summary> for Message {
    fn from(s: relaynest::Summary) -> Self {
        Self {
            id: s.id,
            direction: s.direction,
            status: s.status,
            from: s.from_address,
            from_name: s.from_name,
            to: s.to.unwrap_or_default(),
            subject: s.subject,
            snippet: s.snippet,
            has_attachments: s.has_attachments,
            is_read: s.is_read,
            at: s.received_at.or(s.sent_at).unwrap_or(s.created_at),
        }
    }
}

/// A message, read.
#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
#[schema(as = OwnMessageDetail)]
pub struct MessageDetail {
    #[serde(flatten)]
    pub message: Message,
    pub cc: Vec<String>,
    /// The text of the message (not its HTML), as sent.
    pub text: Option<String>,
    /// Names of its attachments.
    pub attachments: Vec<String>,
}

#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
#[schema(as = OwnMessages)]
pub struct Messages {
    pub messages: Vec<Message>,
    pub page: u64,
    pub pages: u64,
    pub total: u64,
}

/// Everything a person does with their addresses.
#[derive(Clone)]
pub struct Addresses {
    pub relaynest: Option<Relaynest>,
    pub dns_json_url: String,
}

fn not_set_up() -> Error {
    Error::new(
        ErrorKind::Conflict,
        "Addresses are not available on this instance yet: an administrator sets them up first.",
    )
}

impl Addresses {
    pub fn from_config(cfg: &Config) -> Self {
        Self {
            relaynest: Relaynest::from_config(cfg),
            dns_json_url: cfg.dns_json_url.clone(),
        }
    }

    pub fn client(&self) -> Result<&Relaynest, Error> {
        self.relaynest.as_ref().ok_or_else(not_set_up)
    }

    /// The person's addresses.
    pub async fn list(&self, tx: &mut Tx) -> Result<Vec<Address>, Error> {
        Ok(rows(tx).await?.iter().map(Row::view).collect())
    }

    /// Creates an address for the person in `tx`'s scope. The main address comes first: it is the
    /// mailbox every other one delivers to.
    pub async fn create(
        &self,
        tx: &mut Tx,
        scope: bragnan_db::Scope,
        display_name: Option<&str>,
        new: &NewAddress,
    ) -> Result<Address, Error> {
        let client = self.client()?;
        let (_, _, domain) = domain(tx).await?.ok_or_else(not_set_up)?;
        let mine = rows(tx).await?;
        let main = mine.iter().find(|r| r.kind == "main");
        let note = new
            .note
            .as_deref()
            .map(str::trim)
            .filter(|n| !n.is_empty())
            .map(|n| n.chars().take(80).collect::<String>());
        let local = match new.kind {
            Kind::Temporary => random_local_part(),
            _ => {
                let l = new
                    .local_part
                    .as_deref()
                    .map(|l| l.trim().to_ascii_lowercase())
                    .unwrap_or_default();
                if !valid_local_part(&l) {
                    return Err(Error::field("local_part", "invalid"));
                }
                l
            }
        };
        let address = format!("{local}@{domain}");
        let id = Uuid::now_v7();
        let (relaynest_id, mailbox, identity, expires_at) = match new.kind {
            Kind::Main => {
                if main.is_some() {
                    return Err(Error::field("kind", "main_exists"));
                }
                // The mailbox carries an identifier only: nothing in it names the person.
                let mailbox = client
                    .add_mailbox(&id.to_string())
                    .await
                    .map_err(|e| refusal(e, "local_part"))?;
                match client.add_identity(&address, display_name, mailbox).await {
                    Ok(identity) => (identity, mailbox, identity, None),
                    Err(e) => {
                        let _ = client.remove_mailbox(mailbox).await;
                        return Err(refusal(e, "local_part"));
                    }
                }
            }
            Kind::Alias | Kind::Temporary => {
                let main = main.ok_or_else(|| Error::field("kind", "main_first"))?;
                let (count, limit) = if new.kind == Kind::Alias {
                    (mine.iter().filter(|r| r.kind == "alias").count(), MAX_ALIASES)
                } else {
                    (
                        mine.iter().filter(|r| r.kind == "temporary").count(),
                        MAX_TEMPORARY,
                    )
                };
                if i64::try_from(count).unwrap_or(i64::MAX) >= limit {
                    return Err(Error::field("kind", "too_many"));
                }
                let expires_at = if new.kind == Kind::Temporary {
                    let hours = new.hours.unwrap_or(24);
                    if !(1..=MAX_HOURS).contains(&hours) {
                        return Err(Error::field("hours", "out_of_range"));
                    }
                    Some(OffsetDateTime::now_utc() + time::Duration::hours(hours))
                } else {
                    None
                };
                let expiry = expires_at
                    .map(|t| t.format(&time::format_description::well_known::Rfc3339))
                    .transpose()
                    .map_err(|_| Error::new(ErrorKind::Internal, "time"))?;
                let alias = client
                    .add_alias(&address, main.identity_id, main.mailbox_id, expiry.as_deref())
                    .await
                    .map_err(|e| refusal(e, "local_part"))?;
                (alias, main.mailbox_id, main.identity_id, expires_at)
            }
        };
        let inserted: Result<RowTuple, _> = sqlx::query_as(concat!(
            "INSERT INTO own_addresses (id, tenant_id, user_id, kind, address, relaynest_id, mailbox_id,
                                        identity_id, note, expires_at)
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10) RETURNING ",
            columns!()
        ))
        .bind(id)
        .bind(scope.tenant_id)
        .bind(scope.user_id)
        .bind(new.kind.as_str())
        .bind(&address)
        .bind(relaynest_id)
        .bind(mailbox)
        .bind(identity)
        .bind(&note)
        .bind(expires_at)
        .fetch_one(&mut **tx)
        .await;
        match inserted {
            Ok(t) => Ok(row(t).view()),
            Err(e) => {
                // Undone in Relaynest, so that nothing is left that nobody owns.
                if new.kind == Kind::Main {
                    let _ = client.remove_identity(relaynest_id).await;
                    let _ = client.remove_mailbox(mailbox).await;
                } else {
                    let _ = client.remove_alias(relaynest_id).await;
                }
                Err(if is_unique(&e) {
                    Error::field("local_part", "taken")
                } else {
                    db_err(e)
                })
            }
        }
    }

    /// Removes one of the person's addresses. The main address goes last, with its mailbox.
    pub async fn remove(&self, tx: &mut Tx, id: Uuid) -> Result<Address, Error> {
        let client = self.client()?;
        let mine = rows(tx).await?;
        let r = mine
            .iter()
            .find(|r| r.id == id)
            .ok_or_else(|| Error::new(ErrorKind::NotFound, "No such address."))?;
        if r.kind == "main" {
            if mine.len() > 1 {
                return Err(Error::new(
                    ErrorKind::Conflict,
                    "Remove your other addresses first: they deliver to this one.",
                ));
            }
            gone(client.remove_identity(r.relaynest_id).await)?;
            gone(client.remove_mailbox(r.mailbox_id).await)?;
        } else {
            gone(client.remove_alias(r.relaynest_id).await)?;
        }
        sqlx::query("DELETE FROM own_addresses WHERE id = $1")
            .bind(id)
            .execute(&mut **tx)
            .await
            .map_err(db_err)?;
        Ok(r.view())
    }

    /// The person's mailbox and main identity, if they have an address.
    async fn mailbox(tx: &mut Tx) -> Result<(Uuid, Uuid), Error> {
        rows(tx)
            .await?
            .iter()
            .find(|r| r.kind == "main")
            .map(|r| (r.mailbox_id, r.identity_id))
            .ok_or_else(|| Error::new(ErrorKind::NotFound, "You have no address yet."))
    }

    pub async fn messages(&self, tx: &mut Tx, page: u32) -> Result<Messages, Error> {
        let client = self.client()?;
        let (mailbox, _) = Self::mailbox(tx).await?;
        let p = client
            .messages(mailbox, page.max(1))
            .await
            .map_err(|e| refusal(e, "page"))?;
        Ok(Messages {
            messages: p
                .data
                .into_iter()
                // Relaynest filters by mailbox; checked again here.
                .filter(|m| m.mailbox_id == Some(mailbox))
                .map(Message::from)
                .collect(),
            page: p.meta.current_page,
            pages: p.meta.last_page,
            total: p.meta.total,
        })
    }

    /// One message, only if it is in the person's mailbox or was sent from their address.
    pub async fn message(&self, tx: &mut Tx, id: Uuid) -> Result<MessageDetail, Error> {
        let client = self.client()?;
        let (mailbox, identity) = Self::mailbox(tx).await?;
        let not_found = || Error::new(ErrorKind::NotFound, "No such message.");
        let d = client.message(id).await.map_err(|e| match e {
            CallError::Refused { .. } => not_found(),
            other => refusal(other, "id"),
        })?;
        let theirs = d.summary.mailbox_id == Some(mailbox)
            || (d.summary.direction == "outbound" && d.summary.identity_id == Some(identity));
        if !theirs {
            return Err(not_found());
        }
        let cc = d
            .recipients
            .iter()
            .filter(|r| r.kind == "cc")
            .map(|r| r.address.clone())
            .collect();
        let mut message = Message::from(d.summary);
        if message.to.is_empty() {
            message.to = d
                .recipients
                .iter()
                .filter(|r| r.kind == "to")
                .map(|r| r.address.clone())
                .collect();
        }
        Ok(MessageDetail {
            message,
            cc,
            text: d.text_body,
            attachments: d.attachments.into_iter().map(|a| a.filename).collect(),
        })
    }

    /// Sends from one of the person's addresses (the main one by default). `key` makes a retry
    /// harmless: Relaynest sends a message once per key.
    pub async fn send(
        &self,
        tx: &mut Tx,
        from: Option<&str>,
        to: &[String],
        subject: &str,
        text: &str,
        key: &str,
    ) -> Result<(String, Message), Error> {
        let client = self.client()?;
        let mine = rows(tx).await?;
        let main = mine
            .iter()
            .find(|r| r.kind == "main")
            .ok_or_else(|| Error::new(ErrorKind::NotFound, "You have no address yet."))?;
        let sender = match from
            .map(|f| f.trim().to_ascii_lowercase())
            .filter(|f| !f.is_empty())
        {
            Some(f) => mine
                .iter()
                .find(|r| r.address == f)
                .ok_or_else(|| Error::field("from", "not_yours"))?,
            None => main,
        };
        let to: Vec<String> = to
            .iter()
            .map(|t| t.trim().to_owned())
            .filter(|t| !t.is_empty())
            .collect();
        if to.is_empty() || to.len() > 50 || to.iter().any(|t| !t.contains('@') || t.len() > 254) {
            return Err(Error::field("to", "invalid"));
        }
        if subject.trim().is_empty() || subject.len() > 998 {
            return Err(Error::field("subject", "required"));
        }
        if text.trim().is_empty() {
            return Err(Error::field("text", "required"));
        }
        let out = relaynest::Outgoing {
            identity_id: main.identity_id,
            from: &sender.address,
            to: &to,
            subject: subject.trim(),
            text,
        };
        let sent = client.send(&out, key).await.map_err(|e| refusal(e, "to"))?;
        Ok((sender.address.clone(), Message::from(sent)))
    }

    /// The administrator's view of the domain: its records, each looked up now.
    pub async fn check(&self, tx: &mut Tx) -> Result<Option<DomainView>, Error> {
        let Some((_, id, _)) = domain(tx).await? else {
            return Ok(None);
        };
        let client = self.client()?;
        // Relaynest asks the provider again; its own view of the records may then change.
        let d = match client.check_domain(id).await {
            Ok(d) => d,
            Err(CallError::Unavailable) => return Err(refusal(CallError::Unavailable, "domain")),
            Err(_) => client.domain(id).await.map_err(|e| refusal(e, "domain"))?,
        };
        Ok(Some(self.view(d).await))
    }

    pub async fn view(&self, d: relaynest::Domain) -> DomainView {
        let records = dns::check(&self.dns_json_url, &d.records).await;
        DomainView {
            ready: records.iter().all(|r| r.found || !r.record.required),
            name: d.name,
            status: d.status,
            records,
        }
    }

    /// Sets up the domain: the mail provider first, then the domain at Relaynest, remembered
    /// here. Nothing is kept when a step fails.
    pub async fn set_up(
        &self,
        tx: &mut Tx,
        provider_key: &str,
        config: &Value,
        name: &str,
        receiving: bool,
    ) -> Result<DomainView, Error> {
        let client = self.client()?;
        if domain(tx).await?.is_some() {
            return Err(Error::new(ErrorKind::Conflict, "A domain is already set up."));
        }
        let name = name.trim().trim_end_matches('.').to_ascii_lowercase();
        let looks_like_domain = name.contains('.')
            && name.len() <= 253
            && name.split('.').all(|l| {
                !l.is_empty() && l.len() <= 63 && l.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
            });
        if !looks_like_domain {
            return Err(Error::field("domain", "invalid"));
        }
        if !config.is_object() {
            return Err(Error::field("config", "invalid"));
        }
        let provider = client
            .add_provider(provider_key, &name, config)
            .await
            .map_err(|e| refusal(e, "config"))?;
        let d = match client.add_domain(&name, provider, receiving).await {
            Ok(d) => d,
            Err(e) => {
                let _ = client.remove_provider(provider).await;
                return Err(refusal(e, "domain"));
            }
        };
        sqlx::query("SELECT set_relaynest_domain($1, $2, $3)")
            .bind(provider)
            .bind(d.id)
            .bind(&d.name)
            .execute(&mut **tx)
            .await
            .map_err(db_err)?;
        Ok(self.view(d).await)
    }
}

/// A removal that finds nothing left is done.
fn gone(r: Result<(), CallError>) -> Result<(), Error> {
    match r {
        Ok(()) | Err(CallError::Refused { status: 404, .. }) => Ok(()),
        Err(e) => Err(refusal(e, "id")),
    }
}

fn is_unique(e: &sqlx::Error) -> bool {
    e.as_database_error()
        .is_some_and(|d| d.code().as_deref() == Some("23505"))
}

/// The domain, as an administrator sets it up.
#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
#[schema(as = MailDomain)]
pub struct DomainView {
    pub name: String,
    /// Relaynest's word for it: pending, verifying, verified or failed.
    pub status: String,
    /// Every required record is published.
    pub ready: bool,
    pub records: Vec<dns::Checked>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn local_parts_are_plain_and_not_reserved() {
        for ok in ["ada", "ada.lovelace", "a-b_c", "x1", "7"] {
            assert!(valid_local_part(ok), "{ok}");
        }
        for bad in [
            "",
            ".ada",
            "ada.",
            "a..b",
            "Ada",
            "a+b",
            "a b",
            "postmaster",
            "abuse",
            &"a".repeat(65),
        ] {
            assert!(!valid_local_part(bad), "{bad}");
        }
    }

    #[test]
    fn temporary_local_parts_are_random_and_valid() {
        let a = random_local_part();
        assert_eq!(a.len(), 12);
        assert!(valid_local_part(&a));
        assert_ne!(a, random_local_part());
    }

    #[test]
    fn refusals_become_field_errors() {
        let e = refusal(
            CallError::Refused {
                status: 409,
                code: "address_in_use".into(),
                field: None,
            },
            "local_part",
        );
        assert_eq!(e.fields[0].field, "local_part");
        assert_eq!(e.fields[0].code, "taken");
        let e = refusal(
            CallError::Refused {
                status: 422,
                code: "domain_existing_mx".into(),
                field: None,
            },
            "domain",
        );
        assert_eq!(e.fields[0].code, "existing_mx");
        assert_eq!(refusal(CallError::Unavailable, "x").kind, ErrorKind::Unavailable);
    }
}
