//! The instance's own domains (ADR-0075).
//!
//! The main domain is the host of `BRAGNAN_PUBLIC_URL`: the one origin of the app, its cookies,
//! passkeys and sign-in addresses. Administrators add other domains; each one is proved through
//! DNS before anything serves it:
//!
//! - a TXT record `_bragnan.<domain>` holding a random token shows the administrator controls the
//!   domain's DNS (checked once, when the domain is added);
//! - an A/AAAA record to the addresses of the main domain, or a CNAME to it, shows the domain
//!   reaches this server (checked then, and again every day).
//!
//! A verified domain answers with a permanent redirect to the main one, or with the one page somebody
//! put there (ADR-0270), and can carry people's email addresses (ADR-0074) without being proved again.

pub mod check;
pub mod moves;

use bragnan_core::error::{Error, ErrorKind};
use bragnan_core::hostname;
use bragnan_db::{Scope, Tx, db_err, sqlx};
use serde::Serialize;
use time::OffsetDateTime;
use uuid::Uuid;

pub use check::{Checked, Outcome, Problem, Record};

/// The label of the ownership record, and the start of its value.
pub const TXT_LABEL: &str = "_bragnan";
pub const TXT_PREFIX: &str = "bragnan-verification=";

/// At most this many domains next to the main one.
pub const MAX_DOMAINS: i64 = 20;

/// Where a domain stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
#[schema(as = InstanceDomainStatus)]
pub enum Status {
    /// Added; its records were not found yet.
    Pending,
    /// Proved: it is served, and can be used for email.
    Verified,
    /// It was verified, and no longer reaches this server.
    Failing,
}

impl Status {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Pending => "pending",
            Self::Verified => "verified",
            Self::Failing => "failing",
        }
    }

    fn parse(s: &str) -> Self {
        match s {
            "verified" => Self::Verified,
            "failing" => Self::Failing,
            _ => Self::Pending,
        }
    }
}

/// A domain of the instance, as administrators see it.
#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
#[schema(as = InstanceDomain)]
pub struct Domain {
    pub id: Uuid,
    /// Lower-case, internationalized names in punycode.
    pub domain: String,
    pub status: Status,
    /// The domain of people's own addresses (ADR-0074).
    pub use_for_mail: bool,
    /// The hosting platform was told to serve it (Coolify, Dokploy).
    pub on_platform: bool,
    /// People can put a page on the web there (ADR-0270).
    pub for_pages: bool,
    /// A page is there: the domain opens it instead of sending visitors to the main one.
    pub has_page: bool,
    /// Why the last check failed: a code of [`Problem`], or `main_unresolved`.
    pub last_error: Option<String>,
    #[serde(with = "time::serde::rfc3339::option")]
    #[schema(value_type = Option<String>, format = DateTime)]
    pub checked_at: Option<OffsetDateTime>,
    #[serde(with = "time::serde::rfc3339::option")]
    #[schema(value_type = Option<String>, format = DateTime)]
    pub verified_at: Option<OffsetDateTime>,
    #[serde(with = "time::serde::rfc3339")]
    #[schema(value_type = String, format = DateTime)]
    pub created_at: OffsetDateTime,
    /// The records to create at the domain's DNS host.
    pub records: Vec<Record>,
}

type RowTuple = (
    Uuid,
    String,
    String,
    String,
    bool,
    bool,
    Option<String>,
    Option<OffsetDateTime>,
    Option<OffsetDateTime>,
    OffsetDateTime,
    bool,
    bool,
);

macro_rules! columns {
    () => {
        "id, domain, token, status, use_for_mail, on_platform, last_error, checked_at, verified_at, created_at,
         for_pages, app_domain_has_page(id)"
    };
}

/// A stored domain with its token, which only the records show.
#[derive(Debug, Clone)]
pub struct Row {
    pub id: Uuid,
    pub domain: String,
    pub token: String,
    pub status: Status,
    pub use_for_mail: bool,
    pub on_platform: bool,
    pub last_error: Option<String>,
    pub checked_at: Option<OffsetDateTime>,
    pub verified_at: Option<OffsetDateTime>,
    pub created_at: OffsetDateTime,
    pub for_pages: bool,
    pub has_page: bool,
}

