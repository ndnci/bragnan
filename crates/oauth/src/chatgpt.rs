//! A ChatGPT plan used for models (ADR-0070), through OpenAI's sign-in for open-source apps:
//! developers.openai.com/siwc/token-sharing-open-source (and its pages "Registration and sign-in",
//! "Accounts and sessions", "Token reference", "Errors and recovery").
//!
//! What OpenAI asks, and how Bragnan does it:
//!
//! - **A stable host identifier** (`ext_agent_host_id`), chosen before the first sign-in: this
//!   instance's `urn:uuid:` value, made once by the database (`instance_settings.agent_host_id`).
//!   It names no person.
//! - **Dynamic registration**: a first sign-in uses `client_id=dynamic_agent_client` with
//!   `agent_name_hint=Bragnan`; OpenAI sends back the issued client ID, kept per person
//!   (`chatgpt_registrations`) and reused for later sign-ins to the same account, also after a
//!   sign-out. No client secret, no partner key.
//! - **A loopback callback**: `http://127.0.0.1:<port>/auth/callback`, only the port varying. The
//!   port is the instance's public URL's, so this works when Bragnan is opened on the computer it
//!   runs on ([`redirect_uri`]); the web app forwards that path to the API.
//! - **state, nonce and PKCE (S256)** fresh for each attempt, the attempt single use, ten minutes,
//!   finished only by the person who started it ([`crate::flow`]).
//! - **Checks before keeping anything**: the issued client ID (a new registration must send one, a
//!   returning one must not change it), the code exchanged with the same redirect URI and
//!   `resource`, the ID token's signature against OpenAI's published keys, its issuer, audience,
//!   expiry and nonce, the same account as before for a returning sign-in, and the
//!   `chatgpt.tokens.use.direct` scope before any model request.
//! - **Tokens sealed** in an OAuth connection ([`crate::connections`]): refreshed under a row lock
//!   (refresh tokens rotate), never logged, never in a URL; revoked at OpenAI on disconnect.

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use bragnan_core::error::Error;
use bragnan_core::token;
use bragnan_db::{AuditEntry, Db, Scope, audit, db_err};
use bragnan_net::Url;
use bragnan_vault::Envelope;
use serde::{Deserialize, Serialize};
use time::OffsetDateTime;
use uuid::Uuid;
use zeroize::{Zeroize, ZeroizeOnDrop, Zeroizing};

use crate::flow::{self, pkce};
use crate::http::{self, ClientAuth, Method, Secrets, TokenError};
use crate::{Clients, Failure, Provider, Purpose, TOKENS_PURPOSE, scope_list};

/// The `client_id` of a first sign-in, which registers a client for this person.
pub const DYNAMIC_CLIENT: &str = "dynamic_agent_client";
/// This app's name, the same on every installation (`agent_name_hint`).
pub const AGENT_NAME: &str = "Bragnan";
/// Identity scopes, then those that let Bragnan use the person's ChatGPT plan.
pub const SCOPES: &str = "openid profile email offline_access resource.invoke chatgpt.tokens.use.direct";
/// Without it, a sign-in does not allow using the plan.
pub const PLAN_SCOPE: &str = "chatgpt.tokens.use.direct";
/// The path OpenAI sends the browser back to, on `127.0.0.1`.
pub const CALLBACK_PATH: &str = "/auth/callback";
/// Where people see and limit what apps use of their plan.
pub const USAGE_URL: &str = "https://chatgpt.com/settings/usage";

/// The callback OpenAI accepts for this instance: `http://127.0.0.1:<port>/auth/callback`, where
/// the port is the public URL's. `None` when the public URL is not plain HTTP on this computer
/// (`localhost`, `127.0.0.1` or `[::1]`): OpenAI's callback could not reach Bragnan then.
pub fn redirect_uri(public_url: &str) -> Option<String> {
    let url = Url::parse(public_url).ok()?;
    let local = matches!(
        url.host(),
        Some(url::Host::Domain("localhost"))
            | Some(url::Host::Ipv4(std::net::Ipv4Addr::LOCALHOST))
            | Some(url::Host::Ipv6(std::net::Ipv6Addr::LOCALHOST))
    );
    if url.scheme() != "http" || !local {
        return None;
    }
    let port = url.port_or_known_default()?;
    Some(format!("http://127.0.0.1:{port}{CALLBACK_PATH}"))
}

