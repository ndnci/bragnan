//! Card issuers a person connected (ADR-0079): their credentials sealed in a vault item of kind
//! `connector_token`, with the tokens and keys the issuer's connector keeps between calls. Calls to
//! an issuer run in a [`Session`]: the connection's row is locked, so two workers never renew the
//! same token at once, and what the connector changed is sealed again before the lock is let go.

use std::sync::RwLock;

use aws_lc_rs::rand::{SecureRandom, SystemRandom};
use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use bragnan_cards::catalog::{self, Field};
use bragnan_cards::{Environment, Failure, Issuer, Kind, Secrets, Settings};
use bragnan_core::error::{Error, ErrorKind};
use bragnan_core::ids::new_id;
use bragnan_db::{AuditEntry, Db, Scope, Tx, audit, db_err, sqlx};
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use time::OffsetDateTime;
use uuid::Uuid;
use zeroize::Zeroizing;

use crate::crypto::Envelope;
use crate::store::{self, NewSecret, SecretKind};

/// Connections a person may have.
pub const MAX_ISSUERS: i64 = 10;
/// How long a sign-in on the issuer's site may take.
const SIGN_IN_TTL: time::Duration = time::Duration::minutes(15);
/// Details the person may keep on a connection for checkouts that ask for them.
pub const BILLING: &[&str] = &[
    "holder",
    "address_line1",
    "address_line2",
    "city",
    "postal_code",
    "region",
    "country",
];

static SETTINGS: RwLock<Option<Settings>> = RwLock::new(None);

/// Where the issuers are: the catalog's addresses, and this instance's public address for the
/// issuers that send the person back. Set at startup by the API and the worker (tests point it at
/// a stand-in).
pub fn configure(settings: Settings) {
    if let Ok(mut s) = SETTINGS.write() {
        *s = Some(settings);
    }
}

/// At startup: this instance's public address, and every issuer at a stand-in when the
/// configuration names one (`BRAGNAN_CARD_ISSUERS_URL`, never in production).
pub fn start(public_url: &str, stand_in: Option<&str>) {
    match stand_in {
        Some(url) => configure(Settings::stand_in(url, public_url)),
        None => set_public_url(public_url),
    }
}

/// Sets this instance's public address, keeping the rest (a test's stand-in) as it is.
pub fn set_public_url(public_url: &str) {
    if let Ok(mut s) = SETTINGS.write() {
        s.get_or_insert_with(Settings::default).public_url = public_url.to_owned();
    }
}

pub fn settings() -> Settings {
    SETTINGS.read().ok().and_then(|s| s.clone()).unwrap_or_default()
}

/// A connection, as the person sees it: never a credential.
#[derive(Debug, Clone, Serialize, sqlx::FromRow, utoipa::ToSchema)]
#[schema(as = CardIssuer)]
pub struct Connection {
    pub id: Uuid,
    /// The issuer, as in the catalog.
    pub kind: String,
    /// `live` or `sandbox`.
    pub environment: String,
    pub label: String,
    /// `sign_in`, `active` or `failed`.
    pub status: String,
    /// Why the last check failed: a stable code (`unauthorized`, `forbidden`, `unreachable`…).
    pub error: Option<String>,
    /// The account's name at the issuer.
    pub account_name: Option<String>,
    pub currencies: Vec<String>,
    pub is_default: bool,
    #[serde(skip)]
    pub secret_id: Uuid,
    #[serde(with = "time::serde::rfc3339::option")]
    pub checked_at: Option<OffsetDateTime>,
    #[serde(with = "time::serde::rfc3339")]
    pub created_at: OffsetDateTime,
}

const COLUMNS: &str = "id, kind, environment, label, status, error, account_name, currencies, is_default, \
                       secret_id, checked_at, created_at";

impl Connection {
    pub fn kind(&self) -> Result<Kind, Error> {
        Kind::parse(&self.kind).ok_or_else(|| Error::new(ErrorKind::Internal, "Unknown issuer."))
    }

    pub fn environment(&self) -> Environment {
        Environment::parse(&self.environment).unwrap_or(Environment::Live)
    }
}

