//! The authorization code flow with PKCE (S256) and `state`.
//!
//! [`begin`] records an attempt (only the hash of `state` is stored; the PKCE verifier and any
//! client secret are sealed) and returns the address to send the browser to. [`complete`] runs in
//! the scope of the signed-in person who comes back: an attempt is found only by its owner, is
//! consumed before anything else, and expires after ten minutes.

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use bragnan_core::error::{Error, ErrorKind};
use bragnan_core::token;
use bragnan_db::{AuditEntry, Db, Scope, audit, db_err};
use bragnan_vault::{Envelope, Sealed};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use time::OffsetDateTime;
use uuid::Uuid;
use zeroize::{Zeroize, ZeroizeOnDrop, Zeroizing};

use crate::discovery::{AuthServer, Registered};
use crate::http::{self, ClientAuth, Method, Secrets, TokenError};
use crate::{ATTEMPT_PURPOSE, Clients, Failure, Provider, Purpose, TOKENS_PURPOSE, scope_list, scopes_for};

const ATTEMPT_TTL: time::Duration = time::Duration::minutes(10);
/// Sign-ins a person may have in progress at once.
const MAX_OPEN_ATTEMPTS: i64 = 10;
const STATE_PREFIX: &str = "bgs_";

/// What to sign in to, and what for.
pub struct Start {
    pub provider: Provider,
    pub purpose: Purpose,
    /// The mail account or MCP server this sign-in is for, when it exists already.
    pub target_id: Option<Uuid>,
    /// The connection to renew instead of making a new one.
    pub connection_id: Option<Uuid>,
    /// The caller's own details, given back by [`complete`] (never secret).
    pub extra: Value,
    /// Suggests the account at the provider (an email address).
    pub login_hint: Option<String>,
}

/// For an MCP server: where and as whom to sign in ([`crate::discovery`]).
pub struct McpSignIn {
    pub server: AuthServer,
    pub client: Registered,
    /// Shown as the connection's account.
    pub name: String,
}

/// For a web API: what its documentation says, and the app the person registered there (ADR-0272).
pub struct ApiSignIn {
    pub authorize_url: String,
    pub token_url: String,
    pub scopes: Vec<String>,
    pub client_id: String,
    pub client_secret: Zeroizing<String>,
    /// Shown as the connection's account.
    pub name: String,
}

/// A sign-in whose endpoints and client are its own, not those of an app an administrator set up.
pub enum Own {
    Mcp(McpSignIn),
    Api(ApiSignIn),
}

/// [`Own`], as an attempt keeps it.
struct Described {
    authorize_url: String,
    token_endpoint: String,
    revocation_endpoint: Option<String>,
    issuer: String,
    names_itself: bool,
    resource: Option<String>,
    scopes: Vec<String>,
    client_id: String,
    client_secret: Option<String>,
    method: Method,
    name: String,
}

impl From<Own> for Described {
    fn from(own: Own) -> Self {
        match own {
            Own::Mcp(m) => Described {
                authorize_url: m.server.authorization_endpoint,
                token_endpoint: m.server.token_endpoint,
                revocation_endpoint: m.server.revocation_endpoint,
                issuer: m.server.issuer,
                names_itself: m.server.names_itself,
                resource: Some(m.server.resource),
                scopes: m.server.scopes,
                client_id: m.client.client_id,
                client_secret: m.client.client_secret.as_ref().map(|s| s.to_string()),
                method: m.client.method,
                name: m.name,
            },
            Own::Api(a) => Described {
                issuer: bragnan_net::Url::parse(&a.authorize_url)
                    .map(|u| u.origin().ascii_serialization())
                    .unwrap_or_default(),
                authorize_url: a.authorize_url,
                token_endpoint: a.token_url,
                revocation_endpoint: None,
                names_itself: false,
                resource: None,
                scopes: a.scopes,
                client_id: a.client_id,
                client_secret: Some(a.client_secret.to_string()),
                // What RFC 6749 asks every server to take; the other way is tried when it is refused.
                method: Method::Basic,
                name: a.name,
            },
        }
    }
}