/// OpenAI's OpenID Connect discovery document, the parts used here.
#[derive(Debug, Clone, Deserialize)]
struct Discovery {
    issuer: String,
    authorization_endpoint: String,
    token_endpoint: String,
    jwks_uri: String,
    revocation_endpoint: Option<String>,
}

async fn discover(clients: &Clients) -> Result<Discovery, Failure> {
    let issuer = clients.subscriptions.chatgpt_issuer.trim_end_matches('/');
    let reply = http::get_json(clients, &format!("{issuer}/.well-known/openid-configuration")).await?;
    if reply.status != 200 {
        return Err(Failure::Unreachable);
    }
    let d: Discovery = serde_json::from_value(reply.body).map_err(|_| Failure::InvalidResponse)?;
    // The document must name exactly the configured issuer (OpenID Connect Discovery §4.3).
    if d.issuer.trim_end_matches('/') != issuer {
        return Err(Failure::InvalidResponse);
    }
    Ok(d)
}

/// Not secret; stored as JSON with the attempt.
#[derive(Serialize, Deserialize)]
struct Context {
    /// `dynamic_agent_client` for a new registration, else the issued client ID.
    client_id: String,
    registration_id: Option<Uuid>,
    redirect_uri: String,
    issuer: String,
    token_endpoint: String,
    jwks_uri: String,
    revocation_endpoint: Option<String>,
    resource: String,
}

#[derive(Serialize, Deserialize, Zeroize, ZeroizeOnDrop)]
struct AttemptSecrets {
    code_verifier: String,
    nonce: String,
}

/// A saved ChatGPT registration of the signed-in person.
#[derive(Debug, Clone, Serialize, sqlx::FromRow, utoipa::ToSchema)]
#[schema(as = ChatgptAccount)]
pub struct Registration {
    pub id: Uuid,
    /// The account's email, when OpenAI gave one.
    pub email: Option<String>,
    /// A model provider uses this account now.
    pub connected: bool,
    #[serde(with = "time::serde::rfc3339")]
    pub last_used_at: OffsetDateTime,
}

/// The person's saved ChatGPT accounts, the most recently used first.
pub async fn registrations(db: &Db, scope: Scope) -> Result<Vec<Registration>, Error> {
    let mut tx = db.scoped(scope).await?;
    let rows = sqlx::query_as(
        "SELECT r.id, r.email, r.last_used_at,
                EXISTS (SELECT 1 FROM oauth_connections c
                        WHERE c.provider = 'chatgpt' AND c.client_id = r.client_id) AS connected
         FROM chatgpt_registrations r ORDER BY r.last_used_at DESC",
    )
    .fetch_all(&mut *tx)
    .await
    .map_err(db_err)?;
    tx.commit().await.map_err(db_err)?;
    Ok(rows)
}

