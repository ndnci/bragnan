//! The MCP servers a person connected (row-level security: their own only). The token is sealed in
//! the row; the tools are the definitions the person accepted.
//!
//! A server is reached at an address (`http`) or is a program started in the code sandbox
//! (`stdio`, ADR-0027). A program's environment is sealed where an address's token would be; only
//! the variables' names stay in clear.
//!
//! An agent outside Bragnan (`a2a`, ADR-0214) is one of them too: an address, a token, and tools to review.

use std::collections::BTreeMap;

use bragnan_core::error::{Error, ErrorKind};
use bragnan_db::{AuditEntry, Db, Scope, Tx, audit, db_err, sqlx};
use bragnan_vault::{Envelope, Sealed};
use serde::{Deserialize, Serialize};
use sqlx::types::Json;
use time::OffsetDateTime;
use uuid::Uuid;
use zeroize::Zeroizing;

use crate::a2a;
use crate::client::{self, Failure, ServerInfo, Target};
use crate::{ToolInfo, slug_of, tools_hash};

/// AAD purpose of the sealed token (also listed for key rotation).
pub const PURPOSE: &str = "mcp.token";
/// Servers one person can connect.
pub const MAX_SERVERS: i64 = 20;

/// Why the assistant proposes a server the person has not approved yet (ADR-0185).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Proposal {
    /// Its own words, for the person.
    pub reason: String,
    /// The request had read content from outside before it proposed the server.
    pub outside: bool,
}

#[derive(Debug, Clone, Serialize, sqlx::FromRow)]
pub struct Server {
    pub id: Uuid,
    pub name: String,
    pub slug: String,
    /// `http`, `stdio` or `a2a`.
    pub transport: String,
    /// The address (`http`, `a2a`).
    pub url: Option<String>,
    /// The program and its arguments (`stdio`).
    pub command: Option<Vec<String>>,
    /// Names of the program's environment variables (their values are sealed).
    pub env_names: Vec<String>,
    /// The program may reach the network through the sandbox's egress proxy.
    pub network: bool,
    pub has_token: bool,
    pub enabled: bool,
    pub server_name: Option<String>,
    pub server_version: Option<String>,
    pub protocol_version: Option<String>,
    pub tools: Json<Vec<ToolInfo>>,
    pub disabled_tools: Vec<String>,
    pub pending_tools: Option<Json<Vec<ToolInfo>>>,
    pub status: String,
    pub checked_at: Option<OffsetDateTime>,
    pub created_at: OffsetDateTime,
    /// Signs in with this OAuth connection instead of a fixed token (C-005).
    pub oauth_connection_id: Option<Uuid>,
    /// It works without an account, and offers a sign-in that opens more of its tools.
    pub sign_in_offered: bool,
    /// The assistant proposes it, and the person has not decided: it is off, without tools.
    pub proposal: Option<Json<Proposal>>,
}

impl Server {
    /// An agent outside Bragnan, spoken to over A2A.
    pub fn is_agent(&self) -> bool {
        self.transport == a2a::TRANSPORT
    }

    /// The accepted tools the person did not turn off.
    pub fn usable_tools(&self) -> impl Iterator<Item = &ToolInfo> {
        self.tools
            .0
            .iter()
            .filter(|t| !self.disabled_tools.contains(&t.name))
    }

    /// Whether this server is the one at `url`, however the address was written.
    fn is_at(&self, url: &bragnan_net::Url) -> bool {
        self.url
            .as_deref()
            .and_then(|u| bragnan_net::Url::parse(u).ok())
            .is_some_and(|mine| {
                mine.origin() == url.origin()
                    && mine.path().trim_end_matches('/') == url.path().trim_end_matches('/')
            })
    }
}

const COLUMNS: &str = "id, name, slug, transport, url, command, env_names, network, \
     (transport <> 'stdio' AND ciphertext IS NOT NULL) AS has_token, enabled, server_name, server_version, \
     protocol_version, tools, disabled_tools, pending_tools, status, checked_at, created_at, \
     oauth_connection_id, sign_in_offered, proposal";

