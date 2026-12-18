//! Addresses on the instance's own domain (ADR-0074), through Relaynest: the domain for
//! administrators, each person's addresses and messages for themselves, and the mail providers'
//! calls passed on to Relaynest.

use axum::{
    Json,
    body::Bytes,
    extract::{Path, Query, State},
    http::{HeaderMap, StatusCode, Uri, header},
    response::{IntoResponse, Response},
};
use bragnan_addresses::{Address, CallError, DomainView, MessageDetail, Messages, NewAddress};
use bragnan_core::Error;
use bragnan_core::error::ErrorKind;
use bragnan_db::{AuditEntry, audit, db_err, sqlx};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use utoipa::{IntoParams, ToSchema};
use uuid::Uuid;

use crate::{
    auth::Authed,
    error::{ApiResult, Problem},
    state::AppState,
};

fn admin_only(ctx: &bragnan_identity::session::AuthContext) -> Result<(), Error> {
    if ctx.is_instance_admin {
        Ok(())
    } else {
        Err(Error::new(
            ErrorKind::Forbidden,
            "Only instance administrators can do this.",
        ))
    }
}

async fn record(
    state: &AppState,
    ctx: &bragnan_identity::session::AuthContext,
    action: &str,
    target: Option<String>,
    metadata: Value,
) -> Result<(), Error> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let entry = AuditEntry {
        tenant_id: Some(ctx.tenant_id),
        actor_type: "user",
        actor_id: Some(ctx.user_id),
        target_type: Some("own_address"),
        target_id: target,
        metadata,
        ..AuditEntry::new(action, "success")
    };
    audit(&mut tx, entry).await?;
    tx.commit().await.map_err(db_err)
}

/// The domain, as an administrator sets it up.
#[derive(Serialize, ToSchema)]
#[schema(as = AddressesAdmin)]
pub struct AdminView {
    /// Relaynest was installed (Administration, Server).
    pub installed: bool,
    /// It answers with the installer's token.
    pub reachable: bool,
    /// The mail providers it can send through, while no domain is set up.
    pub providers: Vec<bragnan_addresses::relaynest::ProviderDefinition>,
    pub domain: Option<DomainView>,
    /// The instance's verified domains and its main domain (ADR-0075), the one chosen for email
    /// first: offered while no domain is set up. Their ownership is proved; their mail records are
    /// checked here.
    pub domain_choices: Vec<String>,
}

/// The domains the assistant offers: the one chosen in Domains, the other verified ones, then the
/// main domain when it is a public name.
async fn choices(state: &AppState, tx: &mut bragnan_db::Tx) -> Result<Vec<String>, Error> {
    let main = crate::routes::domains::main_host(state);
    let mut rows = bragnan_domains::verified(tx, &main).await?;
    rows.sort_by_key(|r| !r.use_for_mail);
    let mut out: Vec<String> = rows.into_iter().map(|r| r.domain).collect();
    if bragnan_core::hostname::is_normalized(&main) {
        out.push(main);
    }
    Ok(out)
}

#[utoipa::path(get, operation_id = "getAddressesAdmin", path = "/api/v1/admin/addresses", tag = "addresses",
    responses((status = 200, body = AdminView), (status = 403, body = Problem)))]
pub async fn admin_view(State(state): State<AppState>, Authed(ctx): Authed) -> ApiResult<Json<AdminView>> {
    admin_only(&ctx)?;
    let Some(client) = state.addresses.relaynest.clone() else {
        return Ok(Json(AdminView {
            installed: false,
            reachable: false,
            providers: Vec::new(),
            domain: None,
            domain_choices: Vec::new(),
        }));
    };
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let set_up = bragnan_addresses::domain(&mut tx).await?;
    let domain_choices = if set_up.is_none() {
        choices(&state, &mut tx).await?
    } else {
        Vec::new()
    };
    tx.commit().await.map_err(db_err)?;
    let (reachable, providers, domain) = match set_up {
        Some((_, id, _)) => match client.domain(id).await {
            Ok(d) => (true, Vec::new(), Some(state.addresses.view(d).await)),
            Err(CallError::Unavailable) => (false, Vec::new(), None),
            Err(e) => return Err(bragnan_addresses::refusal(e, "domain").into()),
        },
        None => match client.providers().await {
            Ok(p) => (true, p, None),
            Err(_) => (false, Vec::new(), None),
        },
    };
    Ok(Json(AdminView {
        installed: true,
        reachable,
        providers,
        domain,
        domain_choices,
    }))
}

