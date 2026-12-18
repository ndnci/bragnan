//! A person's GitHub connection (ADR-0078): a user access token got through the web flow with
//! PKCE, renewed under a row lock (GitHub rotates the refresh token and refuses a used one), and
//! the installations that token can see with the repositories it reaches in each. Installations
//! are only ever learned from the person's own token, never from an address GitHub sends back.

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use bragnan_core::error::{Error, ErrorKind};
use bragnan_core::token;
use bragnan_db::{AuditEntry, Db, Scope, Tx, audit, db_err};
use bragnan_vault::{Envelope, Sealed};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use time::{Duration, OffsetDateTime};
use uuid::Uuid;
use zeroize::{Zeroize, ZeroizeOnDrop, Zeroizing};

use crate::app::{self, AppInfo};
use crate::http::{self, Auth};
use crate::{ATTEMPT_PURPOSE, Failure, Settings, TOKENS_PURPOSE, valid_login};

const ATTEMPT_TTL: Duration = Duration::minutes(10);
const MAX_OPEN_ATTEMPTS: i64 = 10;
const STATE_PREFIX: &str = "bgh_";
/// A token this close to its end is renewed first.
const REFRESH_MARGIN: Duration = Duration::minutes(5);
/// The installations are listed again after this.
pub const STALE_AFTER: Duration = Duration::hours(1);
/// Repositories kept per installation (the rest are not offered and get no events).
const MAX_REPOSITORIES: usize = 5000;
const MAX_INSTALLATIONS: usize = 100;

#[derive(Serialize, Deserialize, Zeroize, ZeroizeOnDrop)]
struct Tokens {
    access_token: String,
    refresh_token: Option<String>,
}

#[derive(Serialize, Deserialize, Zeroize, ZeroizeOnDrop)]
struct AttemptSecrets {
    code_verifier: String,
}

/// The person's connection as they see it.
#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
#[schema(as = GithubAccount)]
pub struct AccountInfo {
    pub login: String,
    /// `active`, or `needs_reconnect` when GitHub no longer accepts the token.
    pub status: String,
    #[serde(with = "time::serde::rfc3339::option")]
    #[schema(value_type = Option<String>, format = DateTime)]
    pub synced_at: Option<OffsetDateTime>,
}

/// An installation the person's token can see.
#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
#[schema(as = GithubInstallation)]
pub struct Installation {
    pub installation_id: i64,
    /// The account or organization it is installed on.
    pub account_login: String,
    pub account_type: String,
    /// `all` or `selected` repositories.
    pub repository_selection: String,
    /// Repositories the person reaches through it.
    pub repositories: i64,
    pub suspended: bool,
    /// Where its owner changes the repositories or removes it, on GitHub.
    pub settings_url: String,
}

/// GitHub as one person sees it.
#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
#[schema(as = GithubStatus)]
pub struct Status {
    /// The instance's app; absent until an administrator sets it up.
    pub app: Option<AppInfo>,
    pub account: Option<AccountInfo>,
    pub installations: Vec<Installation>,
}

/// A repository the person reaches.
#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
#[schema(as = GithubRepository)]
pub struct Repository {
    pub id: i64,
    pub full_name: String,
    pub private: bool,
    pub default_branch: String,
    pub html_url: String,
    /// Whether the person may push to it.
    pub can_push: bool,
}

pub(crate) fn repository(v: &Value) -> Option<Repository> {
    let full_name = v["full_name"].as_str()?.to_owned();
    if !crate::valid_repository(&full_name) {
        return None;
    }
    Some(Repository {
        id: v["id"].as_i64().filter(|i| *i > 0)?,
        full_name,
        private: v["private"].as_bool().unwrap_or(true),
        default_branch: v["default_branch"]
            .as_str()
            .filter(|b| crate::valid_branch(b))
            .unwrap_or("main")
            .to_owned(),
        html_url: v["html_url"]
            .as_str()
            .unwrap_or_default()
            .chars()
            .take(300)
            .collect(),
        can_push: v["permissions"]["push"].as_bool().unwrap_or(false),
    })
}

fn settings_url(settings: &Settings, account_type: &str, login: &str, id: i64) -> String {
    if account_type == "Organization" {
        format!(
            "{}/organizations/{}/settings/installations/{id}",
            settings.web_url,
            http::enc(login)
        )
    } else {
        format!("{}/settings/installations/{id}", settings.web_url)
    }
}