fn clean_name(name: &str) -> Result<String, Error> {
    let name = name.trim();
    if name.is_empty() || name.chars().count() > 80 || name.chars().any(char::is_control) {
        return Err(Error::field("name", "invalid"));
    }
    Ok(name.to_owned())
}

fn check_token(token: &str) -> Result<(), Error> {
    if token.is_empty() || token.len() > 4096 || token.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return Err(Error::field("token", "invalid"));
    }
    Ok(())
}

fn audit_entry(
    scope: Scope,
    action: &'static str,
    id: Uuid,
    metadata: serde_json::Value,
) -> AuditEntry<'static> {
    audit_by(scope, "user", action, id, metadata)
}

/// `actor`: `user`, or `agent` for what the assistant did.
fn audit_by(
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
        target_type: Some("mcp_server"),
        target_id: Some(id.to_string()),
        metadata,
        ..AuditEntry::new(action, "success")
    }
}

pub struct New<'a> {
    pub name: &'a str,
    pub url: &'a str,
    pub token: Option<&'a str>,
    /// An agent (A2A) instead of an MCP server.
    pub agent: bool,
}

/// Validates what a person typed before the server is contacted.
pub fn validate(new: &New<'_>) -> Result<(), Error> {
    clean_name(new.name)?;
    if let Some(t) = new.token {
        check_token(t)?;
    }
    Ok(())
}

/// Saves a server that was just checked, with the tools it listed (accepted by adding it).
pub async fn create(
    tx: &mut Tx,
    env: &Envelope,
    scope: Scope,
    new: New<'_>,
    info: &ServerInfo,
    tools: &[ToolInfo],
) -> Result<Server, Error> {
    let name = clean_name(new.name)?;
    let slug = next_slug(tx, &name).await?;
    let id = Uuid::now_v7();
    let sealed = match new.token {
        Some(t) => {
            check_token(t)?;
            Some(env.seal(scope.tenant_id, id, PURPOSE, t.as_bytes())?)
        }
        None => None,
    };
    let row: Server = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "INSERT INTO mcp_servers (id, tenant_id, user_id, name, slug, url, key_version, wrapped_dek, ciphertext,
             server_name, server_version, protocol_version, tools, tools_hash, transport, status, checked_at)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $15, 'ok', now())
         RETURNING {COLUMNS}"
    )))
    .bind(id)
    .bind(scope.tenant_id)
    .bind(scope.user_id)
    .bind(&name)
    .bind(&slug)
    .bind(new.url.trim())
    .bind(sealed.as_ref().map(|s| s.key_version as i32))
    .bind(sealed.as_ref().map(|s| s.wrapped_dek.clone()))
    .bind(sealed.as_ref().map(|s| s.ciphertext.clone()))
    .bind(&info.name)
    .bind(&info.version)
    .bind(&info.protocol_version)
    .bind(Json(tools))
    .bind(tools_hash(tools))
    .bind(if new.agent { a2a::TRANSPORT } else { "http" })
    .fetch_one(&mut **tx)
    .await
    .map_err(db_err)?;
    let host = row
        .url
        .as_deref()
        .and_then(|u| bragnan_net::Url::parse(u).ok())
        .and_then(|u| u.host_str().map(str::to_owned));
    audit(
        tx,
        audit_entry(
            scope,
            "mcp.server.added",
            id,
            serde_json::json!({ "host": host, "agent": new.agent, "tools": tools.len() }),
        ),
    )
    .await?;
    Ok(row)
}

/// A program to start in the code sandbox.
pub struct NewStdio<'a> {
    pub name: &'a str,
    pub command: &'a [String],
    pub env: &'a BTreeMap<String, String>,
    pub network: bool,
}

/// Validates a program before it is started (the sandbox checks it again).
pub fn validate_stdio(new: &NewStdio<'_>) -> Result<(), Error> {
    clean_name(new.name)?;
    check_program(new.command, new.env)
}