#[derive(Deserialize, ToSchema)]
#[schema(as = AddressesDomainRequest)]
pub struct DomainRequest {
    /// One of the providers' `key`.
    pub provider: String,
    /// The provider's settings, as its fields describe them. Passed on to Relaynest, which keeps
    /// the secret ones encrypted; Bragnan keeps none of them.
    pub config: Value,
    /// The domain (or subdomain) the addresses are at.
    pub domain: String,
    /// Also receive mail at these addresses (the provider must be able to).
    #[serde(default = "yes")]
    pub receiving: bool,
}

fn yes() -> bool {
    true
}

#[utoipa::path(post, operation_id = "setUpAddressesDomain", path = "/api/v1/admin/addresses/domain", tag = "addresses",
    request_body = DomainRequest,
    responses((status = 200, body = DomainView), (status = 403, body = Problem), (status = 409, body = Problem),
              (status = 422, body = Problem), (status = 503, body = Problem)))]
pub async fn set_up_domain(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Json(req): Json<DomainRequest>,
) -> ApiResult<Json<DomainView>> {
    admin_only(&ctx)?;
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let view = state
        .addresses
        .set_up(&mut tx, &req.provider, &req.config, &req.domain, req.receiving)
        .await?;
    // When it is one of the instance's domains, Domains says it carries the addresses.
    bragnan_domains::mark_mail(&mut tx, &view.name).await?;
    tx.commit().await.map_err(db_err)?;
    record(
        &state,
        &ctx,
        "admin.addresses.domain",
        None,
        json!({ "domain": view.name, "provider": req.provider, "receiving": req.receiving }),
    )
    .await?;
    Ok(Json(view))
}

#[utoipa::path(post, operation_id = "checkAddressesDomain", path = "/api/v1/admin/addresses/check", tag = "addresses",
    responses((status = 200, body = DomainView), (status = 403, body = Problem), (status = 409, body = Problem),
              (status = 503, body = Problem)))]
pub async fn check_domain(State(state): State<AppState>, Authed(ctx): Authed) -> ApiResult<Json<DomainView>> {
    admin_only(&ctx)?;
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let view = state.addresses.check(&mut tx).await?;
    tx.commit().await.map_err(db_err)?;
    let view = view.ok_or_else(|| Error::new(ErrorKind::Conflict, "No domain is set up yet."))?;
    Ok(Json(view))
}

/// Why a person has no addresses yet.
#[derive(Serialize, ToSchema, Clone, Copy)]
#[serde(rename_all = "snake_case")]
#[schema(as = OwnAddressesUnavailable)]
pub enum Unavailable {
    /// Relaynest is not installed.
    NotInstalled,
    /// No domain is set up.
    NoDomain,
}

#[derive(Serialize, ToSchema)]
#[schema(as = OwnAddresses)]
pub struct MyView {
    /// Set when addresses cannot be created here, and why.
    pub unavailable: Option<Unavailable>,
    pub domain: Option<String>,
    pub addresses: Vec<Address>,
    pub max_aliases: i64,
    pub max_temporary: i64,
    pub max_hours: i64,
}

#[utoipa::path(get, operation_id = "listOwnAddresses", path = "/api/v1/me/addresses", tag = "addresses",
    responses((status = 200, body = MyView), (status = 401, body = Problem)))]
pub async fn mine(State(state): State<AppState>, Authed(ctx): Authed) -> ApiResult<Json<MyView>> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let domain = bragnan_addresses::domain(&mut tx).await?.map(|d| d.2);
    let addresses = state.addresses.list(&mut tx).await?;
    tx.commit().await.map_err(db_err)?;
    let unavailable = if state.addresses.relaynest.is_none() {
        Some(Unavailable::NotInstalled)
    } else if domain.is_none() {
        Some(Unavailable::NoDomain)
    } else {
        None
    };
    Ok(Json(MyView {
        unavailable,
        domain,
        addresses,
        max_aliases: bragnan_addresses::MAX_ALIASES,
        max_temporary: bragnan_addresses::MAX_TEMPORARY,
        max_hours: bragnan_addresses::MAX_HOURS,
    }))
}

#[utoipa::path(post, operation_id = "createOwnAddress", path = "/api/v1/me/addresses", tag = "addresses",
    request_body = NewAddress,
    responses((status = 201, body = Address), (status = 409, body = Problem), (status = 422, body = Problem),
              (status = 503, body = Problem)))]
pub async fn create(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Json(req): Json<NewAddress>,
) -> ApiResult<(StatusCode, Json<Address>)> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let name: Option<String> = sqlx::query_scalar("SELECT display_name FROM users WHERE id = $1")
        .bind(ctx.user_id)
        .fetch_optional(&mut *tx)
        .await
        .map_err(db_err)?;
    let address = state
        .addresses
        .create(&mut tx, ctx.scope(), name.as_deref(), &req)
        .await?;
    tx.commit().await.map_err(db_err)?;
    record(
        &state,
        &ctx,
        "addresses.create",
        Some(address.id.to_string()),
        json!({ "kind": address.kind }),
    )
    .await?;
    Ok((StatusCode::CREATED, Json(address)))
}

