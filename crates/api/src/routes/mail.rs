//! Email accounts (C-001): the person's mailboxes, reached over IMAP and SMTP with a password or an
//! app password. Both servers are checked before an account is saved; the password is sealed and
//! never returned. Commands by email are off until the person lists the senders allowed to send
//! them and the server whose authentication results are trusted.

use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use axum::{
    Json,
    extract::{Path, State},
    http::StatusCode,
};
use bragnan_agent::ways;
use bragnan_core::{Error, ErrorKind};
use bragnan_db::{Scope, db_err, sqlx};
use bragnan_mail::accounts::{self, Account, NewAccount, NewSecret, Update};
use bragnan_mail::{Credentials, Security, Server, imap, smtp};
use serde::{Deserialize, Serialize};
use time::OffsetDateTime;
use utoipa::ToSchema;
use uuid::Uuid;
use zeroize::Zeroizing;

use crate::{
    auth::Authed,
    error::{ApiResult, Problem},
    state::AppState,
};

#[derive(Serialize, ToSchema)]
#[schema(as = MailAccount)]
pub struct MailAccountDto {
    pub id: Uuid,
    pub label: String,
    pub address: String,
    pub display_name: Option<String>,
    pub imap_host: String,
    pub imap_port: i32,
    /// `tls`, `starttls` or `none`.
    pub imap_security: String,
    pub smtp_host: String,
    pub smtp_port: i32,
    pub smtp_security: String,
    pub username: String,
    pub drafts_folder: Option<String>,
    pub sent_folder: Option<String>,
    /// `ok`, `unknown` (password changed, not checked yet) or the code of the last failure
    /// (`auth_failed`, `unreachable`, `tls`, `not_allowed`, `tls_required`, `protocol`).
    pub status: String,
    #[serde(with = "time::serde::rfc3339::option")]
    #[schema(value_type = Option<String>, format = DateTime)]
    pub checked_at: Option<OffsetDateTime>,
    pub commands_enabled: bool,
    pub command_senders: Vec<String>,
    /// The receiving server's name in `Authentication-Results` (its authserv-id).
    pub authserv_id: Option<String>,
    #[serde(with = "time::serde::rfc3339::option")]
    #[schema(value_type = Option<String>, format = DateTime)]
    pub commands_checked_at: Option<OffsetDateTime>,
    /// `password`, or `oauth` (signed in at the provider; see `oauth_provider`).
    pub auth: String,
    /// `google` or `microsoft` while the OAuth connection exists; `null` once it was removed
    /// (status `needs_sign_in`).
    pub oauth_provider: Option<String>,
}

fn dto(a: Account) -> MailAccountDto {
    MailAccountDto {
        id: a.id,
        label: a.label,
        address: a.address,
        display_name: a.display_name,
        imap_host: a.imap_host,
        imap_port: a.imap_port,
        imap_security: a.imap_security,
        smtp_host: a.smtp_host,
        smtp_port: a.smtp_port,
        smtp_security: a.smtp_security,
        username: a.username,
        drafts_folder: a.drafts_folder,
        sent_folder: a.sent_folder,
        status: a.status,
        checked_at: a.checked_at,
        commands_enabled: a.commands_enabled,
        command_senders: a.command_senders,
        authserv_id: a.authserv_id,
        commands_checked_at: a.commands_checked_at,
        auth: a.auth,
        oauth_provider: a.oauth_provider,
    }
}

fn settings(state: &AppState) -> bragnan_mail::Settings {
    bragnan_mail::Settings {
        private_hosts: state.cfg.mail_private_hosts.clone(),
        oauth: state.oauth.clone(),
        out: None,
    }
}

/// Each check reaches another server with a password: limited like sign-in attempts.
pub(crate) fn limit(state: &AppState, ctx: &bragnan_identity::session::AuthContext) -> Result<(), Error> {
    if !state.auth_limiter.check(&format!("mail|{}", ctx.user_id)) {
        return Err(Error::new(
            ErrorKind::RateLimited,
            "Too many attempts. Try again in a few minutes.",
        ));
    }
    Ok(())
}

