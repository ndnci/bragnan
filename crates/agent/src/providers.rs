//! Configured model providers (table `model_providers`). Personal providers belong to one user;
//! shared ones (owner NULL) are managed by instance administrators and usable by everyone in the
//! tenant. API keys are envelope-encrypted; only a 4-character hint is ever shown again.
//! An administrator can share a provider of theirs, or take a shared one back as their own.
//!
//! One shared provider may be **managed**: the host of the instance supplies it through settings
//! (ADR-0050). It is written on the system path by [`ensure_managed`] and nobody edits or removes
//! it from inside the instance.

use bragnan_core::access::Capability;
use bragnan_core::config::{ManagedProfileModels, ManagedProviderConfig, Mode};
use bragnan_core::error::{Error, ErrorKind, FieldError};
use bragnan_core::ids::new_id;
use bragnan_db::{AuditEntry, Db, Scope, Tx, audit, db_err, sqlx};
use bragnan_identity::preferences::Preferences;
use bragnan_net::way_out::Out;
use bragnan_providers::{Mask, ModelInfo, ModelUse, ProviderConfig, ProviderKind};
use bragnan_vault::{Envelope, Sealed};
use serde::Serialize;
use serde_json::Value;
use time::OffsetDateTime;
use uuid::Uuid;
use zeroize::Zeroizing;

pub const KEY_PURPOSE: &str = "provider.key";

#[derive(Debug, Clone, Serialize, sqlx::FromRow)]
pub struct ProviderRow {
    pub id: Uuid,
    pub owner_user_id: Option<Uuid>,
    pub kind: String,
    pub label: String,
    pub base_url: Option<String>,
    pub allow_private: bool,
    pub key_hint: Option<String>,
    pub has_key: bool,
    pub default_model: Option<String>,
    pub enabled: bool,
    pub is_default: bool,
    /// Supplied by the host of the instance: read-only here.
    pub managed: bool,
    /// The host's model per profile and its light model (managed provider only).
    pub profile_models: Option<Value>,
    pub models: Option<Value>,
    #[serde(with = "time::serde::rfc3339::option")]
    pub models_fetched_at: Option<OffsetDateTime>,
    #[serde(with = "time::serde::rfc3339")]
    pub created_at: OffsetDateTime,
    /// The sign-in it answers through instead of a key (a ChatGPT plan, ADR-0070).
    pub oauth_connection_id: Option<Uuid>,
    /// Personal data is taken out of what is sent to it, for everyone who uses it (ADR-0197).
    pub mask_personal: bool,
    /// OpenRouter is told that its requests come from Bragnan (ADR-0240).
    pub names_app: bool,
}

impl ProviderRow {
    /// The models of its last test, each with what it is for and how much it can be asked to think.
    pub fn listed(&self) -> Vec<ModelInfo> {
        let kind = ProviderKind::parse(&self.kind);
        self.models
            .as_ref()
            .and_then(|m| serde_json::from_value::<Vec<ModelInfo>>(m.clone()).ok())
            .unwrap_or_default()
            .into_iter()
            .map(|m| ModelInfo {
                uses: m.uses(),
                thinking: m
                    .thinking
                    .clone()
                    .or_else(|| bragnan_providers::thinking::by_name(kind?, &m.id)),
                ..m
            })
            .collect()
    }

    /// The tokens one of its models takes at once, when its list says it.
    pub fn window(&self, model: &str) -> Option<u64> {
        self.listed()
            .into_iter()
            .find(|m| m.id == model)
            .and_then(|m| m.context_window)
    }

    /// What can be asked of one of its models about thinking, as far as is known (ADR-0170). A list kept from before it
    /// was read there says it of no model: both can be asked then, and the request reads the list again.
    pub fn can_think(&self, model: &str) -> Option<bragnan_providers::CanThink> {
        let kind = ProviderKind::parse(&self.kind)?;
        let listed = self.listed();
        if kind.lists_thinking() && listed.iter().all(|m| m.thinking.is_none()) {
            return Some(bragnan_providers::CanThink {
                quick: true,
                deep: true,
            });
        }
        listed
            .into_iter()
            .find(|m| m.id == model)
            .and_then(|m| m.thinking)
            .or_else(|| bragnan_providers::thinking::by_name(kind, model))
            .map(|t| t.can())
    }

    /// Its listed models for one use, those that are about to end last: the first may be picked for someone.
    pub fn listed_for(&self, wanted: ModelUse) -> Vec<String> {
        let today = OffsetDateTime::now_utc().date();
        let mut listed = self.listed();
        listed.retain(|m| m.uses.contains(&wanted));
        listed.sort_by_key(|m| crate::model_ends::ending(m, today));
        listed.into_iter().map(|m| m.id).collect()
    }

    /// It answers messages: some services only create, and this server may only have models that do.
    pub fn thinks(&self) -> bool {
        ProviderKind::parse(&self.kind).is_some_and(|k| k.capabilities().chat)
            && (!self.built_in() || self.default_model.is_some())
    }

    /// The models of this server (ADR-0087): Bragnan writes it from what is installed.
    pub fn built_in(&self) -> bool {
        ProviderKind::parse(&self.kind).is_some_and(ProviderKind::built_in)
    }

    /// Nobody edits or removes it from inside the instance, but for the default.
    pub fn fixed(&self) -> bool {
        self.managed || self.built_in()
    }
}

const COLUMNS: &str =
    "id, owner_user_id, kind, label, base_url, allow_private, key_hint, ciphertext IS NOT NULL AS has_key,
     default_model, enabled, is_default, managed, profile_models, models, models_fetched_at, created_at,
     oauth_connection_id, mask_personal, names_app";

#[derive(Debug, Default)]
pub struct NewProvider {
    pub kind: String,
    pub label: Option<String>,
    pub base_url: Option<String>,
    pub api_key: Option<Zeroizing<String>>,
    pub default_model: Option<String>,
    /// Shared with the whole instance (administrators only).
    pub shared: bool,
    /// Allow private/loopback destinations (administrators only, shared providers).
    pub allow_private: bool,
    /// OpenRouter is told that its requests come from Bragnan (ADR-0240); yes when nothing is said.
    pub names_app: Option<bool>,
}