/// A new connection, as typed: the issuer's credentials (its catalog fields) and the billing
/// details checkouts may ask for.
pub struct NewConnection {
    pub kind: Kind,
    pub environment: Environment,
    pub label: String,
    pub credentials: BTreeMap<String, String>,
    pub billing: BTreeMap<String, String>,
}

fn entry(scope: Scope, action: &'static str, id: Uuid, metadata: serde_json::Value) -> AuditEntry<'static> {
    AuditEntry {
        tenant_id: Some(scope.tenant_id),
        actor_type: "user",
        actor_id: Some(scope.user_id),
        target_type: Some("card_issuer"),
        target_id: Some(id.to_string()),
        metadata,
        ..AuditEntry::new(action, "success")
    }
}

/// The credentials a catalog entry asks for, checked: each field present unless optional (or for
/// the sandbox only), nothing else, at most 8 KiB each.
fn credentials(
    fields: &[Field],
    env: Environment,
    given: &BTreeMap<String, String>,
) -> Result<BTreeMap<String, String>, Error> {
    let mut out = BTreeMap::new();
    for key in given.keys() {
        if !fields.iter().any(|f| f.key == key) {
            return Err(Error::field(&format!("credentials.{key}"), "unknown"));
        }
    }
    for f in fields {
        let value = given.get(f.key).map(|v| v.trim()).unwrap_or_default();
        let needed = !f.optional && (!f.sandbox_only || env == Environment::Sandbox);
        if value.is_empty() {
            if needed {
                return Err(Error::field(&format!("credentials.{}", f.key), "required"));
            }
            continue;
        }
        if value.len() > 8 * 1024 {
            return Err(Error::field(&format!("credentials.{}", f.key), "length"));
        }
        out.insert(f.key.to_owned(), value.to_owned());
    }
    Ok(out)
}

/// The billing details, checked: known keys only, short, a two-letter country.
fn billing(given: &BTreeMap<String, String>) -> Result<BTreeMap<String, String>, Error> {
    let mut out = BTreeMap::new();
    for (k, v) in given {
        if !BILLING.contains(&k.as_str()) {
            return Err(Error::field(&format!("billing.{k}"), "unknown"));
        }
        let v = v.trim();
        if v.is_empty() {
            continue;
        }
        if v.chars().count() > 200 {
            return Err(Error::field(&format!("billing.{k}"), "length"));
        }
        let v = if k == "country" {
            let c = v.to_ascii_uppercase();
            if c.len() != 2 || !c.bytes().all(|b| b.is_ascii_uppercase()) {
                return Err(Error::field("billing.country", "invalid_country"));
            }
            c
        } else {
            v.to_owned()
        };
        out.insert(format!("billing.{k}"), v);
    }
    Ok(out)
}

async fn personal_workspace(tx: &mut Tx) -> Result<Uuid, Error> {
    sqlx::query_scalar(
        "SELECT id FROM workspaces WHERE kind = 'personal' AND created_by = app_user()
           AND id = ANY (app_workspaces())",
    )
    .fetch_optional(&mut **tx)
    .await
    .map_err(db_err)?
    .ok_or_else(|| Error::new(ErrorKind::Internal, "The personal workspace is missing."))
}

pub async fn list(tx: &mut Tx) -> Result<Vec<Connection>, Error> {
    sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {COLUMNS} FROM card_issuers ORDER BY is_default DESC, created_at"
    )))
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)
}

pub async fn get(tx: &mut Tx, id: Uuid) -> Result<Connection, Error> {
    sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {COLUMNS} FROM card_issuers WHERE id = $1"
    )))
    .bind(id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(db_err)?
    .ok_or_else(Error::not_found)
}

