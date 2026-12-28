//! Contacts (ADR-0192): the address books a person connects (Google, Outlook, CardDAV) or gives as a vCard file, read
//! only. Passwords are sealed and never returned; tokens stay in the OAuth connection.

use axum::{
    Json,
    body::Bytes,
    extract::{Path, Query, State},
    http::StatusCode,
};
use bragnan_calendar::contacts::store::{self, Account, Card, NewAccount};
use bragnan_calendar::contacts::{FEATURE, Kind, carddav, google, microsoft, sync, vcard};
use bragnan_calendar::{Failure, caldav::Conn};
use bragnan_core::{Error, ErrorKind};
use bragnan_db::{Scope, db_err};
use bragnan_oauth::Provider;
use serde::{Deserialize, Serialize};
use utoipa::{IntoParams, ToSchema};
use uuid::Uuid;
use zeroize::Zeroizing;

use crate::{
    auth::Authed,
    error::{ApiResult, Problem},
    routes::calendar::by,
    state::AppState,
};

/// Contacts given in one answer at most.
const PAGE: i64 = 50;

/// Each call reaches another service: limited like sign-in attempts.
fn limit(state: &AppState, user: Uuid) -> Result<(), Error> {
    if !state.auth_limiter.check(&format!("contacts|{user}")) {
        return Err(Error::new(
            ErrorKind::RateLimited,
            "Too many attempts. Try again in a few minutes.",
        ));
    }
    Ok(())
}

fn offered(state: &AppState) -> Result<(), Error> {
    if state.cfg.features.has(FEATURE) {
        return Ok(());
    }
    Err(Error::new(
        ErrorKind::Forbidden,
        "address books are turned off on this instance",
    ))
}

async fn read_account(state: &AppState, scope: Scope, id: Uuid) -> Result<Account, Error> {
    let mut tx = state.db.scoped(scope).await?;
    let account = store::account(&mut tx, id).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(account)
}

/// Reads an account now; what went wrong is written on it.
async fn sync_account(state: &AppState, scope: Scope, id: Uuid) -> Result<(), Error> {
    let by = by(state, scope).await?;
    let _ = sync::account(&state.db, &state.envelope, &by, scope, id).await?;
    Ok(())
}

/// Reads an account just made or signed in again.
async fn first_sync(state: &AppState, scope: Scope, id: Uuid) {
    if let Err(e) = sync_account(state, scope, id).await {
        tracing::warn!(error = %e.message, "the first look at the contacts failed");
    }
}

#[derive(Serialize, ToSchema)]
#[schema(as = ContactAccounts)]
pub struct AccountsDto {
    pub accounts: Vec<Account>,
    /// Sign-in with Google is set up by the administrator.
    pub google: bool,
    /// Sign-in with Microsoft is set up by the administrator.
    pub microsoft: bool,
    /// Off: what is there stays, and is neither read again nor given to the assistant.
    pub on: bool,
}

#[utoipa::path(get, operation_id = "listContactAccounts", path = "/api/v1/contacts/accounts", tag = "contacts",
    responses((status = 200, body = AccountsDto), (status = 401, body = Problem)))]
pub async fn accounts(State(state): State<AppState>, Authed(ctx): Authed) -> ApiResult<Json<AccountsDto>> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let accounts = store::accounts(&mut tx).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(Json(AccountsDto {
        accounts,
        google: state.oauth.google.is_some(),
        microsoft: state.oauth.microsoft.is_some(),
        on: state.cfg.features.has(FEATURE),
    }))
}

#[derive(Deserialize, ToSchema)]
#[schema(as = NewContactAccount)]
pub struct CreateBody {
    #[serde(default)]
    pub label: String,
    /// The CardDAV server, the principal or an address book.
    pub url: String,
    pub username: String,
    /// An app password at iCloud and Fastmail. Never returned.
    pub password: String,
}

fn address(url: &str) -> Result<String, Error> {
    let invalid = || Error::field("url", "invalid");
    let u = url::Url::parse(url.trim()).map_err(|_| invalid())?;
    // A password in an address would be stored in the clear.
    let plain = u.username().is_empty() && u.password().is_none();
    if !matches!(u.scheme(), "https" | "http") || u.host_str().is_none() || url.len() > 2000 || !plain {
        return Err(invalid());
    }
    Ok(u.into())
}