/// A connection failure names the server that failed (`imap` or `smtp`) instead of `server`, and
/// is answered as a problem with what the person typed (422), like any other field.
pub(crate) fn on(which: &'static str, mut e: Error) -> Error {
    let mut named = false;
    for f in &mut e.fields {
        if f.field == "server" {
            f.field = which.into();
            named = true;
        }
    }
    if named {
        e.kind = ErrorKind::Validation;
    }
    e
}

/// Checks both servers; returns the folders found on the IMAP one.
async fn check(
    state: &AppState,
    scope: Scope,
    imap_server: &Server,
    smtp_server: &Server,
    creds: &Credentials,
) -> Result<imap::Folders, Error> {
    let s = ways::mail(&state.db, scope, &state.envelope, &settings(state)).await?;
    let folders = imap::test(imap_server, creds, &s)
        .await
        .map_err(|e| on("imap", e))?;
    smtp::test(smtp_server, creds, &s)
        .await
        .map_err(|e| on("smtp", e))?;
    Ok(folders)
}

#[utoipa::path(get, operation_id = "listMailAccounts", path = "/api/v1/mail/accounts", tag = "mail",
    responses((status = 200, body = [MailAccountDto]), (status = 401, body = Problem)))]
pub async fn list(
    State(state): State<AppState>,
    Authed(ctx): Authed,
) -> ApiResult<Json<Vec<MailAccountDto>>> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let all = accounts::list(&mut tx).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(Json(all.into_iter().map(dto).collect()))
}

/// An email that was not read yet: who wrote and about what, never its text.
#[derive(Clone, Serialize, ToSchema)]
pub struct UnreadMessage {
    pub account_id: Uuid,
    pub uid: u32,
    pub from: String,
    pub subject: String,
    /// RFC 3339.
    pub date: Option<String>,
}

#[derive(Clone, Serialize, ToSchema)]
pub struct UnreadMail {
    /// The newest first, from every account.
    pub messages: Vec<UnreadMessage>,
    /// The accounts whose inbox could not be read.
    pub failed: Vec<Uuid>,
    /// How many accounts were looked at.
    pub accounts: usize,
}

/// What each person was last told, for the pages they have open side by side.
pub type LastUnread = Mutex<HashMap<Uuid, (Instant, UnreadMail)>>;
const UNREAD_KEPT: Duration = Duration::from_secs(60);
const UNREAD_TIMEOUT: Duration = Duration::from_secs(20);
const MOST_UNREAD: usize = 20;
/// Accounts read at once at most.
const MOST_READ: usize = 5;

#[utoipa::path(get, operation_id = "listUnreadMail", path = "/api/v1/mail/unread", tag = "mail",
    responses((status = 200, body = UnreadMail, description = "Of the inbox of each account; nothing is marked read"),
        (status = 401, body = Problem)))]
pub async fn unread(State(state): State<AppState>, Authed(ctx): Authed) -> ApiResult<Json<UnreadMail>> {
    if let Some((at, last)) = last_unread(&state).get(&ctx.user_id)
        && at.elapsed() < UNREAD_KEPT
    {
        return Ok(Json(last.clone()));
    }
    let scope = ctx.scope();
    let mut tx = state.db.scoped(scope).await?;
    let all = accounts::list(&mut tx).await?;
    tx.commit().await.map_err(db_err)?;
    let mut found = UnreadMail {
        messages: Vec::new(),
        failed: Vec::new(),
        accounts: all.len().min(MOST_READ),
    };
    let from = &state;
    let read = all.iter().take(MOST_READ).map(|a| async move {
        // A password that was refused is not tried again until the person mends the account: some services
        // close the door after a few.
        if matches!(a.status.as_str(), "auth_failed" | "needs_sign_in") {
            return (a, Err(Error::field("server", "auth_failed")));
        }
        let read = tokio::time::timeout(UNREAD_TIMEOUT, unread_of(from, scope, a)).await;
        (
            a,
            read.unwrap_or_else(|_| Err(Error::field("server", "unreachable"))),
        )
    });
    for (account, read) in futures_util::future::join_all(read).await {
        match read {
            Ok(messages) => found.messages.extend(messages.into_iter().map(|m| UnreadMessage {
                account_id: account.id,
                uid: m.uid,
                from: m.from,
                subject: m.subject,
                date: m.date,
            })),
            Err(e) => {
                if account.status != "auth_failed" && e.fields.iter().any(|f| f.code == "auth_failed") {
                    let mut tx = state.db.scoped(scope).await?;
                    accounts::set_status(&mut tx, account.id, "auth_failed", None).await?;
                    tx.commit().await.map_err(db_err)?;
                }
                found.failed.push(account.id);
            }
        }
    }
    let when = |m: &UnreadMessage| {
        m.date
            .as_deref()
            .and_then(|d| OffsetDateTime::parse(d, &time::format_description::well_known::Rfc3339).ok())
    };
    found.messages.sort_by_key(|m| std::cmp::Reverse(when(m)));
    found.messages.truncate(MOST_UNREAD);
    let mut last = last_unread(&state);
    last.retain(|_, (at, _)| at.elapsed() < UNREAD_KEPT);
    last.insert(ctx.user_id, (Instant::now(), found.clone()));
    Ok(Json(found))
}