/// What a few services want in the address to give a refresh token: they tell it apart from the scopes.
fn lasting(host: &str) -> &'static [(&'static str, &'static str)] {
    match host {
        // A refresh token, every time (Google only gives one on consent).
        "accounts.google.com" => &[("access_type", "offline"), ("prompt", "consent")],
        // Dropbox gives only a short-lived access token otherwise.
        "www.dropbox.com" | "dropbox.com" => &[("token_access_type", "offline")],
        _ => &[],
    }
}

/// Not secret; stored as JSON with the attempt.
#[derive(Serialize, Deserialize)]
struct Context {
    connection_id: Option<Uuid>,
    extra: Value,
    scopes: Vec<String>,
    // MCP servers and web APIs only.
    account: Option<String>,
    issuer: Option<String>,
    token_endpoint: Option<String>,
    revocation_endpoint: Option<String>,
    client_id: Option<String>,
    client_auth: Option<String>,
    resource: Option<String>,
    /// The server said that it names itself when the person comes back.
    #[serde(default)]
    names_itself: bool,
}

#[derive(Serialize, Deserialize, Zeroize, ZeroizeOnDrop)]
struct AttemptSecrets {
    code_verifier: String,
    client_secret: Option<String>,
}

/// A finished sign-in.
#[derive(Debug, Clone)]
pub struct Completed {
    pub connection_id: Uuid,
    pub provider: Provider,
    pub purpose: Purpose,
    pub target_id: Option<Uuid>,
    /// Who the person is at the service.
    pub account: String,
    pub extra: Value,
    /// A renewed connection rather than a new one.
    pub renewed: bool,
}

/// Records an attempt; returns the address to send the browser to.
pub async fn begin(
    db: &Db,
    env: &Envelope,
    clients: &Clients,
    scope: Scope,
    start: Start,
    own: Option<Own>,
) -> Result<String, Error> {
    let verifier = URL_SAFE_NO_PAD.encode(token::random_bytes::<32>());
    let challenge = URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()));
    let state = token::issue(STATE_PREFIX);

    let own = own.map(Described::from);
    let (auth_url, client_id, scopes) = match (start.provider, &own) {
        (Provider::Mcp | Provider::Api, Some(o)) => {
            (o.authorize_url.clone(), o.client_id.clone(), o.scopes.clone())
        }
        (Provider::Mcp | Provider::Api, None) => return Err(Failure::NotOAuth.into()),
        (p, _) => {
            let app = clients.app(p).ok_or(Failure::NotConfigured)?;
            let scopes = scopes_for(start.purpose, p, clients.google_drive_full)
                .0
                .iter()
                .map(|s| (*s).to_owned())
                .collect();
            (app.auth_url.clone(), app.client_id.clone(), scopes)
        }
    };
    let (mut url, _) = clients.checked(&auth_url).map_err(|f| f.into_field("url"))?;

    let context = Context {
        connection_id: start.connection_id,
        extra: start.extra,
        scopes: scopes.clone(),
        account: own.as_ref().map(|o| o.name.clone()),
        issuer: own.as_ref().map(|o| o.issuer.clone()),
        token_endpoint: own.as_ref().map(|o| o.token_endpoint.clone()),
        revocation_endpoint: own.as_ref().and_then(|o| o.revocation_endpoint.clone()),
        client_id: own.as_ref().map(|o| o.client_id.clone()),
        client_auth: own.as_ref().map(|o| o.method.as_str().to_owned()),
        resource: own.as_ref().and_then(|o| o.resource.clone()),
        names_itself: own.as_ref().is_some_and(|o| o.names_itself),
    };
    let secrets = AttemptSecrets {
        code_verifier: verifier,
        client_secret: own.and_then(|o| o.client_secret),
    };
    let id = bragnan_core::ids::new_id();
    let plain = Zeroizing::new(serde_json::to_vec(&secrets).map_err(Error::internal)?);
    let sealed = env.seal(scope.tenant_id, id, ATTEMPT_PURPOSE, &plain)?;

    let mut tx = db.scoped(scope).await?;
    sqlx::query("DELETE FROM oauth_attempts WHERE expires_at < now()")
        .execute(&mut *tx)
        .await
        .map_err(db_err)?;
    let open: i64 = sqlx::query_scalar("SELECT count(*) FROM oauth_attempts WHERE consumed_at IS NULL")
        .fetch_one(&mut *tx)
        .await
        .map_err(db_err)?;
    if open >= MAX_OPEN_ATTEMPTS {
        return Err(Error::new(
            ErrorKind::RateLimited,
            "Too many sign-ins in progress. Try again in a few minutes.",
        ));
    }
    sqlx::query(
        "INSERT INTO oauth_attempts (id, tenant_id, user_id, state_hash, provider, purpose, target_id, context,
                                     key_version, wrapped_dek, ciphertext, expires_at)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12)",
    )
    .bind(id)
    .bind(scope.tenant_id)
    .bind(scope.user_id)
    .bind(&state.hash)
    .bind(start.provider.as_str())
    .bind(start.purpose.as_str())
    .bind(start.target_id)
    .bind(sqlx::types::Json(&context))
    .bind(sealed.key_version as i32)
    .bind(&sealed.wrapped_dek)
    .bind(&sealed.ciphertext)
    .bind(OffsetDateTime::now_utc() + ATTEMPT_TTL)
    .execute(&mut *tx)
    .await
    .map_err(db_err)?;
    tx.commit().await.map_err(db_err)?;

    let host = url.host_str().unwrap_or_default().to_owned();
    // Written in the address its documentation gives: it is not said twice.
    let said: Vec<String> = url.query_pairs().map(|(k, _)| k.into_owned()).collect();
    {
        let mut q = url.query_pairs_mut();
        q.append_pair("response_type", "code")
            .append_pair("client_id", &client_id)
            .append_pair("redirect_uri", &clients.redirect_uri)
            .append_pair("state", state.plaintext.expose())
            .append_pair("code_challenge", &challenge)
            .append_pair("code_challenge_method", "S256");
        if !scopes.is_empty() {
            q.append_pair("scope", &scopes.join(" "));
        }
        if let Some(r) = &context.resource {
            q.append_pair("resource", r);
        }
        let lasting = match start.provider {
            Provider::Google => lasting("accounts.google.com"),
            Provider::Dropbox => lasting("www.dropbox.com"),
            Provider::Api => lasting(&host),
            _ => &[],
        };
        for (name, value) in lasting.iter().filter(|(name, _)| !said.iter().any(|s| s == name)) {
            q.append_pair(name, value);
        }
        if let Some(h) = start.login_hint.as_deref().filter(|h| h.len() <= 254) {
            q.append_pair("login_hint", h);
        }
    }
    Ok(url.into())
}