#[derive(Debug, Default)]
pub struct ProviderUpdate {
    pub label: Option<String>,
    pub base_url: Option<Option<String>>,
    pub api_key: Option<Zeroizing<String>>,
    pub default_model: Option<Option<String>>,
    pub enabled: Option<bool>,
    pub is_default: Option<bool>,
    /// Share with everyone, or take back as the caller's own (administrators only).
    pub shared: Option<bool>,
    /// Take personal data out of what is sent to it.
    pub mask_personal: Option<bool>,
    /// Tell OpenRouter that its requests come from Bragnan.
    pub names_app: Option<bool>,
}

/// What depends on a provider besides the administrator asking, as counts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, sqlx::FromRow)]
pub struct SharingImpact {
    /// Other people whose own models name it.
    pub people: i64,
    /// Other people who use it because they have no provider of their own.
    pub by_default: i64,
    /// Workspaces with other members whose models name it.
    pub workspaces: i64,
    /// Other people whose voice goes through it.
    pub voice: i64,
}

fn key_hint(key: &str) -> String {
    let chars: Vec<char> = key.trim().chars().collect();
    chars[chars.len().saturating_sub(4)..].iter().collect()
}

fn validate_key(key: &str) -> Result<(), Error> {
    let k = key.trim();
    if k.len() < 8 || k.len() > 512 || k.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return Err(Error::field("api_key", "invalid"));
    }
    Ok(())
}

fn validate_model(model: &str) -> Result<String, Error> {
    let m = model.trim();
    if m.is_empty() || m.len() > 200 || m.chars().any(char::is_control) {
        return Err(Error::field("default_model", "invalid"));
    }
    Ok(m.to_string())
}

fn parse_kind(kind: &str, mode: Mode) -> Result<ProviderKind, Error> {
    let k = ProviderKind::parse(kind).ok_or_else(|| Error::field("kind", "unsupported"))?;
    if k == ProviderKind::Fake && !mode.allows_fake_providers() {
        return Err(Error::field("kind", "unsupported"));
    }
    // Made by Bragnan from what is installed (ADR-0087).
    if k.built_in() {
        return Err(Error::field("kind", "unsupported"));
    }
    // A ChatGPT plan has no key: it is added by signing in (ADR-0070).
    if k == ProviderKind::Chatgpt {
        return Err(Error::field("kind", "sign_in_required"));
    }
    if k != ProviderKind::Fake
        && !bragnan_core::isolation::real_models_allowed(mode, bragnan_core::isolation::current())
    {
        return Err(Error::field("kind", "dev_vm_only"));
    }
    Ok(k)
}

/// What a service's documentation shows is often the whole address of one call: its root is before these.
const CALLS: [&str; 5] = [
    "/chat/completions",
    "/completions",
    "/responses",
    "/embeddings",
    "/models",
];

/// Whether a path ends with a version, as `/v1`.
fn after_version(path: &str) -> bool {
    path.rsplit('/')
        .next()
        .and_then(|last| last.strip_prefix('v'))
        .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
}

/// The path the calls start from, without the call itself when the address of one was pasted. `/chat` alone goes only
/// after a version (`/v1/chat`): elsewhere it may be the root of a service.
fn root_path(path: &str) -> &str {
    let call = path.trim_end_matches('/');
    if let Some(root) = CALLS.iter().find_map(|end| call.strip_suffix(end)) {
        return root;
    }
    match call.strip_suffix("/chat") {
        Some(root) if after_version(root) => root,
        _ => path,
    }
}

fn validate_base_url(kind: ProviderKind, url: Option<&str>) -> Result<Option<String>, Error> {
    match url.map(str::trim).filter(|u| !u.is_empty()) {
        None if kind == ProviderKind::OpenaiCompatible => Err(Error::field("base_url", "required")),
        None => Ok(None),
        Some(_) if !kind.custom_base_url() => Err(Error::field("base_url", "not_allowed")),
        Some(u) => {
            let mut parsed = bragnan_net::validate_url(u).map_err(|_| Error::field("base_url", "invalid"))?;
            if parsed.query().is_some() {
                return Err(Error::field("base_url", "invalid"));
            }
            let root = root_path(parsed.path()).to_owned();
            parsed.set_path(&root);
            Ok(Some(parsed.to_string()))
        }
    }
}

fn audit_entry<'a>(scope: Scope, action: &'a str, id: Uuid, meta: Value) -> AuditEntry<'a> {
    AuditEntry {
        tenant_id: Some(scope.tenant_id),
        actor_type: "user",
        actor_id: Some(scope.user_id),
        target_type: Some("model_provider"),
        target_id: Some(id.to_string()),
        metadata: meta,
        ..AuditEntry::new(action, "success")
    }
}

/// A new provider's settings, checked as [`create`] checks them, without storing anything.
struct Checked {
    kind: ProviderKind,
    base_url: Option<String>,
    key: Option<Zeroizing<String>>,
    label: String,
    default_model: Option<String>,
}

async fn check_new(tx: &mut Tx, mode: Mode, new: &NewProvider) -> Result<Checked, Error> {
    let kind = parse_kind(&new.kind, mode)?;
    let base_url = validate_base_url(kind, new.base_url.as_deref())?;
    if (new.shared || new.allow_private) && !bragnan_db::can(tx, Capability::Models).await? {
        return Err(Error::forbidden());
    }
    if new.allow_private && !new.shared {
        return Err(Error::field("allow_private", "shared_only"));
    }
    // Ollama's default endpoint is local: it only works when an administrator allows private targets.
    if kind == ProviderKind::Ollama && !new.allow_private && base_url.is_none() {
        return Err(Error::field("base_url", "local_requires_admin"));
    }
    let key = new.api_key.clone().filter(|k| !k.trim().is_empty());
    match &key {
        Some(k) => validate_key(k)?,
        None if kind.requires_key() => return Err(Error::field("api_key", "required")),
        None => {}
    }
    let label = new
        .label
        .as_deref()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .map_or_else(|| kind.label().to_string(), str::to_string);
    if label.chars().count() > 80 {
        return Err(Error::field("label", "too_long"));
    }
    let default_model = new.default_model.as_deref().map(validate_model).transpose()?;
    Ok(Checked {
        kind,
        base_url,
        key,
        label,
        default_model,
    })
}