/// Saves a connection, not checked yet: [`check`] (or, for the issuers that sign in, the person's
/// sign-in) comes next. The first one is the default.
pub async fn create(
    tx: &mut Tx,
    env: &Envelope,
    scope: Scope,
    new: NewConnection,
) -> Result<Connection, Error> {
    let e = catalog::entry(new.kind);
    if new.environment == Environment::Sandbox && !e.capabilities.sandbox {
        return Err(Error::field("environment", "invalid"));
    }
    let label = new.label.trim();
    let label = if label.is_empty() { e.name } else { label };
    if label.chars().count() > 60 {
        return Err(Error::field("label", "length"));
    }
    let count: i64 = sqlx::query_scalar("SELECT count(*) FROM card_issuers")
        .fetch_one(&mut **tx)
        .await
        .map_err(db_err)?;
    if count >= MAX_ISSUERS {
        return Err(Error::new(ErrorKind::Conflict, "Too many card issuers."));
    }
    let mut secrets = Secrets::default();
    secrets
        .credentials
        .extend(credentials(e.fields, new.environment, &new.credentials)?);
    secrets.credentials.extend(billing(&new.billing)?);
    let workspace_id = personal_workspace(tx).await?;
    let secret = store::create(
        tx,
        env,
        scope,
        NewSecret {
            workspace_id,
            kind: SecretKind::ConnectorToken,
            name: format!("Card issuer: {label}").chars().take(200).collect(),
            metadata: serde_json::json!({ "card_issuer": new.kind.as_str() }),
            tags: vec![],
            fields: secrets.to_json(),
            expires_at: None,
            rotate_after: None,
        },
    )
    .await?;
    let id = new_id();
    let status = if e.capabilities.sign_in {
        "sign_in"
    } else {
        "failed"
    };
    let c: Connection = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "INSERT INTO card_issuers (id, tenant_id, user_id, kind, environment, label, secret_id, status, error, is_default)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, NOT EXISTS (SELECT 1 FROM card_issuers))
         RETURNING {COLUMNS}"
    )))
    .bind(id)
    .bind(scope.tenant_id)
    .bind(scope.user_id)
    .bind(new.kind.as_str())
    .bind(new.environment.as_str())
    .bind(label)
    .bind(secret.id)
    .bind(status)
    .bind((!e.capabilities.sign_in).then_some("unchecked"))
    .fetch_one(&mut **tx)
    .await
    .map_err(db_err)?;
    audit(
        tx,
        entry(
            scope,
            "card_issuer.connect",
            id,
            serde_json::json!({ "kind": new.kind.as_str(), "environment": new.environment.as_str() }),
        ),
    )
    .await?;
    Ok(c)
}

/// An issuer's connector over a locked connection. [`Session::finish`] seals again what the
/// connector changed (a renewed token, a new session) and gives the transaction back.
pub struct Session {
    pub tx: Tx,
    pub connection: Connection,
    pub issuer: Box<dyn Issuer>,
}

/// Locks a connection in `tx` and makes its connector, with the secrets it keeps.
pub async fn connector(
    tx: &mut Tx,
    env: &Envelope,
    scope: Scope,
    id: Uuid,
) -> Result<(Connection, Box<dyn Issuer>), Error> {
    let connection: Connection = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {COLUMNS} FROM card_issuers WHERE id = $1 FOR UPDATE"
    )))
    .bind(id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(db_err)?
    .ok_or_else(Error::not_found)?;
    let plain = store::reveal(tx, env, scope, connection.secret_id, "card_issuer.use").await?;
    let secrets = Secrets::from_json(&plain)
        .ok_or_else(|| Error::new(ErrorKind::Internal, "Unreadable connection."))?;
    drop(plain);
    let issuer = bragnan_cards::issuer(&settings(), connection.kind()?, connection.environment(), secrets);
    Ok((connection, issuer))
}

/// Seals again what a connector changed (a renewed token, a new session).
pub async fn save(
    tx: &mut Tx,
    env: &Envelope,
    scope: Scope,
    connection: &Connection,
    issuer: &dyn Issuer,
) -> Result<(), Error> {
    if issuer.changed() {
        store::replace_fields(tx, env, scope, connection.secret_id, issuer.secrets().to_json()).await?;
    }
    Ok(())
}

/// The billing details kept in a connector's secrets.
pub fn billing_in(issuer: &dyn Issuer) -> BTreeMap<String, String> {
    issuer
        .secrets()
        .credentials
        .iter()
        .filter_map(|(k, v)| k.strip_prefix("billing.").map(|k| (k.to_owned(), v.clone())))
        .collect()
}

impl Session {
    /// Locks the connection and reads its secrets.
    pub async fn open(db: &Db, env: &Envelope, scope: Scope, id: Uuid) -> Result<Session, Error> {
        let mut tx = db.scoped(scope).await?;
        let (connection, issuer) = connector(&mut tx, env, scope, id).await?;
        Ok(Session {
            tx,
            connection,
            issuer,
        })
    }