/// Whether a token endpoint says that it did not recognize the client: sent the other way, it may. LinkedIn
/// answers `invalid_request`, for the ID it does not find in the body.
fn client_not_read(code: &str) -> bool {
    matches!(code, "invalid_client" | "unauthorized_client" | "invalid_request")
}

type AttemptRow = (
    Uuid,
    String,
    String,
    Option<Uuid>,
    sqlx::types::Json<Context>,
    i32,
    Vec<u8>,
    Vec<u8>,
);

/// [`complete_from`], for a service that did not say who it is.
pub async fn complete(
    db: &Db,
    env: &Envelope,
    clients: &Clients,
    scope: Scope,
    state: &str,
    code: Option<&str>,
    error: Option<&str>,
) -> Result<Completed, Failure> {
    complete_from(db, env, clients, scope, state, None, code, error).await
}

/// Finishes an attempt with what the service sent back, in the scope of the person who returns. `iss`: who it
/// says it is, for an MCP server's: another one than the person was sent to is refused, before its code goes
/// anywhere (RFC 9207).
#[allow(clippy::too_many_arguments)]
pub async fn complete_from(
    db: &Db,
    env: &Envelope,
    clients: &Clients,
    scope: Scope,
    state: &str,
    iss: Option<&str>,
    code: Option<&str>,
    error: Option<&str>,
) -> Result<Completed, Failure> {
    // Single use: consumed before anything else, even if the rest fails.
    let mut tx = db.scoped(scope).await.map_err(|_| Failure::Expired)?;
    let row: Option<AttemptRow> = sqlx::query_as(
        "UPDATE oauth_attempts SET consumed_at = now()
         WHERE state_hash = $1 AND consumed_at IS NULL AND expires_at > now()
           AND provider IN ('google', 'microsoft', 'dropbox', 'mcp', 'api')
         RETURNING id, provider, purpose, target_id, context, key_version, wrapped_dek, ciphertext",
    )
    .bind(token::hash_token(state))
    .fetch_optional(&mut *tx)
    .await
    .map_err(|_| Failure::Expired)?;
    tx.commit().await.map_err(|_| Failure::Expired)?;
    let Some((attempt_id, provider, purpose, target_id, ctx, v, dek, ct)) = row else {
        return Err(Failure::Expired);
    };
    let ctx = ctx.0;
    let provider = Provider::parse(&provider).ok_or(Failure::Expired)?;
    let purpose = Purpose::parse(&purpose).ok_or(Failure::Expired)?;
    if provider == Provider::Mcp
        && match iss {
            Some(iss) => ctx.issuer.as_deref() != Some(iss),
            None => ctx.names_itself,
        }
    {
        return Err(Failure::InvalidResponse);
    }
    if let Some(e) = error {
        return Err(if e == "access_denied" {
            Failure::Denied
        } else {
            Failure::Refused(e.chars().take(60).collect())
        });
    }
    let code = code
        .filter(|c| !c.is_empty() && c.len() <= 4096)
        .ok_or(Failure::InvalidResponse)?;
    let plain = env
        .open(
            scope.tenant_id,
            attempt_id,
            ATTEMPT_PURPOSE,
            &Sealed {
                key_version: v as u32,
                wrapped_dek: dek,
                ciphertext: ct,
            },
        )
        .map_err(|_| Failure::Expired)?;
    let secrets: AttemptSecrets = serde_json::from_slice(&plain).map_err(|_| Failure::Expired)?;

    let (endpoint, mut auth) = match provider {
        Provider::Mcp | Provider::Api => (
            ctx.token_endpoint.clone().ok_or(Failure::Expired)?,
            ClientAuth {
                client_id: ctx.client_id.clone().ok_or(Failure::Expired)?,
                secret: secrets.client_secret.clone().map(Zeroizing::new),
                method: Method::parse(ctx.client_auth.as_deref().unwrap_or("none")),
            },
        ),
        p => {
            let app = clients.app(p).ok_or(Failure::NotConfigured)?;
            (
                app.token_url.clone(),
                ClientAuth {
                    client_id: app.client_id.clone(),
                    secret: Some(Zeroizing::new(app.client_secret.expose().clone())),
                    method: Method::Post,
                },
            )
        }
    };
    let mut params: Vec<(&str, &str)> = vec![
        ("grant_type", "authorization_code"),
        ("code", code),
        ("redirect_uri", &clients.redirect_uri),
        ("code_verifier", &secrets.code_verifier),
    ];
    if let Some(r) = &ctx.resource {
        params.push(("resource", r));
    }
    let mut answered = http::token(clients, &endpoint, &auth, &params).await;
    if provider == Provider::Api
        && matches!(&answered, Err(TokenError::Rejected(code)) if client_not_read(code))
    {
        // It reads the client in the body, not in the header. The code was not looked at.
        auth.method = Method::Post;
        answered = http::token(clients, &endpoint, &auth, &params).await;
    }
    let t = answered.map_err(|e| match e {
        TokenError::Rejected(code) => Failure::Refused(code),
        TokenError::Failed(f) => f,
    })?;
    let client_auth = provider.self_described().then(|| auth.method.as_str());

    // RFC 6749 §5.1: without `scope`, what was asked was granted.
    let granted = t
        .scope
        .as_deref()
        .map(scope_list)
        .unwrap_or_else(|| ctx.scopes.clone());
    let has = |r: &str| granted.iter().any(|g| g.eq_ignore_ascii_case(r));
    if !scopes_for(purpose, provider, clients.google_drive_full)
        .1
        .iter()
        .all(|r| has(r))
    {
        return Err(Failure::MissingScopes);
    }
    let account = match provider {
        Provider::Mcp => ctx.account.clone().unwrap_or_else(|| "MCP server".into()),
        Provider::Api => ctx.account.clone().unwrap_or_else(|| "API".into()),
        _ => t
            .id_token
            .as_deref()
            .and_then(http::id_token_account)
            .ok_or(Failure::InvalidResponse)?,
    };
    let expires_at = t
        .expires_in
        .filter(|s| *s > 0)
        .map(|s| OffsetDateTime::now_utc() + time::Duration::seconds(s.min(86_400 * 366)));
    let sealed_secrets = Secrets {
        access_token: t.access_token.clone(),
        refresh_token: t.refresh_token.clone(),
        client_secret: secrets.client_secret.clone(),
        id_token: None,
    };

    let mut tx = db.scoped(scope).await.map_err(|_| Failure::Expired)?;
    let existing: Option<Uuid> = match ctx.connection_id {
        Some(id) => {
            sqlx::query_scalar("SELECT id FROM oauth_connections WHERE id = $1 AND provider = $2 FOR UPDATE")
                .bind(id)
                .bind(provider.as_str())
                .fetch_optional(&mut *tx)
                .await
                .map_err(|_| Failure::Expired)?
        }
        None => None,
    };
    let id = existing.unwrap_or_else(bragnan_core::ids::new_id);
    let plain = Zeroizing::new(serde_json::to_vec(&sealed_secrets).map_err(|_| Failure::InvalidResponse)?);
    let sealed = env
        .seal(scope.tenant_id, id, TOKENS_PURPOSE, &plain)
        .map_err(|_| Failure::InvalidResponse)?;
    let q = if existing.is_some() {
        "UPDATE oauth_connections SET account = $4, issuer = $5, token_endpoint = $6, revocation_endpoint = $7,
             client_id = $8, client_auth = $9, resource = $10, scopes_requested = $11, scopes_granted = $12,
             key_version = $13, wrapped_dek = $14, ciphertext = $15, access_expires_at = $16, has_refresh_token = $17,
             status = 'active',
             refreshed_at = now(), updated_at = now()
         WHERE id = $1 AND tenant_id = $2 AND user_id = $3"
    } else {
        "INSERT INTO oauth_connections (id, tenant_id, user_id, account, issuer, token_endpoint, revocation_endpoint,
             client_id, client_auth, resource, scopes_requested, scopes_granted, key_version, wrapped_dek, ciphertext,
             access_expires_at, has_refresh_token, provider, purpose, refreshed_at)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $15, $16, $17, $18, $19, now())"
    };
    let mut query = sqlx::query(q)
        .bind(id)
        .bind(scope.tenant_id)
        .bind(scope.user_id)
        .bind(&account)
        .bind(&ctx.issuer)
        .bind(&ctx.token_endpoint)
        .bind(&ctx.revocation_endpoint)
        .bind(&ctx.client_id)
        .bind(client_auth)
        .bind(&ctx.resource)
        .bind(&ctx.scopes)
        .bind(&granted)
        .bind(sealed.key_version as i32)
        .bind(&sealed.wrapped_dek)
        .bind(&sealed.ciphertext)
        .bind(expires_at)
        .bind(t.refresh_token.is_some());
    if existing.is_none() {
        query = query.bind(provider.as_str()).bind(purpose.as_str());
    }
    query
        .execute(&mut *tx)
        .await
        .map_err(|_| Failure::InvalidResponse)?;
    audit(
        &mut tx,
        AuditEntry {
            tenant_id: Some(scope.tenant_id),
            actor_type: "user",
            actor_id: Some(scope.user_id),
            target_type: Some("oauth_connection"),
            target_id: Some(id.to_string()),
            metadata: serde_json::json!({
                "provider": provider.as_str(),
                "purpose": purpose.as_str(),
                "scopes": granted,
                "refresh_token": t.refresh_token.is_some(),
            }),
            ..AuditEntry::new(
                if existing.is_some() {
                    "oauth.connection.renewed"
                } else {
                    "oauth.connection.added"
                },
                "success",
            )
        },
    )
    .await
    .map_err(|_| Failure::InvalidResponse)?;
    tx.commit().await.map_err(|_| Failure::InvalidResponse)?;

    Ok(Completed {
        connection_id: id,
        provider,
        purpose,
        target_id,
        account,
        extra: ctx.extra,
        renewed: existing.is_some(),
    })
}