/// Starts a sign-in at GitHub; returns the address to send the browser to.
pub async fn begin(db: &Db, env: &Envelope, settings: &Settings, scope: Scope) -> Result<String, Error> {
    let verifier = URL_SAFE_NO_PAD.encode(token::random_bytes::<32>());
    let challenge = URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()));
    let state = token::issue(STATE_PREFIX);
    let id = bragnan_core::ids::new_id();
    let secrets = AttemptSecrets {
        code_verifier: verifier,
    };
    let plain = Zeroizing::new(serde_json::to_vec(&secrets).map_err(Error::internal)?);
    let sealed = env.seal(scope.tenant_id, id, ATTEMPT_PURPOSE, &plain)?;

    let mut tx = db.scoped(scope).await?;
    let app = app::load(&mut tx, env).await?;
    sqlx::query("DELETE FROM github_attempts WHERE expires_at < now()")
        .execute(&mut *tx)
        .await
        .map_err(db_err)?;
    let open: i64 = sqlx::query_scalar("SELECT count(*) FROM github_attempts WHERE consumed_at IS NULL")
        .fetch_one(&mut *tx)
        .await
        .map_err(db_err)?;
    if open >= MAX_OPEN_ATTEMPTS {
        return Err(Error::new(
            ErrorKind::RateLimited,
            "Too many GitHub sign-ins in progress. Try again in a few minutes.",
        ));
    }
    sqlx::query(
        "INSERT INTO github_attempts (id, tenant_id, user_id, kind, state_hash, key_version, wrapped_dek, ciphertext, expires_at)
         VALUES ($1, $2, $3, 'user', $4, $5, $6, $7, $8)",
    )
    .bind(id)
    .bind(scope.tenant_id)
    .bind(scope.user_id)
    .bind(&state.hash)
    .bind(sealed.key_version as i32)
    .bind(&sealed.wrapped_dek)
    .bind(&sealed.ciphertext)
    .bind(OffsetDateTime::now_utc() + ATTEMPT_TTL)
    .execute(&mut *tx)
    .await
    .map_err(db_err)?;
    tx.commit().await.map_err(db_err)?;

    let mut url = url::Url::parse(&format!("{}/login/oauth/authorize", settings.web_url))
        .map_err(|_| Failure::NotAllowed)?;
    url.query_pairs_mut()
        .append_pair("client_id", &app.client_id)
        .append_pair("redirect_uri", &settings.callback_url())
        .append_pair("state", state.plaintext.expose())
        .append_pair("code_challenge", &challenge)
        .append_pair("code_challenge_method", "S256");
    Ok(url.to_string())
}

/// What the token endpoint answered.
struct Granted {
    tokens: Tokens,
    expires_at: Option<OffsetDateTime>,
}

fn granted(body: &Value) -> Result<Granted, Failure> {
    if let Some(e) = body["error"].as_str() {
        return Err(match e {
            "bad_verification_code" | "incorrect_client_credentials" | "redirect_uri_mismatch" => {
                Failure::Expired
            }
            "bad_refresh_token" | "unauthorized_client" => Failure::NeedsReconnect,
            "access_denied" => Failure::Denied,
            _ => Failure::Rejected(e.chars().take(60).collect()),
        });
    }
    let access_token = body["access_token"]
        .as_str()
        .filter(|t| !t.is_empty())
        .ok_or(Failure::InvalidResponse)?
        .to_owned();
    Ok(Granted {
        tokens: Tokens {
            access_token,
            refresh_token: body["refresh_token"]
                .as_str()
                .filter(|t| !t.is_empty())
                .map(str::to_owned),
        },
        expires_at: body["expires_in"]
            .as_i64()
            .filter(|s| *s > 0)
            .map(|s| OffsetDateTime::now_utc() + Duration::seconds(s.min(86_400 * 366))),
    })
}