/// The adapter configuration a new provider would have, checked as [`create`] checks it: what its
/// key is tested with before anything is stored.
pub async fn candidate(
    tx: &mut Tx,
    env: &Envelope,
    mode: Mode,
    new: &NewProvider,
) -> Result<ProviderConfig, Error> {
    let c = check_new(tx, mode, new).await?;
    Ok(ProviderConfig {
        kind: c.kind,
        base_url: c.base_url,
        api_key: c.key.map(|k| Zeroizing::new(k.trim().to_string())),
        allow_private: new.allow_private,
        token: None,
        mask: None,
        names_app: new.names_app.unwrap_or(true),
        out: way_out(tx, env, new.allow_private).await?,
    })
}

pub async fn create(
    tx: &mut Tx,
    env: &Envelope,
    scope: Scope,
    mode: Mode,
    new: NewProvider,
) -> Result<ProviderRow, Error> {
    let Checked {
        kind,
        base_url,
        key,
        label,
        default_model,
    } = check_new(tx, mode, &new).await?;
    let id = new_id();
    let sealed: Option<Sealed> = key
        .as_ref()
        .map(|k| env.seal(scope.tenant_id, id, KEY_PURPOSE, k.trim().as_bytes()))
        .transpose()?;
    let owner = if new.shared { None } else { Some(scope.user_id) };
    // The first provider to think with a user (or the instance) configures becomes the default.
    let has_default: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM model_providers WHERE is_default AND owner_user_id IS NOT DISTINCT FROM $1)",
    )
    .bind(owner)
    .fetch_one(&mut **tx)
    .await
    .map_err(db_err)?;
    let row = sqlx::query_as::<_, ProviderRow>(sqlx::AssertSqlSafe(format!(
        "INSERT INTO model_providers (id, tenant_id, owner_user_id, kind, label, base_url, allow_private,
             key_version, wrapped_dek, ciphertext, key_hint, default_model, is_default, created_by, names_app)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $15) RETURNING {COLUMNS}"
    )))
    .bind(id)
    .bind(scope.tenant_id)
    .bind(owner)
    .bind(kind.as_str())
    .bind(&label)
    .bind(base_url)
    .bind(new.allow_private)
    .bind(sealed.as_ref().map(|s| s.key_version as i32))
    .bind(sealed.as_ref().map(|s| s.wrapped_dek.clone()))
    .bind(sealed.as_ref().map(|s| s.ciphertext.clone()))
    .bind(key.as_deref().map(|k| key_hint(k)))
    .bind(default_model)
    .bind(!has_default && kind.thinks())
    .bind(scope.user_id)
    .bind(new.names_app.unwrap_or(true))
    .fetch_one(&mut **tx)
    .await
    .map_err(db_err)?;
    audit(
        tx,
        audit_entry(
            scope,
            "provider.create",
            id,
            serde_json::json!({ "kind": kind.as_str(), "shared": new.shared }),
        ),
    )
    .await?;
    Ok(row)
}

/// The provider of a ChatGPT sign-in (ADR-0070): the person's own, created on their first sign-in
/// with that account and kept for later ones. `point` moves it to a stand-in of OpenAI's API
/// (tests only: the configuration refuses it in production).
pub async fn signed_in_chatgpt(
    tx: &mut Tx,
    scope: Scope,
    connection_id: Uuid,
) -> Result<(ProviderRow, bool), Error> {
    let existing = sqlx::query_as::<_, ProviderRow>(sqlx::AssertSqlSafe(format!(
        "SELECT {COLUMNS} FROM model_providers WHERE oauth_connection_id = $1"
    )))
    .bind(connection_id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(db_err)?;
    if let Some(row) = existing {
        return Ok((row, false));
    }
    let kind = ProviderKind::Chatgpt;
    let id = new_id();
    let has_default: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM model_providers WHERE is_default AND owner_user_id = $1)",
    )
    .bind(scope.user_id)
    .fetch_one(&mut **tx)
    .await
    .map_err(db_err)?;
    let row = sqlx::query_as::<_, ProviderRow>(sqlx::AssertSqlSafe(format!(
        "INSERT INTO model_providers (id, tenant_id, owner_user_id, kind, label, is_default,
             oauth_connection_id, created_by)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $3) RETURNING {COLUMNS}"
    )))
    .bind(id)
    .bind(scope.tenant_id)
    .bind(scope.user_id)
    .bind(kind.as_str())
    .bind(kind.label())
    .bind(!has_default)
    .bind(connection_id)
    .fetch_one(&mut **tx)
    .await
    .map_err(db_err)?;
    audit(
        tx,
        audit_entry(
            scope,
            "provider.create",
            id,
            serde_json::json!({ "kind": kind.as_str(), "shared": false, "sign_in": true }),
        ),
    )
    .await?;
    Ok((row, true))
}

/// Moves a provider to a stand-in of its service (tests only: the configuration refuses moving
/// subscription services in production). [`attach_token`] then lets it reach that address.
pub async fn point_to(tx: &mut Tx, id: Uuid, base_url: &str) -> Result<(), Error> {
    sqlx::query("UPDATE model_providers SET base_url = $2 WHERE id = $1")
        .bind(id)
        .bind(format!("{}/", base_url.trim_end_matches('/')))
        .execute(&mut **tx)
        .await
        .map_err(db_err)?;
    Ok(())
}

static SIGN_IN_CLIENTS: std::sync::RwLock<Option<bragnan_oauth::Clients>> = std::sync::RwLock::new(None);

/// Sets how this process renews sign-in tokens (the egress rules of the instance's configuration),
/// again when the instance's settings change. Without it the defaults apply: the services' public
/// HTTPS addresses only.
pub fn set_sign_in_clients(clients: bragnan_oauth::Clients) {
    if let Ok(mut c) = SIGN_IN_CLIENTS.write() {
        *c = Some(clients);
    }
}

/// What [`set_sign_in_clients`] set, or the defaults.
pub fn sign_in_clients() -> bragnan_oauth::Clients {
    SIGN_IN_CLIENTS
        .read()
        .ok()
        .and_then(|c| c.clone())
        .unwrap_or_default()
}