/// An attempt recorded by another sign-in of this crate ([`crate::chatgpt`], [`crate::openrouter`]).
pub(crate) struct Attempt {
    pub id: Uuid,
    pub context: Value,
    /// What was sealed with it, opened.
    pub secrets: Zeroizing<Vec<u8>>,
}

/// Records an attempt of `provider` for `purpose`, its `secrets` sealed; returns the plaintext
/// `state` (only its hash is stored).
pub(crate) async fn record(
    db: &Db,
    env: &Envelope,
    scope: Scope,
    provider: Provider,
    purpose: Purpose,
    context: &Value,
    secrets: &[u8],
) -> Result<String, Error> {
    let state = token::issue(STATE_PREFIX);
    let id = bragnan_core::ids::new_id();
    let sealed = env.seal(scope.tenant_id, id, ATTEMPT_PURPOSE, secrets)?;
    let mut tx = db.scoped(scope).await?;
    sqlx::query("DELETE FROM oauth_attempts WHERE expires_at < now()")
        .execute(&mut *tx)
        .await
        .map_err(db_err)?;
    let open: i64 = sqlx::query_scalar("SELECT count(*) FROM oauth_attempts WHERE consumed_at IS NULL")
        .fetch_one(&mut *tx)
        .await
        .map_err(db_err)?;
    if open >= MAX_OPEN_ATTEMPTS {
        return Err(Error::new(
            ErrorKind::RateLimited,
            "Too many sign-ins in progress. Try again in a few minutes.",
        ));
    }
    sqlx::query(
        "INSERT INTO oauth_attempts (id, tenant_id, user_id, state_hash, provider, purpose, target_id, context,
                                     key_version, wrapped_dek, ciphertext, expires_at)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12)",
    )
    .bind(id)
    .bind(scope.tenant_id)
    .bind(scope.user_id)
    .bind(&state.hash)
    .bind(provider.as_str())
    .bind(purpose.as_str())
    .bind(None::<Uuid>)
    .bind(sqlx::types::Json(context))
    .bind(sealed.key_version as i32)
    .bind(&sealed.wrapped_dek)
    .bind(&sealed.ciphertext)
    .bind(OffsetDateTime::now_utc() + ATTEMPT_TTL)
    .execute(&mut *tx)
    .await
    .map_err(db_err)?;
    tx.commit().await.map_err(db_err)?;
    Ok(state.plaintext.expose().clone())
}