impl From<RowTuple> for Row {
    fn from(t: RowTuple) -> Self {
        Self {
            id: t.0,
            domain: t.1,
            token: t.2,
            status: Status::parse(&t.3),
            use_for_mail: t.4,
            on_platform: t.5,
            last_error: t.6,
            checked_at: t.7,
            verified_at: t.8,
            created_at: t.9,
            for_pages: t.10,
            has_page: t.11,
        }
    }
}

impl Row {
    /// What administrators see; `main` is the main domain and `addresses` its addresses.
    pub fn view(&self, main: &str, addresses: &[String]) -> Domain {
        Domain {
            id: self.id,
            domain: self.domain.clone(),
            status: self.status,
            use_for_mail: self.use_for_mail,
            on_platform: self.on_platform,
            for_pages: self.for_pages,
            has_page: self.has_page,
            last_error: self.last_error.clone(),
            checked_at: self.checked_at,
            verified_at: self.verified_at,
            created_at: self.created_at,
            records: check::records(&self.domain, &self.token, main, addresses),
        }
    }
}

/// A token nobody can guess: 128 random bits, in lower-case hexadecimal.
fn new_token() -> String {
    bragnan_core::token::random_bytes::<16>()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

fn not_found() -> Error {
    Error::new(ErrorKind::NotFound, "No such domain.")
}

/// The domains next to the main one, oldest first. The main domain itself is left out: it may
/// still have a row from before it became the main one.
pub async fn list(tx: &mut Tx, main: &str) -> Result<Vec<Row>, Error> {
    let rows: Vec<RowTuple> = sqlx::query_as(concat!(
        "SELECT ",
        columns!(),
        " FROM instance_domains WHERE domain <> $1 ORDER BY created_at, domain"
    ))
    .bind(main)
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)?;
    Ok(rows.into_iter().map(Row::from).collect())
}