/// The person came back from GitHub: the attempt is consumed first, the code exchanged with the
/// PKCE verifier, the account stored, and its installations listed. Returns how many there are.
pub async fn complete(
    db: &Db,
    env: &Envelope,
    settings: &Settings,
    scope: Scope,
    code: &str,
    state: &str,
) -> Result<usize, Error> {
    let hash = token::hash_token(state);
    let mut tx = db.scoped(scope).await?;
    let attempt: Option<(Uuid, i32, Vec<u8>, Vec<u8>)> = sqlx::query_as(
        "UPDATE github_attempts SET consumed_at = now()
         WHERE state_hash = $1 AND kind = 'user' AND consumed_at IS NULL AND expires_at > now()
         RETURNING id, key_version, wrapped_dek, ciphertext",
    )
    .bind(&hash)
    .fetch_optional(&mut *tx)
    .await
    .map_err(db_err)?;
    let app = app::load(&mut tx, env).await?;
    tx.commit().await.map_err(db_err)?;
    let Some((attempt_id, key_version, wrapped_dek, ciphertext)) = attempt else {
        return Err(Failure::Expired.into());
    };
    let plain = env.open(
        scope.tenant_id,
        attempt_id,
        ATTEMPT_PURPOSE,
        &Sealed {
            key_version: key_version as u32,
            wrapped_dek,
            ciphertext,
        },
    )?;
    let secrets: AttemptSecrets = serde_json::from_slice(&plain).map_err(|_| Failure::Expired)?;

    let redirect = settings.callback_url();
    let reply = http::web_form(
        settings,
        "/login/oauth/access_token",
        &[
            ("client_id", app.client_id.as_str()),
            ("client_secret", app.secrets.client_secret.as_str()),
            ("code", code),
            ("redirect_uri", redirect.as_str()),
            ("code_verifier", secrets.code_verifier.as_str()),
        ],
    )
    .await?;
    if !reply.ok() {
        return Err(Failure::Expired.into());
    }
    let g = granted(&reply.body)?;
    let user = http::api(
        settings,
        http::get(),
        "/user",
        Auth::Bearer(&g.tokens.access_token),
        None,
    )
    .await?
    .checked()?;
    let github_user_id = user["id"]
        .as_i64()
        .filter(|i| *i > 0)
        .ok_or(Failure::InvalidResponse)?;
    let login = user["login"]
        .as_str()
        .filter(|l| valid_login(l))
        .ok_or(Failure::InvalidResponse)?
        .to_owned();

    let mut tx = db.scoped(scope).await?;
    let existing: Option<Uuid> = sqlx::query_scalar("SELECT id FROM github_accounts")
        .fetch_optional(&mut *tx)
        .await
        .map_err(db_err)?;
    let id = existing.unwrap_or_else(bragnan_core::ids::new_id);
    let plain = Zeroizing::new(serde_json::to_vec(&g.tokens).map_err(Error::internal)?);
    let sealed = env.seal(scope.tenant_id, id, TOKENS_PURPOSE, &plain)?;
    sqlx::query(
        "INSERT INTO github_accounts (id, tenant_id, user_id, app_id, github_user_id, login, status, key_version,
                                      wrapped_dek, ciphertext, access_expires_at)
         VALUES ($1, $2, $3, $4, $5, $6, 'active', $7, $8, $9, $10)
         ON CONFLICT (user_id) DO UPDATE SET app_id = EXCLUDED.app_id, github_user_id = EXCLUDED.github_user_id,
             login = EXCLUDED.login, status = 'active', key_version = EXCLUDED.key_version,
             wrapped_dek = EXCLUDED.wrapped_dek, ciphertext = EXCLUDED.ciphertext,
             access_expires_at = EXCLUDED.access_expires_at, updated_at = now()",
    )
    .bind(id)
    .bind(scope.tenant_id)
    .bind(scope.user_id)
    .bind(app.id)
    .bind(github_user_id)
    .bind(&login)
    .bind(sealed.key_version as i32)
    .bind(&sealed.wrapped_dek)
    .bind(&sealed.ciphertext)
    .bind(g.expires_at)
    .execute(&mut *tx)
    .await
    .map_err(db_err)?;
    audit(
        &mut tx,
        AuditEntry {
            tenant_id: Some(scope.tenant_id),
            actor_type: "user",
            actor_id: Some(scope.user_id),
            target_type: Some("github_account"),
            target_id: Some(github_user_id.to_string()),
            metadata: json!({ "login": login }),
            ..AuditEntry::new("github.connected", "success")
        },
    )
    .await?;
    tx.commit().await.map_err(db_err)?;
    let n = list_installations(db, env, settings, scope).await?;
    Ok(n)
}