/// An attempt as stored: id, context, and its sealed secrets (key version, wrapped key, text).
type SealedAttempt = (Uuid, sqlx::types::Json<Value>, i32, Vec<u8>, Vec<u8>);

/// Consumes the attempt of `provider` that `state` names, in the scope of the person who comes
/// back: unknown, used, expired, another person's or another provider's attempts are all
/// [`Failure::Expired`]. Single use: consumed before anything else, even if the rest fails.
pub(crate) async fn consume(
    db: &Db,
    env: &Envelope,
    scope: Scope,
    provider: Provider,
    state: &str,
) -> Result<Attempt, Failure> {
    if state.is_empty() || state.len() > 200 {
        return Err(Failure::Expired);
    }
    let mut tx = db.scoped(scope).await.map_err(|_| Failure::Expired)?;
    let row: Option<SealedAttempt> = sqlx::query_as(
        "UPDATE oauth_attempts SET consumed_at = now()
         WHERE state_hash = $1 AND provider = $2 AND consumed_at IS NULL AND expires_at > now()
         RETURNING id, context, key_version, wrapped_dek, ciphertext",
    )
    .bind(token::hash_token(state))
    .bind(provider.as_str())
    .fetch_optional(&mut *tx)
    .await
    .map_err(|_| Failure::Expired)?;
    tx.commit().await.map_err(|_| Failure::Expired)?;
    let (id, context, v, dek, ct) = row.ok_or(Failure::Expired)?;
    let secrets = env
        .open(
            scope.tenant_id,
            id,
            ATTEMPT_PURPOSE,
            &Sealed {
                key_version: v as u32,
                wrapped_dek: dek,
                ciphertext: ct,
            },
        )
        .map_err(|_| Failure::Expired)?;
    Ok(Attempt {
        id,
        context: context.0,
        secrets,
    })
}

/// A fresh PKCE verifier and its S256 challenge.
pub(crate) fn pkce() -> (Zeroizing<String>, String) {
    let verifier = Zeroizing::new(URL_SAFE_NO_PAD.encode(token::random_bytes::<32>()));
    let challenge = URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()));
    (verifier, challenge)
}