/// Starts a sign-in: with a saved registration (`registration`), or a new one. Returns the
/// address to send the browser to. A field error `loopback_only` on `provider` when OpenAI's
/// callback could not reach this instance.
pub async fn begin(
    db: &Db,
    env: &Envelope,
    clients: &Clients,
    scope: Scope,
    registration: Option<Uuid>,
) -> Result<String, Error> {
    let subs = &clients.subscriptions;
    let redirect =
        redirect_uri(&subs.public_url).ok_or_else(|| Failure::LoopbackOnly.into_field("provider"))?;
    let (host_id, saved): (String, Option<(String, Option<String>, bool)>) = {
        let mut tx = db.scoped(scope).await?;
        let host: String = sqlx::query_scalar("SELECT agent_host_id FROM instance_settings")
            .fetch_one(&mut *tx)
            .await
            .map_err(db_err)?;
        let saved = match registration {
            Some(id) => Some(
                sqlx::query_as::<_, (String, Option<String>, bool)>(
                    "SELECT r.client_id, r.email,
                            EXISTS (SELECT 1 FROM oauth_connections c WHERE c.provider = 'chatgpt'
                                    AND c.client_id = r.client_id AND c.status = 'missing_scopes')
                     FROM chatgpt_registrations r WHERE r.id = $1",
                )
                .bind(id)
                .fetch_optional(&mut *tx)
                .await
                .map_err(db_err)?
                .ok_or_else(Error::not_found)?,
            ),
            None => None,
        };
        tx.commit().await.map_err(db_err)?;
        (host, saved)
    };
    let d = discover(clients).await.map_err(Error::from)?;
    let (mut url, _) = clients.checked(&d.authorization_endpoint).map_err(Error::from)?;
    let (verifier, challenge) = pkce();
    let nonce = Zeroizing::new(URL_SAFE_NO_PAD.encode(token::random_bytes::<24>()));
    let client_id = saved
        .as_ref()
        .map(|(c, _, _)| c.clone())
        .unwrap_or_else(|| DYNAMIC_CLIENT.to_owned());
    let resource = subs.chatgpt_api_url.trim_end_matches('/').to_owned();
    let context = Context {
        client_id: client_id.clone(),
        registration_id: registration,
        redirect_uri: redirect.clone(),
        issuer: d.issuer.trim_end_matches('/').to_owned(),
        token_endpoint: d.token_endpoint.clone(),
        jwks_uri: d.jwks_uri.clone(),
        revocation_endpoint: d.revocation_endpoint.clone(),
        resource: resource.clone(),
    };
    let secrets = AttemptSecrets {
        code_verifier: verifier.to_string(),
        nonce: nonce.to_string(),
    };
    let plain = Zeroizing::new(serde_json::to_vec(&secrets).map_err(Error::internal)?);
    let state = Zeroizing::new(
        flow::record(
            db,
            env,
            scope,
            Provider::Chatgpt,
            Purpose::Model,
            &serde_json::to_value(&context).map_err(Error::internal)?,
            &plain,
        )
        .await?,
    );
    {
        let mut q = url.query_pairs_mut();
        q.append_pair("response_type", "code")
            .append_pair("client_id", &client_id)
            .append_pair("redirect_uri", &redirect)
            .append_pair("scope", SCOPES)
            .append_pair("resource", &resource)
            .append_pair("state", &state)
            .append_pair("nonce", &nonce)
            .append_pair("code_challenge", &challenge)
            .append_pair("code_challenge_method", "S256")
            .append_pair("ext_agent_host_id", &host_id);
        match &saved {
            // The name is display metadata for a new registration only.
            None => {
                q.append_pair("agent_name_hint", AGENT_NAME);
            }
            Some((_, email, missing_plan)) => {
                if let Some(e) = email.as_deref().filter(|e| e.len() <= 254) {
                    q.append_pair("login_hint", e);
                }
                // Asked again after the plan was not allowed: show the consent screen.
                if *missing_plan {
                    q.append_pair("prompt", "consent");
                }
            }
        }
    }
    Ok(url.into())
}

/// What OpenAI sent the browser back with.
#[derive(Debug, Default, Clone)]
pub struct Callback {
    pub state: String,
    pub code: Option<String>,
    /// The issued client ID (a new registration).
    pub client_id: Option<String>,
    pub error: Option<String>,
}

/// A finished ChatGPT sign-in.
#[derive(Debug, Clone)]
pub struct Connected {
    pub connection_id: Uuid,
    /// The person allowed Bragnan to use their ChatGPT plan (`chatgpt.tokens.use.direct`).
    pub plan: bool,
    /// The first ChatGPT sign-in of this person on this instance.
    pub first: bool,
    pub account: String,
}