fn last_unread(state: &AppState) -> std::sync::MutexGuard<'_, HashMap<Uuid, (Instant, UnreadMail)>> {
    state
        .unread_mail
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

async fn unread_of(
    state: &AppState,
    scope: Scope,
    account: &Account,
) -> Result<Vec<bragnan_mail::parse::Summary>, Error> {
    let mine = settings(state);
    let creds = accounts::credentials(&state.db, &state.envelope, &mine, scope, account).await?;
    let by = ways::mail(&state.db, scope, &state.envelope, &mine).await?;
    let mut session = imap::Session::open(&account.imap(), &creds, &by).await?;
    let query = imap::Query {
        unread_only: true,
        ..imap::Query::default()
    };
    let found = session.search(&query, MOST_UNREAD).await;
    session.logout().await;
    found
}

#[derive(Deserialize, ToSchema)]
#[schema(as = MailAccountInput)]
pub struct MailAccountBody {
    #[serde(default)]
    pub label: String,
    pub address: String,
    pub display_name: Option<String>,
    pub imap_host: String,
    pub imap_port: u16,
    /// `tls`, `starttls` or `none` (only for servers the administrator allowed).
    pub imap_security: String,
    pub smtp_host: String,
    pub smtp_port: u16,
    pub smtp_security: String,
    /// Usually the address.
    pub username: String,
    /// The password or an app password. Write-only.
    pub password: String,
}

impl Drop for MailAccountBody {
    fn drop(&mut self) {
        zeroize::Zeroize::zeroize(&mut self.password);
    }
}

fn security(field: &'static str, s: &str) -> Result<Security, Error> {
    Security::parse(s).ok_or_else(|| Error::field(field, "invalid"))
}

#[utoipa::path(post, operation_id = "createMailAccount", path = "/api/v1/mail/accounts", tag = "mail",
    request_body = MailAccountBody,
    responses((status = 201, body = MailAccountDto), (status = 422, body = Problem), (status = 429, body = Problem)))]
pub async fn create(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Json(body): Json<MailAccountBody>,
) -> ApiResult<(StatusCode, Json<MailAccountDto>)> {
    let new = NewAccount {
        label: body.label.clone(),
        address: body.address.clone(),
        display_name: body.display_name.clone(),
        imap: Server {
            host: body.imap_host.trim().to_ascii_lowercase(),
            port: body.imap_port,
            security: security("imap_security", &body.imap_security)?,
        },
        smtp: Server {
            host: body.smtp_host.trim().to_ascii_lowercase(),
            port: body.smtp_port,
            security: security("smtp_security", &body.smtp_security)?,
        },
        username: body.username.trim().to_owned(),
        secret: NewSecret::Password(Zeroizing::new(body.password.clone())),
    };
    accounts::validate(&new)?;
    limit(&state, &ctx)?;
    let creds = Credentials {
        username: new.username.clone(),
        password: Zeroizing::new(body.password.clone()),
        xoauth2: false,
    };
    let folders = check(&state, ctx.scope(), &new.imap, &new.smtp, &creds).await?;
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let account = accounts::create(&mut tx, &state.envelope, ctx.scope(), new, &folders).await?;
    tx.commit().await.map_err(db_err)?;
    Ok((StatusCode::CREATED, Json(dto(account))))
}

