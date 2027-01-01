//! The connections of a person (row-level security: their own only), and what each API can do.
//!
//! What the assistant proposes is kept apart (`proposal`) and used by nothing until the person
//! approves it on screen: an address, a way to sign in, or the right to change things.

use bragnan_core::error::{Error, ErrorKind};
use bragnan_db::{AuditEntry, Db, Scope, Tx, audit, db_err, sqlx};
use bragnan_vault::store::SecretKind;
use bragnan_vault::{Envelope, broker, items};
use serde::{Deserialize, Serialize};
use serde_json::json;
use sqlx::types::Json;
use time::OffsetDateTime;
use uuid::Uuid;

use crate::http::Key;
use crate::services::{ListedOperation, search_words};
use crate::{Auth, Operation, Setup, Target};

/// Connections one person can have.
pub const MAX_CONNECTIONS: i64 = 50;

/// What the assistant proposes.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Proposal {
    pub setup: Setup,
    /// Why, in the assistant's words.
    pub reason: String,
    /// It also asks to change things there.
    #[serde(default)]
    pub allow_changes: bool,
    /// Operations it read in the API's documentation, when there is no document to import.
    #[serde(default)]
    pub operations: Vec<ListedOperation>,
}

#[derive(Debug, Clone, sqlx::FromRow)]
pub struct Connection {
    pub id: Uuid,
    pub name: String,
    pub slug: String,
    /// `None`: proposed by the assistant, never approved.
    pub setup: Option<Json<Setup>>,
    pub secret_id: Option<Uuid>,
    /// The account the person signed in to, for an API that wants one ([`Auth::Account`]).
    pub oauth_connection_id: Option<Uuid>,
    pub allow_changes: bool,
    pub enabled: bool,
    pub proposal: Option<Json<Proposal>>,
    pub status: String,
    pub source: String,
    pub source_status: Option<String>,
    pub checked_at: Option<OffsetDateTime>,
    pub last_used_at: Option<OffsetDateTime>,
    /// Where the API last refused the key: read again to know whether it takes it now.
    pub refused_path: Option<String>,
    pub created_at: OffsetDateTime,
    /// Operations known.
    pub operations: i64,
}

const COLUMNS: &str = "id, name, slug, setup, secret_id, oauth_connection_id, allow_changes, enabled, proposal, status, source,
     source_status, checked_at, last_used_at, refused_path, created_at,
     (SELECT count(*) FROM api_operations o WHERE o.connection_id = api_connections.id AND o.kind <> 'type') AS operations";

pub fn clean_name(name: &str) -> Result<String, Error> {
    let name = name.trim();
    if name.is_empty() || name.chars().count() > 80 || name.chars().any(char::is_control) {
        return Err(Error::field("name", "invalid"));
    }
    Ok(name.to_owned())
}

/// Lowercase letters and digits of the name, for the assistant's calls.
fn slug_of(name: &str) -> String {
    let slug: String = name
        .chars()
        .filter(char::is_ascii_alphanumeric)
        .take(16)
        .map(|c| c.to_ascii_lowercase())
        .collect();
    if slug.is_empty() { "api".into() } else { slug }
}

fn entry(
    scope: Scope,
    actor: &'static str,
    action: &'static str,
    id: Uuid,
    metadata: serde_json::Value,
) -> AuditEntry<'static> {
    AuditEntry {
        tenant_id: Some(scope.tenant_id),
        actor_type: actor,
        actor_id: Some(scope.user_id),
        target_type: Some("api_connection"),
        target_id: Some(id.to_string()),
        metadata,
        ..AuditEntry::new(action, "success")
    }
}

pub async fn list(tx: &mut Tx) -> Result<Vec<Connection>, Error> {
    sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {COLUMNS} FROM api_connections ORDER BY (proposal IS NULL), lower(name), created_at"
    )))
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)
}

pub async fn get(tx: &mut Tx, id: Uuid) -> Result<Connection, Error> {
    sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {COLUMNS} FROM api_connections WHERE id = $1"
    )))
    .bind(id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(db_err)?
    .ok_or_else(Error::not_found)
}

/// By the name the assistant uses.
pub async fn by_slug(tx: &mut Tx, slug: &str) -> Result<Option<Connection>, Error> {
    sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {COLUMNS} FROM api_connections WHERE slug = $1"
    )))
    .bind(slug)
    .fetch_optional(&mut **tx)
    .await
    .map_err(db_err)
}

