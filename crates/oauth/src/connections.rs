//! A person's connections (row-level security: their own only).

use bragnan_core::error::{Error, ErrorKind};
use bragnan_db::{AuditEntry, Db, Scope, Tx, audit, db_err};
use bragnan_vault::{Envelope, Sealed};
use serde::Serialize;
use time::OffsetDateTime;
use uuid::Uuid;
use zeroize::Zeroizing;

use crate::http::{self, ClientAuth, Method, Secrets, TokenError};
use crate::{Clients, Failure, Provider, TOKENS_PURPOSE, scope_list};

/// An access token is renewed when it has less than this left.
const REFRESH_MARGIN: time::Duration = time::Duration::seconds(60);

/// A connection as shown to its owner: never its tokens.
#[derive(Debug, Clone, Serialize, sqlx::FromRow, utoipa::ToSchema)]
#[schema(as = OAuthConnection)]
pub struct Connection {
    pub id: Uuid,
    /// `google`, `microsoft`, `dropbox`, `mcp`, `api`, `chatgpt` or `openrouter`.
    pub provider: String,
    /// `mail`, `mcp`, `api`, `model`, `calendar`, `contacts` or `drive`.
    pub purpose: String,
    /// Who the person is at the service (an email address, or the name of the MCP server or of the API).
    pub account: String,
    /// The authorization server (MCP).
    pub issuer: Option<String>,
    pub scopes_requested: Vec<String>,
    pub scopes_granted: Vec<String>,
    /// `active`, `needs_reconnect`, `missing_scopes` or `unreachable`.
    pub status: String,
    pub has_refresh_token: bool,
    #[serde(with = "time::serde::rfc3339::option")]
    pub access_expires_at: Option<OffsetDateTime>,
    #[serde(with = "time::serde::rfc3339::option")]
    pub refreshed_at: Option<OffsetDateTime>,
    #[serde(with = "time::serde::rfc3339::option")]
    pub last_used_at: Option<OffsetDateTime>,
    #[serde(with = "time::serde::rfc3339")]
    pub created_at: OffsetDateTime,
    /// The email account, MCP server, API, model provider, calendar account, address book or drive that uses it.
    pub used_by: Option<String>,
}

const SELECT: &str =
    "SELECT c.id, c.provider, c.purpose, c.account, c.issuer, c.scopes_requested, c.scopes_granted,
        c.status, c.has_refresh_token, c.access_expires_at, c.refreshed_at, c.last_used_at, c.created_at,
        coalesce((SELECT m.label FROM mail_accounts m WHERE m.oauth_connection_id = c.id LIMIT 1),
                 (SELECT s.name FROM mcp_servers s WHERE s.oauth_connection_id = c.id LIMIT 1),
                 (SELECT i.name FROM api_connections i WHERE i.oauth_connection_id = c.id LIMIT 1),
                 (SELECT p.label FROM model_providers p WHERE p.oauth_connection_id = c.id LIMIT 1),
                 (SELECT a.label FROM calendar_accounts a WHERE a.oauth_connection_id = c.id LIMIT 1),
                 (SELECT b.label FROM contact_accounts b WHERE b.oauth_connection_id = c.id LIMIT 1),
                 (SELECT d.label FROM drives d WHERE d.oauth_connection_id = c.id LIMIT 1)) AS used_by
     FROM oauth_connections c";

pub async fn list(tx: &mut Tx) -> Result<Vec<Connection>, Error> {
    sqlx::query_as(sqlx::AssertSqlSafe(format!("{SELECT} ORDER BY c.created_at")))
        .fetch_all(&mut **tx)
        .await
        .map_err(db_err)
}

pub async fn get(tx: &mut Tx, id: Uuid) -> Result<Connection, Error> {
    sqlx::query_as(sqlx::AssertSqlSafe(format!("{SELECT} WHERE c.id = $1")))
        .bind(id)
        .fetch_optional(&mut **tx)
        .await
        .map_err(db_err)?
        .ok_or_else(Error::not_found)
}

