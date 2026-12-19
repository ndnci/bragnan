//! Card issuers and the virtual cards made there (ADR-0079): the issuers Bragnan speaks to, the
//! person's connections to them, and the cards made for their purchases. Credentials are kept in
//! the vault and never returned; card numbers are never returned at all.

use std::collections::BTreeMap;

use axum::{
    Json,
    extract::{Path, Query, State},
    http::StatusCode,
    response::{IntoResponse, Redirect, Response},
};
use bragnan_cards::catalog::{self, Entry};
use bragnan_cards::{Environment, Kind};
use bragnan_core::error::ErrorKind;
use bragnan_core::{Error, app_links};
use bragnan_db::db_err;
use bragnan_vault::issued::{self, IssuedCard};
use bragnan_vault::issuers::{self, Connection, NewConnection};
use serde::{Deserialize, Serialize};
use utoipa::{IntoParams, ToSchema};
use uuid::Uuid;
use zeroize::Zeroize;

use crate::{
    auth::Authed,
    error::{ApiError, ApiResult, Problem},
    state::AppState,
};

fn limited(state: &AppState, user: Uuid) -> Result<(), Error> {
    // Each call reaches the issuer: limited like sign-in attempts.
    if state.auth_limiter.check(&format!("card-issuer|{user}")) {
        Ok(())
    } else {
        Err(Error::new(
            ErrorKind::RateLimited,
            "Too many attempts. Try again in a few minutes.",
        ))
    }
}

/// The issuers Bragnan can make cards at: who they are for, where they work, what they can do and
/// what connecting one asks for.
#[utoipa::path(get, operation_id = "cardIssuerCatalog", path = "/api/v1/card-issuers/catalog", tag = "vault",
    responses((status = 200, body = [Entry])))]
pub async fn catalog(Authed(_ctx): Authed) -> Json<Vec<Entry>> {
    Json(catalog::ENTRIES.to_vec())
}

#[utoipa::path(get, operation_id = "listCardIssuers", path = "/api/v1/card-issuers", tag = "vault",
    responses((status = 200, body = [Connection])))]
pub async fn list(State(state): State<AppState>, Authed(ctx): Authed) -> ApiResult<Json<Vec<Connection>>> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let rows = issuers::list(&mut tx).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(Json(rows))
}

/// What the person typed: the issuer's credentials, as its catalog entry names them, and the
/// billing details a checkout may ask for. Wiped after the request.
#[derive(Deserialize, ToSchema)]
#[schema(as = ConnectCardIssuer)]
pub struct ConnectRequest {
    pub kind: Kind,
    pub environment: Environment,
    /// 1 to 60 characters.
    pub label: String,
    /// The catalog entry's fields, by key.
    pub credentials: BTreeMap<String, String>,
    /// `holder`, `address_line1`, `address_line2`, `postal_code`, `city`, `region`, `country`,
    /// `email`, `phone`: all optional.
    #[serde(default)]
    pub billing: BTreeMap<String, String>,
}

fn wipe(map: &mut BTreeMap<String, String>) {
    for v in map.values_mut() {
        v.zeroize();
    }
}

impl Drop for ConnectRequest {
    fn drop(&mut self) {
        wipe(&mut self.credentials);
    }
}

/// Connects an issuer. One that the person allows on its own site (`capabilities.sign_in`) waits
/// in `sign_in` for that; any other is checked at once, and kept even when the check fails, with
/// the reason.
#[utoipa::path(post, operation_id = "connectCardIssuer", path = "/api/v1/card-issuers", tag = "vault",
    request_body = ConnectRequest,
    responses((status = 201, body = Connection), (status = 409, body = Problem), (status = 422, body = Problem), (status = 429, body = Problem)))]