/// The connection meant by a name written by hand or by a model: the one the assistant uses, else the one
/// people read, whatever its capitals, spaces and dashes.
pub fn meant<'a>(all: &'a [Connection], name: &str) -> Option<&'a Connection> {
    let slug = slug_of(name);
    all.iter()
        .find(|c| c.slug == name)
        .or_else(|| all.iter().find(|c| c.slug == slug))
        .or_else(|| all.iter().find(|c| slug_of(&c.name) == slug))
}

async fn next_slug(tx: &mut Tx, name: &str) -> Result<String, Error> {
    let taken: Vec<String> = sqlx::query_scalar("SELECT slug FROM api_connections")
        .fetch_all(&mut **tx)
        .await
        .map_err(db_err)?;
    if taken.len() as i64 >= MAX_CONNECTIONS {
        return Err(Error::field("name", "too_many"));
    }
    let base = slug_of(name);
    let mut slug = base.clone();
    let mut n = 2;
    while taken.contains(&slug) {
        let suffix = n.to_string();
        slug = format!("{}{suffix}", &base[..base.len().min(16 - suffix.len())]);
        n += 1;
    }
    Ok(slug)
}

/// The item of the vault a connection may use: the person's own or shared with them, a login or an
/// API key, not expired.
pub async fn usable_item(tx: &mut Tx, id: Uuid, login: bool) -> Result<items::Item, Error> {
    let item = items::get(tx, id)
        .await
        .map_err(|_| Error::field("secret_id", "unknown"))?;
    match SecretKind::parse(&item.meta.kind) {
        Some(SecretKind::Login) => {}
        Some(SecretKind::ApiKey) if !login => {}
        Some(SecretKind::ApiKey) => return Err(Error::field("secret_id", "login_needed")),
        _ => return Err(Error::field("secret_id", "invalid")),
    }
    if item
        .meta
        .expires_at
        .is_some_and(|e| e <= OffsetDateTime::now_utc())
    {
        return Err(Error::field("secret_id", "expired"));
    }
    Ok(item)
}

/// Opens the key of a connection for one use (audited in the vault).
pub async fn key(
    tx: &mut Tx,
    env: &Envelope,
    scope: Scope,
    secret_id: Uuid,
    login: bool,
    reason: &str,
) -> Result<Key, Error> {
    let resolved = open_item(tx, env, scope, secret_id, login, reason).await?;
    Key::of(&resolved).map_err(|f| Error::field("secret_id", f.code()))
}

async fn open_item(
    tx: &mut Tx,
    env: &Envelope,
    scope: Scope,
    secret_id: Uuid,
    login: bool,
    reason: &str,
) -> Result<broker::Resolved, Error> {
    let item = usable_item(tx, secret_id, login).await?;
    let kind = SecretKind::parse(&item.meta.kind).ok_or_else(Error::not_found)?;
    let plain = bragnan_vault::sources::reveal(tx, env, scope, secret_id, reason).await?;
    broker::Resolved::opened(secret_id, kind, &plain)
}

/// Opens everything a call to `target` takes from the vault: its key, and what its headers name. `None` when it
/// takes nothing. For an API the person signs in to, the key is not here: see [`crate::account::keys`].
pub async fn keys(
    tx: &mut Tx,
    env: &Envelope,
    scope: Scope,
    target: &Target,
    secret_id: Option<Uuid>,
    reason: &str,
) -> Result<Option<Key>, Error> {
    let mut opened = match (&target.auth, secret_id) {
        (Auth::None, _) => None,
        (Auth::Account { .. }, _) => return Err(Error::field("secret_id", "sign_in")),
        (_, None) => return Err(Error::field("secret_id", "required")),
        (auth, Some(id)) => Some(key(tx, env, scope, id, auth.needs_login(), reason).await?),
    };
    add_headers(tx, env, scope, target, &mut opened, reason).await?;
    Ok(opened)
}