pub async fn get(tx: &mut Tx, id: Uuid) -> Result<Row, Error> {
    let row: Option<RowTuple> = sqlx::query_as(concat!(
        "SELECT ",
        columns!(),
        " FROM instance_domains WHERE id = $1"
    ))
    .bind(id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(db_err)?;
    row.map(Row::from).ok_or_else(not_found)
}

/// Adds a domain, waiting for its records. `raw` is what the administrator typed.
pub async fn add(tx: &mut Tx, scope: Scope, raw: &str, main: &str) -> Result<Row, Error> {
    let domain = hostname::normalize(raw).map_err(|r| Error::field("domain", r.code()))?;
    if domain == main {
        return Err(Error::field("domain", "is_main"));
    }
    let count: i64 = sqlx::query_scalar("SELECT count(*) FROM instance_domains WHERE domain <> $1")
        .bind(main)
        .fetch_one(&mut **tx)
        .await
        .map_err(db_err)?;
    if count >= MAX_DOMAINS {
        return Err(Error::field("domain", "too_many"));
    }
    let inserted: Result<RowTuple, sqlx::Error> = sqlx::query_as(concat!(
        "INSERT INTO instance_domains (id, tenant_id, domain, token, created_by)
         VALUES ($1, $2, $3, $4, $5) RETURNING ",
        columns!(),
        ""
    ))
    .bind(Uuid::now_v7())
    .bind(scope.tenant_id)
    .bind(&domain)
    .bind(new_token())
    .bind(scope.user_id)
    .fetch_one(&mut **tx)
    .await;
    match inserted {
        Ok(t) => Ok(t.into()),
        Err(e) if is_unique(&e) => Err(Error::field("domain", "taken")),
        Err(e) => Err(db_err(e)),
    }
}

/// Keeps the outcome of a check: a domain whose records are all there is verified; a verified one
/// that no longer reaches the server is failing; a new one stays pending. Returns the domain.
pub async fn record(tx: &mut Tx, id: Uuid, outcome: &Outcome) -> Result<Row, Error> {
    let row: Option<RowTuple> = sqlx::query_as(concat!(
        "UPDATE instance_domains SET
             status = CASE WHEN $2 THEN 'verified' WHEN status = 'pending' THEN 'pending' ELSE 'failing' END,
             verified_at = CASE WHEN $2 THEN coalesce(verified_at, now()) ELSE verified_at END,
             last_error = $3, checked_at = now(), updated_at = now()
           WHERE id = $1 RETURNING ",
        columns!(),
        ""
    ))
    .bind(id)
    .bind(outcome.ok)
    .bind(outcome.error.as_deref())
    .fetch_optional(&mut **tx)
    .await
    .map_err(db_err)?;
    row.map(Row::from).ok_or_else(not_found)
}

/// Chooses a verified domain for people's own addresses; the one chosen before is no longer.
pub async fn use_for_mail(tx: &mut Tx, id: Uuid) -> Result<Row, Error> {
    let row = get(tx, id).await?;
    if row.status != Status::Verified {
        return Err(Error::new(
            ErrorKind::Conflict,
            "Only a verified domain can be used for email.",
        )
        .with_field("domain", "not_verified"));
    }
    mark_mail(tx, &row.domain).await?;
    get(tx, id).await
}

/// Keeps a verified domain for a page of somebody of the instance, or stops: the page that was there keeps its other address.
pub async fn keep_for_pages(tx: &mut Tx, id: Uuid, on: bool) -> Result<Row, Error> {
    let row = get(tx, id).await?;
    if on && row.status != Status::Verified {
        return Err(
            Error::new(ErrorKind::Conflict, "Only a verified domain can open a page.")
                .with_field("domain", "not_verified"),
        );
    }
    sqlx::query("UPDATE instance_domains SET for_pages = $2, updated_at = now() WHERE id = $1")
        .bind(id)
        .bind(on)
        .execute(&mut **tx)
        .await
        .map_err(db_err)?;
    get(tx, id).await
}

/// Marks `domain` as the domain of people's own addresses, if it is one of the instance's.
pub async fn mark_mail(tx: &mut Tx, domain: &str) -> Result<(), Error> {
    sqlx::query(
        "UPDATE instance_domains SET use_for_mail = (domain = $1 AND status <> 'pending'), updated_at = now()
          WHERE use_for_mail OR domain = $1",
    )
    .bind(domain)
    .execute(&mut **tx)
    .await
    .map_err(db_err)?;
    Ok(())
}

/// Removes a domain; the main domain cannot be removed.
pub async fn remove(tx: &mut Tx, id: Uuid, main: &str) -> Result<Row, Error> {
    let row = get(tx, id).await?;
    if row.domain == main {
        return Err(Error::new(
            ErrorKind::Conflict,
            "This is the main domain: make another domain the main one first.",
        )
        .with_field("domain", "is_main"));
    }
    sqlx::query("DELETE FROM instance_domains WHERE id = $1")
        .bind(id)
        .execute(&mut **tx)
        .await
        .map_err(db_err)?;
    Ok(row)
}

/// Records whether the hosting platform serves the domain.
pub async fn set_on_platform(tx: &mut Tx, ids: &[Uuid], on: bool) -> Result<(), Error> {
    sqlx::query("UPDATE instance_domains SET on_platform = $2, updated_at = now() WHERE id = ANY($1)")
        .bind(ids)
        .bind(on)
        .execute(&mut **tx)
        .await
        .map_err(db_err)?;
    Ok(())
}

/// Keeps the main domain that is being replaced as a verified domain, so that its links keep
/// working through the redirect. Nothing is done for an address or a name such as `localhost`.
pub async fn keep_former_main(tx: &mut Tx, scope: Scope, former: &str) -> Result<(), Error> {
    if !hostname::is_normalized(former) {
        return Ok(());
    }
    sqlx::query(
        "INSERT INTO instance_domains (id, tenant_id, domain, token, status, verified_at, checked_at, main_until, created_by)
         VALUES ($1, $2, $3, $4, 'verified', now(), now(), now(), $5)
         ON CONFLICT (domain) DO UPDATE SET status = 'verified', last_error = NULL, main_until = now(), settled_at = NULL,
             verified_at = coalesce(instance_domains.verified_at, now()), updated_at = now()",
    )
    .bind(Uuid::now_v7())
    .bind(scope.tenant_id)
    .bind(former)
    .bind(new_token())
    .bind(scope.user_id)
    .execute(&mut **tx)
    .await
    .map_err(db_err)?;
    Ok(())
}

/// The verified domains, for the email domain's assistant.
pub async fn verified(tx: &mut Tx, main: &str) -> Result<Vec<Row>, Error> {
    Ok(list(tx, main)
        .await?
        .into_iter()
        .filter(|r| r.status == Status::Verified)
        .collect())
}

/// Whether `host` is a verified domain other than the main one: Caddy asks before it gets a
/// certificate, and the web app before it redirects (system path: no session asks).
pub async fn is_served(pool: &sqlx::PgPool, host: &str, main: &str) -> Result<bool, Error> {
    let Ok(host) = hostname::normalize(host) else {
        return Ok(false);
    };
    if host == main {
        return Ok(false);
    }
    sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM instance_domains WHERE domain = $1 AND status = 'verified')",
    )
    .bind(&host)
    .fetch_one(pool)
    .await
    .map_err(db_err)
}