#[derive(sqlx::FromRow)]
struct AccountRow {
    id: Uuid,
    status: String,
    key_version: i32,
    wrapped_dek: Vec<u8>,
    ciphertext: Vec<u8>,
    access_expires_at: Option<OffsetDateTime>,
}

fn open_tokens(env: &Envelope, scope: Scope, row: &AccountRow) -> Result<Tokens, Error> {
    let plain = env.open(
        scope.tenant_id,
        row.id,
        TOKENS_PURPOSE,
        &Sealed {
            key_version: row.key_version as u32,
            wrapped_dek: row.wrapped_dek.clone(),
            ciphertext: row.ciphertext.clone(),
        },
    )?;
    serde_json::from_slice(&plain).map_err(|_| {
        Error::new(
            ErrorKind::Internal,
            "The GitHub connection could not be decrypted.",
        )
    })
}

async fn set_status(tx: &mut Tx, id: Uuid, status: &str) -> Result<(), Error> {
    sqlx::query("UPDATE github_accounts SET status = $2, updated_at = now() WHERE id = $1")
        .bind(id)
        .bind(status)
        .execute(&mut **tx)
        .await
        .map_err(db_err)?;
    Ok(())
}

/// A valid access token of the person, renewed when needed. Never log or return it.
pub(crate) async fn token(
    db: &Db,
    env: &Envelope,
    settings: &Settings,
    scope: Scope,
) -> Result<Zeroizing<String>, Error> {
    let mut tx = db.scoped(scope).await?;
    let row: Option<AccountRow> = sqlx::query_as(
        "SELECT id, status, key_version, wrapped_dek, ciphertext, access_expires_at FROM github_accounts FOR UPDATE",
    )
    .fetch_optional(&mut *tx)
    .await
    .map_err(db_err)?;
    let Some(row) = row else {
        let configured: bool = sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM github_apps)")
            .fetch_one(&mut *tx)
            .await
            .map_err(db_err)?;
        return Err(if configured {
            Failure::NotConnected
        } else {
            Failure::NotConfigured
        }
        .into());
    };
    if row.status == "needs_reconnect" {
        return Err(Failure::NeedsReconnect.into());
    }
    let tokens = open_tokens(env, scope, &row)?;
    let fresh = row
        .access_expires_at
        .is_none_or(|t| t > OffsetDateTime::now_utc() + REFRESH_MARGIN);
    if fresh {
        return Ok(Zeroizing::new(tokens.access_token.clone()));
    }
    let Some(refresh) = tokens.refresh_token.clone().map(Zeroizing::new) else {
        set_status(&mut tx, row.id, "needs_reconnect").await?;
        tx.commit().await.map_err(db_err)?;
        return Err(Failure::NeedsReconnect.into());
    };
    let app = app::load(&mut tx, env).await?;
    let reply = http::web_form(
        settings,
        "/login/oauth/access_token",
        &[
            ("client_id", app.client_id.as_str()),
            ("client_secret", app.secrets.client_secret.as_str()),
            ("grant_type", "refresh_token"),
            ("refresh_token", refresh.as_str()),
        ],
    )
    .await;
    let g = match reply.and_then(|r| {
        if r.ok() {
            granted(&r.body)
        } else {
            Err(Failure::Unreachable)
        }
    }) {
        Ok(g) => g,
        Err(Failure::NeedsReconnect) => {
            // A refresh token GitHub refuses only gets worse: connect again.
            set_status(&mut tx, row.id, "needs_reconnect").await?;
            tx.commit().await.map_err(db_err)?;
            return Err(Failure::NeedsReconnect.into());
        }
        Err(f) => return Err(f.into()),
    };
    let next = Tokens {
        access_token: g.tokens.access_token.clone(),
        refresh_token: g
            .tokens
            .refresh_token
            .clone()
            .or_else(|| tokens.refresh_token.clone()),
    };
    let plain = Zeroizing::new(serde_json::to_vec(&next).map_err(Error::internal)?);
    let sealed = env.seal(scope.tenant_id, row.id, TOKENS_PURPOSE, &plain)?;
    sqlx::query(
        "UPDATE github_accounts SET key_version = $2, wrapped_dek = $3, ciphertext = $4, access_expires_at = $5,
             status = 'active', updated_at = now() WHERE id = $1",
    )
    .bind(row.id)
    .bind(sealed.key_version as i32)
    .bind(&sealed.wrapped_dek)
    .bind(&sealed.ciphertext)
    .bind(g.expires_at)
    .execute(&mut *tx)
    .await
    .map_err(db_err)?;
    tx.commit().await.map_err(db_err)?;
    tracing::info!("GitHub user access token renewed");
    Ok(Zeroizing::new(next.access_token.clone()))
}