/// Adds what the headers of `target` name in the vault to a key that is already open.
pub async fn add_headers(
    tx: &mut Tx,
    env: &Envelope,
    scope: Scope,
    target: &Target,
    opened: &mut Option<Key>,
    reason: &str,
) -> Result<(), Error> {
    for (name, header) in &target.secret_headers {
        let item = open_item(tx, env, scope, header.item, false, reason)
            .await
            .and_then(|item| {
                match &header.field {
                    Some(field) => Key::of_field(&item, field),
                    None => Key::of(&item),
                }
                .map_err(|f| Error::field("secret_id", f.code()))
            })
            .map_err(|e| match e.fields.first().map(|f| f.code.as_str()) {
                Some("unknown" | "no_key") => Error::field("headers", "no_key"),
                Some("expired") => Error::field("headers", "expired"),
                Some("empty_key") => Error::field("headers", "empty_key"),
                Some(_) => Error::field("headers", "invalid"),
                None => e,
            })?;
        opened
            .get_or_insert_with(Key::none)
            .with_header(name, &header.before, item)
            .map_err(|f| Error::field("headers", f.code()))?;
    }
    Ok(())
}

/// A connection the person made, checked.
pub struct New<'a> {
    pub name: &'a str,
    pub setup: &'a Setup,
    pub secret_id: Option<Uuid>,
    pub allow_changes: bool,
}

pub async fn create(tx: &mut Tx, scope: Scope, new: New<'_>) -> Result<Connection, Error> {
    let name = clean_name(new.name)?;
    let slug = next_slug(tx, &name).await?;
    let id = Uuid::now_v7();
    sqlx::query(
        "INSERT INTO api_connections (id, tenant_id, user_id, name, slug, setup, secret_id, allow_changes)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8)",
    )
    .bind(id)
    .bind(scope.tenant_id)
    .bind(scope.user_id)
    .bind(&name)
    .bind(&slug)
    .bind(Json(new.setup))
    .bind(new.secret_id)
    .bind(new.allow_changes)
    .execute(&mut **tx)
    .await
    .map_err(db_err)?;
    audit(
        tx,
        entry(
            scope,
            "user",
            "api.connection.added",
            id,
            json!({ "name": name, "allow_changes": new.allow_changes }),
        ),
    )
    .await?;
    get(tx, id).await
}

/// Keeps a connection the assistant proposes. Nothing is contacted before the person approves it.
pub async fn propose(
    tx: &mut Tx,
    scope: Scope,
    name: &str,
    proposal: &Proposal,
) -> Result<Connection, Error> {
    let name = clean_name(name)?;
    let slug = next_slug(tx, &name).await?;
    let id = Uuid::now_v7();
    sqlx::query(
        "INSERT INTO api_connections (id, tenant_id, user_id, name, slug, proposal, status)
         VALUES ($1, $2, $3, $4, $5, $6, 'proposed')",
    )
    .bind(id)
    .bind(scope.tenant_id)
    .bind(scope.user_id)
    .bind(&name)
    .bind(&slug)
    .bind(Json(proposal))
    .execute(&mut **tx)
    .await
    .map_err(db_err)?;
    audit(
        tx,
        entry(
            scope,
            "agent",
            "api.connection.proposed",
            id,
            json!({ "name": name }),
        ),
    )
    .await?;
    get(tx, id).await
}

/// Keeps a change the assistant proposes to a connection in use, which goes on as it is.
pub async fn propose_change(
    tx: &mut Tx,
    scope: Scope,
    id: Uuid,
    proposal: &Proposal,
) -> Result<Connection, Error> {
    let n = sqlx::query("UPDATE api_connections SET proposal = $2, updated_at = now() WHERE id = $1")
        .bind(id)
        .bind(Json(proposal))
        .execute(&mut **tx)
        .await
        .map_err(db_err)?
        .rows_affected();
    if n == 0 {
        return Err(Error::not_found());
    }
    audit(
        tx,
        entry(
            scope,
            "agent",
            "api.connection.proposed",
            id,
            json!({ "change": true }),
        ),
    )
    .await?;
    get(tx, id).await
}

/// What the notifications about a proposal to decide on begin their key with (`bragnan_notify::follow::settled`).
pub fn told(id: Uuid) -> String {
    format!("approval.api:{id}")
}