pub async fn connect(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Json(mut req): Json<ConnectRequest>,
) -> ApiResult<(StatusCode, Json<Connection>)> {
    limited(&state, ctx.user_id)?;
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let made = issuers::create(
        &mut tx,
        &state.envelope,
        ctx.scope(),
        NewConnection {
            kind: req.kind,
            environment: req.environment,
            label: std::mem::take(&mut req.label),
            credentials: std::mem::take(&mut req.credentials),
            billing: std::mem::take(&mut req.billing),
        },
    )
    .await?;
    tx.commit().await.map_err(db_err)?;
    let connection = if made.status == "sign_in" {
        made
    } else {
        issuers::check(&state.db, &state.envelope, ctx.scope(), made.id).await?
    };
    Ok((StatusCode::CREATED, Json(connection)))
}

/// Asks the issuer again whether the credentials work.
#[utoipa::path(post, operation_id = "checkCardIssuer", path = "/api/v1/card-issuers/{id}/check", tag = "vault",
    params(("id" = Uuid, Path)),
    responses((status = 200, body = Connection), (status = 404, body = Problem), (status = 429, body = Problem)))]
pub async fn check(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<Connection>> {
    limited(&state, ctx.user_id)?;
    Ok(Json(
        issuers::check(&state.db, &state.envelope, ctx.scope(), id).await?,
    ))
}

/// The issuer the assistant uses when it makes a card.
#[utoipa::path(post, operation_id = "defaultCardIssuer", path = "/api/v1/card-issuers/{id}/default", tag = "vault",
    params(("id" = Uuid, Path)),
    responses((status = 200, body = Connection), (status = 404, body = Problem)))]
pub async fn make_default(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<Connection>> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let c = issuers::make_default(&mut tx, id).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(Json(c))
}

#[derive(Serialize, ToSchema)]
#[schema(as = CardIssuerSignIn)]
pub struct SignInDto {
    /// Where to send the browser: the issuer's own page, which sends it back here.
    pub url: String,
}

/// Starts allowing Bragnan on the issuer's site (OAuth), for issuers that work that way.
#[utoipa::path(post, operation_id = "signInCardIssuer", path = "/api/v1/card-issuers/{id}/sign-in", tag = "vault",
    params(("id" = Uuid, Path)),
    responses((status = 200, body = SignInDto), (status = 404, body = Problem), (status = 409, body = Problem), (status = 429, body = Problem)))]
pub async fn sign_in(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<SignInDto>> {
    limited(&state, ctx.user_id)?;
    let url = issuers::sign_in(&state.db, &state.envelope, ctx.scope(), id).await?;
    Ok(Json(SignInDto { url }))
}

#[derive(Deserialize, IntoParams)]
pub struct CallbackQuery {
    pub state: Option<String>,
    pub code: Option<String>,
    /// Set by the issuer when the person cancelled or it refused.
    pub error: Option<String>,
}

/// Where an issuer sends the browser back. Always answers with a redirect into the web app; the
/// outcome travels in the URL fragment (`/vault/payments#card-issuer=<outcome>`): `connected`, `cancelled`,
/// `expired` or the failure's code.
#[utoipa::path(get, operation_id = "cardIssuerCallback", path = "/api/v1/card-issuers/callback", tag = "vault",
    params(CallbackQuery), responses((status = 303, description = "Back into the web app")))]
pub async fn callback(
    State(state): State<AppState>,
    auth: Result<Authed, ApiError>,
    Query(mut q): Query<CallbackQuery>,
) -> Response {
    let base = state.cfg.public_url.trim_end_matches('/').to_owned();
    let back = |outcome: &str| {
        Redirect::to(&format!("{base}{}#card-issuer={outcome}", app_links::PAYMENTS)).into_response()
    };
    // Only the person who started the sign-in can finish it: their session finds the attempt.
    let Ok(Authed(ctx)) = auth else {
        return Redirect::to(&format!("{base}/login")).into_response();
    };
    let st = q.state.take().filter(|s| !s.is_empty() && s.len() <= 200);
    let code = q.code.take().filter(|c| !c.is_empty() && c.len() <= 2048);
    let outcome = match (st, code, q.error.is_some()) {
        (_, _, true) => "cancelled".to_owned(),
        (Some(st), Some(mut code), false) => {
            let done = issuers::signed_in(&state.db, &state.envelope, ctx.scope(), &st, &code).await;
            code.zeroize();
            match done {
                Ok(c) if c.status == "active" => "connected".to_owned(),
                Ok(c) => c.error.unwrap_or_else(|| "failed".to_owned()),
                Err(e) if e.kind == ErrorKind::Conflict => "expired".to_owned(),
                Err(e) => {
                    tracing::info!(error = %e.message, "card issuer sign-in not completed");
                    "failed".to_owned()
                }
            }
        }
        _ => "expired".to_owned(),
    };
    back(&outcome)
}