/// The person's token was refused by the API: mark the connection.
pub(crate) async fn refused(db: &Db, scope: Scope) {
    if let Ok(mut tx) = db.scoped(scope).await {
        let _ = sqlx::query("UPDATE github_accounts SET status = 'needs_reconnect', updated_at = now()")
            .execute(&mut *tx)
            .await;
        let _ = tx.commit().await;
    }
}

/// A GET with the person's token; a refused token marks the connection.
pub(crate) async fn get(
    db: &Db,
    env: &Envelope,
    settings: &Settings,
    scope: Scope,
    path: &str,
) -> Result<Value, Error> {
    send(db, env, settings, scope, http::get(), path, None).await
}

/// A request with the person's token; a refused token marks the connection.
pub(crate) async fn send(
    db: &Db,
    env: &Envelope,
    settings: &Settings,
    scope: Scope,
    method: bragnan_net::reqwest::Method,
    path: &str,
    body: Option<&Value>,
) -> Result<Value, Error> {
    Ok(send_raw(db, env, settings, scope, method, path, body)
        .await?
        .checked()?)
}

/// The same, with GitHub's status kept for the caller to read.
pub(crate) async fn send_raw(
    db: &Db,
    env: &Envelope,
    settings: &Settings,
    scope: Scope,
    method: bragnan_net::reqwest::Method,
    path: &str,
    body: Option<&Value>,
) -> Result<http::Reply, Error> {
    let t = token(db, env, settings, scope).await?;
    let reply = http::api(settings, method, path, Auth::Bearer(&t), body).await?;
    if reply.status == 401 {
        refused(db, scope).await;
        return Err(Failure::NeedsReconnect.into());
    }
    Ok(reply)
}

/// Lists the installations the person's token sees, and the repositories of each, and keeps
/// them. Returns how many installations there are.
pub async fn list_installations(
    db: &Db,
    env: &Envelope,
    settings: &Settings,
    scope: Scope,
) -> Result<usize, Error> {
    let mut found: Vec<(Value, Vec<i64>)> = Vec::new();
    let mut page = 1;
    loop {
        let body = get(
            db,
            env,
            settings,
            scope,
            &format!("/user/installations?per_page=100&page={page}"),
        )
        .await?;
        let items = body["installations"].as_array().cloned().unwrap_or_default();
        let n = items.len();
        for inst in items {
            if found.len() >= MAX_INSTALLATIONS {
                break;
            }
            let Some(id) = inst["id"].as_i64().filter(|i| *i > 0) else {
                continue;
            };
            let mut ids = Vec::new();
            let mut repo_page = 1;
            loop {
                let r = get(
                    db,
                    env,
                    settings,
                    scope,
                    &format!("/user/installations/{id}/repositories?per_page=100&page={repo_page}"),
                )
                .await?;
                let repos = r["repositories"].as_array().cloned().unwrap_or_default();
                ids.extend(repos.iter().filter_map(|r| r["id"].as_i64()));
                if repos.len() < 100 || ids.len() >= MAX_REPOSITORIES {
                    break;
                }
                repo_page += 1;
            }
            ids.truncate(MAX_REPOSITORIES);
            found.push((inst, ids));
        }
        if n < 100 || found.len() >= MAX_INSTALLATIONS {
            break;
        }
        page += 1;
    }

    let mut tx = db.scoped(scope).await?;
    let account: Uuid = sqlx::query_scalar("SELECT id FROM github_accounts")
        .fetch_optional(&mut *tx)
        .await
        .map_err(db_err)?
        .ok_or(Failure::NotConnected)?;
    let mut seen = Vec::new();
    for (inst, ids) in &found {
        let id = inst["id"].as_i64().unwrap_or_default();
        let login = inst["account"]["login"].as_str().unwrap_or_default();
        if !valid_login(login) {
            continue;
        }
        let account_type: String = inst["account"]["type"]
            .as_str()
            .unwrap_or("User")
            .chars()
            .take(40)
            .collect();
        let selection = match inst["repository_selection"].as_str() {
            Some("all") => "all",
            _ => "selected",
        };
        let suspended = !inst["suspended_at"].is_null();
        sqlx::query(
            "INSERT INTO github_installations (id, tenant_id, user_id, account_id, installation_id, account_login,
                                               account_type, repository_selection, repository_ids, suspended, synced_at)
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, now())
             ON CONFLICT (user_id, installation_id) DO UPDATE SET account_id = EXCLUDED.account_id,
                 account_login = EXCLUDED.account_login, account_type = EXCLUDED.account_type,
                 repository_selection = EXCLUDED.repository_selection, repository_ids = EXCLUDED.repository_ids,
                 suspended = EXCLUDED.suspended, synced_at = now()",
        )
        .bind(bragnan_core::ids::new_id())
        .bind(scope.tenant_id)
        .bind(scope.user_id)
        .bind(account)
        .bind(id)
        .bind(login)
        .bind(&account_type)
        .bind(selection)
        .bind(ids)
        .bind(suspended)
        .execute(&mut *tx)
        .await
        .map_err(db_err)?;
        seen.push(id);
    }
    sqlx::query("DELETE FROM github_installations WHERE NOT (installation_id = ANY ($1))")
        .bind(&seen)
        .execute(&mut *tx)
        .await
        .map_err(db_err)?;
    sqlx::query("UPDATE github_accounts SET synced_at = now()")
        .execute(&mut *tx)
        .await
        .map_err(db_err)?;
    tx.commit().await.map_err(db_err)?;
    Ok(seen.len())
}