fn check_program(command: &[String], env: &BTreeMap<String, String>) -> Result<(), Error> {
    let only_command = bragnan_sandbox::session::SessionRequest {
        command: command.to_vec(),
        env: BTreeMap::new(),
        network: false,
        allow: None,
        out: None,
        browser: false,
        engine: None,
        own: None,
        call: false,
    };
    bragnan_sandbox::session::validate(&only_command).map_err(|_| Error::field("command", "invalid"))?;
    let with_env = bragnan_sandbox::session::SessionRequest {
        env: env.clone(),
        ..only_command
    };
    bragnan_sandbox::session::validate(&with_env).map_err(|_| Error::field("env", "invalid"))?;
    Ok(())
}

fn seal_env(
    env: &Envelope,
    scope: Scope,
    id: Uuid,
    vars: &BTreeMap<String, String>,
) -> Result<Option<Sealed>, Error> {
    if vars.is_empty() {
        return Ok(None);
    }
    let plain = Zeroizing::new(serde_json::to_vec(vars).map_err(|_| Error::new(ErrorKind::Internal, "env"))?);
    Ok(Some(env.seal(scope.tenant_id, id, PURPOSE, &plain)?))
}

/// The program's name, for the audit log (never its arguments, which may hold secrets).
fn program(command: &[String]) -> Option<String> {
    command
        .first()
        .map(|p| p.rsplit('/').next().unwrap_or(p).chars().take(80).collect())
}

/// Saves a program that was just started and listed its tools (accepted by adding it).
pub async fn create_stdio(
    tx: &mut Tx,
    env: &Envelope,
    scope: Scope,
    new: NewStdio<'_>,
    info: &ServerInfo,
    tools: &[ToolInfo],
) -> Result<Server, Error> {
    let name = clean_name(new.name)?;
    check_program(new.command, new.env)?;
    let slug = next_slug(tx, &name).await?;
    let id = Uuid::now_v7();
    let sealed = seal_env(env, scope, id, new.env)?;
    let names: Vec<&String> = new.env.keys().collect();
    let row: Server = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "INSERT INTO mcp_servers (id, tenant_id, user_id, name, slug, transport, command, env_names, network,
             key_version, wrapped_dek, ciphertext, server_name, server_version, protocol_version, tools,
             tools_hash, status, checked_at)
         VALUES ($1, $2, $3, $4, $5, 'stdio', $6, $7, $8, $9, $10, $11, $12, $13, $14, $15, $16, 'ok', now())
         RETURNING {COLUMNS}"
    )))
    .bind(id)
    .bind(scope.tenant_id)
    .bind(scope.user_id)
    .bind(&name)
    .bind(&slug)
    .bind(new.command)
    .bind(&names)
    .bind(new.network)
    .bind(sealed.as_ref().map(|s| s.key_version as i32))
    .bind(sealed.as_ref().map(|s| s.wrapped_dek.clone()))
    .bind(sealed.as_ref().map(|s| s.ciphertext.clone()))
    .bind(&info.name)
    .bind(&info.version)
    .bind(&info.protocol_version)
    .bind(Json(tools))
    .bind(tools_hash(tools))
    .fetch_one(&mut **tx)
    .await
    .map_err(db_err)?;
    audit(
        tx,
        audit_entry(
            scope,
            "mcp.server.added",
            id,
            serde_json::json!({ "program": program(new.command), "network": new.network, "tools": tools.len() }),
        ),
    )
    .await?;
    Ok(row)
}

/// A program's environment, opened (never logged or returned by the API).
pub async fn environment(
    db: &Db,
    env: &Envelope,
    scope: Scope,
    id: Uuid,
) -> Result<BTreeMap<String, String>, Error> {
    let mut tx = db.scoped(scope).await?;
    let sealed = open_sealed(&mut tx, env, scope, id).await?;
    tx.commit().await.map_err(db_err)?;
    let Some(plain) = sealed else {
        return Ok(BTreeMap::new());
    };
    serde_json::from_slice(&plain)
        .map_err(|_| Error::new(ErrorKind::Internal, "The environment could not be decrypted."))
}

pub async fn list(tx: &mut Tx) -> Result<Vec<Server>, Error> {
    sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {COLUMNS} FROM mcp_servers ORDER BY created_at"
    )))
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)
}