/// The person refuses a proposal: a connection never approved goes away, one in use stays as it is.
pub async fn decline(tx: &mut Tx, scope: Scope, id: Uuid) -> Result<(), Error> {
    let current = get(tx, id).await?;
    if current.proposal.is_none() {
        return Err(Error::new(
            ErrorKind::Conflict,
            "There is nothing to decide on this connection.",
        ));
    }
    let sql = if current.setup.is_none() {
        "DELETE FROM api_connections WHERE id = $1"
    } else {
        "UPDATE api_connections SET proposal = NULL, updated_at = now() WHERE id = $1"
    };
    sqlx::query(sql)
        .bind(id)
        .execute(&mut **tx)
        .await
        .map_err(db_err)?;
    audit(
        tx,
        entry(
            scope,
            "user",
            "api.connection.declined",
            id,
            json!({ "name": current.name }),
        ),
    )
    .await
}

/// What the person changes or approves; `None` keeps the current value.
#[derive(Default)]
pub struct Update<'a> {
    pub name: Option<&'a str>,
    pub enabled: Option<bool>,
    /// The person's own words: they replace a pending proposal.
    pub setup: Option<&'a Setup>,
    pub secret_id: Option<Option<Uuid>>,
    pub allow_changes: Option<bool>,
}

/// Changes a connection, for the person (`actor`: `user`) or for the assistant (`agent`), which can
/// only rename one or turn it on and off.
pub async fn update(
    tx: &mut Tx,
    scope: Scope,
    actor: &'static str,
    id: Uuid,
    u: Update<'_>,
) -> Result<Connection, Error> {
    let name = u.name.map(clean_name).transpose()?;
    if actor != "user" && (u.setup.is_some() || u.secret_id.is_some() || u.allow_changes.is_some()) {
        return Err(Error::forbidden());
    }
    let n = sqlx::query(
        "UPDATE api_connections SET name = coalesce($2, name), enabled = coalesce($3, enabled),
             setup = coalesce($4, setup),
             -- What was refused at another address says nothing of this one.
             refused_path = CASE WHEN $4 IS NULL OR ($4 -> 'base_url', $4 -> 'service', $4 -> 'address')
                 IS NOT DISTINCT FROM (setup -> 'base_url', setup -> 'service', setup -> 'address')
                 THEN refused_path END,
             proposal = CASE WHEN $4 IS NULL THEN proposal END,
             secret_id = CASE WHEN $5 THEN $6 ELSE secret_id END,
             allow_changes = coalesce($7, allow_changes), updated_at = now()
         WHERE id = $1",
    )
    .bind(id)
    .bind(&name)
    .bind(u.enabled)
    .bind(u.setup.map(Json))
    .bind(u.secret_id.is_some())
    .bind(u.secret_id.flatten())
    .bind(u.allow_changes)
    .execute(&mut **tx)
    .await
    .map_err(db_err)?
    .rows_affected();
    if n == 0 {
        return Err(Error::not_found());
    }
    audit(
        tx,
        entry(
            scope,
            actor,
            "api.connection.updated",
            id,
            json!({
                "name": name,
                "enabled": u.enabled,
                "address_changed": u.setup.is_some(),
                "key_changed": u.secret_id.is_some(),
                "allow_changes": u.allow_changes,
            }),
        ),
    )
    .await?;
    get(tx, id).await
}

pub async fn delete(tx: &mut Tx, scope: Scope, actor: &'static str, id: Uuid) -> Result<(), Error> {
    let name: Option<String> = sqlx::query_scalar("DELETE FROM api_connections WHERE id = $1 RETURNING name")
        .bind(id)
        .fetch_optional(&mut **tx)
        .await
        .map_err(db_err)?;
    let name = name.ok_or_else(Error::not_found)?;
    audit(
        tx,
        entry(
            scope,
            actor,
            "api.connection.removed",
            id,
            json!({ "name": name }),
        ),
    )
    .await
}

/// Uses the account the person has just signed in to, or none any more.
pub async fn use_account(
    tx: &mut Tx,
    scope: Scope,
    id: Uuid,
    oauth_connection_id: Option<Uuid>,
) -> Result<(), Error> {
    let n = sqlx::query(
        "UPDATE api_connections SET oauth_connection_id = $2, updated_at = now(),
             status = CASE WHEN $2 IS NULL THEN 'sign_in' ELSE 'unchecked' END
         WHERE id = $1 AND setup IS NOT NULL",
    )
    .bind(id)
    .bind(oauth_connection_id)
    .execute(&mut **tx)
    .await
    .map_err(db_err)?
    .rows_affected();
    if n == 0 {
        return Err(Error::not_found());
    }
    audit(
        tx,
        entry(
            scope,
            "user",
            "api.connection.signed_in",
            id,
            json!({ "signed_in": oauth_connection_id.is_some() }),
        ),
    )
    .await
}

