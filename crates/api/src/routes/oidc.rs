//! Sign-in with an OpenID Connect provider (B-009): start, callback, and linked accounts.

use axum::{
    Json,
    extract::{Path, Query, State},
    http::{StatusCode, header},
    response::{IntoResponse, Redirect, Response},
};
use axum_extra::extract::cookie::{Cookie, CookieJar, SameSite};
use bragnan_core::{Error, ErrorKind};
use bragnan_identity::{SessionKind, bootstrap, oidc, password};
use serde::{Deserialize, Serialize};
use utoipa::{IntoParams, ToSchema};
use uuid::Uuid;

use crate::{
    auth::{Authed, ClientMeta, SESSION_COOKIE, limit_key, session_cookies},
    error::{ApiResult, Problem},
    state::AppState,
};

/// Ties an attempt to the browser that started it.
const BINDING_COOKIE: &str = "bragnan_oidc";
const BINDING_PATH: &str = "/api/v1/auth/oidc";

fn provider(state: &AppState) -> Result<&oidc::Provider, Error> {
    state.oidc.as_deref().ok_or_else(Error::not_found)
}

fn binding_cookie(state: &AppState, value: String) -> Cookie<'static> {
    Cookie::build((BINDING_COOKIE, value))
        .http_only(true)
        .secure(state.cfg.secure_cookies())
        // Lax: the provider sends the browser back with a top-level GET.
        .same_site(SameSite::Lax)
        .path(BINDING_PATH)
        .max_age(time::Duration::minutes(10))
        .build()
}

#[derive(Serialize, ToSchema)]
#[schema(as = OidcStatus)]
pub struct StatusDto {
    pub enabled: bool,
    /// Shown on the button: "Continue with {name}".
    pub name: Option<String>,
    /// The same, of the SAML provider (ADR-0208), when there is one.
    pub saml: Option<String>,
    /// The company directory whose passwords also open an account: people type the name of their account
    /// there, which may not be an address.
    pub directory: Option<String>,
    /// Nobody has set this instance up, and it expects its owner to arrive through the provider:
    /// the setup page offers the button instead of asking for a setup link.
    pub owner_sign_in: bool,
    /// The provider is the account of who hosts this instance (ADR-0148): most people here have no
    /// password of their own, so the sign-in page offers it first.
    pub first: bool,
}

#[utoipa::path(get, operation_id = "oidcStatus", path = "/api/v1/auth/oidc", tag = "auth",
    responses((status = 200, body = StatusDto)))]
pub async fn status(State(state): State<AppState>) -> Json<StatusDto> {
    let owner_sign_in = match state.oidc.as_deref() {
        Some(p) if p.names_an_owner() => !bootstrap::is_initialized(&state.db).await.unwrap_or(true),
        _ => false,
    };
    Json(StatusDto {
        enabled: state.oidc.is_some(),
        name: state.oidc.as_ref().map(|p| p.name().to_owned()),
        saml: state.saml.as_ref().map(|p| p.name().to_owned()),
        directory: state.ldap.as_ref().map(|d| d.name().to_owned()),
        owner_sign_in,
        first: state.oidc.is_some() && state.cfg.cloud_account_url.is_some(),
    })
}

/// Sends the browser to the provider to sign in.
#[utoipa::path(get, operation_id = "oidcStart", path = "/api/v1/auth/oidc/start", tag = "auth",
    responses((status = 303, description = "To the provider"), (status = 404, body = Problem),
              (status = 429, body = Problem)))]
pub async fn start(
    State(state): State<AppState>,
    ClientMeta(meta): ClientMeta,
    jar: CookieJar,
) -> ApiResult<(CookieJar, Redirect)> {
    let p = provider(&state)?;
    if !state.auth_limiter.check(&limit_key(&meta, "oidc")) {
        return Err(Error::new(ErrorKind::RateLimited, "Too many attempts. Try again later.").into());
    }
    let started = oidc::begin(&state.db, p, SessionKind::Web, None).await?;
    let jar = jar.add(binding_cookie(&state, started.binding.expose().clone()));
    Ok((jar, Redirect::to(&started.url)))
}