    /// Seals what changed, and gives the transaction back to commit.
    pub async fn finish(mut self, env: &Envelope, scope: Scope) -> Result<Tx, Error> {
        save(&mut self.tx, env, scope, &self.connection, self.issuer.as_ref()).await?;
        Ok(self.tx)
    }

    /// The billing details kept on the connection.
    pub fn billing(&self) -> BTreeMap<String, String> {
        billing_in(self.issuer.as_ref())
    }
}

/// An issuer's failure as an API error: `field` names what it was about.
pub fn failure(f: &Failure) -> Error {
    match f {
        Failure::Unauthorized | Failure::InvalidCredentials(_) => Error::field("credentials", f.code()),
        Failure::Rejected(m) => Error::new(ErrorKind::Conflict, m.clone()),
        Failure::NotFound => Error::not_found(),
        Failure::Unsupported => Error::field("currency", "unsupported"),
        Failure::Unreachable | Failure::RateLimited | Failure::InvalidResponse => {
            Error::new(ErrorKind::Unavailable, "The card issuer did not answer.")
        }
        _ => Error::field("issuer", f.code()),
    }
}

/// Short words of an issuer's failure kept on the connection: its code, and the issuer's own
/// refusal when it gave one.
fn recorded(f: &Failure) -> String {
    match f {
        Failure::Rejected(m) => format!("rejected: {m}").chars().take(300).collect(),
        Failure::InvalidCredentials(k) => format!("invalid_credentials: {k}"),
        _ => f.code().to_owned(),
    }
}

/// Checks a connection with its issuer and records the outcome (the account's name and currencies,
/// or why it failed).
pub async fn check(db: &Db, env: &Envelope, scope: Scope, id: Uuid) -> Result<Connection, Error> {
    let mut s = Session::open(db, env, scope, id).await?;
    let outcome = s.issuer.check().await;
    let mut tx = s.finish(env, scope).await?;
    match &outcome {
        Ok(account) => {
            sqlx::query(
                "UPDATE card_issuers SET status = 'active', error = NULL, account_name = $2, currencies = $3,
                        checked_at = now(), updated_at = now() WHERE id = $1",
            )
            .bind(id)
            .bind(account.name.as_deref())
            .bind(&account.currencies)
            .execute(&mut *tx)
            .await
            .map_err(db_err)?;
        }
        Err(f) => {
            sqlx::query(
                "UPDATE card_issuers SET status = CASE WHEN status = 'sign_in' AND $3 THEN 'sign_in' ELSE 'failed' END,
                        error = $2, checked_at = now(), updated_at = now() WHERE id = $1",
            )
            .bind(id)
            .bind(recorded(f))
            .bind(*f == Failure::Unauthorized)
            .execute(&mut *tx)
            .await
            .map_err(db_err)?;
        }
    }
    let c = get(&mut tx, id).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(c)
}

fn state_hash(state: &str) -> Vec<u8> {
    Sha256::digest(state.as_bytes()).to_vec()
}

/// Where to send the person to allow Bragnan on the issuer's site, with a single-use state.
pub async fn sign_in(db: &Db, env: &Envelope, scope: Scope, id: Uuid) -> Result<String, Error> {
    let mut raw = [0u8; 32];
    SystemRandom::new()
        .fill(&mut raw)
        .map_err(|_| Error::new(ErrorKind::Internal, "No randomness available."))?;
    let state = URL_SAFE_NO_PAD.encode(raw);
    let mut s = Session::open(db, env, scope, id).await?;
    let url = s.issuer.sign_in_url(&state).map_err(|f| failure(&f))?;
    sqlx::query(
        "UPDATE card_issuers SET sign_in_state = $2, sign_in_until = $3, updated_at = now() WHERE id = $1",
    )
    .bind(id)
    .bind(state_hash(&state))
    .bind(OffsetDateTime::now_utc() + SIGN_IN_TTL)
    .execute(&mut *s.tx)
    .await
    .map_err(db_err)?;
    let tx = s.finish(env, scope).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(url)
}