/// GitHub as the person sees it; the installations are listed again when stale (`refresh`), and a
/// failure then leaves the last list.
pub async fn status(
    db: &Db,
    env: &Envelope,
    settings: &Settings,
    scope: Scope,
    refresh: bool,
) -> Result<Status, Error> {
    let mut tx = db.scoped(scope).await?;
    let app = app::get(&mut tx, settings).await?;
    let account: Option<(String, String, Option<OffsetDateTime>)> =
        sqlx::query_as("SELECT login, status, synced_at FROM github_accounts")
            .fetch_optional(&mut *tx)
            .await
            .map_err(db_err)?;
    tx.commit().await.map_err(db_err)?;
    let stale = account.as_ref().is_some_and(|(_, status, synced)| {
        status == "active" && synced.is_none_or(|t| t < OffsetDateTime::now_utc() - STALE_AFTER)
    });
    if refresh
        && stale
        && app.is_some()
        && let Err(e) = list_installations(db, env, settings, scope).await
    {
        tracing::debug!(error = %e, "GitHub installations could not be listed again");
    }
    let mut tx = db.scoped(scope).await?;
    let account: Option<AccountInfo> = sqlx::query_as("SELECT login, status, synced_at FROM github_accounts")
        .fetch_optional(&mut *tx)
        .await
        .map_err(db_err)?
        .map(|(login, status, synced_at)| AccountInfo {
            login,
            status,
            synced_at,
        });
    let rows: Vec<(i64, String, String, String, i32, bool)> = sqlx::query_as(
        "SELECT installation_id, account_login, account_type, repository_selection,
                cardinality(repository_ids), suspended
         FROM github_installations ORDER BY account_type DESC, account_login",
    )
    .fetch_all(&mut *tx)
    .await
    .map_err(db_err)?;
    tx.commit().await.map_err(db_err)?;
    Ok(Status {
        app,
        account,
        installations: rows
            .into_iter()
            .map(|(id, login, kind, selection, n, suspended)| Installation {
                settings_url: settings_url(settings, &kind, &login, id),
                installation_id: id,
                account_login: login,
                account_type: kind,
                repository_selection: selection,
                repositories: i64::from(n),
                suspended,
            })
            .collect(),
    })
}