pub async fn get(tx: &mut Tx, id: Uuid) -> Result<Server, Error> {
    sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {COLUMNS} FROM mcp_servers WHERE id = $1"
    )))
    .bind(id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(db_err)?
    .ok_or_else(Error::not_found)
}

/// The person's enabled servers.
pub async fn usable(db: &Db, scope: Scope) -> Result<Vec<Server>, Error> {
    let mut tx = db.scoped(scope).await?;
    let rows = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {COLUMNS} FROM mcp_servers WHERE enabled ORDER BY created_at"
    )))
    .fetch_all(&mut *tx)
    .await
    .map_err(db_err)?;
    tx.commit().await.map_err(db_err)?;
    Ok(rows)
}

/// `key_version, wrapped_dek, ciphertext`, all null without a token.
type SealedColumns = (Option<i32>, Option<Vec<u8>>, Option<Vec<u8>>);

/// The server's token, opened (never logged or returned by the API).
pub async fn token(
    tx: &mut Tx,
    env: &Envelope,
    scope: Scope,
    id: Uuid,
) -> Result<Option<Zeroizing<String>>, Error> {
    let Some(plain) = open_sealed(tx, env, scope, id).await? else {
        return Ok(None);
    };
    let token = String::from_utf8(plain.to_vec())
        .map_err(|_| Error::new(ErrorKind::Internal, "The token could not be decrypted."))?;
    Ok(Some(Zeroizing::new(token)))
}

/// The sealed columns of a server, opened.
async fn open_sealed(
    tx: &mut Tx,
    env: &Envelope,
    scope: Scope,
    id: Uuid,
) -> Result<Option<Zeroizing<Vec<u8>>>, Error> {
    let row: Option<SealedColumns> =
        sqlx::query_as("SELECT key_version, wrapped_dek, ciphertext FROM mcp_servers WHERE id = $1")
            .bind(id)
            .fetch_optional(&mut **tx)
            .await
            .map_err(db_err)?;
    let Some(row) = row else {
        return Err(Error::not_found());
    };
    let (Some(v), Some(dek), Some(ct)) = row else {
        return Ok(None);
    };
    let plain = env.open(
        scope.tenant_id,
        id,
        PURPOSE,
        &Sealed {
            key_version: v as u32,
            wrapped_dek: dek,
            ciphertext: ct,
        },
    )?;
    Ok(Some(Zeroizing::new(plain.to_vec())))
}

/// What to send as the bearer: an access token of the server's OAuth connection (renewed when
/// needed), else its fixed token, else nothing.
pub async fn bearer(
    db: &Db,
    env: &Envelope,
    oauth: &bragnan_oauth::Clients,
    scope: Scope,
    id: Uuid,
) -> Result<Option<Zeroizing<String>>, Error> {
    let mut tx = db.scoped(scope).await?;
    let connection: Option<Option<Uuid>> =
        sqlx::query_scalar("SELECT oauth_connection_id FROM mcp_servers WHERE id = $1")
            .bind(id)
            .fetch_optional(&mut *tx)
            .await
            .map_err(db_err)?;
    let Some(connection) = connection else {
        return Err(Error::not_found());
    };
    if let Some(c) = connection {
        tx.commit().await.map_err(db_err)?;
        return bragnan_oauth::connections::access_token(db, env, oauth, scope, c)
            .await
            .map(Some);
    }
    let t = token(&mut tx, env, scope, id).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(t)
}

