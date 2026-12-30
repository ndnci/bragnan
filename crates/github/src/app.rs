//! The instance's GitHub App (ADR-0078): registered from a manifest by an administrator, its
//! secrets sealed by the vault, one per instance.

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use bragnan_core::error::{Error, ErrorKind};
use bragnan_core::token;
use bragnan_db::{AuditEntry, Db, Scope, Tx, audit, db_err, tries};
use bragnan_vault::{Envelope, Sealed};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use time::OffsetDateTime;
use uuid::Uuid;
use zeroize::{Zeroize, ZeroizeOnDrop, Zeroizing};

use crate::http::{self, Auth};
use crate::{
    APP_PURPOSE, Failure, MANIFEST_CALLBACK_PATH, SETUP_PATH, Settings, WEBHOOK_PATH, jwt, valid_login,
};

const MANIFEST_TTL: time::Duration = time::Duration::hours(1);
const MAX_OPEN_ATTEMPTS: i64 = 10;
/// GitHub refuses longer app names.
pub const MAX_NAME: usize = 34;
const STATE_PREFIX: &str = "bgh_";

/// Who owns the app on GitHub.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Owner {
    /// The administrator's own GitHub account.
    Personal,
    /// An organization the administrator manages.
    Organization(String),
}

/// The app as members see it: never its secrets.
#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
#[schema(as = GithubApp)]
pub struct AppInfo {
    pub name: String,
    pub slug: String,
    /// The account or organization that owns the app.
    pub owner_login: String,
    pub owner_type: String,
    /// The app's page on GitHub (its settings, for the owner).
    pub html_url: String,
    /// Where a person installs the app on an account or organization.
    pub install_url: String,
    /// Whether GitHub sends events to this instance.
    pub webhooks: bool,
    #[serde(with = "time::serde::rfc3339")]
    #[schema(value_type = String, format = DateTime)]
    pub created_at: OffsetDateTime,
}

#[derive(Serialize, Deserialize, Zeroize, ZeroizeOnDrop)]
pub(crate) struct AppSecrets {
    pub client_secret: String,
    pub webhook_secret: Option<String>,
    pub pem: String,
}

/// The app with its secrets opened, for one request.
pub(crate) struct Loaded {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub app_id: i64,
    pub client_id: String,
    pub secrets: AppSecrets,
}

#[derive(sqlx::FromRow)]
struct Row {
    id: Uuid,
    tenant_id: Uuid,
    app_id: i64,
    slug: String,
    name: String,
    client_id: String,
    owner_login: String,
    owner_type: String,
    html_url: String,
    webhooks: bool,
    key_version: i32,
    wrapped_dek: Vec<u8>,
    ciphertext: Vec<u8>,
    created_at: OffsetDateTime,
}

impl Row {
    fn info(&self, settings: &Settings) -> AppInfo {
        AppInfo {
            name: self.name.clone(),
            slug: self.slug.clone(),
            owner_login: self.owner_login.clone(),
            owner_type: self.owner_type.clone(),
            html_url: self.html_url.clone(),
            install_url: install_url(settings, &self.slug),
            webhooks: self.webhooks,
            created_at: self.created_at,
        }
    }

    fn open(&self, env: &Envelope) -> Result<Loaded, Error> {
        let plain = env.open(
            self.tenant_id,
            self.id,
            APP_PURPOSE,
            &Sealed {
                key_version: self.key_version as u32,
                wrapped_dek: self.wrapped_dek.clone(),
                ciphertext: self.ciphertext.clone(),
            },
        )?;
        let secrets: AppSecrets = serde_json::from_slice(&plain)
            .map_err(|_| Error::new(ErrorKind::Internal, "The GitHub App could not be decrypted."))?;
        Ok(Loaded {
            id: self.id,
            tenant_id: self.tenant_id,
            app_id: self.app_id,
            client_id: self.client_id.clone(),
            secrets,
        })
    }
}

const COLUMNS: &str =
    "id, tenant_id, app_id, slug, name, client_id, owner_login, owner_type, html_url, webhooks,
                       key_version, wrapped_dek, ciphertext, created_at";