/// Keeps another way of sending the key that was tried and works, unless the person changed the connection
/// meanwhile.
pub async fn correct(tx: &mut Tx, scope: Scope, id: Uuid, from: &Setup, to: &Setup) -> Result<(), Error> {
    let n = sqlx::query(
        "UPDATE api_connections SET setup = $3, updated_at = now() WHERE id = $1 AND setup = $2::jsonb",
    )
    .bind(id)
    .bind(Json(from))
    .bind(Json(to))
    .execute(&mut **tx)
    .await
    .map_err(db_err)?
    .rows_affected();
    if n == 0 {
        return Ok(());
    }
    audit(
        tx,
        entry(
            scope,
            "system",
            "api.connection.corrected",
            id,
            json!({ "way_the_key_is_sent": true }),
        ),
    )
    .await
}

/// Records whether the key works.
pub async fn record_check(tx: &mut Tx, id: Uuid, status: &str) -> Result<(), Error> {
    sqlx::query("UPDATE api_connections SET status = $2, checked_at = now() WHERE id = $1")
        .bind(id)
        .bind(status)
        .execute(&mut **tx)
        .await
        .map_err(db_err)?;
    Ok(())
}

/// Records a use, and what the HTTP status of its answer says: the API refused the key, or it works.
/// `read`: the path, for a call that only reads.
pub async fn record_use(
    db: &Db,
    scope: Scope,
    id: Uuid,
    answered: u16,
    read: Option<&str>,
) -> Result<(), Error> {
    let read = read
        .and_then(|p| p.split('?').next())
        .filter(|p| !p.is_empty() && p.len() <= 500);
    let mut tx = db.scoped(scope).await?;
    sqlx::query(
        "UPDATE api_connections SET last_used_at = now(),
             status = CASE WHEN $2 = 401 THEN 'unauthorized'
                           WHEN $2 BETWEEN 200 AND 299 OR status = 'unauthorized' THEN 'ok' ELSE status END,
             refused_path = CASE WHEN $2 = 401 THEN coalesce($3, refused_path) ELSE refused_path END
         WHERE id = $1",
    )
    .bind(id)
    .bind(i32::from(answered))
    .bind(read)
    .execute(&mut *tx)
    .await
    .map_err(db_err)?;
    tx.commit().await.map_err(db_err)
}

/// Records why the document could not be read; the operations already known stay.
pub async fn record_source_failure(tx: &mut Tx, id: Uuid, code: &str) -> Result<(), Error> {
    sqlx::query("UPDATE api_connections SET source_status = $2 WHERE id = $1")
        .bind(id)
        .bind(code)
        .execute(&mut **tx)
        .await
        .map_err(db_err)?;
    Ok(())
}

/// Replaces what an API can do. `source`: `document`, `schema`, `listed` or `written`.
pub async fn replace_operations(
    tx: &mut Tx,
    scope: Scope,
    id: Uuid,
    source: &str,
    operations: &[Operation],
    cut: bool,
) -> Result<(), Error> {
    sqlx::query("DELETE FROM api_operations WHERE connection_id = $1")
        .bind(id)
        .execute(&mut **tx)
        .await
        .map_err(db_err)?;
    for (chunk, part) in operations.chunks(500).enumerate() {
        let column = |f: &dyn Fn(&Operation) -> Option<String>| part.iter().map(f).collect::<Vec<_>>();
        let positions: Vec<i32> = (0..part.len()).map(|i| (chunk * 500 + i) as i32).collect();
        sqlx::query(
            "INSERT INTO api_operations (connection_id, tenant_id, user_id, position, kind, name, method, path,
                 summary, detail, search)
             SELECT $1, $2, $3, o.position, o.kind, o.name, o.method, o.path, o.summary, o.detail,
                    to_tsvector('simple', o.words)
             FROM unnest($4::int[], $5::text[], $6::text[], $7::text[], $8::text[], $9::text[], $10::text[], $11::text[])
                  AS o(position, kind, name, method, path, summary, detail, words)",
        )
        .bind(id)
        .bind(scope.tenant_id)
        .bind(scope.user_id)
        .bind(positions)
        .bind(column(&|o| Some(o.kind.as_str().to_owned())))
        .bind(column(&|o| Some(clean(&o.name))))
        .bind(column(&|o| o.method.clone()))
        .bind(column(&|o| o.path.as_ref().map(|p| clean(p).chars().take(2_000).collect())))
        .bind(column(&|o| Some(clean(&o.summary))))
        .bind(column(&|o| Some(clean(&o.detail))))
        .bind(column(&|o| Some(clean(&search_words(o)))))
        .execute(&mut **tx)
        .await
        .map_err(db_err)?;
    }
    sqlx::query("UPDATE api_connections SET source = $2, source_status = $3 WHERE id = $1")
        .bind(id)
        .bind(if operations.is_empty() { "none" } else { source })
        .bind(cut.then_some("cut"))
        .execute(&mut **tx)
        .await
        .map_err(db_err)?;
    Ok(())
}