/// A free slug for a new server's tools.
async fn next_slug(tx: &mut Tx, name: &str) -> Result<String, Error> {
    let count: i64 = sqlx::query_scalar("SELECT count(*) FROM mcp_servers")
        .fetch_one(&mut **tx)
        .await
        .map_err(db_err)?;
    if count >= MAX_SERVERS {
        return Err(Error::field("url", "too_many"));
    }
    let taken: Vec<String> = sqlx::query_scalar("SELECT slug FROM mcp_servers")
        .fetch_all(&mut **tx)
        .await
        .map_err(db_err)?;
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

/// Saves a server that asks for a sign-in, before it: no tools yet (status `sign_in`). Its tools
/// are taken at the first check after the sign-in.
pub async fn create_for_sign_in(tx: &mut Tx, scope: Scope, name: &str, url: &str) -> Result<Server, Error> {
    let name = clean_name(name)?;
    let slug = next_slug(tx, &name).await?;
    let id = Uuid::now_v7();
    let row: Server = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "INSERT INTO mcp_servers (id, tenant_id, user_id, name, slug, url, status)
         VALUES ($1, $2, $3, $4, $5, $6, 'sign_in')
         RETURNING {COLUMNS}"
    )))
    .bind(id)
    .bind(scope.tenant_id)
    .bind(scope.user_id)
    .bind(&name)
    .bind(&slug)
    .bind(url.trim())
    .fetch_one(&mut **tx)
    .await
    .map_err(db_err)?;
    let host = row
        .url
        .as_deref()
        .and_then(|u| bragnan_net::Url::parse(u).ok())
        .and_then(|u| u.host_str().map(str::to_owned));
    audit(
        tx,
        audit_entry(
            scope,
            "mcp.server.added",
            id,
            serde_json::json!({ "host": host, "sign_in": true }),
        ),
    )
    .await?;
    Ok(row)
}

/// Keeps a server the assistant proposes (ADR-0185): off, without tools, and not contacted. The same
/// address proposed again is the proposal already waiting: `true` when it is a new one.
pub async fn propose(
    tx: &mut Tx,
    scope: Scope,
    name: &str,
    url: &str,
    proposal: &Proposal,
    private_origins: &[String],
) -> Result<(Server, bool), Error> {
    let name = clean_name(name)?;
    let (url, _) = client::endpoint(url, private_origins).map_err(|_| Error::field("url", "invalid"))?;
    let all = list(tx).await?;
    if let Some(there) = all.into_iter().find(|s| s.is_at(&url)) {
        return if there.proposal.is_some() {
            Ok((there, false))
        } else {
            Err(Error::field("url", "already_connected"))
        };
    }
    let slug = next_slug(tx, &name).await?;
    let id = Uuid::now_v7();
    let row: Server = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "INSERT INTO mcp_servers (id, tenant_id, user_id, name, slug, url, enabled, status, proposal)
         VALUES ($1, $2, $3, $4, $5, $6, false, 'proposed', $7)
         RETURNING {COLUMNS}"
    )))
    .bind(id)
    .bind(scope.tenant_id)
    .bind(scope.user_id)
    .bind(&name)
    .bind(&slug)
    .bind(url.as_str())
    .bind(Json(proposal))
    .fetch_one(&mut **tx)
    .await
    .map_err(db_err)?;
    audit(
        tx,
        audit_by(
            scope,
            "agent",
            "mcp.server.proposed",
            id,
            serde_json::json!({ "host": url.host_str(), "outside": proposal.outside }),
        ),
    )
    .await?;
    Ok((row, true))
}

/// What the notifications about a proposed server begin their key with (`bragnan_notify::follow::settled`).
pub fn told(id: Uuid) -> String {
    format!("approval.mcp:{id}")
}

/// The person approved a server that was just checked: its tools are accepted, as when they add one.
pub async fn approve(
    tx: &mut Tx,
    env: &Envelope,
    scope: Scope,
    id: Uuid,
    token: Option<&str>,
    info: &ServerInfo,
    tools: &[ToolInfo],
) -> Result<Server, Error> {
    let sealed = match token {
        Some(t) => {
            check_token(t)?;
            Some(env.seal(scope.tenant_id, id, PURPOSE, t.as_bytes())?)
        }
        None => None,
    };
    let row: Option<Server> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "UPDATE mcp_servers SET proposal = NULL, enabled = true, key_version = $2, wrapped_dek = $3,
             ciphertext = $4, server_name = $5, server_version = $6, protocol_version = $7, tools = $8,
             tools_hash = $9, status = 'ok', checked_at = now(), updated_at = now()
         WHERE id = $1 AND proposal IS NOT NULL
         RETURNING {COLUMNS}"
    )))
    .bind(id)
    .bind(sealed.as_ref().map(|s| s.key_version as i32))
    .bind(sealed.as_ref().map(|s| s.wrapped_dek.clone()))
    .bind(sealed.as_ref().map(|s| s.ciphertext.clone()))
    .bind(&info.name)
    .bind(&info.version)
    .bind(&info.protocol_version)
    .bind(Json(tools))
    .bind(tools_hash(tools))
    .fetch_optional(&mut **tx)
    .await
    .map_err(db_err)?;
    let Some(row) = row else {
        return Err(decided());
    };
    audit(
        tx,
        audit_entry(
            scope,
            "mcp.server.approved",
            id,
            serde_json::json!({ "tools": tools.len() }),
        ),
    )
    .await?;
    Ok(row)
}