pub fn install_url(settings: &Settings, slug: &str) -> String {
    format!("{}/apps/{}/installations/new", settings.web_url, http::enc(slug))
}

/// The name proposed for a new app: `Bragnan <host>`, cut to GitHub's limit.
pub fn default_name(settings: &Settings) -> String {
    let host = url::Url::parse(&settings.public_url)
        .ok()
        .and_then(|u| u.host_str().map(str::to_owned))
        .unwrap_or_default();
    let name = format!("Bragnan {host}");
    name.chars()
        .take(MAX_NAME)
        .collect::<String>()
        .trim_end()
        .to_owned()
}

/// A name GitHub accepts for an app: printable, 34 characters at most.
pub fn valid_name(name: &str) -> bool {
    let n = name.trim();
    !n.is_empty() && n.chars().count() <= MAX_NAME && n.chars().all(|c| !c.is_control()) && n == name
}

/// The manifest posted to GitHub: the least the app needs (ADR-0078).
pub fn manifest(settings: &Settings, name: &str) -> Value {
    let base = &settings.public_url;
    let webhooks = settings.webhooks_blocked().is_none();
    json!({
        "name": name,
        "url": base,
        "description": "A personal AI on your own infrastructure: reads repositories, proposes changes as pull requests and keeps its apps here.",
        "public": true,
        "redirect_url": format!("{base}{MANIFEST_CALLBACK_PATH}"),
        "callback_urls": [settings.callback_url()],
        "setup_url": format!("{base}{SETUP_PATH}"),
        "setup_on_update": true,
        "request_oauth_on_install": false,
        "hook_attributes": { "url": format!("{base}{WEBHOOK_PATH}"), "active": webhooks },
        "default_permissions": {
            "metadata": "read",
            "contents": "write",
            "pull_requests": "write",
            "issues": "write",
        },
        "default_events": ["push", "pull_request", "issues", "issue_comment"],
    })
}

/// The page that hands the manifest to GitHub, with the policy it must be served with.
pub struct ManifestPage {
    pub html: String,
    pub content_security_policy: String,
}

fn escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
}