#[derive(Deserialize, ToSchema)]
#[schema(as = MailAccountUpdate)]
pub struct MailAccountPatch {
    pub label: Option<String>,
    /// Empty to remove.
    pub display_name: Option<String>,
    /// A new password; both servers are checked with it before it is saved. Write-only.
    pub password: Option<String>,
    pub commands_enabled: Option<bool>,
    pub command_senders: Option<Vec<String>>,
    /// Empty to remove.
    pub authserv_id: Option<String>,
}

impl Drop for MailAccountPatch {
    fn drop(&mut self) {
        if let Some(p) = &mut self.password {
            zeroize::Zeroize::zeroize(p);
        }
    }
}

#[utoipa::path(patch, operation_id = "updateMailAccount", path = "/api/v1/mail/accounts/{id}", tag = "mail",
    params(("id" = Uuid, Path)), request_body = MailAccountPatch,
    responses((status = 200, body = MailAccountDto), (status = 404, body = Problem), (status = 422, body = Problem),
        (status = 429, body = Problem)))]
pub async fn update(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
    Json(body): Json<MailAccountPatch>,
) -> ApiResult<Json<MailAccountDto>> {
    let scope = ctx.scope();
    let password = body.password.clone().map(Zeroizing::new);
    let mut folders = None;
    if let Some(p) = &password {
        if p.is_empty() || p.len() > 1024 {
            return Err(Error::field("password", "invalid").into());
        }
        let mut tx = state.db.scoped(scope).await?;
        let account = accounts::get(&mut tx, id).await?;
        tx.commit().await.map_err(db_err)?;
        if account.auth == "oauth" {
            return Err(Error::field("password", "oauth").into());
        }
        limit(&state, &ctx)?;
        let creds = Credentials {
            username: account.username.clone(),
            password: p.clone(),
            xoauth2: false,
        };
        folders = Some(check(&state, scope, &account.imap(), &account.smtp(), &creds).await?);
    }
    let mut tx = state.db.scoped(scope).await?;
    let mut account = accounts::update(
        &mut tx,
        &state.envelope,
        scope,
        id,
        Update {
            label: body.label.clone(),
            display_name: body
                .display_name
                .clone()
                .map(|d| Some(d).filter(|d| !d.trim().is_empty())),
            password,
            commands_enabled: body.commands_enabled,
            command_senders: body.command_senders.clone(),
            authserv_id: body
                .authserv_id
                .clone()
                .map(|a| Some(a).filter(|a| !a.trim().is_empty())),
        },
    )
    .await?;
    if let Some(f) = &folders {
        accounts::set_status(&mut tx, id, "ok", Some(f)).await?;
        account = accounts::get(&mut tx, id).await?;
    }
    tx.commit().await.map_err(db_err)?;
    Ok(Json(dto(account)))
}

#[utoipa::path(post, operation_id = "testMailAccount", path = "/api/v1/mail/accounts/{id}/test", tag = "mail",
    params(("id" = Uuid, Path)),
    responses((status = 200, body = MailAccountDto, description = "The account with the result of the check in `status`"),
        (status = 404, body = Problem), (status = 429, body = Problem)))]
pub async fn test(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<MailAccountDto>> {
    let scope = ctx.scope();
    let mut tx = state.db.scoped(scope).await?;
    let account = accounts::get(&mut tx, id).await?;
    tx.commit().await.map_err(db_err)?;
    limit(&state, &ctx)?;
    let result =
        match accounts::credentials(&state.db, &state.envelope, &settings(&state), scope, &account).await {
            Ok(creds) => check(&state, scope, &account.imap(), &account.smtp(), &creds).await,
            // The OAuth connection is gone or refused: a new sign-in is needed.
            Err(e) if account.auth == "oauth" && e.kind == ErrorKind::Conflict => {
                Err(Error::field("server", "needs_sign_in"))
            }
            Err(e) if account.auth == "oauth" && e.kind == ErrorKind::Validation => Err(e),
            Err(e) if account.auth == "oauth" => {
                tracing::info!(error = %e.message, "oauth mail account could not get a token");
                Err(Error::field("server", "needs_sign_in"))
            }
            Err(e) => return Err(e.into()),
        };
    let mut tx = state.db.scoped(scope).await?;
    match &result {
        Ok(f) => accounts::set_status(&mut tx, id, "ok", Some(f)).await?,
        Err(e) => {
            let code = e.fields.first().map(|f| f.code.as_str()).unwrap_or("protocol");
            accounts::set_status(&mut tx, id, code, None).await?;
        }
    }
    let account = accounts::get(&mut tx, id).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(Json(dto(account)))
}

#[utoipa::path(delete, operation_id = "deleteMailAccount", path = "/api/v1/mail/accounts/{id}", tag = "mail",
    params(("id" = Uuid, Path)), responses((status = 204), (status = 404, body = Problem)))]