/// There is no proposal to decide on any more.
pub fn decided() -> Error {
    Error::new(ErrorKind::Conflict, "There is nothing to decide on this server.")
}

/// A server the person has not approved is neither contacted nor changed.
pub fn not_approved() -> Error {
    Error::new(
        ErrorKind::Conflict,
        "This server waits for your approval: connect it first.",
    )
}

/// Signs the server in with an OAuth connection from now on; a fixed token is dropped. Signing in at a
/// server the assistant proposed approves it.
pub async fn use_oauth(tx: &mut Tx, scope: Scope, id: Uuid, connection: Uuid) -> Result<(), Error> {
    let n = sqlx::query(
        "UPDATE mcp_servers SET oauth_connection_id = $2, key_version = NULL, wrapped_dek = NULL, ciphertext = NULL,
             sign_in_offered = false, enabled = enabled OR proposal IS NOT NULL, proposal = NULL, updated_at = now() WHERE id = $1",
    )
    .bind(id)
    .bind(connection)
    .execute(&mut **tx)
    .await
    .map_err(db_err)?
    .rows_affected();
    if n == 0 {
        return Err(Error::not_found());
    }
    audit(
        tx,
        audit_entry(
            scope,
            "mcp.server.updated",
            id,
            serde_json::json!({ "oauth": true }),
        ),
    )
    .await
}

/// What a person can change; `None` keeps the current value. The address cannot change: the tools
/// were reviewed for that server.
#[derive(Default)]
pub struct Update {
    pub name: Option<String>,
    pub enabled: Option<bool>,
    /// `Some(None)` removes the token.
    pub token: Option<Option<String>>,
    /// A program's whole environment, replaced (`stdio`).
    pub env: Option<BTreeMap<String, String>>,
    /// Whether a program may reach the network (`stdio`).
    pub network: Option<bool>,
    pub disabled_tools: Option<Vec<String>>,
}