/// Whether a subscription provider points at the stand-in of its service that the configuration
/// set (plain HTTP, which the configuration refuses in production): it may then reach it.
fn at_moved_service(cfg: &ProviderConfig, clients: &bragnan_oauth::Clients) -> bool {
    let service = match cfg.kind {
        ProviderKind::Chatgpt => &clients.subscriptions.chatgpt_api_url,
        ProviderKind::Openrouter => &clients.subscriptions.openrouter_url,
        _ => return false,
    };
    let origin = |u: &str| url::Url::parse(u).ok().map(|u| u.origin().ascii_serialization());
    let base = cfg.base_url.as_deref().unwrap_or_default();
    service.starts_with("http://") && origin(service).is_some() && origin(service) == origin(base)
}

/// Gives a provider that answers through a sign-in its token source: a fresh access token for
/// each request, renewed under the connection's lock when it expires.
pub fn attach_token(
    cfg: &mut ProviderConfig,
    row: &ProviderRow,
    db: &Db,
    env: &Envelope,
    clients: &bragnan_oauth::Clients,
    scope: Scope,
) {
    if at_moved_service(cfg, clients) {
        cfg.allow_private = true;
    }
    let Some(connection) = row.oauth_connection_id else {
        return;
    };
    let (db, env, clients) = (db.clone(), env.clone(), clients.clone());
    cfg.token = Some(std::sync::Arc::new(move || {
        let (db, env, clients) = (db.clone(), env.clone(), clients.clone());
        Box::pin(async move {
            bragnan_oauth::connections::access_token(&db, &env, &clients, scope, connection)
                .await
                .map_err(|e| {
                    let kind = if e.kind == ErrorKind::Conflict || e.kind == ErrorKind::NotFound {
                        bragnan_providers::ErrorKind::Auth
                    } else {
                        bragnan_providers::ErrorKind::Unavailable
                    };
                    bragnan_providers::ProviderError::new(kind, e.message)
                })
        })
    }));
}

/// The person's own first, then those lent to everyone; the default, then the order that was chosen (ADR-0251), then
/// the oldest.
const ORDER: &str = "owner_user_id IS NULL, is_default DESC, place NULLS LAST, created_at";

pub async fn list(tx: &mut Tx) -> Result<Vec<ProviderRow>, Error> {
    sqlx::query_as::<_, ProviderRow>(sqlx::AssertSqlSafe(format!(
        "SELECT {COLUMNS} FROM model_providers ORDER BY {ORDER}"
    )))
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)
}

pub async fn get(tx: &mut Tx, id: Uuid) -> Result<ProviderRow, Error> {
    sqlx::query_as::<_, ProviderRow>(sqlx::AssertSqlSafe(format!(
        "SELECT {COLUMNS} FROM model_providers WHERE id = $1"
    )))
    .bind(id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(db_err)?
    .ok_or_else(Error::not_found)
}

/// Why a shared provider cannot become someone's own, as a stable code.
async fn unshare_blocked(tx: &mut Tx, row: &ProviderRow) -> Result<Option<&'static str>, Error> {
    if row.managed {
        return Ok(Some("managed"));
    }
    if row.built_in() {
        return Ok(Some("built_in"));
    }
    let searching: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM instance_settings WHERE embedding_mode = 'provider' AND embedding_provider_id = $1)",
    )
    .bind(row.id)
    .fetch_one(&mut **tx)
    .await
    .map_err(db_err)?;
    if searching {
        return Ok(Some("memory_search"));
    }
    if row.allow_private && needs_private_address(row).await {
        return Ok(Some("private_address"));
    }
    Ok(None)
}

/// Whether the provider only works with private addresses allowed, which a personal provider
/// never is. An address that cannot be checked counts as private: nothing breaks silently.
async fn needs_private_address(row: &ProviderRow) -> bool {
    let kind = ProviderKind::parse(&row.kind);
    if kind == Some(ProviderKind::Fake) {
        return false; // Answers by itself: there is no address.
    }
    let default = kind.and_then(ProviderKind::default_base_url);
    let Some(url) = row.base_url.as_deref().or(default) else {
        return true;
    };
    match bragnan_net::validate_url(url) {
        Ok(url) => bragnan_net::resolve_checked(&url, bragnan_net::Policy::PublicOnly)
            .await
            .is_err(),
        Err(_) => true,
    }
}

fn cannot_unshare(code: &'static str) -> Error {
    let message = match code {
        "managed" => "This provider comes with your hosting: it stays shared.",
        "built_in" => "The models of this server are for everyone here: they stay shared.",
        "memory_search" => {
            "Memory search uses this provider. Choose another one in Administration → Memory search first."
        }
        _ => "This provider is on a private address, which only shared providers may use.",
    };
    Error {
        fields: vec![FieldError {
            field: "shared".into(),
            code: code.into(),
        }],
        ..Error::new(ErrorKind::Conflict, message)
    }
}

/// What depends on a provider and why it cannot be taken back, if so (administrators only).
pub async fn sharing_impact(tx: &mut Tx, id: Uuid) -> Result<(SharingImpact, Option<&'static str>), Error> {
    if !bragnan_db::can(tx, Capability::Models).await? {
        return Err(Error::forbidden());
    }
    let row = get(tx, id).await?;
    let impact = sqlx::query_as::<_, SharingImpact>("SELECT * FROM provider_sharing_impact($1)")
        .bind(id)
        .fetch_one(&mut **tx)
        .await
        .map_err(db_err)?;
    let blocked = if row.owner_user_id.is_none() {
        unshare_blocked(tx, &row).await?
    } else {
        None
    };
    Ok((impact, blocked))
}

/// Shares the caller's provider with everyone, or makes a shared one the caller's own. Other
/// people's models and voice settings that name it are kept: they are skipped while it is
/// personal, and work again if it is shared again.
async fn set_shared(
    tx: &mut Tx,
    scope: Scope,
    current: ProviderRow,
    shared: bool,
) -> Result<ProviderRow, Error> {
    if !bragnan_db::can(tx, Capability::Models).await? {
        return Err(Error::forbidden());
    }
    if !shared {
        // Locked against memory search choosing it at the same time.
        sqlx::query("SELECT 1 FROM model_providers WHERE id = $1 FOR UPDATE")
            .bind(current.id)
            .execute(&mut **tx)
            .await
            .map_err(db_err)?;
        if let Some(code) = unshare_blocked(tx, &current).await? {
            return Err(cannot_unshare(code));
        }
    }
    let owner = (!shared).then_some(scope.user_id);
    // One default per owner: it only takes that place where there is none.
    sqlx::query_as::<_, ProviderRow>(sqlx::AssertSqlSafe(format!(
        "UPDATE model_providers p SET owner_user_id = $2,
            allow_private = allow_private AND $2 IS NULL,
            is_default = p.thinks AND NOT EXISTS (SELECT 1 FROM model_providers o
                                     WHERE o.tenant_id = p.tenant_id AND o.is_default
                                       AND o.owner_user_id IS NOT DISTINCT FROM $2),
            place = NULL,
            updated_at = now()
         WHERE id = $1 RETURNING {COLUMNS}"
    )))
    .bind(current.id)
    .bind(owner)
    .fetch_optional(&mut **tx)
    .await
    .map_err(db_err)?
    .ok_or_else(Error::forbidden)
}