/// The server is asked for its address books before anything is kept; a failure names the field to fix.
async fn check(
    state: &AppState,
    scope: Scope,
    url: &str,
    username: &str,
    password: &str,
) -> Result<(), Error> {
    if password.is_empty() {
        return Err(Error::field("password", "required"));
    }
    if password.len() > 1000 {
        return Err(Error::field("password", "too_long"));
    }
    limit(state, scope.user_id)?;
    let conn = Conn {
        settings: &by(state, scope).await?,
        username,
        password,
    };
    carddav::discover(&conn, url).await.map_err(|f| match f {
        Failure::AuthFailed => Error::field("password", "auth_failed"),
        f => f.into_field("url"),
    })?;
    Ok(())
}

#[utoipa::path(post, operation_id = "createContactAccount", path = "/api/v1/contacts/accounts", tag = "contacts",
    request_body = CreateBody,
    responses((status = 201, body = Account), (status = 403, body = Problem), (status = 422, body = Problem),
        (status = 429, body = Problem)))]
pub async fn create(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Json(body): Json<CreateBody>,
) -> ApiResult<(StatusCode, Json<Account>)> {
    offered(&state)?;
    let url = address(&body.url)?;
    let username = body.username.trim().to_owned();
    if username.is_empty() {
        return Err(Error::field("username", "required").into());
    }
    if username.chars().count() > 200 {
        return Err(Error::field("username", "too_long").into());
    }
    let password = Zeroizing::new(body.password);
    let scope = ctx.scope();
    check(&state, scope, &url, &username, &password).await?;
    let new = NewAccount {
        kind: Kind::Carddav,
        label: body.label,
        url: Some(url),
        username: Some(username),
        password: Some(password),
        oauth_connection_id: None,
    };
    let mut tx = state.db.scoped(scope).await?;
    let made = store::create(&mut tx, &state.envelope, scope, new).await?;
    tx.commit().await.map_err(db_err)?;
    first_sync(&state, scope, made.id).await;
    Ok((
        StatusCode::CREATED,
        Json(read_account(&state, scope, made.id).await?),
    ))
}

#[derive(Deserialize, IntoParams)]
pub struct FileQuery {
    /// What the person calls these contacts: the name of the file by default.
    #[serde(default)]
    pub label: String,
    /// The account of an earlier file: this one takes its place.
    pub account_id: Option<Uuid>,
}

/// The contacts of a vCard file (`.vcf`), as phones and address books export them.
#[utoipa::path(post, operation_id = "importContacts", path = "/api/v1/contacts/file", tag = "contacts",
    params(FileQuery), request_body(content = Vec<u8>, content_type = "text/vcard"),
    responses((status = 201, body = Account), (status = 403, body = Problem), (status = 404, body = Problem),
        (status = 422, body = Problem)))]
pub async fn import(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Query(q): Query<FileQuery>,
    body: Bytes,
) -> ApiResult<(StatusCode, Json<Account>)> {
    offered(&state)?;
    if body.len() > vcard::MAX_BYTES {
        return Err(Error::field("file", "too_large").into());
    }
    let read = tokio::task::spawn_blocking(move || vcard::read(&String::from_utf8_lossy(&body)))
        .await
        .map_err(|_| Error::field("file", "not_contacts"))?;
    if read.is_empty() {
        return Err(Error::field("file", "not_contacts").into());
    }
    // Two cards of a file may say the same identifier: the last one is kept.
    let mut contacts: Vec<_> = Vec::with_capacity(read.len());
    let mut present = std::collections::HashMap::new();
    for c in read {
        match present.get(&c.remote_id) {
            Some(&at) => contacts[at] = c,
            None => {
                present.insert(c.remote_id.clone(), contacts.len());
                contacts.push(c);
            }
        }
    }
    let present: Vec<String> = present.into_keys().collect();
    let scope = ctx.scope();
    let mut tx = state.db.scoped(scope).await?;
    let account = match q.account_id {
        Some(id) => {
            let a = store::account(&mut tx, id).await?;
            if a.kind() != Kind::File {
                return Err(Error::field("account_id", "invalid").into());
            }
            a
        }
        None => {
            let new = NewAccount {
                kind: Kind::File,
                label: q.label.trim().chars().take(80).collect(),
                url: None,
                username: None,
                password: None,
                oauth_connection_id: None,
            };
            store::create(&mut tx, &state.envelope, scope, new).await?
        }
    };
    store::keep(&mut tx, scope, account.id, &contacts, &present).await?;
    store::read_from_file(&mut tx, account.id).await?;
    let account = store::account(&mut tx, account.id).await?;
    tx.commit().await.map_err(db_err)?;
    Ok((StatusCode::CREATED, Json(account)))
}

#[derive(Deserialize, ToSchema)]
#[schema(as = ContactAccountUpdate)]
pub struct UpdateBody {
    pub label: Option<String>,
    /// CardDAV: a new password, checked before it is kept.
    pub password: Option<String>,
}