/// The repositories the person reaches through their installations (at most 1000).
pub async fn repositories(
    db: &Db,
    env: &Envelope,
    settings: &Settings,
    scope: Scope,
) -> Result<Vec<Repository>, Error> {
    let mut tx = db.scoped(scope).await?;
    let connected: bool = sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM github_accounts)")
        .fetch_one(&mut *tx)
        .await
        .map_err(db_err)?;
    if !connected {
        return Err(Failure::NotConnected.into());
    }
    let installations: Vec<i64> = sqlx::query_scalar(
        "SELECT installation_id FROM github_installations WHERE NOT suspended ORDER BY account_login",
    )
    .fetch_all(&mut *tx)
    .await
    .map_err(db_err)?;
    tx.commit().await.map_err(db_err)?;
    let mut out = Vec::new();
    'outer: for id in installations {
        let mut page = 1;
        loop {
            let r = get(
                db,
                env,
                settings,
                scope,
                &format!("/user/installations/{id}/repositories?per_page=100&page={page}"),
            )
            .await?;
            let repos = r["repositories"].as_array().cloned().unwrap_or_default();
            out.extend(repos.iter().filter_map(repository));
            if out.len() >= 1000 {
                break 'outer;
            }
            if repos.len() < 100 {
                break;
            }
            page += 1;
        }
    }
    out.sort_by_key(|r| r.full_name.to_lowercase());
    out.dedup_by_key(|r| r.id);
    Ok(out)
}

/// Removes the person's connection; the token is revoked at GitHub first (best effort).
pub async fn disconnect(db: &Db, env: &Envelope, settings: &Settings, scope: Scope) -> Result<(), Error> {
    let mut tx = db.scoped(scope).await?;
    let row: Option<AccountRow> = sqlx::query_as(
        "SELECT id, status, key_version, wrapped_dek, ciphertext, access_expires_at FROM github_accounts FOR UPDATE",
    )
    .fetch_optional(&mut *tx)
    .await
    .map_err(db_err)?;
    let Some(row) = row else {
        return Err(Error::not_found());
    };
    if let (Ok(tokens), Ok(app)) = (open_tokens(env, scope, &row), app::load(&mut tx, env).await) {
        let body = json!({ "access_token": tokens.access_token });
        let path = format!("/applications/{}/token", http::enc(&app.client_id));
        match http::api(
            settings,
            http::delete(),
            &path,
            Auth::Basic(&app.client_id, &app.secrets.client_secret),
            Some(&body),
        )
        .await
        {
            Ok(r) if r.ok() || r.status == 404 || r.status == 422 => {}
            _ => tracing::warn!("GitHub token could not be revoked; it expires by itself"),
        }
    }
    sqlx::query("DELETE FROM github_accounts WHERE id = $1")
        .bind(row.id)
        .execute(&mut *tx)
        .await
        .map_err(db_err)?;
    audit(
        &mut tx,
        AuditEntry {
            tenant_id: Some(scope.tenant_id),
            actor_type: "user",
            actor_id: Some(scope.user_id),
            target_type: Some("github_account"),
            ..AuditEntry::new("github.disconnected", "success")
        },
    )
    .await?;
    tx.commit().await.map_err(db_err)?;
    Ok(())
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    #[test]
    fn token_answers_are_read_and_refusals_named() {
        let g = granted(
            &json!({ "access_token": "ghu_x", "expires_in": 28800, "refresh_token": "ghr_y",
                                 "refresh_token_expires_in": 15897600, "token_type": "bearer", "scope": "" }),
        )
        .unwrap();
        assert_eq!(g.tokens.refresh_token.as_deref(), Some("ghr_y"));
        assert!(g.expires_at.is_some());
        let forever = granted(&json!({ "access_token": "ghu_x", "token_type": "bearer" })).unwrap();
        assert!(forever.expires_at.is_none());
        assert_eq!(
            granted(&json!({ "error": "bad_refresh_token" })).err(),
            Some(Failure::NeedsReconnect)
        );
        assert_eq!(
            granted(&json!({ "error": "bad_verification_code" })).err(),
            Some(Failure::Expired)
        );
        assert_eq!(granted(&json!({})).err(), Some(Failure::InvalidResponse));
    }

    #[test]
    fn repositories_are_read_carefully() {
        let r = repository(&json!({ "id": 7, "full_name": "octo/hello", "private": false, "default_branch": "trunk",
                                    "html_url": "https://github.com/octo/hello", "permissions": { "push": true } }))
        .unwrap();
        assert_eq!(r.default_branch, "trunk");
        assert!(r.can_push);
        assert!(repository(&json!({ "id": 7, "full_name": "../etc" })).is_none());
        assert!(repository(&json!({ "full_name": "octo/hello" })).is_none());
    }
}