/// Puts the caller's own providers in this order, or those lent to everyone when they are named (administrators only,
/// enforced by RLS). The first that is on and answers becomes the default; one that is not named comes after them.
pub async fn arrange(tx: &mut Tx, scope: Scope, ids: &[Uuid]) -> Result<(), Error> {
    let known = list(tx).await?;
    let mut rows: Vec<&ProviderRow> = Vec::with_capacity(ids.len());
    for id in ids {
        let row = known
            .iter()
            .find(|p| p.id == *id)
            .ok_or_else(|| Error::field("ids", "unknown"))?;
        if rows.iter().any(|r| r.id == row.id) {
            return Err(Error::field("ids", "duplicate"));
        }
        if rows.first().is_some_and(|r| r.owner_user_id != row.owner_user_id) {
            return Err(Error::field("ids", "providers_mixed"));
        }
        rows.push(row);
    }
    let Some(owner) = rows.first().map(|r| r.owner_user_id) else {
        return Err(Error::field("ids", "required"));
    };
    if owner.is_none() && !bragnan_db::can(tx, Capability::Models).await? {
        return Err(Error::forbidden());
    }
    let first = rows.iter().find(|r| r.enabled && r.thinks()).map(|r| r.id);
    if first.is_some() {
        sqlx::query("UPDATE model_providers SET is_default = false WHERE is_default AND owner_user_id IS NOT DISTINCT FROM $1")
            .bind(owner)
            .execute(&mut **tx)
            .await
            .map_err(db_err)?;
    }
    sqlx::query(
        "UPDATE model_providers p SET place = array_position($1::uuid[], p.id) - 1,
                is_default = p.is_default OR p.id IS NOT DISTINCT FROM $3
          WHERE p.owner_user_id IS NOT DISTINCT FROM $2",
    )
    .bind(ids)
    .bind(owner)
    .bind(first)
    .execute(&mut **tx)
    .await
    .map_err(db_err)?;
    let entry = AuditEntry {
        tenant_id: Some(scope.tenant_id),
        actor_type: "user",
        actor_id: Some(scope.user_id),
        target_type: Some("model_provider"),
        metadata: serde_json::json!({ "shared": owner.is_none(), "count": ids.len() }),
        ..AuditEntry::new("provider.arrange", "success")
    };
    audit(tx, entry).await
}

/// Updates a provider the caller may edit (own, or shared when administrator — enforced by RLS).
pub async fn update(
    tx: &mut Tx,
    env: &Envelope,
    scope: Scope,
    id: Uuid,
    up: ProviderUpdate,
) -> Result<ProviderRow, Error> {
    let current = get(tx, id).await?;
    // The host's provider keeps the host's settings; choosing it as the default is all that is left.
    let settings_touched = up.label.is_some()
        || up.base_url.is_some()
        || up.api_key.is_some()
        || (up.default_model.is_some() && !current.built_in())
        || up.enabled.is_some()
        // The host's service may be told less; what runs on this server keeps everything here.
        || (up.mask_personal.is_some() && current.built_in());
    if current.fixed() && settings_touched {
        return Err(is_fixed(&current));
    }
    // Which installed model answers by default is an administrator's choice.
    if let Some(m) = up.default_model.as_ref().filter(|_| current.built_in())
        && !m
            .as_ref()
            .is_some_and(|m| current.listed_for(ModelUse::Chat).contains(m))
    {
        return Err(Error::field("default_model", "not_installed"));
    }
    let sharing = up.shared.filter(|s| *s != current.owner_user_id.is_none());
    // A ChatGPT plan is its owner's alone (ADR-0070).
    if sharing == Some(true) && current.kind == ProviderKind::Chatgpt.as_str() {
        return Err(Error::field("shared", "personal_only"));
    }
    let current = match sharing {
        Some(shared) => set_shared(tx, scope, current, shared).await?,
        None => current,
    };
    let kind = ProviderKind::parse(&current.kind).ok_or_else(Error::not_found)?;
    if kind == ProviderKind::Chatgpt && up.api_key.is_some() {
        return Err(Error::field("api_key", "not_allowed"));
    }
    let label = up.label.map(|l| l.trim().to_string());
    if label
        .as_deref()
        .is_some_and(|l| l.is_empty() || l.chars().count() > 80)
    {
        return Err(Error::field("label", "length"));
    }
    let base_url = up
        .base_url
        .map(|u| validate_base_url(kind, u.as_deref()))
        .transpose()?;
    let default_model = up
        .default_model
        .map(|m| m.as_deref().map(validate_model).transpose())
        .transpose()?;
    let sealed = match &up.api_key {
        Some(k) => {
            validate_key(k)?;
            Some(env.seal(scope.tenant_id, id, KEY_PURPOSE, k.trim().as_bytes())?)
        }
        None => None,
    };
    if up.is_default == Some(true) {
        if !current.thinks() {
            return Err(Error::field("is_default", "only_creates"));
        }
        sqlx::query("UPDATE model_providers SET is_default = false WHERE is_default AND owner_user_id IS NOT DISTINCT FROM $1 AND id <> $2")
            .bind(current.owner_user_id)
            .bind(id)
            .execute(&mut **tx)
            .await
            .map_err(db_err)?;
    }
    let row = sqlx::query_as::<_, ProviderRow>(sqlx::AssertSqlSafe(format!(
        "UPDATE model_providers SET
            label = coalesce($2, label),
            base_url = CASE WHEN $3 THEN $4 ELSE base_url END,
            default_model = CASE WHEN $5 THEN $6 ELSE default_model END,
            enabled = coalesce($7, enabled),
            is_default = coalesce($8, is_default),
            key_version = coalesce($9, key_version),
            wrapped_dek = coalesce($10, wrapped_dek),
            ciphertext = coalesce($11, ciphertext),
            key_hint = coalesce($12, key_hint),
            mask_personal = coalesce($13, mask_personal),
            names_app = coalesce($14, names_app),
            updated_at = now()
         WHERE id = $1 RETURNING {COLUMNS}"
    )))
    .bind(id)
    .bind(label)
    .bind(base_url.is_some())
    .bind(base_url.flatten())
    .bind(default_model.is_some())
    .bind(default_model.flatten())
    .bind(up.enabled)
    .bind(up.is_default)
    .bind(sealed.as_ref().map(|s| s.key_version as i32))
    .bind(sealed.as_ref().map(|s| s.wrapped_dek.clone()))
    .bind(sealed.as_ref().map(|s| s.ciphertext.clone()))
    .bind(up.api_key.as_deref().map(|k| key_hint(k)))
    .bind(up.mask_personal)
    .bind(up.names_app)
    .fetch_optional(&mut **tx)
    .await
    .map_err(db_err)?
    .ok_or_else(Error::forbidden)?;
    let mut meta = serde_json::json!({ "key_changed": up.api_key.is_some() });
    if let Some(shared) = sharing {
        meta["shared"] = shared.into();
    }
    if let Some(on) = up.mask_personal {
        meta["mask_personal"] = on.into();
    }
    if let Some(on) = up.names_app {
        meta["names_app"] = on.into();
    }
    audit(tx, audit_entry(scope, "provider.update", id, meta)).await?;
    Ok(row)
}