/// The person came back from the issuer's site: the state finds the connection (theirs, not
/// expired, used once), the code becomes its tokens, and it is checked.
pub async fn signed_in(
    db: &Db,
    env: &Envelope,
    scope: Scope,
    state: &str,
    code: &str,
) -> Result<Connection, Error> {
    let expired = || Error::new(ErrorKind::Conflict, "expired");
    let mut tx = db.scoped(scope).await?;
    let id: Option<Uuid> = sqlx::query_scalar(
        "UPDATE card_issuers SET sign_in_state = NULL, sign_in_until = NULL
         WHERE sign_in_state = $1 AND sign_in_until > now() RETURNING id",
    )
    .bind(state_hash(state))
    .fetch_optional(&mut *tx)
    .await
    .map_err(db_err)?;
    tx.commit().await.map_err(db_err)?;
    let id = id.ok_or_else(expired)?;
    if code.is_empty() || code.len() > 2000 {
        return Err(expired());
    }
    let mut s = Session::open(db, env, scope, id).await?;
    let exchanged = s.issuer.signed_in(code).await;
    let tx = s.finish(env, scope).await?;
    tx.commit().await.map_err(db_err)?;
    exchanged.map_err(|f| failure(&f))?;
    audit_now(db, scope, "card_issuer.sign_in", id).await?;
    check(db, env, scope, id).await
}

async fn audit_now(db: &Db, scope: Scope, action: &'static str, id: Uuid) -> Result<(), Error> {
    let mut tx = db.scoped(scope).await?;
    audit(&mut tx, entry(scope, action, id, serde_json::json!({}))).await?;
    tx.commit().await.map_err(db_err)
}

/// Makes a connection the one used when none is named.
pub async fn make_default(tx: &mut Tx, id: Uuid) -> Result<Connection, Error> {
    get(tx, id).await?;
    sqlx::query("UPDATE card_issuers SET is_default = false WHERE is_default AND id <> $1")
        .bind(id)
        .execute(&mut **tx)
        .await
        .map_err(db_err)?;
    sqlx::query("UPDATE card_issuers SET is_default = true, updated_at = now() WHERE id = $1")
        .bind(id)
        .execute(&mut **tx)
        .await
        .map_err(db_err)?;
    get(tx, id).await
}

/// Removes a connection and its sealed credentials. Its open cards are closed first: one that
/// cannot be closed keeps the connection (an error says so).
pub async fn delete(db: &Db, env: &Envelope, scope: Scope, id: Uuid) -> Result<(), Error> {
    let open: Vec<Uuid> = {
        let mut tx = db.scoped(scope).await?;
        let c = get(&mut tx, id).await?;
        let open = sqlx::query_scalar(
            "SELECT id FROM issued_cards WHERE issuer_id = $1 AND state IN ('approval', 'active', 'frozen')",
        )
        .bind(c.id)
        .fetch_all(&mut *tx)
        .await
        .map_err(db_err)?;
        tx.commit().await.map_err(db_err)?;
        open
    };
    for card in open {
        crate::issued::close(db, env, scope, card).await?;
    }
    let mut tx = db.scoped(scope).await?;
    let c = get(&mut tx, id).await?;
    let still: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM issued_cards WHERE issuer_id = $1 AND state IN ('approval', 'active', 'frozen'))",
    )
    .bind(id)
    .fetch_one(&mut *tx)
    .await
    .map_err(db_err)?;
    if still {
        return Err(Error::new(ErrorKind::Conflict, "cards_open"));
    }
    // The credentials' deletion removes the connection, and its cards' records with it.
    store::delete(&mut tx, scope, c.secret_id).await?;
    sqlx::query("UPDATE card_issuers SET is_default = true WHERE id = (SELECT id FROM card_issuers ORDER BY created_at LIMIT 1)
                 AND NOT EXISTS (SELECT 1 FROM card_issuers WHERE is_default)")
        .execute(&mut *tx)
        .await
        .map_err(db_err)?;
    audit(
        &mut tx,
        entry(scope, "card_issuer.disconnect", id, serde_json::json!({})),
    )
    .await?;
    tx.commit().await.map_err(db_err)
}