#[derive(Deserialize, ToSchema)]
#[schema(as = OidcLinkRequest)]
pub struct LinkRequest {
    /// The account password: linking adds a way to sign in.
    pub password: String,
}

#[derive(Serialize, ToSchema)]
#[schema(as = OidcLinkStart)]
pub struct LinkStartDto {
    /// Send the browser here; it comes back to My Bragnan → Security.
    pub url: String,
}

#[utoipa::path(post, operation_id = "oidcLink", path = "/api/v1/me/identities/oidc", tag = "auth",
    request_body = LinkRequest,
    responses((status = 200, body = LinkStartDto), (status = 404, body = Problem), (status = 422, body = Problem),
              (status = 429, body = Problem)))]
pub async fn link(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    jar: CookieJar,
    Json(req): Json<LinkRequest>,
) -> ApiResult<(CookieJar, Json<LinkStartDto>)> {
    let p = provider(&state)?;
    if !state.auth_limiter.check(&format!("reauth|{}", ctx.user_id)) {
        return Err(Error::new(ErrorKind::RateLimited, "Too many attempts. Try again later.").into());
    }
    if !password::verify_user(&state.db, ctx.user_id, req.password).await? {
        return Err(Error::field("password", "incorrect").into());
    }
    let started = oidc::begin(&state.db, p, SessionKind::Web, Some(ctx.scope())).await?;
    let jar = jar.add(binding_cookie(&state, started.binding.expose().clone()));
    Ok((jar, Json(LinkStartDto { url: started.url })))
}

#[derive(Deserialize, IntoParams)]
pub struct CallbackQuery {
    pub state: Option<String>,
    pub code: Option<String>,
    /// Set by the provider when the person cancelled or it refused.
    pub error: Option<String>,
}

/// Where an account is linked to the provider: My Bragnan → Security.
const SECURITY: &str = "/account/security";

/// Where the provider sends the browser back. Always answers with a redirect into the web app;
/// the outcome travels in the URL fragment, which never reaches a server.
#[utoipa::path(get, operation_id = "oidcCallback", path = "/api/v1/auth/oidc/callback", tag = "auth",
    params(CallbackQuery), responses((status = 303, description = "Back into the web app")))]
pub async fn callback(
    State(state): State<AppState>,
    ClientMeta(meta): ClientMeta,
    jar: CookieJar,
    Query(q): Query<CallbackQuery>,
) -> Response {
    let signed_in_before = jar.get(SESSION_COOKIE).is_some();
    let binding = jar.get(BINDING_COOKIE).map(|c| c.value().to_owned());
    let jar = jar.remove(Cookie::build(BINDING_COOKIE).path(BINDING_PATH).build());
    let of = match (state.oidc.as_deref(), q.state, q.code, q.error) {
        (Some(p), Some(st), Some(code), None) => {
            let ttls = super::auth::ttls(&state);
            oidc::complete(&state.db, p, &st, binding.as_deref(), &code, ttls, &meta).await
        }
        _ => Err(Error::unauthenticated()),
    };
    back(&state, jar, Outcome { of, signed_in_before }).await
}

/// How a sign-in elsewhere ended, and whether somebody was signed in here when it started.
pub(super) struct Outcome {
    pub of: Result<oidc::Completed, Error>,
    pub signed_in_before: bool,
}