pub async fn delete(tx: &mut Tx, scope: Scope, id: Uuid) -> Result<(), Error> {
    let row = get(tx, id).await?;
    if row.fixed() {
        return Err(is_fixed(&row));
    }
    let n = sqlx::query("DELETE FROM model_providers WHERE id = $1")
        .bind(id)
        .execute(&mut **tx)
        .await
        .map_err(db_err)?
        .rows_affected();
    if n == 0 {
        return Err(Error::forbidden());
    }
    audit(
        tx,
        audit_entry(scope, "provider.delete", id, serde_json::json!({})),
    )
    .await?;
    Ok(())
}

/// (key_version, wrapped_dek, ciphertext), all NULL when no key is stored.
type SealedKey = (Option<i32>, Option<Vec<u8>>, Option<Vec<u8>>);

/// What is taken out of the conversations this person sends to a service (ADR-0197): asked for by the service's
/// settings, or by the person for every service that is not on their own network.
async fn mask(tx: &mut Tx, row: &ProviderRow) -> Result<Option<Mask>, Error> {
    if row.built_in() {
        return Ok(None);
    }
    let person: Option<(String, Option<String>, sqlx::types::Json<Preferences>)> =
        sqlx::query_as("SELECT first_name, last_name, preferences FROM users WHERE id = app_user()")
            .fetch_optional(&mut **tx)
            .await
            .map_err(db_err)?;
    let Some((first, last, preferences)) = person else {
        return Ok(row.mask_personal.then(Mask::default));
    };
    let leaves = || async { !row.allow_private || !needs_private_address(row).await };
    if !row.mask_personal && !(preferences.hide_personal && leaves().await) {
        return Ok(None);
    }
    let last = last.unwrap_or_default();
    let mut names = vec![first.trim().to_owned()];
    // Somebody with one name alone has no other to hide.
    if !last.trim().is_empty() {
        names.push(format!("{} {}", names[0], last.trim()));
        names.push(last.trim().to_owned());
    }
    Ok(Some(Mask {
        words: preferences.0.hidden_words,
        names,
    }))
}

/// The way out of the caller's requests to models (ADR-0137): never to a server of their own network, which no way
/// out leads to.
async fn way_out(tx: &mut Tx, env: &Envelope, private: bool) -> Result<Option<Out>, Error> {
    if private {
        return Ok(None);
    }
    let picked = bragnan_ways_out::pick(tx, env, bragnan_ways_out::Use::Models).await?;
    Ok(picked.map(|p| p.later()))
}

/// Decrypts the provider's settings into an adapter configuration.
pub async fn config(
    tx: &mut Tx,
    env: &Envelope,
    scope: Scope,
    id: Uuid,
) -> Result<(ProviderRow, ProviderConfig), Error> {
    let row = get(tx, id).await?;
    let kind = ProviderKind::parse(&row.kind).ok_or_else(Error::not_found)?;
    let sealed: Option<SealedKey> =
        sqlx::query_as("SELECT key_version, wrapped_dek, ciphertext FROM model_providers WHERE id = $1")
            .bind(id)
            .fetch_optional(&mut **tx)
            .await
            .map_err(db_err)?;
    let api_key = match sealed {
        Some((Some(v), Some(dek), Some(ct))) => {
            let plain = env.open(
                scope.tenant_id,
                id,
                KEY_PURPOSE,
                &Sealed {
                    key_version: v as u32,
                    wrapped_dek: dek,
                    ciphertext: ct,
                },
            )?;
            Some(Zeroizing::new(String::from_utf8(plain.to_vec()).map_err(
                |_| Error::new(ErrorKind::Internal, "The provider key could not be decrypted."),
            )?))
        }
        _ => None,
    };
    let cfg = ProviderConfig {
        kind,
        base_url: row.base_url.clone(),
        api_key,
        allow_private: row.allow_private,
        token: None,
        mask: mask(tx, &row).await?,
        names_app: row.names_app,
        out: way_out(tx, env, row.allow_private).await?,
    };
    Ok((row, cfg))
}

/// The adapter configuration a provider would have once `up` is applied, when `up` changes how it
/// is reached (its key or its address): what is tested before the change is stored. `None` when
/// there is nothing to test.
pub async fn updated_config(
    tx: &mut Tx,
    env: &Envelope,
    scope: Scope,
    id: Uuid,
    up: &ProviderUpdate,
) -> Result<Option<ProviderConfig>, Error> {
    if up.api_key.is_none() && up.base_url.is_none() {
        return Ok(None);
    }
    let (row, mut cfg) = config(tx, env, scope, id).await?;
    if row.fixed() {
        return Err(is_fixed(&row));
    }
    if cfg.kind == ProviderKind::Chatgpt {
        return Ok(None);
    }
    if let Some(k) = &up.api_key {
        validate_key(k)?;
        cfg.api_key = Some(Zeroizing::new(k.trim().to_string()));
    }
    if let Some(u) = &up.base_url {
        cfg.base_url = validate_base_url(cfg.kind, u.as_deref())?;
    }
    Ok(Some(cfg))
}