#[utoipa::path(patch, operation_id = "updateContactAccount", path = "/api/v1/contacts/accounts/{id}",
    tag = "contacts", params(("id" = Uuid, Path)), request_body = UpdateBody,
    responses((status = 200, body = Account), (status = 404, body = Problem), (status = 422, body = Problem),
        (status = 429, body = Problem)))]
pub async fn update(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
    Json(body): Json<UpdateBody>,
) -> ApiResult<Json<Account>> {
    let scope = ctx.scope();
    let current = read_account(&state, scope, id).await?;
    let password = body.password.filter(|p| !p.is_empty()).map(Zeroizing::new);
    if let Some(p) = &password {
        if current.kind() != Kind::Carddav {
            return Err(Error::field("password", "invalid").into());
        }
        offered(&state)?;
        let url = current.url.as_deref().unwrap_or_default();
        let username = current.username.as_deref().unwrap_or_default();
        check(&state, scope, url, username, p).await?;
    }
    let mut tx = state.db.scoped(scope).await?;
    if let Some(label) = &body.label {
        store::rename(&mut tx, id, label).await?;
    }
    if let Some(p) = &password {
        store::sign_in_again(&mut tx, &state.envelope, scope, id, Some(p), None).await?;
    }
    tx.commit().await.map_err(db_err)?;
    if password.is_some() {
        first_sync(&state, scope, id).await;
    }
    Ok(Json(read_account(&state, scope, id).await?))
}

/// Takes an account and its contacts out of Bragnan; nothing changes at the service.
#[utoipa::path(delete, operation_id = "deleteContactAccount", path = "/api/v1/contacts/accounts/{id}",
    tag = "contacts", params(("id" = Uuid, Path)),
    responses((status = 204), (status = 404, body = Problem)))]
pub async fn delete(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
) -> ApiResult<StatusCode> {
    let scope = ctx.scope();
    let mut tx = state.db.scoped(scope).await?;
    let removed = store::delete(&mut tx, scope, id).await?;
    tx.commit().await.map_err(db_err)?;
    // The sign-in was made for this account only: revoked with it.
    if let Some(c) = removed.oauth_connection_id {
        crate::routes::oauth::drop_connection(&state, scope, c).await;
    }
    Ok(StatusCode::NO_CONTENT)
}

/// Reads the address book now, also one that failed too many times.
#[utoipa::path(post, operation_id = "syncContactAccount", path = "/api/v1/contacts/accounts/{id}/sync",
    tag = "contacts", params(("id" = Uuid, Path)),
    responses((status = 200, body = Account, description = "The account, with the outcome in `status`"),
        (status = 403, body = Problem), (status = 404, body = Problem), (status = 429, body = Problem)))]
pub async fn sync_now(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<Account>> {
    offered(&state)?;
    let scope = ctx.scope();
    // Unknown accounts are refused before anything is counted.
    read_account(&state, scope, id).await?;
    limit(&state, ctx.user_id)?;
    sync_account(&state, scope, id).await?;
    Ok(Json(read_account(&state, scope, id).await?))
}

#[derive(Deserialize, ToSchema)]
#[schema(as = ContactsOAuthStart)]
pub struct OAuthStartBody {
    /// `google` or `microsoft`.
    pub provider: String,
    /// A name for a new account (the address signed in by default).
    #[serde(default)]
    pub label: String,
    /// Sign an existing account in again.
    pub account_id: Option<Uuid>,
}

#[utoipa::path(post, operation_id = "startContactsOAuth", path = "/api/v1/contacts/accounts/oauth", tag = "contacts",
    request_body = OAuthStartBody,
    responses((status = 201, body = crate::routes::oauth::StartDto, description = "Where to send the browser"),
        (status = 403, body = Problem), (status = 404, body = Problem), (status = 422, body = Problem),
        (status = 429, body = Problem)))]