fn page(settings: &Settings, action: &str, manifest: &Value, locale: &str) -> ManifestPage {
    let t = bragnan_notify::text::texts(locale);
    let nonce = STANDARD.encode(token::random_bytes::<18>());
    let lang = bragnan_core::locale::supported(locale);
    let dir = bragnan_core::locale::direction(lang);
    let html = format!(
        r#"<!DOCTYPE html>
<html lang="{lang}" dir="{dir}"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width, initial-scale=1">
<meta name="referrer" content="no-referrer"><title>{title}</title>
<style>body{{font-family:system-ui,sans-serif;background:#0b0d12;color:#e8eaf0;display:grid;place-items:center;min-height:100vh;margin:0}}
main{{max-width:28rem;padding:2rem;text-align:center}}button{{font:inherit;padding:.6rem 1.2rem;border-radius:.6rem;border:0;background:#e8eaf0;color:#0b0d12;cursor:pointer}}
a{{color:#9fb3ff}}p{{line-height:1.5}}</style></head>
<body><main><h1>{title}</h1><p>{body}</p>
<form id="manifest" method="post" action="{action}"><input type="hidden" name="manifest" value="{manifest}"><button type="submit">{cont}</button></form>
<p><a href="{back}">{back_label}</a></p></main>
<script nonce="{nonce}">document.getElementById("manifest").submit();</script></body></html>"#,
        title = escape(t.github_page_title),
        body = escape(t.github_page_body),
        action = escape(action),
        manifest = escape(&manifest.to_string()),
        cont = escape(t.github_page_continue),
        back = escape(&format!(
            "{}{}#github=back",
            settings.public_url,
            bragnan_core::app_links::section("githubApp").unwrap_or("/")
        )),
        back_label = escape(t.github_page_back),
    );
    let github = url::Url::parse(&settings.web_url)
        .map(|u| u.origin().ascii_serialization())
        .unwrap_or_else(|_| "https://github.com".into());
    ManifestPage {
        html,
        content_security_policy: format!(
            "default-src 'none'; style-src 'unsafe-inline'; script-src 'nonce-{nonce}'; form-action {github}; base-uri 'none'; frame-ancestors 'none'"
        ),
    }
}

/// Records a single-use attempt and returns the page that posts the manifest to GitHub. For an
/// instance administrator (the caller checks it; only administrators can store the result).
pub async fn begin_manifest(
    db: &Db,
    settings: &Settings,
    scope: Scope,
    owner: Owner,
    name: &str,
    locale: &str,
) -> Result<ManifestPage, Error> {
    let mut errors = Vec::new();
    if !valid_name(name) {
        errors.push(bragnan_core::error::FieldError {
            field: "name".into(),
            code: "invalid".into(),
        });
    }
    if let Owner::Organization(org) = &owner
        && !valid_login(org)
    {
        errors.push(bragnan_core::error::FieldError {
            field: "organization".into(),
            code: "invalid".into(),
        });
    }
    if !errors.is_empty() {
        return Err(Error::validation(errors));
    }
    let mut tx = db.scoped(scope).await?;
    if row(&mut tx).await?.is_some() {
        return Err(Error::new(
            ErrorKind::Conflict,
            "This instance already has a GitHub App.",
        ));
    }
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
            "Too many GitHub steps in progress. Try again in a few minutes.",
        ));
    }
    let state = token::issue(STATE_PREFIX);
    let owner_json = match &owner {
        Owner::Personal => json!({ "type": "personal" }),
        Owner::Organization(o) => json!({ "type": "organization", "login": o }),
    };
    sqlx::query(
        "INSERT INTO github_attempts (id, tenant_id, user_id, kind, state_hash, context, expires_at)
         VALUES ($1, $2, $3, 'manifest', $4, $5, $6)",
    )
    .bind(bragnan_core::ids::new_id())
    .bind(scope.tenant_id)
    .bind(scope.user_id)
    .bind(&state.hash)
    .bind(sqlx::types::Json(json!({ "owner": owner_json, "name": name })))
    .bind(OffsetDateTime::now_utc() + MANIFEST_TTL)
    .execute(&mut *tx)
    .await
    .map_err(db_err)?;
    tx.commit().await.map_err(db_err)?;

    let path = match &owner {
        Owner::Personal => "/settings/apps/new".to_owned(),
        Owner::Organization(o) => format!("/organizations/{}/settings/apps/new", http::enc(o)),
    };
    let action = format!(
        "{}{path}?state={}",
        settings.web_url,
        http::enc(state.plaintext.expose())
    );
    Ok(page(settings, &action, &manifest(settings, name), locale))
}

/// What GitHub answers when the code is exchanged (only the fields Bragnan keeps).
struct Conversion {
    app_id: i64,
    slug: String,
    name: String,
    client_id: String,
    owner_login: String,
    owner_type: String,
    html_url: String,
    secrets: AppSecrets,
}

fn conversion(body: &Value) -> Result<Conversion, Failure> {
    let s = |k: &str| {
        body[k]
            .as_str()
            .map(str::to_owned)
            .ok_or(Failure::InvalidResponse)
    };
    let c = Conversion {
        app_id: body["id"]
            .as_i64()
            .filter(|i| *i > 0)
            .ok_or(Failure::InvalidResponse)?,
        slug: s("slug")?,
        name: s("name")?,
        client_id: s("client_id")?,
        owner_login: body["owner"]["login"]
            .as_str()
            .ok_or(Failure::InvalidResponse)?
            .to_owned(),
        owner_type: body["owner"]["type"].as_str().unwrap_or("User").to_owned(),
        html_url: s("html_url")?,
        secrets: AppSecrets {
            client_secret: s("client_secret")?,
            webhook_secret: body["webhook_secret"].as_str().map(str::to_owned),
            pem: s("pem")?,
        },
    };
    let slug_ok = !c.slug.is_empty()
        && c.slug.len() <= 100
        && c.slug
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_');
    let client_ok = !c.client_id.is_empty()
        && c.client_id.len() <= 100
        && c.client_id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'));
    if !slug_ok
        || !client_ok
        || !valid_login(&c.owner_login)
        || c.name.is_empty()
        || c.name.chars().count() > 100
        || !c.html_url.starts_with("http")
        || c.html_url.len() > 300
    {
        return Err(Failure::InvalidResponse);
    }
    // The key must be usable before anything is stored.
    jwt::key(&c.secrets.pem)?;
    Ok(c)
}

/// GitHub came back with the code: the attempt is consumed first, the code exchanged within the
/// hour GitHub allows, the app stored with its secrets sealed. Administrators only (RLS).
pub async fn complete_manifest(
    db: &Db,
    env: &Envelope,
    settings: &Settings,
    scope: Scope,
    code: &str,
    state: &str,
) -> Result<AppInfo, Error> {
    let hash = token::hash_token(state);
    let mut tx = db.scoped(scope).await?;
    let attempt: Option<Uuid> = sqlx::query_scalar(
        "UPDATE github_attempts SET consumed_at = now()
         WHERE state_hash = $1 AND kind = 'manifest' AND consumed_at IS NULL AND expires_at > now()
         RETURNING id",
    )
    .bind(&hash)
    .fetch_optional(&mut *tx)
    .await
    .map_err(db_err)?;
    tx.commit().await.map_err(db_err)?;
    if attempt.is_none() {
        return Err(Failure::Expired.into());
    }
    if code.is_empty()
        || code.len() > 100
        || !code
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
    {
        return Err(Failure::Expired.into());
    }
    let reply = http::api(
        settings,
        http::post(),
        &format!("/app-manifests/{}/conversions", http::enc(code)),
        Auth::None,
        None,
    )
    .await?;
    if reply.status == 404 || reply.status == 422 {
        return Err(Failure::Expired.into());
    }
    let body = reply.checked()?;
    let c = conversion(&body)?;

    let id = bragnan_core::ids::new_id();
    let plain = Zeroizing::new(serde_json::to_vec(&c.secrets).map_err(Error::internal)?);
    let sealed = env.seal(scope.tenant_id, id, APP_PURPOSE, &plain)?;
    let webhooks = settings.webhooks_blocked().is_none() && c.secrets.webhook_secret.is_some();
    let mut tx = db.scoped(scope).await?;
    let r = sqlx::query(
        "INSERT INTO github_apps (id, tenant_id, app_id, slug, name, client_id, owner_login, owner_type, html_url,
                                  webhooks, key_version, wrapped_dek, ciphertext, created_by, hook_url)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $15)
         ON CONFLICT (tenant_id) DO NOTHING",
    )
    .bind(id)
    .bind(scope.tenant_id)
    .bind(c.app_id)
    .bind(&c.slug)
    .bind(&c.name)
    .bind(&c.client_id)
    .bind(&c.owner_login)
    .bind(&c.owner_type)
    .bind(&c.html_url)
    .bind(webhooks)
    .bind(sealed.key_version as i32)
    .bind(&sealed.wrapped_dek)
    .bind(&sealed.ciphertext)
    .bind(scope.user_id)
    .bind(settings.hook_url())
    .execute(&mut *tx)
    .await
    .map_err(|e| match e {
        // Row-level security: only administrators store the app.
        sqlx::Error::Database(d) if d.code().as_deref() == Some("42501") => Error::forbidden(),
        e => db_err(e),
    })?;
    if r.rows_affected() == 0 {
        return Err(Error::new(
            ErrorKind::Conflict,
            "This instance already has a GitHub App.",
        ));
    }
    audit(
        &mut tx,
        AuditEntry {
            tenant_id: Some(scope.tenant_id),
            actor_type: "user",
            actor_id: Some(scope.user_id),
            target_type: Some("github_app"),
            target_id: Some(c.app_id.to_string()),
            metadata: json!({ "slug": c.slug, "owner": c.owner_login }),
            ..AuditEntry::new("github.app_created", "success")
        },
    )
    .await?;
    let row = row(&mut tx).await?.ok_or_else(Error::not_found)?;
    tx.commit().await.map_err(db_err)?;
    tracing::info!(app = c.app_id, "GitHub App registered from its manifest");
    Ok(row.info(settings))
}

async fn row(tx: &mut Tx) -> Result<Option<Row>, Error> {
    sqlx::query_as(sqlx::AssertSqlSafe(format!("SELECT {COLUMNS} FROM github_apps")))
        .fetch_optional(&mut **tx)
        .await
        .map_err(db_err)
}

/// The instance's app, if an administrator set one up.
pub async fn get(tx: &mut Tx, settings: &Settings) -> Result<Option<AppInfo>, Error> {
    Ok(row(tx).await?.map(|r| r.info(settings)))
}

/// The app with its secrets, in a person's scope.
pub(crate) async fn load(tx: &mut Tx, env: &Envelope) -> Result<Loaded, Error> {
    let r = row(tx).await?.ok_or(Failure::NotConfigured)?;
    r.open(env)
}

/// The app GitHub's numeric id names, with its secrets (system path: webhooks).
pub(crate) async fn load_by_app_id(
    pool: &sqlx::PgPool,
    env: &Envelope,
    app_id: i64,
) -> Result<Option<Loaded>, Error> {
    let r: Option<Row> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {COLUMNS} FROM github_apps WHERE app_id = $1"
    )))
    .bind(app_id)
    .fetch_optional(pool)
    .await
    .map_err(db_err)?;
    r.map(|r| r.open(env)).transpose()
}