/// Stores a fetched model list (connectivity test result). What is installed on this server is
/// known better than a test says it (ADR-0087).
pub async fn store_models(tx: &mut Tx, id: Uuid, models: &[ModelInfo]) -> Result<(), Error> {
    sqlx::query("UPDATE model_providers SET models = $2, models_fetched_at = now() WHERE id = $1 AND kind <> 'local_models'")
        .bind(id)
        .bind(serde_json::to_value(models).map_err(Error::internal)?)
        .execute(&mut **tx)
        .await
        .map_err(db_err)?;
    Ok(())
}

/// Picks the provider for a run: the user's default personal provider, else the shared default,
/// else any enabled one. Never silently falls back to a provider the user did not configure.
pub async fn resolve(tx: &mut Tx) -> Result<Option<ProviderRow>, Error> {
    sqlx::query_as::<_, ProviderRow>(sqlx::AssertSqlSafe(format!(
        "SELECT {COLUMNS} FROM model_providers WHERE enabled AND thinks
         ORDER BY {ORDER} LIMIT 1"
    )))
    .fetch_optional(&mut **tx)
    .await
    .map_err(db_err)
}

fn is_fixed(row: &ProviderRow) -> Error {
    Error::new(
        ErrorKind::Conflict,
        if row.managed {
            "This provider comes with your hosting: it cannot be changed or removed here."
        } else {
            "These are the models of this server: an administrator installs and removes them in \
             Administration → Local models."
        },
    )
}

/// Whether the key stored for a provider is this one; one that no longer opens is not.
pub(crate) async fn key_is(
    tx: &mut Tx,
    env: &Envelope,
    tenant: Uuid,
    id: Uuid,
    key: &str,
) -> Result<bool, Error> {
    let sealed: Option<SealedKey> =
        sqlx::query_as("SELECT key_version, wrapped_dek, ciphertext FROM model_providers WHERE id = $1")
            .bind(id)
            .fetch_optional(&mut **tx)
            .await
            .map_err(db_err)?;
    let Some((Some(v), Some(wrapped_dek), Some(ciphertext))) = sealed else {
        return Ok(false);
    };
    let sealed = Sealed {
        key_version: v as u32,
        wrapped_dek,
        ciphertext,
    };
    Ok(env
        .open(tenant, id, KEY_PURPOSE, &sealed)
        .is_ok_and(|plain| plain.as_slice() == key.as_bytes()))
}

/// What [`ensure_managed`] found or did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Managed {
    /// No managed provider in the settings; a leftover one was removed.
    Off,
    /// Configured, but the instance has no administrator yet: it is written once setup is done.
    Waiting,
    /// Configured, but real models are not allowed here (development outside the dev VM).
    Unavailable,
    /// In place for every tenant; `changed` counts the rows created or updated by this call.
    Ready { changed: usize },
}

/// (id, label, base_url, default_model, profile_models, allow_private, enabled)
type ManagedRow = (
    Uuid,
    String,
    Option<String>,
    Option<String>,
    Option<Value>,
    bool,
    bool,
);

/// The host's per-profile models as stored: only the keys that are set, `None` when there are none.
fn profile_models_json(models: &ManagedProfileModels) -> Result<Option<Value>, Error> {
    let mut out = serde_json::Map::new();
    for (key, model) in [
        ("economical", &models.economical),
        ("balanced", &models.balanced),
        ("performance", &models.performance),
        ("light", &models.light),
    ] {
        if let Some(m) = model {
            out.insert(key.into(), Value::String(validate_model(m)?));
        }
    }
    Ok((!out.is_empty()).then_some(Value::Object(out)))
}

impl ProviderRow {
    /// The model the host chose under `key` (a profile's name, or `light`); managed provider only.
    pub fn profile_model(&self, key: &str) -> Option<String> {
        self.profile_models
            .as_ref()?
            .get(key)?
            .as_str()
            .map(str::to_owned)
    }
}

fn managed_audit<'a>(tenant: Uuid, action: &'a str, id: Uuid, meta: Value) -> AuditEntry<'a> {
    AuditEntry {
        tenant_id: Some(tenant),
        target_type: Some("model_provider"),
        target_id: Some(id.to_string()),
        metadata: meta,
        ..AuditEntry::new(action, "success")
    }
}