/// A domain whose daily check found it no longer reaches the server.
#[derive(Debug, Clone)]
pub struct Lost {
    pub domain: String,
    pub error: String,
}

/// The daily check (system path, the worker): every verified or failing domain is looked up again,
/// for the address only. Returns the domains that stopped reaching the server today.
pub async fn recheck(pool: &sqlx::PgPool, dns: &str, main: &str) -> Result<Vec<Lost>, Error> {
    let rows: Vec<(Uuid, String, String)> = sqlx::query_as(
        "SELECT id, domain, status FROM instance_domains
          WHERE status IN ('verified', 'failing') AND domain <> $1 ORDER BY domain",
    )
    .bind(main)
    .fetch_all(pool)
    .await
    .map_err(db_err)?;
    if rows.is_empty() {
        return Ok(Vec::new());
    }
    let addresses = check::main_addresses(dns, main).await;
    let mut lost = Vec::new();
    for (id, domain, status) in rows {
        let outcome = check::reach(dns, &domain, main, addresses.as_deref()).await;
        // A resolver that does not answer says nothing about the domain.
        if outcome.error.as_deref() == Some(Problem::LookupFailed.code()) {
            continue;
        }
        sqlx::query(
            "UPDATE instance_domains SET status = CASE WHEN $2 THEN 'verified' ELSE 'failing' END,
                    last_error = $3, checked_at = now(), updated_at = now() WHERE id = $1",
        )
        .bind(id)
        .bind(outcome.ok)
        .bind(outcome.error.as_deref())
        .execute(pool)
        .await
        .map_err(db_err)?;
        if !outcome.ok && status == "verified" {
            lost.push(Lost {
                domain,
                error: outcome.error.unwrap_or_default(),
            });
        }
    }
    Ok(lost)
}

fn is_unique(e: &sqlx::Error) -> bool {
    e.as_database_error()
        .is_some_and(|d| d.code().as_deref() == Some("23505"))
}

trait WithField {
    fn with_field(self, field: &str, code: &str) -> Self;
}

impl WithField for Error {
    fn with_field(mut self, field: &str, code: &str) -> Self {
        self.fields.push(bragnan_core::error::FieldError {
            field: field.into(),
            code: code.into(),
        });
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tokens_are_random_and_fit_the_column() {
        let a = new_token();
        assert_eq!(a.len(), 32);
        assert!(
            a.bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        );
        assert_ne!(a, new_token());
    }

    #[test]
    fn statuses_read_back() {
        for s in [Status::Pending, Status::Verified, Status::Failing] {
            assert_eq!(Status::parse(s.as_str()), s);
        }
    }
}