#[utoipa::path(delete, operation_id = "removeOwnAddress", path = "/api/v1/me/addresses/{id}", tag = "addresses",
    params(("id" = Uuid, Path)),
    responses((status = 204), (status = 404, body = Problem), (status = 409, body = Problem)))]
pub async fn remove(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
) -> ApiResult<StatusCode> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let gone = state.addresses.remove(&mut tx, id).await?;
    tx.commit().await.map_err(db_err)?;
    record(
        &state,
        &ctx,
        "addresses.remove",
        Some(id.to_string()),
        json!({ "kind": gone.kind }),
    )
    .await?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize, IntoParams)]
pub struct PageQuery {
    pub page: Option<u32>,
}

#[utoipa::path(get, operation_id = "listOwnMessages", path = "/api/v1/me/addresses/messages", tag = "addresses",
    params(PageQuery),
    responses((status = 200, body = Messages), (status = 404, body = Problem), (status = 503, body = Problem)))]
pub async fn messages(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Query(q): Query<PageQuery>,
) -> ApiResult<Json<Messages>> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let list = state.addresses.messages(&mut tx, q.page.unwrap_or(1)).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(Json(list))
}

#[utoipa::path(get, operation_id = "getOwnMessage", path = "/api/v1/me/addresses/messages/{id}", tag = "addresses",
    params(("id" = Uuid, Path)),
    responses((status = 200, body = MessageDetail), (status = 404, body = Problem), (status = 503, body = Problem)))]
pub async fn message(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<MessageDetail>> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let m = state.addresses.message(&mut tx, id).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(Json(m))
}

#[derive(Deserialize, ToSchema)]
#[schema(as = OwnMessageSend)]
pub struct SendRequest {
    /// One of the person's addresses; the main one when absent.
    pub from: Option<String>,
    pub to: Vec<String>,
    pub subject: String,
    pub text: String,
}

#[derive(Serialize, ToSchema)]
#[schema(as = OwnMessageSent)]
pub struct Sent {
    pub from: String,
    pub message: bragnan_addresses::Message,
}

#[utoipa::path(post, operation_id = "sendOwnMessage", path = "/api/v1/me/addresses/messages", tag = "addresses",
    request_body = SendRequest,
    responses((status = 202, body = Sent), (status = 404, body = Problem), (status = 422, body = Problem),
              (status = 503, body = Problem)))]
pub async fn send(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    headers: HeaderMap,
    Json(req): Json<SendRequest>,
) -> ApiResult<(StatusCode, Json<Sent>)> {
    // The browser sends a key per message written, so a second click sends nothing more.
    let key = headers
        .get("idempotency-key")
        .and_then(|v| v.to_str().ok())
        .filter(|k| (8..=100).contains(&k.len()) && k.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-'))
        .map_or_else(|| Uuid::now_v7().to_string(), str::to_owned);
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let (from, message) = state
        .addresses
        .send(
            &mut tx,
            req.from.as_deref(),
            &req.to,
            &req.subject,
            &req.text,
            &format!("{}-{key}", ctx.user_id),
        )
        .await?;
    tx.commit().await.map_err(db_err)?;
    record(
        &state,
        &ctx,
        "addresses.send",
        Some(message.id.to_string()),
        json!({ "recipients": req.to.len() }),
    )
    .await?;
    Ok((StatusCode::ACCEPTED, Json(Sent { from, message })))
}

/// Mail providers post incoming mail and delivery events here; Relaynest checks their signature.
/// Nothing else of Relaynest is reachable from outside.
pub async fn webhook(
    State(state): State<AppState>,
    Path(rest): Path<String>,
    uri: Uri,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let Some(client) = state.addresses.relaynest.clone() else {
        return StatusCode::NOT_FOUND.into_response();
    };
    match client
        .forward_webhook(&rest, uri.query(), &headers, body.to_vec())
        .await
    {
        Ok((status, kind, bytes)) => {
            let mut res = (
                StatusCode::from_u16(status).unwrap_or(StatusCode::BAD_GATEWAY),
                bytes,
            )
                .into_response();
            if let Some(k) = kind.and_then(|k| k.parse().ok()) {
                res.headers_mut().insert(header::CONTENT_TYPE, k);
            }
            res
        }
        Err(CallError::Refused { .. }) => StatusCode::NOT_FOUND.into_response(),
        // The provider retries later; the message is not lost.
        Err(CallError::Unavailable) => StatusCode::SERVICE_UNAVAILABLE.into_response(),
    }
}