pub async fn start_oauth(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Json(body): Json<OAuthStartBody>,
) -> ApiResult<(StatusCode, Json<crate::routes::oauth::StartDto>)> {
    offered(&state)?;
    let provider = Provider::parse(&body.provider)
        .filter(|p| matches!(p, Provider::Google | Provider::Microsoft))
        .ok_or_else(|| Error::field("provider", "invalid"))?;
    if state.oauth.app(provider).is_none() {
        return Err(Error::field("provider", "not_configured").into());
    }
    let label = body.label.trim();
    if label.chars().count() > 80 {
        return Err(Error::field("label", "too_long").into());
    }
    let scope = ctx.scope();
    let (connection_id, login_hint) = match body.account_id {
        Some(id) => {
            let a = read_account(&state, scope, id).await?;
            if a.kind != provider.as_str() {
                return Err(Error::field("provider", "invalid").into());
            }
            (a.oauth_connection_id, a.oauth_account)
        }
        None => (None, None),
    };
    crate::routes::oauth::limit(&state, ctx.user_id)?;
    let start = bragnan_oauth::flow::Start {
        provider,
        purpose: bragnan_oauth::Purpose::Contacts,
        target_id: body.account_id,
        connection_id,
        extra: serde_json::json!({ "label": label }),
        login_hint,
    };
    let url =
        bragnan_oauth::flow::begin(&state.db, &state.envelope, &state.oauth, scope, start, None).await?;
    Ok(crate::routes::oauth::started(url))
}

/// After a sign-in at Google or Microsoft: the contacts are read with the new token before the account is made (or
/// signed in again with it). On failure the connection is dropped.
pub(crate) async fn finish_oauth(
    state: &AppState,
    scope: Scope,
    c: &bragnan_oauth::flow::Completed,
) -> Result<(), String> {
    let kind = match c.provider {
        Provider::Google => Kind::Google,
        Provider::Microsoft => Kind::Microsoft,
        _ => return Err("invalid_response".into()),
    };
    let settings = by(state, scope).await.map_err(|e| e.message)?;
    let token = bragnan_oauth::connections::access_token(
        &state.db,
        &state.envelope,
        &state.oauth,
        scope,
        c.connection_id,
    )
    .await;
    let checked = match token {
        Ok(token) if kind == Kind::Google => google::reachable(&settings, &token).await,
        Ok(token) => microsoft::reachable(&settings, &token).await,
        Err(_) => Err(Failure::NeedsSignIn),
    };
    let outcome: Result<Uuid, Error> = async {
        checked.map_err(|f| f.into_field("account"))?;
        let mut tx = state.db.scoped(scope).await?;
        let existing = match c.target_id {
            Some(id) => Some(store::account(&mut tx, id).await?),
            None => store::accounts(&mut tx)
                .await?
                .into_iter()
                .find(|a| a.kind() == kind && a.oauth_account.as_deref() == Some(c.account.as_str())),
        };
        let Some(a) = existing else {
            let label = c.extra["label"].as_str().unwrap_or_default();
            let new = NewAccount {
                kind,
                label: if label.is_empty() { &c.account } else { label }
                    .chars()
                    .take(80)
                    .collect(),
                url: None,
                username: None,
                password: None,
                oauth_connection_id: Some(c.connection_id),
            };
            let a = store::create(&mut tx, &state.envelope, scope, new).await?;
            tx.commit().await.map_err(db_err)?;
            return Ok(a.id);
        };
        if a.kind() != kind {
            return Err(Error::field("account", "invalid"));
        }
        let old = a.oauth_connection_id.filter(|o| *o != c.connection_id);
        store::sign_in_again(&mut tx, &state.envelope, scope, a.id, None, Some(c.connection_id)).await?;
        tx.commit().await.map_err(db_err)?;
        if let Some(old) = old {
            crate::routes::oauth::drop_connection(state, scope, old).await;
        }
        Ok(a.id)
    }
    .await;
    match outcome {
        Ok(id) => {
            first_sync(state, scope, id).await;
            Ok(())
        }
        Err(e) => {
            if c.target_id.is_none() {
                crate::routes::oauth::drop_connection(state, scope, c.connection_id).await;
            }
            Err(e
                .fields
                .first()
                .map_or_else(|| "protocol".into(), |f| f.code.clone()))
        }
    }
}

#[derive(Deserialize, IntoParams)]
pub struct SearchQuery {
    /// A name, an organization, an address or a number; everyone by name when absent.
    #[serde(default)]
    pub q: String,
}

#[derive(Serialize, ToSchema)]
#[schema(as = ContactsFound)]
pub struct FoundDto {
    pub contacts: Vec<Card>,
    /// There are more than those given.
    pub more: bool,
}

#[utoipa::path(get, operation_id = "findContacts", path = "/api/v1/contacts", tag = "contacts",
    params(SearchQuery), responses((status = 200, body = FoundDto), (status = 401, body = Problem)))]
pub async fn search(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Query(q): Query<SearchQuery>,
) -> ApiResult<Json<FoundDto>> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let mut contacts = store::search(&mut tx, &q.q, PAGE + 1).await?;
    tx.commit().await.map_err(db_err)?;
    let more = contacts.len() as i64 > PAGE;
    contacts.truncate(PAGE as usize);
    Ok(Json(FoundDto { contacts, more }))
}