/// Brings the managed provider in line with the instance's settings (ADR-0050). Runs on the
/// system path when a process starts and right after the first administrator is created; calling
/// it again changes nothing, and the key is sealed again only when it differs from the stored one.
///
/// With settings, each tenant that has an administrator gets one shared `openai_compatible`
/// provider; it becomes the shared default only when there is none, so an administrator's own
/// choice is kept. Without settings, a managed provider left from before is deleted.
pub async fn ensure_managed(
    db: &Db,
    env: &Envelope,
    mode: Mode,
    cfg: Option<&ManagedProviderConfig>,
) -> Result<Managed, Error> {
    let mut tx = db.system().begin().await.map_err(db_err)?;
    // The API and the worker start together: one of them writes, the other finds it done.
    sqlx::query("SELECT pg_advisory_xact_lock(hashtext('bragnan.managed_provider'))")
        .execute(&mut *tx)
        .await
        .map_err(db_err)?;
    let Some(cfg) = cfg else {
        let gone: Vec<(Uuid, Uuid)> =
            sqlx::query_as("DELETE FROM model_providers WHERE managed RETURNING tenant_id, id")
                .fetch_all(&mut *tx)
                .await
                .map_err(db_err)?;
        for (tenant, id) in gone {
            audit(
                &mut tx,
                managed_audit(tenant, "provider.managed.remove", id, serde_json::json!({})),
            )
            .await?;
        }
        tx.commit().await.map_err(db_err)?;
        return Ok(Managed::Off);
    };
    if !bragnan_core::isolation::real_models_allowed(mode, bragnan_core::isolation::current()) {
        return Ok(Managed::Unavailable);
    }
    let kind = ProviderKind::OpenaiCompatible;
    let base_url = validate_base_url(kind, Some(&cfg.base_url))?;
    let key = cfg.api_key.expose().trim();
    validate_key(key)?;
    let model = cfg.model.as_deref().map(validate_model).transpose()?;
    let profile_models = profile_models_json(&cfg.profiles)?;
    // Plain http only passes the configuration for a loopback address outside production.
    let allow_private = cfg.base_url.starts_with("http://");

    let admins: Vec<(Uuid, Uuid)> = sqlx::query_as(
        "SELECT DISTINCT ON (tenant_id) tenant_id, id FROM users_who_can('models') ORDER BY tenant_id, created_at, id",
    )
    .fetch_all(&mut *tx)
    .await
    .map_err(db_err)?;
    if admins.is_empty() {
        return Ok(Managed::Waiting);
    }
    let mut changed = 0;
    for (tenant, admin) in admins {
        let current: Option<ManagedRow> = sqlx::query_as(
            "SELECT id, label, base_url, default_model, profile_models, allow_private, enabled
             FROM model_providers WHERE tenant_id = $1 AND managed FOR UPDATE",
        )
        .bind(tenant)
        .fetch_optional(&mut *tx)
        .await
        .map_err(db_err)?;
        let Some((id, label, url, stored_model, stored_profiles, private, enabled)) = current else {
            let id = new_id();
            let sealed = env.seal(tenant, id, KEY_PURPOSE, key.as_bytes())?;
            sqlx::query(
                "INSERT INTO model_providers (id, tenant_id, owner_user_id, kind, label, base_url, allow_private,
                     key_version, wrapped_dek, ciphertext, key_hint, default_model, is_default, created_by, managed,
                     profile_models)
                 VALUES ($1, $2, NULL, $3, $4, $5, $6, $7, $8, $9, $10, $11,
                     NOT EXISTS (SELECT 1 FROM model_providers
                                 WHERE tenant_id = $2 AND is_default AND owner_user_id IS NULL),
                     $12, true, $13)",
            )
            .bind(id)
            .bind(tenant)
            .bind(kind.as_str())
            .bind(&cfg.name)
            .bind(&base_url)
            .bind(allow_private)
            .bind(sealed.key_version as i32)
            .bind(&sealed.wrapped_dek)
            .bind(&sealed.ciphertext)
            .bind(key_hint(key))
            .bind(&model)
            .bind(admin)
            .bind(&profile_models)
            .execute(&mut *tx)
            .await
            .map_err(db_err)?;
            audit(
                &mut tx,
                managed_audit(tenant, "provider.managed.create", id, serde_json::json!({})),
            )
            .await?;
            changed += 1;
            continue;
        };
        // A stored key that no longer opens is replaced like a different one.
        let same_key = key_is(&mut tx, env, tenant, id, key).await?;
        let model_differs = model.is_some() && model != stored_model;
        let same_settings = label == cfg.name
            && url == base_url
            && private == allow_private
            && enabled
            && !model_differs
            && stored_profiles == profile_models;
        if same_key && same_settings {
            continue;
        }
        let sealed = if same_key {
            None
        } else {
            Some(env.seal(tenant, id, KEY_PURPOSE, key.as_bytes())?)
        };
        sqlx::query(
            "UPDATE model_providers SET
                label = $2, base_url = $3, allow_private = $4, enabled = true,
                default_model = coalesce($5, default_model),
                key_version = coalesce($6, key_version),
                wrapped_dek = coalesce($7, wrapped_dek),
                ciphertext = coalesce($8, ciphertext),
                key_hint = coalesce($9, key_hint),
                profile_models = $10,
                updated_at = now()
             WHERE id = $1",
        )
        .bind(id)
        .bind(&cfg.name)
        .bind(&base_url)
        .bind(allow_private)
        .bind(&model)
        .bind(sealed.as_ref().map(|s| s.key_version as i32))
        .bind(sealed.as_ref().map(|s| s.wrapped_dek.clone()))
        .bind(sealed.as_ref().map(|s| s.ciphertext.clone()))
        .bind(sealed.as_ref().map(|_| key_hint(key)))
        .bind(&profile_models)
        .execute(&mut *tx)
        .await
        .map_err(db_err)?;
        audit(
            &mut tx,
            managed_audit(
                tenant,
                "provider.managed.update",
                id,
                serde_json::json!({ "key_changed": !same_key }),
            ),
        )
        .await?;
        changed += 1;
    }
    tx.commit().await.map_err(db_err)?;
    Ok(Managed::Ready { changed })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hints_and_validation() {
        assert_eq!(key_hint("sk-abcdefgh1234"), "1234");
        assert_eq!(key_hint("ab"), "ab");
        assert!(validate_key("short").is_err());
        assert!(validate_key("has space inside").is_err());
        assert!(validate_key("sk-proj-0123456789").is_ok());
        assert!(validate_base_url(ProviderKind::Openai, Some("https://evil.test")).is_err());
        assert!(validate_base_url(ProviderKind::OpenaiCompatible, None).is_err());
        assert!(
            validate_base_url(ProviderKind::OpenaiCompatible, Some("https://llm.example.com/v1")).is_ok()
        );
        // The address of a call, as documentations give it, says where the calls start.
        for (given, kept) in [
            (
                "https://llm.example.com/v1/chat/completions",
                "https://llm.example.com/v1",
            ),
            ("https://llm.example.com/v1/chat", "https://llm.example.com/v1"),
            ("https://llm.example.com/v1/models/", "https://llm.example.com/v1"),
            ("https://llm.example.com/v1/", "https://llm.example.com/v1/"),
            (
                "https://llm.example.com/api/chat",
                "https://llm.example.com/api/chat",
            ),
            ("https://llm.example.com", "https://llm.example.com/"),
        ] {
            assert_eq!(
                validate_base_url(ProviderKind::OpenaiCompatible, Some(given))
                    .ok()
                    .flatten()
                    .as_deref(),
                Some(kept)
            );
        }
        assert!(parse_kind("fake", Mode::Production).is_err());
        assert!(parse_kind("fake", Mode::Demo).is_ok());
    }
}