/// A credential typed again (a new key): the state the connector kept goes, and it is checked.
/// Billing details alone change nothing else.
pub async fn replace_credentials(
    db: &Db,
    env: &Envelope,
    scope: Scope,
    id: Uuid,
    given: BTreeMap<String, String>,
    new_billing: Option<BTreeMap<String, String>>,
) -> Result<Connection, Error> {
    let mut s = Session::open(db, env, scope, id).await?;
    let kind = s.connection.kind()?;
    let e = catalog::entry(kind);
    let billing_now = |s: &Session| -> BTreeMap<String, String> {
        s.billing()
            .into_iter()
            .map(|(k, v)| (format!("billing.{k}"), v))
            .collect()
    };
    let new_billing = match new_billing {
        Some(b) => billing(&b)?,
        None => billing_now(&s),
    };
    if given.values().all(|v| v.trim().is_empty()) {
        // Only the billing details: the credentials, and what the connector keeps (a session, an
        // issuer's sign-in), stay as they are.
        let mut secrets = Secrets::default();
        let kept = s.issuer.secrets();
        secrets.credentials.extend(
            kept.credentials
                .iter()
                .filter(|(k, _)| !k.starts_with("billing."))
                .map(|(k, v)| (k.clone(), v.clone())),
        );
        secrets.credentials.extend(new_billing);
        secrets
            .state
            .extend(kept.state.iter().map(|(k, v)| (k.clone(), v.clone())));
        store::replace_fields(&mut s.tx, env, scope, s.connection.secret_id, secrets.to_json()).await?;
        audit(
            &mut s.tx,
            entry(
                scope,
                "card_issuer.update",
                id,
                serde_json::json!({ "billing": true }),
            ),
        )
        .await?;
        let c = get(&mut s.tx, id).await?;
        s.tx.commit().await.map_err(db_err)?;
        return Ok(c);
    }
    let mut secrets = Secrets::default();
    // An empty field keeps the value already saved.
    let merged: BTreeMap<String, String> = e
        .fields
        .iter()
        .map(|f| {
            let v = given.get(f.key).map(String::as_str).unwrap_or_default();
            let v = if v.trim().is_empty() {
                s.issuer
                    .secrets()
                    .credentials
                    .get(f.key)
                    .cloned()
                    .unwrap_or_default()
            } else {
                v.to_owned()
            };
            (f.key.to_owned(), v)
        })
        .collect();
    for key in given.keys() {
        if !e.fields.iter().any(|f| f.key == key) {
            return Err(Error::field(&format!("credentials.{key}"), "unknown"));
        }
    }
    secrets
        .credentials
        .extend(credentials(e.fields, s.connection.environment(), &merged)?);
    secrets.credentials.extend(new_billing);
    store::replace_fields(&mut s.tx, env, scope, s.connection.secret_id, secrets.to_json()).await?;
    let status = if e.capabilities.sign_in {
        "sign_in"
    } else {
        "failed"
    };
    sqlx::query("UPDATE card_issuers SET status = $2, error = 'unchecked', updated_at = now() WHERE id = $1")
        .bind(id)
        .bind(status)
        .execute(&mut *s.tx)
        .await
        .map_err(db_err)?;
    audit(
        &mut s.tx,
        entry(scope, "card_issuer.update", id, serde_json::json!({})),
    )
    .await?;
    s.tx.commit().await.map_err(db_err)?;
    if e.capabilities.sign_in {
        let mut tx = db.scoped(scope).await?;
        let c = get(&mut tx, id).await?;
        tx.commit().await.map_err(db_err)?;
        return Ok(c);
    }
    check(db, env, scope, id).await
}

/// The billing details of a connection, to show them on screen (not a secret, but personal).
pub async fn billing_of(
    db: &Db,
    env: &Envelope,
    scope: Scope,
    id: Uuid,
) -> Result<BTreeMap<String, String>, Error> {
    let mut tx = db.scoped(scope).await?;
    let c = get(&mut tx, id).await?;
    let plain = Zeroizing::new(
        store::reveal(&mut tx, env, scope, c.secret_id, "card_issuer.billing")
            .await?
            .to_string(),
    );
    tx.commit().await.map_err(db_err)?;
    let secrets = Secrets::from_json(&plain)
        .ok_or_else(|| Error::new(ErrorKind::Internal, "Unreadable connection."))?;
    Ok(secrets
        .credentials
        .iter()
        .filter_map(|(k, v)| k.strip_prefix("billing.").map(|k| (k.to_owned(), v.clone())))
        .collect())
}