#[derive(sqlx::FromRow)]
struct Row {
    provider: String,
    status: String,
    token_endpoint: Option<String>,
    revocation_endpoint: Option<String>,
    client_id: Option<String>,
    client_auth: Option<String>,
    resource: Option<String>,
    key_version: i32,
    wrapped_dek: Vec<u8>,
    ciphertext: Vec<u8>,
    access_expires_at: Option<OffsetDateTime>,
}

async fn lock(tx: &mut Tx, id: Uuid) -> Result<Row, Error> {
    sqlx::query_as(
        "SELECT provider, status, token_endpoint, revocation_endpoint, client_id, client_auth, resource,
                key_version, wrapped_dek, ciphertext, access_expires_at
         FROM oauth_connections WHERE id = $1 FOR UPDATE",
    )
    .bind(id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(db_err)?
    .ok_or_else(Error::not_found)
}

fn open(env: &Envelope, scope: Scope, id: Uuid, row: &Row) -> Result<Secrets, Error> {
    let plain = env.open(
        scope.tenant_id,
        id,
        TOKENS_PURPOSE,
        &Sealed {
            key_version: row.key_version as u32,
            wrapped_dek: row.wrapped_dek.clone(),
            ciphertext: row.ciphertext.clone(),
        },
    )?;
    serde_json::from_slice(&plain)
        .map_err(|_| Error::new(ErrorKind::Internal, "The connection could not be decrypted."))
}

/// The token endpoint and how to authenticate there.
fn client(clients: &Clients, row: &Row, secrets: &Secrets) -> Result<(String, ClientAuth), Failure> {
    let provider = Provider::parse(&row.provider).ok_or(Failure::NotConfigured)?;
    match provider {
        p if p.self_described() => Ok((
            row.token_endpoint.clone().ok_or(Failure::NeedsReconnect)?,
            ClientAuth {
                client_id: row.client_id.clone().ok_or(Failure::NeedsReconnect)?,
                secret: secrets.client_secret.clone().map(Zeroizing::new),
                method: Method::parse(row.client_auth.as_deref().unwrap_or("none")),
            },
        )),
        p => {
            let app = clients.app(p).ok_or(Failure::NotConfigured)?;
            Ok((
                app.token_url.clone(),
                ClientAuth {
                    client_id: app.client_id.clone(),
                    secret: Some(Zeroizing::new(app.client_secret.expose().clone())),
                    method: Method::Post,
                },
            ))
        }
    }
}

async fn set_status(tx: &mut Tx, id: Uuid, status: &str) -> Result<(), Error> {
    sqlx::query("UPDATE oauth_connections SET status = $2, updated_at = now() WHERE id = $1")
        .bind(id)
        .bind(status)
        .execute(&mut **tx)
        .await
        .map_err(db_err)?;
    Ok(())
}

/// Refresh errors after which only a new sign-in helps: RFC 6749's, and those OpenAI names for a
/// ChatGPT sign-in (developers.openai.com/siwc/token-sharing-open-source/errors-and-recovery).
fn refresh_is_gone(code: &str) -> bool {
    matches!(
        code,
        "invalid_grant"
            | "invalid_client"
            | "unauthorized_client"
            | "invalid_refresh_token"
            | "token_expired"
            | "refresh_token_expired"
            | "refresh_token_invalidated"
            | "refresh_token_reused"
    )
}

/// Renews the access token with the refresh token, in the locked row's transaction: a rotating
/// refresh token is replaced by the new one before anyone else can read it.
async fn refresh(
    tx: &mut Tx,
    env: &Envelope,
    clients: &Clients,
    scope: Scope,
    id: Uuid,
    row: &Row,
    secrets: Secrets,
) -> Result<Zeroizing<String>, Failure> {
    let Some(refresh_token) = secrets.refresh_token.clone().map(Zeroizing::new) else {
        set_status(tx, id, "needs_reconnect")
            .await
            .map_err(|_| Failure::NeedsReconnect)?;
        return Err(Failure::NeedsReconnect);
    };
    let (endpoint, auth) = client(clients, row, &secrets)?;
    let mut params: Vec<(&str, &str)> = vec![
        ("grant_type", "refresh_token"),
        ("refresh_token", refresh_token.as_str()),
    ];
    if let Some(r) = &row.resource {
        params.push(("resource", r));
    }
    let t = match http::token(clients, &endpoint, &auth, &params).await {
        Ok(t) => t,
        Err(TokenError::Rejected(code)) => {
            // The grant is gone (revoked, expired, or a rotated token used twice): sign in again.
            let status = if refresh_is_gone(&code) {
                "needs_reconnect"
            } else {
                "unreachable"
            };
            set_status(tx, id, status)
                .await
                .map_err(|_| Failure::Unreachable)?;
            return Err(if status == "needs_reconnect" {
                Failure::NeedsReconnect
            } else {
                Failure::Refused(code)
            });
        }
        Err(TokenError::Failed(f)) => {
            set_status(tx, id, "unreachable")
                .await
                .map_err(|_| Failure::Unreachable)?;
            return Err(f);
        }
    };
    let rotated = t.refresh_token.is_some();
    let next = Secrets {
        access_token: t.access_token.clone(),
        refresh_token: t.refresh_token.clone().or_else(|| secrets.refresh_token.clone()),
        client_secret: secrets.client_secret.clone(),
        id_token: t.id_token.clone().or_else(|| secrets.id_token.clone()),
    };
    let plain = Zeroizing::new(serde_json::to_vec(&next).map_err(|_| Failure::InvalidResponse)?);
    let sealed = env
        .seal(scope.tenant_id, id, TOKENS_PURPOSE, &plain)
        .map_err(|_| Failure::InvalidResponse)?;
    let expires_at = t
        .expires_in
        .filter(|s| *s > 0)
        .map(|s| OffsetDateTime::now_utc() + time::Duration::seconds(s.min(86_400 * 366)));
    sqlx::query(
        "UPDATE oauth_connections SET key_version = $2, wrapped_dek = $3, ciphertext = $4, access_expires_at = $5,
             scopes_granted = coalesce($6, scopes_granted), status = 'active', refreshed_at = now(),
             last_used_at = now(), updated_at = now()
         WHERE id = $1",
    )
    .bind(id)
    .bind(sealed.key_version as i32)
    .bind(&sealed.wrapped_dek)
    .bind(&sealed.ciphertext)
    .bind(expires_at)
    .bind(t.scope.as_deref().map(scope_list))
    .execute(&mut **tx)
    .await
    .map_err(|_| Failure::InvalidResponse)?;
    tracing::info!(connection = %id, rotated, "oauth access token refreshed");
    Ok(Zeroizing::new(t.access_token.clone()))
}

/// A valid access token for one outgoing request, renewed when needed. Never log or return it.
pub async fn access_token(
    db: &Db,
    env: &Envelope,
    clients: &Clients,
    scope: Scope,
    id: Uuid,
) -> Result<Zeroizing<String>, Error> {
    let mut tx = db.scoped(scope).await?;
    let row = lock(&mut tx, id).await?;
    if matches!(row.status.as_str(), "needs_reconnect" | "missing_scopes") {
        return Err(Failure::NeedsReconnect.into());
    }
    let secrets = open(env, scope, id, &row)?;
    let fresh = row
        .access_expires_at
        .is_none_or(|t| t > OffsetDateTime::now_utc() + REFRESH_MARGIN);
    let token = if fresh {
        sqlx::query("UPDATE oauth_connections SET last_used_at = now() WHERE id = $1")
            .bind(id)
            .execute(&mut *tx)
            .await
            .map_err(db_err)?;
        Zeroizing::new(secrets.access_token.clone())
    } else {
        match refresh(&mut tx, env, clients, scope, id, &row, secrets).await {
            Ok(t) => t,
            Err(f) => {
                // The status it left is kept.
                tx.commit().await.map_err(db_err)?;
                return Err(f.into());
            }
        }
    };
    tx.commit().await.map_err(db_err)?;
    Ok(token)
}

/// Renews the access token now, to check that the service still accepts the connection.
pub async fn check(
    db: &Db,
    env: &Envelope,
    clients: &Clients,
    scope: Scope,
    id: Uuid,
) -> Result<Connection, Error> {
    let mut tx = db.scoped(scope).await?;
    let row = lock(&mut tx, id).await?;
    let secrets = open(env, scope, id, &row)?;
    let outcome = refresh(&mut tx, env, clients, scope, id, &row, secrets).await;
    let c = get(&mut tx, id).await?;
    tx.commit().await.map_err(db_err)?;
    match outcome {
        Ok(_) | Err(Failure::NeedsReconnect | Failure::Unreachable | Failure::Refused(_)) => Ok(c),
        Err(f) => Err(f.into()),
    }
}

/// Deletes a connection, then asks the service to revoke its tokens (RFC 7009) when it offers
/// revocation. Returns whether the service confirmed. What used it must be signed in again.
pub async fn remove(
    db: &Db,
    env: &Envelope,
    clients: &Clients,
    scope: Scope,
    id: Uuid,
) -> Result<bool, Error> {
    let mut tx = db.scoped(scope).await?;
    let row = lock(&mut tx, id).await?;
    let secrets = open(env, scope, id, &row)?;
    sqlx::query(
        "UPDATE mail_accounts SET status = 'needs_sign_in', updated_at = now() WHERE oauth_connection_id = $1",
    )
    .bind(id)
    .execute(&mut *tx)
    .await
    .map_err(db_err)?;
    sqlx::query(
        "UPDATE mcp_servers SET status = 'unauthorized', updated_at = now() WHERE oauth_connection_id = $1",
    )
    .bind(id)
    .execute(&mut *tx)
    .await
    .map_err(db_err)?;
    sqlx::query(
        "UPDATE api_connections SET status = 'sign_in', updated_at = now() WHERE oauth_connection_id = $1",
    )
    .bind(id)
    .execute(&mut *tx)
    .await
    .map_err(db_err)?;
    sqlx::query(
        "UPDATE calendar_accounts SET status = 'needs_sign_in', updated_at = now() WHERE oauth_connection_id = $1",
    )
    .bind(id)
    .execute(&mut *tx)
    .await
    .map_err(db_err)?;
    // Nothing is tried again without a sign-in.
    sqlx::query(
        "UPDATE contact_accounts SET status = 'needs_sign_in', next_sync_at = 'infinity', updated_at = now()
         WHERE oauth_connection_id = $1",
    )
    .bind(id)
    .execute(&mut *tx)
    .await
    .map_err(db_err)?;
    sqlx::query(
        "UPDATE drives SET status = 'needs_sign_in', updated_at = now() WHERE oauth_connection_id = $1",
    )
    .bind(id)
    .execute(&mut *tx)
    .await
    .map_err(db_err)?;
    sqlx::query("DELETE FROM oauth_connections WHERE id = $1")
        .bind(id)
        .execute(&mut *tx)
        .await
        .map_err(db_err)?;
    let endpoint = match Provider::parse(&row.provider) {
        Some(p) if p.self_described() => row.revocation_endpoint.clone(),
        Some(p) => clients.app(p).and_then(|a| a.revoke_url.clone()),
        None => None,
    };
    audit(
        &mut tx,
        AuditEntry {
            tenant_id: Some(scope.tenant_id),
            actor_type: "user",
            actor_id: Some(scope.user_id),
            target_type: Some("oauth_connection"),
            target_id: Some(id.to_string()),
            metadata: serde_json::json!({ "provider": row.provider, "revocation": endpoint.is_some() }),
            ..AuditEntry::new("oauth.connection.removed", "success")
        },
    )
    .await?;
    tx.commit().await.map_err(db_err)?;

    // After the commit: the connection is gone here even when the service cannot be reached.
    let Some(endpoint) = endpoint else {
        return Ok(false);
    };
    let Ok((_, auth)) = client(clients, &row, &secrets) else {
        return Ok(false);
    };
    let (token, hint) = match &secrets.refresh_token {
        Some(r) => (r.as_str(), "refresh_token"),
        None => (secrets.access_token.as_str(), "access_token"),
    };
    let revoked = http::post_form(
        clients,
        &endpoint,
        &auth,
        &[("token", token), ("token_type_hint", hint)],
    )
    .await
    .is_ok_and(|r| r.status == 200);
    Ok(revoked)
}