pub async fn delete(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
) -> ApiResult<StatusCode> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    accounts::delete(&mut tx, ctx.scope(), id).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Serialize, ToSchema)]
#[schema(as = MailCommand)]
pub struct MailCommandDto {
    pub id: Uuid,
    pub sender: String,
    pub subject: String,
    /// `accepted` or `refused`.
    pub status: String,
    /// Why a message was refused: `unknown_sender`, `too_old`, `unreadable`,
    /// `no_authentication_results` or `not_authenticated`.
    pub reason: Option<String>,
    pub run_id: Option<Uuid>,
    #[serde(with = "time::serde::rfc3339")]
    #[schema(value_type = String, format = DateTime)]
    pub received_at: OffsetDateTime,
}

/// The latest messages looked at as commands (kept 90 days).
#[utoipa::path(get, operation_id = "listMailCommands", path = "/api/v1/mail/accounts/{id}/commands", tag = "mail",
    params(("id" = Uuid, Path)),
    responses((status = 200, body = [MailCommandDto]), (status = 404, body = Problem)))]
pub async fn commands(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<Vec<MailCommandDto>>> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    accounts::get(&mut tx, id).await?;
    type Row = (
        Uuid,
        String,
        String,
        String,
        Option<String>,
        Option<Uuid>,
        OffsetDateTime,
    );
    let rows: Vec<Row> = sqlx::query_as(
        "SELECT id, sender, subject, status, reason, run_id, received_at FROM mail_commands
         WHERE account_id = $1 ORDER BY received_at DESC LIMIT 50",
    )
    .bind(id)
    .fetch_all(&mut *tx)
    .await
    .map_err(db_err)?;
    tx.commit().await.map_err(db_err)?;
    Ok(Json(
        rows.into_iter()
            .map(
                |(id, sender, subject, status, reason, run_id, received_at)| MailCommandDto {
                    id,
                    sender,
                    subject,
                    status,
                    reason,
                    run_id,
                    received_at,
                },
            )
            .collect(),
    ))
}

#[derive(Deserialize, ToSchema)]
#[schema(as = MailOAuthStart)]
pub struct OAuthStartBody {
    /// `google` or `microsoft`.
    pub provider: String,
    /// A name for a new account (its address by default).
    #[serde(default)]
    pub label: String,
    /// Sign an existing account in again (or move it from a password to the provider).
    pub account_id: Option<Uuid>,
}

#[utoipa::path(post, operation_id = "startMailOAuth", path = "/api/v1/mail/accounts/oauth", tag = "mail",
    request_body = OAuthStartBody,
    responses((status = 201, body = crate::routes::oauth::StartDto, description = "Where to send the browser"),
        (status = 404, body = Problem), (status = 422, body = Problem), (status = 429, body = Problem)))]