/// `actor`: `user`, or `agent` for what the assistant does when it is asked.
pub async fn update(
    tx: &mut Tx,
    env: &Envelope,
    scope: Scope,
    actor: &'static str,
    id: Uuid,
    u: Update,
) -> Result<Server, Error> {
    let current = get(tx, id).await?;
    if current.proposal.is_some() {
        return Err(not_approved());
    }
    let name = match &u.name {
        Some(n) => clean_name(n)?,
        None => current.name.clone(),
    };
    if let Some(d) = &u.disabled_tools
        && (d.len() > 500 || d.iter().any(|n| n.is_empty() || n.len() > 128))
    {
        return Err(Error::field("disabled_tools", "invalid"));
    }
    let stdio = current.transport == "stdio";
    if (stdio && u.token.is_some()) || (!stdio && (u.env.is_some() || u.network.is_some())) {
        return Err(Error::field(if stdio { "token" } else { "env" }, "invalid"));
    }
    if let Some(vars) = &u.env {
        check_program(current.command.as_deref().unwrap_or_default(), vars)?;
        let sealed = seal_env(env, scope, id, vars)?;
        let names: Vec<&String> = vars.keys().collect();
        sqlx::query(
            "UPDATE mcp_servers SET key_version = $2, wrapped_dek = $3, ciphertext = $4, env_names = $5 WHERE id = $1",
        )
        .bind(id)
        .bind(sealed.as_ref().map(|s| s.key_version as i32))
        .bind(sealed.as_ref().map(|s| s.wrapped_dek.clone()))
        .bind(sealed.as_ref().map(|s| s.ciphertext.clone()))
        .bind(&names)
        .execute(&mut **tx)
        .await
        .map_err(db_err)?;
    }
    sqlx::query(
        "UPDATE mcp_servers SET name = $2, enabled = coalesce($3, enabled),
             disabled_tools = coalesce($4, disabled_tools), network = coalesce($5, network),
             updated_at = now() WHERE id = $1",
    )
    .bind(id)
    .bind(&name)
    .bind(u.enabled)
    .bind(&u.disabled_tools)
    .bind(u.network)
    .execute(&mut **tx)
    .await
    .map_err(db_err)?;
    if let Some(token) = &u.token {
        let sealed = match token {
            Some(t) => {
                check_token(t)?;
                Some(env.seal(scope.tenant_id, id, PURPOSE, t.as_bytes())?)
            }
            None => None,
        };
        sqlx::query(
            "UPDATE mcp_servers SET key_version = $2, wrapped_dek = $3, ciphertext = $4, sign_in_offered = false
             WHERE id = $1",
        )
        .bind(id)
        .bind(sealed.as_ref().map(|s| s.key_version as i32))
        .bind(sealed.as_ref().map(|s| s.wrapped_dek.clone()))
        .bind(sealed.as_ref().map(|s| s.ciphertext.clone()))
        .execute(&mut **tx)
        .await
        .map_err(db_err)?;
    }
    if u.token.is_some() || u.enabled.is_some() || u.env.is_some() || u.network.is_some() {
        audit(
            tx,
            audit_by(
                scope,
                actor,
                "mcp.server.updated",
                id,
                serde_json::json!({
                    "token_changed": u.token.is_some(),
                    "env_changed": u.env.is_some(),
                    "network": u.network,
                    "enabled": u.enabled,
                }),
            ),
        )
        .await?;
    }
    get(tx, id).await
}

/// What a server said when it was checked.
pub type Checked = Result<(ServerInfo, Vec<ToolInfo>), Failure>;

/// Reaches what is at an address for the first time, or again: an MCP server, or an agent.
pub async fn reach(agent: bool, target: Target<'_>) -> Checked {
    if agent {
        a2a::check(target).await
    } else {
        client::check(target).await
    }
}

/// Reaches a server that has an address, with its current sign-in. Also: whether it works without an
/// account and offers a sign-in (see [`offer_sign_in`]).
pub async fn check_address(
    db: &Db,
    env: &Envelope,
    oauth: &bragnan_oauth::Clients,
    scope: Scope,
    server: &Server,
    private_origins: &[String],
) -> Result<(Checked, bool), Error> {
    let url = server.url.as_deref().unwrap_or_default();
    match bearer(db, env, oauth, scope, server.id).await {
        Ok(token) => {
            let target = Target {
                url,
                token: token.as_ref().map(|t| t.as_str()),
                private_origins,
                known: None,
            };
            let checked = reach(server.is_agent(), target).await;
            let offered = !server.is_agent()
                && token.is_none()
                && checked.is_ok()
                && bragnan_oauth::discovery::offered(oauth, url).await;
            Ok((checked, offered))
        }
        // The OAuth connection was refused or removed: a new sign-in is needed.
        Err(e) if e.kind == ErrorKind::Conflict || e.kind == ErrorKind::Unavailable => {
            Ok((Err(Failure::Unauthorized), false))
        }
        Err(e) => Err(e),
    }
}

/// Keeps whether a server used without an account offers a sign-in. One that has a token or a sign-in
/// already offers none.
pub async fn offer_sign_in(tx: &mut Tx, id: Uuid, offered: bool) -> Result<(), Error> {
    sqlx::query(
        "UPDATE mcp_servers SET sign_in_offered = $2 AND ciphertext IS NULL AND oauth_connection_id IS NULL
         WHERE id = $1",
    )
    .bind(id)
    .bind(offered)
    .execute(&mut **tx)
    .await
    .map_err(db_err)?;
    Ok(())
}