/// Whether another connection than `id` uses this item of the vault.
pub async fn shares_key(tx: &mut Tx, id: Uuid, secret_id: Uuid) -> Result<bool, Error> {
    sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM api_connections WHERE id <> $1 AND (secret_id = $2
                 OR EXISTS (SELECT 1 FROM jsonb_each(setup -> 'secret_headers') h WHERE h.value ->> 'item' = $2::text)))")
        .bind(id)
        .bind(secret_id)
        .fetch_one(&mut **tx)
        .await
        .map_err(db_err)
}

/// PostgreSQL keeps no NUL character.
fn clean(text: &str) -> String {
    text.replace('\0', "")
}

#[derive(Debug, Clone, PartialEq, sqlx::FromRow)]
pub struct Row {
    pub kind: String,
    pub name: String,
    pub method: Option<String>,
    pub path: Option<String>,
    pub summary: String,
    pub detail: String,
}

/// The operations whose words start with those of `query`, best first; all of them in the
/// document's order without a query. `method`: only those with it. `total` counts everything that matches.
pub async fn search(
    tx: &mut Tx,
    id: Uuid,
    query: &str,
    method: Option<&str>,
    limit: i64,
) -> Result<(Vec<Row>, i64), Error> {
    let wanted = crate::words(&[query]);
    let terms: Vec<String> = wanted
        .split(' ')
        .filter(|w| !w.is_empty())
        .take(12)
        .map(|w| format!("{w}:*"))
        .collect();
    // Without words, the types of a GraphQL schema would hide its queries.
    let found = if terms.is_empty() {
        "connection_id = $1 AND ($2 = '' OR true) AND kind <> 'type'"
    } else {
        "connection_id = $1 AND search @@ to_tsquery('simple', $2)"
    };
    let order = if terms.is_empty() {
        "position"
    } else {
        // Operations that hold more of the words first, then queries before the types they use.
        "ts_rank(search, to_tsquery('simple', $2)) DESC, (kind = 'type'), position"
    };
    let terms = terms.join(" | ");
    let total = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
        "SELECT count(*) FROM api_operations WHERE {found} AND ($3::text IS NULL OR method = $3)"
    )))
    .bind(id)
    .bind(&terms)
    .bind(method)
    .fetch_one(&mut **tx)
    .await
    .map_err(db_err)?;
    let rows = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT kind, name, method, path, summary, detail FROM api_operations
         WHERE {found} AND ($3::text IS NULL OR method = $3)
         ORDER BY {order} LIMIT $4"
    )))
    .bind(id)
    .bind(&terms)
    .bind(method)
    .bind(limit)
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)?;
    Ok((rows, total))
}

/// One operation or type, by its exact name or by `METHOD /path`.
pub async fn operation(tx: &mut Tx, id: Uuid, name: &str) -> Result<Option<Row>, Error> {
    sqlx::query_as(
        "SELECT kind, name, method, path, summary, detail FROM api_operations
         WHERE connection_id = $1 AND (name = $2 OR method || ' ' || path = $2)
         ORDER BY (kind = 'type'), position LIMIT 1",
    )
    .bind(id)
    .bind(name.trim())
    .fetch_optional(&mut **tx)
    .await
    .map_err(db_err)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_gives_a_short_word_for_calls() {
        assert_eq!(slug_of("My Notion, é"), "mynotion");
        assert_eq!(slug_of("日本"), "api");
        assert_eq!(slug_of("Notes 2026 2026 2026 2026"), "notes20262026202");
    }
}