/// Sends the browser back into the web app, signed in or with what to say in the fragment. The same for every
/// provider: the page only knows one way of being told.
pub(super) async fn back(state: &AppState, jar: CookieJar, outcome: Outcome) -> Response {
    let base = &state.cfg.public_url;
    let fail = |jar: CookieJar, what: &str| {
        let page = if outcome.signed_in_before {
            SECURITY
        } else {
            "/login"
        };
        (jar, Redirect::to(&format!("{base}{page}#oidc={what}"))).into_response()
    };
    match outcome.of {
        Ok(oidc::Completed::SignedIn {
            session, first_admin, ..
        }) => {
            if first_admin {
                tracing::info!("instance set up by its owner through the sign-in provider");
                // As after setup with a link: the provider the host supplies needs an
                // administrator to exist, and is written now (ADR-0050).
                if let Err(e) = bragnan_agent::providers::ensure_managed(
                    &state.db,
                    &state.envelope,
                    state.cfg.mode,
                    state.cfg.managed_provider.as_ref(),
                )
                .await
                {
                    tracing::error!(error = %e.message, "the managed model provider could not be set up");
                }
                super::autonomy::at_setup(state, session.token.expose(), None).await;
            }
            let jar = session_cookies(jar, &session, state.cfg.secure_cookies());
            (jar, Redirect::to(&format!("{base}/"))).into_response()
        }
        Ok(oidc::Completed::SecondFactor { challenge, .. }) => (
            jar,
            Redirect::to(&format!("{base}/login#challenge={}", challenge.expose())),
        )
            .into_response(),
        Ok(oidc::Completed::Linked) => {
            (jar, Redirect::to(&format!("{base}{SECURITY}#oidc=linked"))).into_response()
        }
        Ok(oidc::Completed::NoAccount) => {
            (jar, Redirect::to(&format!("{base}/login#oidc=no_account"))).into_response()
        }
        Err(e) if e.kind == ErrorKind::Conflict => fail(jar, "taken"),
        Err(_) => fail(jar, "failed"),
    }
}

/// Where a linked account is from.
#[derive(Serialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum IdentityWay {
    Oidc,
    Saml,
    /// The passwords of a company directory.
    Ldap,
}

#[derive(Serialize, ToSchema)]
#[schema(as = LinkedIdentity)]
pub struct IdentityDto {
    pub id: Uuid,
    pub way: IdentityWay,
    pub email: Option<String>,
    #[schema(value_type = String, format = DateTime)]
    pub created_at: String,
    #[schema(value_type = Option<String>, format = DateTime)]
    pub last_used_at: Option<String>,
}

fn rfc3339(t: time::OffsetDateTime) -> String {
    t.format(&time::format_description::well_known::Rfc3339)
        .unwrap_or_default()
}

#[utoipa::path(get, operation_id = "listIdentities", path = "/api/v1/me/identities", tag = "auth",
    responses((status = 200, body = Vec<IdentityDto>)))]
pub async fn list(State(state): State<AppState>, Authed(ctx): Authed) -> ApiResult<Json<Vec<IdentityDto>>> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let rows = oidc::list(&mut tx, ctx.scope()).await?;
    tx.commit().await.map_err(bragnan_db::db_err)?;
    Ok(Json(
        rows.into_iter()
            .map(|r| IdentityDto {
                id: r.id,
                way: match r.way.as_str() {
                    "saml" => IdentityWay::Saml,
                    "ldap" => IdentityWay::Ldap,
                    _ => IdentityWay::Oidc,
                },
                email: r.email,
                created_at: rfc3339(r.created_at),
                last_used_at: r.last_used_at.map(rfc3339),
            })
            .collect(),
    ))
}

#[utoipa::path(delete, operation_id = "unlinkIdentity", path = "/api/v1/me/identities/{id}", tag = "auth",
    params(("id" = Uuid, Path)), responses((status = 204), (status = 404, body = Problem)))]
pub async fn unlink(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
) -> ApiResult<impl IntoResponse> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    oidc::unlink(&mut tx, ctx.scope(), id).await?;
    tx.commit().await.map_err(bragnan_db::db_err)?;
    Ok((StatusCode::NO_CONTENT, [(header::CACHE_CONTROL, "no-store")]))
}