/// Asks GitHub who the app is, with a token signed by its key: proves the key and the app still
/// work. Administrators.
pub async fn test(db: &Db, env: &Envelope, settings: &Settings, scope: Scope) -> Result<(), Failure> {
    let mut tx = db.scoped(scope).await.map_err(|_| Failure::Unreachable)?;
    let app = load(&mut tx, env).await.map_err(|_| Failure::NotConfigured)?;
    drop(tx);
    let jwt = jwt::app_token(&app.secrets.pem, &app.client_id, OffsetDateTime::now_utc())?;
    let body = http::api(settings, http::get(), "/app", Auth::Bearer(&jwt), None)
        .await?
        .checked()?;
    if body["id"].as_i64() != Some(app.app_id) {
        return Err(Failure::InvalidResponse);
    }
    Ok(())
}

/// Gives GitHub the address of this instance for its calls, when another domain became the main one (ADR-0265): the one
/// thing of an app that GitHub lets the app change by itself. Limited tries, then the screen of the domains says it.
pub async fn keep_hook(pool: &sqlx::PgPool, env: &Envelope, settings: &Settings) -> Result<(), Error> {
    if settings.webhooks_blocked().is_some() {
        return Ok(());
    }
    let url = settings.hook_url();
    let late: Option<Row> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {COLUMNS} FROM github_apps WHERE webhooks AND hook_url IS DISTINCT FROM $1"
    )))
    .bind(&url)
    .fetch_optional(pool)
    .await
    .map_err(db_err)?;
    let Some(row) = late else { return Ok(()) };
    let key = format!("github_hook:{}", row.app_id);
    if !tries::may(pool, &key).await? {
        return Ok(());
    }
    let app = row.open(env)?;
    let given: Result<Value, Failure> = async {
        let jwt = jwt::app_token(&app.secrets.pem, &app.client_id, OffsetDateTime::now_utc())?;
        http::api(
            settings,
            http::patch(),
            "/app/hook/config",
            Auth::Bearer(&jwt),
            Some(&json!({ "url": url })),
        )
        .await?
        .checked()
    }
    .await;
    if let Err(e) = given {
        let e = Error::from(e);
        tries::failed(pool, &key, &e.message, tries::PATIENT).await?;
        return Err(e);
    }
    sqlx::query("UPDATE github_apps SET hook_url = $2 WHERE id = $1")
        .bind(row.id)
        .bind(&url)
        .execute(pool)
        .await
        .map_err(db_err)?;
    tries::worked(pool, &key).await
}