/// Finishes a sign-in, in the scope of the person who comes back.
pub async fn complete(
    db: &Db,
    env: &Envelope,
    clients: &Clients,
    scope: Scope,
    back: &Callback,
) -> Result<Connected, Failure> {
    let attempt = flow::consume(db, env, scope, Provider::Chatgpt, &back.state).await?;
    let ctx: Context = serde_json::from_value(attempt.context).map_err(|_| Failure::Expired)?;
    let secrets: AttemptSecrets = serde_json::from_slice(&attempt.secrets).map_err(|_| Failure::Expired)?;
    if let Some(e) = &back.error {
        return Err(if e == "access_denied" {
            Failure::Denied
        } else {
            Failure::Refused(e.chars().take(60).collect())
        });
    }
    let code = back
        .code
        .as_deref()
        .filter(|c| !c.is_empty() && c.len() <= 4096)
        .ok_or(Failure::InvalidResponse)?;
    let sent = back
        .client_id
        .as_deref()
        .filter(|c| !c.is_empty() && c.len() <= 500);
    let client_id = if ctx.client_id == DYNAMIC_CLIENT {
        // A new registration without an issued client ID is incomplete.
        match sent {
            Some(c) if c != DYNAMIC_CLIENT => c.to_owned(),
            _ => return Err(Failure::InvalidResponse),
        }
    } else {
        // A returning sign-in keeps its client; another one is refused, never swapped in.
        if sent.is_some_and(|c| c != ctx.client_id) {
            return Err(Failure::AccountMismatch);
        }
        ctx.client_id.clone()
    };
    let auth = ClientAuth {
        client_id: client_id.clone(),
        secret: None,
        method: Method::None,
    };
    let t = http::token(
        clients,
        &ctx.token_endpoint,
        &auth,
        &[
            ("grant_type", "authorization_code"),
            ("code", code),
            ("code_verifier", &secrets.code_verifier),
            ("redirect_uri", &ctx.redirect_uri),
            ("resource", &ctx.resource),
        ],
    )
    .await
    .map_err(|e| match e {
        TokenError::Rejected(code) => Failure::Refused(code),
        TokenError::Failed(f) => f,
    })?;

    // The ID token, verified against OpenAI's published keys.
    let id_token = t.id_token.clone().ok_or(Failure::InvalidResponse)?;
    let jwks = http::get_json(clients, &ctx.jwks_uri).await?;
    if jwks.status != 200 {
        return Err(Failure::Unreachable);
    }
    let who = bragnan_identity::oidc::verify_id_token_with(
        &id_token,
        &jwks.body,
        &ctx.issuer,
        &client_id,
        &secrets.nonce,
    )
    .map_err(|reason| {
        tracing::warn!(reason, "chatgpt id token rejected");
        Failure::InvalidResponse
    })?;
    let granted = t.scope.as_deref().map(scope_list).unwrap_or_default();
    let plan = granted.iter().any(|s| s == PLAN_SCOPE);
    let email = who.email.clone().filter(|_| who.email_verified);
    let account = email.clone().unwrap_or_else(|| "ChatGPT".to_owned());
    let expires_at = t
        .expires_in
        .filter(|s| *s > 0)
        .map(|s| OffsetDateTime::now_utc() + time::Duration::seconds(s.min(86_400)));
    let sealed_secrets = Secrets {
        access_token: t.access_token.clone(),
        refresh_token: t.refresh_token.clone(),
        client_secret: None,
        id_token: Some(id_token),
    };

    let mut tx = db.scoped(scope).await.map_err(|_| Failure::Expired)?;
    // A returning sign-in must be the account it was for.
    if let Some(reg) = ctx.registration_id {
        let subject: Option<String> =
            sqlx::query_scalar("SELECT subject FROM chatgpt_registrations WHERE id = $1")
                .bind(reg)
                .fetch_optional(&mut *tx)
                .await
                .map_err(|_| Failure::Expired)?;
        if subject.as_deref() != Some(who.subject.as_str()) {
            return Err(Failure::AccountMismatch);
        }
    }
    let first: bool = sqlx::query_scalar("SELECT NOT EXISTS (SELECT 1 FROM chatgpt_registrations)")
        .fetch_one(&mut *tx)
        .await
        .map_err(|_| Failure::Expired)?;
    sqlx::query(
        "INSERT INTO chatgpt_registrations (id, tenant_id, user_id, client_id, subject, email)
         VALUES ($1, $2, $3, $4, $5, $6)
         ON CONFLICT (user_id, client_id) DO UPDATE
             SET subject = EXCLUDED.subject, email = coalesce(EXCLUDED.email, chatgpt_registrations.email),
                 last_used_at = now()",
    )
    .bind(bragnan_core::ids::new_id())
    .bind(scope.tenant_id)
    .bind(scope.user_id)
    .bind(&client_id)
    .bind(&who.subject)
    .bind(&email)
    .execute(&mut *tx)
    .await
    .map_err(|_| Failure::InvalidResponse)?;

    let existing: Option<(Uuid, Option<String>)> = sqlx::query_as(
        "SELECT id, subject FROM oauth_connections WHERE provider = 'chatgpt' AND client_id = $1 FOR UPDATE",
    )
    .bind(&client_id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(|_| Failure::Expired)?;
    if let Some((_, Some(subject))) = &existing
        && *subject != who.subject
    {
        return Err(Failure::AccountMismatch);
    }
    let id = existing
        .as_ref()
        .map(|(id, _)| *id)
        .unwrap_or_else(bragnan_core::ids::new_id);
    let plain = Zeroizing::new(serde_json::to_vec(&sealed_secrets).map_err(|_| Failure::InvalidResponse)?);
    let sealed = env
        .seal(scope.tenant_id, id, TOKENS_PURPOSE, &plain)
        .map_err(|_| Failure::InvalidResponse)?;
    let status = if plan { "active" } else { "missing_scopes" };
    let requested = scope_list(SCOPES);
    let q = if existing.is_some() {
        "UPDATE oauth_connections SET account = $4, subject = $5, issuer = $6, token_endpoint = $7,
             revocation_endpoint = $8, client_id = $9, client_auth = 'none', resource = $10,
             scopes_requested = $11, scopes_granted = $12, key_version = $13, wrapped_dek = $14,
             ciphertext = $15, access_expires_at = $16, has_refresh_token = $17, status = $18,
             refreshed_at = now(), updated_at = now()
         WHERE id = $1 AND tenant_id = $2 AND user_id = $3"
    } else {
        "INSERT INTO oauth_connections (id, tenant_id, user_id, account, subject, issuer, token_endpoint,
             revocation_endpoint, client_id, client_auth, resource, scopes_requested, scopes_granted,
             key_version, wrapped_dek, ciphertext, access_expires_at, has_refresh_token, status, provider,
             purpose, refreshed_at)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, 'none', $10, $11, $12, $13, $14, $15, $16, $17, $18,
                 'chatgpt', 'model', now())"
    };
    sqlx::query(q)
        .bind(id)
        .bind(scope.tenant_id)
        .bind(scope.user_id)
        .bind(&account)
        .bind(&who.subject)
        .bind(&ctx.issuer)
        .bind(&ctx.token_endpoint)
        .bind(&ctx.revocation_endpoint)
        .bind(&client_id)
        .bind(&ctx.resource)
        .bind(&requested)
        .bind(&granted)
        .bind(sealed.key_version as i32)
        .bind(&sealed.wrapped_dek)
        .bind(&sealed.ciphertext)
        .bind(expires_at)
        .bind(t.refresh_token.is_some())
        .bind(status)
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
                "provider": "chatgpt",
                "purpose": "model",
                "scopes": granted,
                "plan": plan,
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
    Ok(Connected {
        connection_id: id,
        plan,
        first,
        account,
    })
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn the_callback_is_on_this_computer_only() {
        assert_eq!(
            redirect_uri("http://localhost:3000").as_deref(),
            Some("http://127.0.0.1:3000/auth/callback")
        );
        assert_eq!(
            redirect_uri("http://127.0.0.1:13510/").as_deref(),
            Some("http://127.0.0.1:13510/auth/callback")
        );
        assert_eq!(
            redirect_uri("http://localhost").as_deref(),
            Some("http://127.0.0.1:80/auth/callback")
        );
        for remote in [
            "https://localhost:3000",
            "https://bragnan.example.org",
            "http://192.168.1.20:3000",
            "http://bragnan.lan:3000",
        ] {
            assert_eq!(redirect_uri(remote), None, "{remote}");
        }
    }
}