pub async fn start_oauth(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Json(body): Json<OAuthStartBody>,
) -> ApiResult<(StatusCode, Json<crate::routes::oauth::StartDto>)> {
    let provider = bragnan_oauth::Provider::parse(&body.provider)
        .filter(|p| {
            matches!(
                p,
                bragnan_oauth::Provider::Google | bragnan_oauth::Provider::Microsoft
            )
        })
        .ok_or_else(|| Error::field("provider", "invalid"))?;
    if state.oauth.app(provider).is_none() {
        return Err(Error::field("provider", "not_configured").into());
    }
    let label = body.label.trim();
    if label.chars().count() > 80 {
        return Err(Error::field("label", "too_long").into());
    }
    crate::routes::oauth::limit(&state, ctx.user_id)?;
    let scope = ctx.scope();
    let (connection_id, login_hint) = match body.account_id {
        Some(id) => {
            let mut tx = state.db.scoped(scope).await?;
            let a = accounts::get(&mut tx, id).await?;
            tx.commit().await.map_err(db_err)?;
            let same = a.oauth_provider.as_deref() == Some(provider.as_str());
            (a.oauth_connection_id.filter(|_| same), Some(a.address))
        }
        None => (None, None),
    };
    let url = bragnan_oauth::flow::begin(
        &state.db,
        &state.envelope,
        &state.oauth,
        scope,
        bragnan_oauth::flow::Start {
            provider,
            purpose: bragnan_oauth::Purpose::Mail,
            target_id: body.account_id,
            connection_id,
            extra: serde_json::json!({ "label": label }),
            login_hint,
        },
        None,
    )
    .await?;
    Ok(crate::routes::oauth::started(url))
}

/// After a sign-in at Google or Microsoft: checks both servers with the new token, then creates
/// the account (or signs the existing one in with it). On failure the connection is dropped.
pub(crate) async fn finish_oauth(
    state: &AppState,
    scope: bragnan_db::Scope,
    c: &bragnan_oauth::flow::Completed,
) -> Result<(), String> {
    let Some((imap_server, smtp_server)) = bragnan_mail::oauth_servers(c.provider) else {
        return Err("invalid_response".into());
    };
    let token = match bragnan_oauth::connections::access_token(
        &state.db,
        &state.envelope,
        &state.oauth,
        scope,
        c.connection_id,
    )
    .await
    {
        Ok(t) => t,
        Err(_) => return Err("refused".into()),
    };
    let creds = Credentials {
        username: c.account.clone(),
        password: token,
        xoauth2: true,
    };
    let checked = check(state, scope, &imap_server, &smtp_server, &creds).await;
    drop(creds);
    let code_of = |e: &Error| {
        e.fields
            .first()
            .map(|f| f.code.clone())
            .unwrap_or_else(|| "protocol".into())
    };
    let outcome: Result<(), Error> = async {
        let mut tx = state.db.scoped(scope).await?;
        // The account signed in again, or one with the same address.
        let existing = match c.target_id {
            Some(id) => Some(accounts::get(&mut tx, id).await?),
            None => accounts::list(&mut tx)
                .await?
                .into_iter()
                .find(|a| a.address == c.account),
        };
        match (existing, &checked) {
            (Some(a), _) => {
                let old = a.oauth_connection_id.filter(|o| *o != c.connection_id);
                accounts::use_oauth(&mut tx, scope, a.id, c.connection_id).await?;
                match &checked {
                    Ok(f) => accounts::set_status(&mut tx, a.id, "ok", Some(f)).await?,
                    Err(e) => accounts::set_status(&mut tx, a.id, &code_of(e), None).await?,
                }
                tx.commit().await.map_err(db_err)?;
                if let Some(old) = old {
                    crate::routes::oauth::drop_connection(state, scope, old).await;
                }
            }
            (None, Ok(folders)) => {
                let label = c.extra["label"].as_str().unwrap_or_default().to_owned();
                let new = NewAccount {
                    label,
                    address: c.account.clone(),
                    display_name: None,
                    imap: imap_server.clone(),
                    smtp: smtp_server.clone(),
                    username: c.account.clone(),
                    secret: NewSecret::OAuth(c.connection_id),
                };
                accounts::create(&mut tx, &state.envelope, scope, new, folders).await?;
                tx.commit().await.map_err(db_err)?;
            }
            (None, Err(e)) => return Err(Error::field("server", &code_of(e))),
        }
        Ok(())
    }
    .await;
    match (outcome, checked) {
        (Ok(()), Ok(_)) => Ok(()),
        (Ok(()), Err(e)) => Err(code_of(&e)),
        (Err(e), _) => {
            if c.target_id.is_none() {
                crate::routes::oauth::drop_connection(state, scope, c.connection_id).await;
            }
            Err(code_of(&e))
        }
    }
}