/// Removes the app from Bragnan, with every person's connection to it. It stays on GitHub until
/// its owner deletes it there. Administrators only (RLS).
pub async fn remove(db: &Db, scope: Scope) -> Result<(), Error> {
    let mut tx = db.scoped(scope).await?;
    let gone: Option<i64> = sqlx::query_scalar("DELETE FROM github_apps RETURNING app_id")
        .fetch_optional(&mut *tx)
        .await
        .map_err(db_err)?;
    let Some(app_id) = gone else {
        return Err(Error::not_found());
    };
    audit(
        &mut tx,
        AuditEntry {
            tenant_id: Some(scope.tenant_id),
            actor_type: "user",
            actor_id: Some(scope.user_id),
            target_type: Some("github_app"),
            target_id: Some(app_id.to_string()),
            ..AuditEntry::new("github.app_removed", "success")
        },
    )
    .await?;
    tx.commit().await.map_err(db_err)?;
    Ok(())
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use std::sync::Arc;

    use super::*;

    fn settings(public: &str) -> Settings {
        Settings {
            web_url: "https://github.com".into(),
            api_url: "https://api.github.com".into(),
            public_url: public.into(),
            private_origins: Arc::new(Vec::new()),
        }
    }

    #[test]
    fn the_manifest_asks_the_least_and_points_back_here() {
        let s = settings("https://bragnan.example.org");
        let m = manifest(&s, "Bragnan example");
        assert_eq!(
            m["redirect_url"],
            "https://bragnan.example.org/api/v1/github/manifest/callback"
        );
        assert_eq!(
            m["callback_urls"][0],
            "https://bragnan.example.org/api/v1/github/callback"
        );
        assert_eq!(m["setup_url"], "https://bragnan.example.org/api/v1/github/setup");
        assert_eq!(m["hook_attributes"]["active"], true);
        assert_eq!(m["public"], true);
        let perms = m["default_permissions"].as_object().unwrap();
        assert_eq!(perms.len(), 4);
        assert!(
            perms.get("administration").is_none(),
            "never the administration permission"
        );
        assert_eq!(perms["metadata"], "read");
        let local = manifest(&settings("http://localhost:3000"), "Bragnan local");
        assert_eq!(local["hook_attributes"]["active"], false);
    }

    #[test]
    fn names_fit_github() {
        let s = settings("https://a-very-long-subdomain.of.some.example.org");
        let name = default_name(&s);
        assert!(name.chars().count() <= MAX_NAME, "{name}");
        assert!(valid_name(&name));
        assert!(!valid_name(""));
        assert!(!valid_name(" padded"));
        assert!(!valid_name(&"x".repeat(35)));
        assert!(!valid_name("bad\nname"));
    }

    #[test]
    fn the_page_escapes_the_manifest_and_only_posts_to_github() {
        let s = settings("https://bragnan.example.org");
        let m = json!({ "name": "\"><script>alert(1)</script>" });
        let p = page(&s, "https://github.com/settings/apps/new?state=x&y", &m, "fr");
        assert!(!p.html.contains("<script>alert"));
        assert!(p.html.contains("&quot;&gt;&lt;script&gt;"));
        assert!(
            p.html
                .contains("action=\"https://github.com/settings/apps/new?state=x&amp;y\"")
        );
        assert!(p.html.contains("lang=\"fr\""));
        assert!(
            p.content_security_policy
                .contains("form-action https://github.com;")
        );
        assert!(p.content_security_policy.contains("frame-ancestors 'none'"));
        let nonce = p
            .content_security_policy
            .split("'nonce-")
            .nth(1)
            .and_then(|r| r.split('\'').next())
            .unwrap();
        assert!(p.html.contains(&format!("<script nonce=\"{nonce}\">")));
    }

    #[test]
    fn a_conversion_missing_anything_is_refused() {
        let body = json!({ "id": 1, "slug": "bragnan-x", "name": "Bragnan x", "client_id": "Iv1.abc",
                           "owner": { "login": "octo", "type": "User" }, "html_url": "https://github.com/apps/bragnan-x",
                           "client_secret": "s", "webhook_secret": "w", "pem": "not a key" });
        assert_eq!(conversion(&body).err(), Some(Failure::InvalidResponse));
        let mut no_id = body.clone();
        no_id["id"] = json!(null);
        assert_eq!(conversion(&no_id).err(), Some(Failure::InvalidResponse));
    }
}
