//! The instance's outgoing email (ADR-0061), for instance administrators: the account Bragnan
//! sends its own messages from. The server is checked before anything is saved; the password is
//! sealed and never returned. While the environment sets it, it is shown and cannot be changed.

use axum::{Json, extract::State};
use bragnan_core::Error;
use bragnan_db::db_err;
use bragnan_identity::session::AuthContext;
use bragnan_mail::{Security, Server};
use bragnan_notify::email::{Email, Mailer, SmtpMailer};
use bragnan_notify::outgoing::{self, New, Source};
use serde::{Deserialize, Serialize};
use time::OffsetDateTime;
use utoipa::ToSchema;
use zeroize::Zeroizing;

use crate::{
    auth::Authed,
    error::{ApiResult, Problem},
    routes::mail::{limit, on},
    state::AppState,
};

/// The account in use, without its password.
#[derive(Serialize, ToSchema)]
pub struct OutgoingEmailAccount {
    /// `environment`: set by whoever runs the server, read-only here.
    pub source: Source,
    pub host: String,
    pub port: u16,
    /// `tls`, `starttls` or `none`.
    pub security: String,
    /// `None`: the server asks for no sign-in.
    pub username: Option<String>,
    pub from_address: String,
    pub from_name: Option<String>,
    #[serde(with = "time::serde::rfc3339::option")]
    #[schema(value_type = Option<String>, format = DateTime)]
    pub updated_at: Option<OffsetDateTime>,
}

#[derive(Serialize, ToSchema)]
pub struct OutgoingEmail {
    /// `None`: the instance cannot send email.
    pub account: Option<OutgoingEmailAccount>,
    /// Where the test goes: the administrator's own address.
    pub test_address: String,
}

#[derive(Deserialize, ToSchema)]
pub struct OutgoingEmailInput {
    pub host: String,
    pub port: u16,
    /// `tls`, `starttls`, or `none` for a server of the local network the operator allowed.
    pub security: String,
    /// Empty: the server asks for no sign-in.
    pub username: Option<String>,
    /// `None` keeps the current one, for the same server and user name only.
    #[schema(value_type = Option<String>)]
    pub password: Option<String>,
    pub from_address: String,
    pub from_name: Option<String>,
}

fn admin(ctx: &AuthContext) -> Result<(), Error> {
    if ctx.is_instance_admin {
        Ok(())
    } else {
        Err(Error::forbidden())
    }
}

async fn view(state: &AppState, ctx: &AuthContext) -> Result<OutgoingEmail, Error> {
    let account = state.outgoing.describe(state.db.system()).await?;
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let test_address = super::notifications::own_address(&mut tx).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(OutgoingEmail {
        account: account.map(|a| OutgoingEmailAccount {
            source: a.source,
            host: a.server.host,
            port: a.server.port,
            security: a.server.security.as_str().into(),
            username: a.username,
            from_address: a.from_address,
            from_name: a.from_name,
            updated_at: a.updated_at,
        }),
        test_address,
    })
}

#[utoipa::path(get, operation_id = "getOutgoingEmail", path = "/api/v1/admin/outgoing-email", tag = "notifications",
    responses((status = 200, body = OutgoingEmail), (status = 403, body = Problem)))]
pub async fn get_outgoing(
    State(state): State<AppState>,
    Authed(ctx): Authed,
) -> ApiResult<Json<OutgoingEmail>> {
    admin(&ctx)?;
    Ok(Json(view(&state, &ctx).await?))
}

/// Saves the account once its server answered and took the sign-in. A connection failure is
/// answered with field `server` and its code (`auth_failed`, `unreachable`, `tls`…).
#[utoipa::path(put, operation_id = "putOutgoingEmail", path = "/api/v1/admin/outgoing-email", tag = "notifications",
    request_body = OutgoingEmailInput,
    responses((status = 200, body = OutgoingEmail), (status = 403, body = Problem), (status = 422, body = Problem)))]
pub async fn put_outgoing(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Json(body): Json<OutgoingEmailInput>,
) -> ApiResult<Json<OutgoingEmail>> {
    admin(&ctx)?;
    limit(&state, &ctx)?;
    let new = New {
        server: Server {
            host: body.host,
            port: body.port,
            security: Security::parse(&body.security).ok_or_else(|| Error::field("security", "invalid"))?,
        },
        username: body.username,
        password: body.password.map(Zeroizing::new),
        from_address: body.from_address,
        from_name: body.from_name,
    };
    let checked = state
        .outgoing
        .check(state.db.system(), &state.envelope, new)
        .await
        .map_err(|e| on("server", e))?;
    let mut tx = state.db.scoped(ctx.scope()).await?;
    outgoing::save(&mut tx, &state.envelope, ctx.scope(), &checked).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(Json(view(&state, &ctx).await?))
}

/// Forgets the account: the instance sends no email any more.
#[utoipa::path(delete, operation_id = "deleteOutgoingEmail", path = "/api/v1/admin/outgoing-email", tag = "notifications",
    responses((status = 200, body = OutgoingEmail), (status = 403, body = Problem), (status = 422, body = Problem)))]
pub async fn delete_outgoing(
    State(state): State<AppState>,
    Authed(ctx): Authed,
) -> ApiResult<Json<OutgoingEmail>> {
    admin(&ctx)?;
    state.outgoing.editable()?;
    let mut tx = state.db.scoped(ctx.scope()).await?;
    outgoing::clear(&mut tx, ctx.scope()).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(Json(view(&state, &ctx).await?))
}

#[derive(Serialize, ToSchema)]
pub struct OutgoingEmailTest {
    /// The mail server took the message for this address.
    pub sent: bool,
    pub address: String,
    /// Why not (`auth_failed`, `unreachable`, `tls`, `rejected`, `not_allowed`…).
    pub reason: Option<String>,
}

/// Sends a message to the administrator's own address, and says whether the server took it.
#[utoipa::path(post, operation_id = "testOutgoingEmail", path = "/api/v1/admin/outgoing-email/test", tag = "notifications",
    responses((status = 200, body = OutgoingEmailTest), (status = 403, body = Problem), (status = 422, body = Problem)))]
pub async fn test_outgoing(
    State(state): State<AppState>,
    Authed(ctx): Authed,
) -> ApiResult<Json<OutgoingEmailTest>> {
    admin(&ctx)?;
    limit(&state, &ctx)?;
    let account = state
        .outgoing
        .load(state.db.system(), &state.envelope)
        .await?
        .ok_or_else(|| Error::field("server", "required"))?;
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let (address, locale): (String, String) =
        bragnan_db::sqlx::query_as("SELECT email::text, locale FROM users WHERE id = app_user()")
            .fetch_one(&mut *tx)
            .await
            .map_err(db_err)?;
    tx.commit().await.map_err(db_err)?;
    let t = bragnan_notify::text::texts(&locale);
    let result = SmtpMailer::new(account)
        .send(&Email {
            to: address.clone(),
            subject: t.outgoing_title.into(),
            text: t.outgoing_body.into(),
        })
        .await;
    Ok(Json(OutgoingEmailTest {
        sent: result.is_ok(),
        address,
        reason: result.err().map(|e| e.code().to_owned()),
    }))
}