/// Records a check. Tools that differ from the accepted ones wait for the person's review; until
/// then the accepted definitions stay in use.
pub async fn record_check(
    tx: &mut Tx,
    id: Uuid,
    outcome: Result<(&ServerInfo, &[ToolInfo]), &Failure>,
) -> Result<Server, Error> {
    match outcome {
        Ok((info, tools)) => {
            let current: String = sqlx::query_scalar("SELECT tools_hash FROM mcp_servers WHERE id = $1")
                .bind(id)
                .fetch_optional(&mut **tx)
                .await
                .map_err(db_err)?
                .ok_or_else(Error::not_found)?;
            if current.is_empty() {
                // The first list, after a sign-in: accepted by adding the server, as in `create`.
                sqlx::query(
                    "UPDATE mcp_servers SET server_name = $2, server_version = $3, protocol_version = $4,
                         tools = $5, tools_hash = $6, pending_tools = NULL, status = 'ok', checked_at = now(),
                         updated_at = now() WHERE id = $1",
                )
                .bind(id)
                .bind(&info.name)
                .bind(&info.version)
                .bind(&info.protocol_version)
                .bind(Json(tools))
                .bind(tools_hash(tools))
                .execute(&mut **tx)
                .await
                .map_err(db_err)?;
                return get(tx, id).await;
            }
            let changed = tools_hash(tools) != current;
            sqlx::query(
                "UPDATE mcp_servers SET server_name = $2, server_version = $3, protocol_version = $4,
                     pending_tools = $5, status = $6, checked_at = now(), updated_at = now(),
                     tools = coalesce($7, tools) WHERE id = $1",
            )
            .bind(id)
            .bind(&info.name)
            .bind(&info.version)
            .bind(&info.protocol_version)
            .bind(changed.then_some(Json(tools)))
            .bind(if changed { "review" } else { "ok" })
            // The same ones, with what is kept of them besides (`says_destructive`).
            .bind((!changed).then_some(Json(tools)))
            .execute(&mut **tx)
            .await
            .map_err(db_err)?;
        }
        Err(f) => {
            sqlx::query("UPDATE mcp_servers SET status = $2, checked_at = now() WHERE id = $1")
                .bind(id)
                .bind(f.code())
                .execute(&mut **tx)
                .await
                .map_err(db_err)?;
        }
    }
    get(tx, id).await
}

/// Accepts the tool definitions found by the last check.
pub async fn accept(tx: &mut Tx, scope: Scope, id: Uuid) -> Result<Server, Error> {
    let server = get(tx, id).await?;
    let Some(pending) = server.pending_tools else {
        return Err(Error::new(ErrorKind::Conflict, "There is nothing to review."));
    };
    sqlx::query(
        "UPDATE mcp_servers SET tools = $2, tools_hash = $3, pending_tools = NULL, status = 'ok',
             updated_at = now() WHERE id = $1",
    )
    .bind(id)
    .bind(&pending)
    .bind(tools_hash(&pending.0))
    .execute(&mut **tx)
    .await
    .map_err(db_err)?;
    audit(
        tx,
        audit_entry(
            scope,
            "mcp.tools.accepted",
            id,
            serde_json::json!({ "tools": pending.0.len() }),
        ),
    )
    .await?;
    get(tx, id).await
}

/// Removes a server, or declines one the assistant proposed.
pub async fn delete(tx: &mut Tx, scope: Scope, actor: &'static str, id: Uuid) -> Result<(), Error> {
    // What was allowed for longer was about this server: another one may take its name (ADR-0225).
    sqlx::query(
        "UPDATE approval_grants g SET revoked_at = now() FROM mcp_servers s
          WHERE s.id = $1 AND g.revoked_at IS NULL
            AND (g.kind = 'service:' || s.id::text OR starts_with(g.kind, 'tool:mcp_' || s.slug || '_'))",
    )
    .bind(id)
    .execute(&mut **tx)
    .await
    .map_err(db_err)?;
    let n = sqlx::query("DELETE FROM mcp_servers WHERE id = $1")
        .bind(id)
        .execute(&mut **tx)
        .await
        .map_err(db_err)?
        .rows_affected();
    if n == 0 {
        return Err(Error::not_found());
    }
    audit(
        tx,
        audit_by(scope, actor, "mcp.server.deleted", id, serde_json::json!({})),
    )
    .await
}