/// New credentials (a key that changed), the billing details, or both. An empty secret field
/// keeps the saved value. Wiped after the request.
#[derive(Deserialize, ToSchema)]
#[schema(as = UpdateCardIssuer)]
pub struct UpdateRequest {
    #[serde(default)]
    pub credentials: BTreeMap<String, String>,
    pub billing: Option<BTreeMap<String, String>>,
}

impl Drop for UpdateRequest {
    fn drop(&mut self) {
        wipe(&mut self.credentials);
    }
}

#[utoipa::path(put, operation_id = "updateCardIssuer", path = "/api/v1/card-issuers/{id}", tag = "vault",
    params(("id" = Uuid, Path)), request_body = UpdateRequest,
    responses((status = 200, body = Connection), (status = 404, body = Problem), (status = 422, body = Problem), (status = 429, body = Problem)))]
pub async fn update(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
    Json(mut req): Json<UpdateRequest>,
) -> ApiResult<Json<Connection>> {
    limited(&state, ctx.user_id)?;
    let c = issuers::replace_credentials(
        &state.db,
        &state.envelope,
        ctx.scope(),
        id,
        std::mem::take(&mut req.credentials),
        req.billing.take(),
    )
    .await?;
    Ok(Json(c))
}

/// The billing details kept on a connection, to edit them: never a credential.
#[utoipa::path(get, operation_id = "cardIssuerBilling", path = "/api/v1/card-issuers/{id}/billing", tag = "vault",
    params(("id" = Uuid, Path)),
    responses((status = 200, body = BTreeMap<String, String>), (status = 404, body = Problem)))]
pub async fn billing(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<BTreeMap<String, String>>> {
    Ok(Json(
        issuers::billing_of(&state.db, &state.envelope, ctx.scope(), id).await?,
    ))
}

/// Disconnects an issuer: its open cards are closed first, and it is kept while one cannot be.
#[utoipa::path(delete, operation_id = "disconnectCardIssuer", path = "/api/v1/card-issuers/{id}", tag = "vault",
    params(("id" = Uuid, Path)),
    responses((status = 204), (status = 404, body = Problem), (status = 409, body = Problem)))]
pub async fn disconnect(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
) -> ApiResult<StatusCode> {
    issuers::delete(&state.db, &state.envelope, ctx.scope(), id).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// The cards made for the person's purchases, latest first: never a number.
#[utoipa::path(get, operation_id = "listIssuedCards", path = "/api/v1/issued-cards", tag = "vault",
    responses((status = 200, body = [IssuedCard])))]
pub async fn cards(State(state): State<AppState>, Authed(ctx): Authed) -> ApiResult<Json<Vec<IssuedCard>>> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let rows = issued::list(&mut tx, 100).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(Json(rows))
}

/// Closes a card now, at its issuer.
#[utoipa::path(post, operation_id = "closeIssuedCard", path = "/api/v1/issued-cards/{id}/close", tag = "vault",
    params(("id" = Uuid, Path)),
    responses((status = 200, body = IssuedCard), (status = 404, body = Problem), (status = 502, body = Problem)))]
pub async fn close(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<IssuedCard>> {
    limited(&state, ctx.user_id)?;
    Ok(Json(
        issued::close(&state.db, &state.envelope, ctx.scope(), id).await?,
    ))
}
