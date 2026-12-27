//! The accounts of a company (ADR-0208): sign-in by SAML, linking one's account to it or to an LDAP directory,
//! the roles that groups give, and the key a directory keeps accounts here with.

use axum::{
    Form, Json,
    extract::{Query, State},
    http::{StatusCode, header},
    response::{IntoResponse, Redirect, Response},
};
use axum_extra::extract::cookie::{Cookie, CookieJar, SameSite};
use bragnan_core::{Error, ErrorKind};
use bragnan_db::db_err;
use bragnan_identity::directory::{self, GroupRole, Way};
use bragnan_identity::{password, saml, scim};
use serde::{Deserialize, Serialize};
use utoipa::{IntoParams, ToSchema};

use crate::{
    auth::{Authed, ClientMeta, SESSION_COOKIE, limit_key},
    error::{ApiResult, Problem},
    routes::oidc::{LinkRequest, LinkStartDto, Outcome, back},
    state::AppState,
};

/// Ties an attempt to the browser that started it.
const BINDING_COOKIE: &str = "bragnan_saml";
const BINDING_PATH: &str = "/api/v1/auth/saml";
/// The signed answer of somebody in many groups, or a group with thousands of people.
pub const MAX_BODY: usize = 4 * 1024 * 1024;

fn provider(state: &AppState) -> Result<&saml::Provider, Error> {
    state.saml.as_deref().ok_or_else(Error::not_found)
}

fn too_many() -> Error {
    Error::new(ErrorKind::RateLimited, "Too many attempts. Try again later.")
}

fn binding_cookie(state: &AppState, value: String) -> Cookie<'static> {
    Cookie::build((BINDING_COOKIE, value))
        .http_only(true)
        .secure(state.cfg.secure_cookies())
        // Lax: the answer itself comes without it, then the browser comes back with a top-level GET.
        .same_site(SameSite::Lax)
        .path(BINDING_PATH)
        .max_age(time::Duration::minutes(10))
        .build()
}

// ── Sign-in by SAML ──────────────────────────────────────────────────────────

/// Sends the browser to the SAML provider to sign in.
#[utoipa::path(get, operation_id = "samlStart", path = "/api/v1/auth/saml/start", tag = "auth",
    responses((status = 303, description = "To the provider"), (status = 404, body = Problem),
              (status = 429, body = Problem)))]
pub async fn start(
    State(state): State<AppState>,
    ClientMeta(meta): ClientMeta,
    jar: CookieJar,
) -> ApiResult<(CookieJar, Redirect)> {
    let p = provider(&state)?;
    if !state.auth_limiter.check(&limit_key(&meta, "oidc")) {
        return Err(too_many().into());
    }
    let started = saml::begin(&state.db, p, None).await?;
    let jar = jar.add(binding_cookie(&state, started.binding.expose().clone()));
    Ok((jar, Redirect::to(&started.url)))
}

/// The description of this instance, for the provider: who it is and where answers go.
#[utoipa::path(get, operation_id = "samlMetadata", path = "/api/v1/auth/saml/metadata", tag = "auth",
    responses((status = 200, body = String, content_type = "application/samlmetadata+xml")))]
pub async fn metadata(State(state): State<AppState>) -> ApiResult<Response> {
    // Asked for before the provider is set up here: it needs this first.
    let xml = saml::own_metadata(&state.cfg.public_url)?;
    Ok((
        [
            (header::CONTENT_TYPE, "application/samlmetadata+xml"),
            (
                header::CONTENT_DISPOSITION,
                "attachment; filename=\"bragnan-saml.xml\"",
            ),
        ],
        xml,
    )
        .into_response())
}

#[derive(Deserialize, ToSchema)]
pub struct SamlAnswer {
    #[serde(rename = "SAMLResponse")]
    pub saml_response: String,
    #[serde(rename = "RelayState", default)]
    pub relay_state: String,
}

/// Where the provider has the browser send its answer. It comes from another site, so without any cookie: the
/// browser is sent back once more to prove that it is the one that started.
#[utoipa::path(post, operation_id = "samlAnswer", path = "/api/v1/auth/saml/acs", tag = "auth",
    request_body(content = SamlAnswer, content_type = "application/x-www-form-urlencoded"),
    responses((status = 303, description = "Back into the web app")))]
pub async fn answer(
    State(state): State<AppState>,
    ClientMeta(meta): ClientMeta,
    Form(said): Form<SamlAnswer>,
) -> Response {
    let base = &state.cfg.public_url;
    let ticket = match provider(&state) {
        Ok(p) if state.auth_limiter.check(&limit_key(&meta, "oidc")) => {
            saml::answered(&state.db, p, &said.relay_state, &said.saml_response).await
        }
        Ok(_) => Err(too_many()),
        Err(e) => Err(e),
    };
    match ticket {
        Ok(t) => Redirect::to(&format!("{base}{BINDING_PATH}/finish?ticket={}", t.expose())),
        // The page of the app that started this says it, whether somebody is signed in there or not.
        Err(_) => Redirect::to(&format!("{base}{BINDING_PATH}/finish")),
    }
    .into_response()
}

#[derive(Deserialize, IntoParams)]
pub struct FinishQuery {
    pub ticket: Option<String>,
}

/// Finishes the sign-in in the browser that started it.
#[utoipa::path(get, operation_id = "samlFinish", path = "/api/v1/auth/saml/finish", tag = "auth",
    params(FinishQuery), responses((status = 303, description = "Back into the web app")))]
pub async fn finish(
    State(state): State<AppState>,
    ClientMeta(meta): ClientMeta,
    jar: CookieJar,
    Query(q): Query<FinishQuery>,
) -> Response {
    let signed_in_before = jar.get(SESSION_COOKIE).is_some();
    let binding = jar.get(BINDING_COOKIE).map(|c| c.value().to_owned());
    let jar = jar.remove(Cookie::build(BINDING_COOKIE).path(BINDING_PATH).build());
    let outcome = match (state.saml.as_deref(), q.ticket) {
        (Some(p), Some(ticket)) => {
            let ttls = super::auth::ttls(&state);
            saml::finish(&state.db, p, &ticket, binding.as_deref(), ttls, &meta).await
        }
        _ => Err(Error::unauthenticated()),
    };
    back(
        &state,
        jar,
        Outcome {
            of: outcome,
            signed_in_before,
        },
    )
    .await
}

/// Links the account of the person to the SAML provider.
#[utoipa::path(post, operation_id = "samlLink", path = "/api/v1/me/identities/saml", tag = "auth",
    request_body = LinkRequest,
    responses((status = 200, body = LinkStartDto), (status = 404, body = Problem), (status = 422, body = Problem),
              (status = 429, body = Problem)))]
pub async fn link_saml(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    jar: CookieJar,
    Json(req): Json<LinkRequest>,
) -> ApiResult<(CookieJar, Json<LinkStartDto>)> {
    let p = provider(&state)?;
    own_password(&state, &ctx, req.password).await?;
    let started = saml::begin(&state.db, p, Some(ctx.scope())).await?;
    let jar = jar.add(binding_cookie(&state, started.binding.expose().clone()));
    Ok((jar, Json(LinkStartDto { url: started.url })))
}

async fn own_password(
    state: &AppState,
    ctx: &bragnan_identity::AuthContext,
    typed: String,
) -> Result<(), Error> {
    if !state.auth_limiter.check(&format!("reauth|{}", ctx.user_id)) {
        return Err(too_many());
    }
    if !password::verify_user(&state.db, ctx.user_id, typed).await? {
        return Err(Error::field("password", "incorrect"));
    }
    Ok(())
}

// ── An LDAP directory ────────────────────────────────────────────────────────

#[derive(Deserialize, ToSchema)]
pub struct DirectoryLinkRequest {
    /// The account password: linking adds a way to sign in.
    pub password: String,
    /// What they sign in with at the directory.
    pub login: String,
    pub directory_password: String,
}

/// Links the account of the person to theirs in the company directory.
#[utoipa::path(post, operation_id = "directoryLink", path = "/api/v1/me/identities/directory", tag = "auth",
    request_body = DirectoryLinkRequest,
    responses((status = 204), (status = 404, body = Problem), (status = 409, body = Problem),
              (status = 422, body = Problem), (status = 429, body = Problem)))]
pub async fn link_directory(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    ClientMeta(meta): ClientMeta,
    Json(req): Json<DirectoryLinkRequest>,
) -> ApiResult<StatusCode> {
    let directory = state.ldap.as_deref().ok_or_else(Error::not_found)?;
    own_password(&state, &ctx, req.password).await?;
    let person = directory
        .who(&req.login, &req.directory_password)
        .await?
        .ok_or_else(|| Error::field("directory_password", "incorrect"))?;
    directory::link(&state.db, Way::Ldap, ctx.tenant_id, ctx.user_id, &person, &meta).await?;
    Ok(StatusCode::NO_CONTENT)
}

// ── Groups and the key of the directory ──────────────────────────────────────

#[derive(Serialize, ToSchema)]
pub struct DirectoryKey {
    /// How it starts, to recognize it.
    pub hint: String,
    #[schema(value_type = String, format = DateTime)]
    pub created_at: String,
    #[schema(value_type = Option<String>, format = DateTime)]
    pub last_used_at: Option<String>,
    /// Who made it: it acts with their rights.
    pub created_by: String,
    /// It opens nothing any more: who made it may no longer change the accounts of others.
    pub stopped: bool,
}

#[derive(Serialize, ToSchema)]
pub struct CompanyDirectory {
    /// The role that a group gives, the first one a person is in.
    pub groups: Vec<GroupRole>,
    /// The groups a directory keeps here, to pick from.
    pub known_groups: Vec<String>,
    /// The key a directory calls with, when there is one.
    pub key: Option<DirectoryKey>,
    /// The address to give the directory.
    pub address: String,
    /// A directory may keep accounts here: the feature `scim` is on.
    pub on: bool,
    /// Making a key needs the password: the sign-in is not recent.
    pub needs_password: bool,
    pub has_password: bool,
}

#[derive(Deserialize, ToSchema)]
pub struct GroupRolesInput {
    pub groups: Vec<GroupRole>,
}

#[derive(Deserialize, ToSchema)]
pub struct DirectoryKeyRequest {
    /// Asked for when the sign-in is not recent: this key makes accounts and closes them.
    #[schema(value_type = Option<String>)]
    pub password: Option<String>,
}

#[derive(Serialize, ToSchema)]
pub struct NewDirectoryKey {
    /// Shown once.
    pub key: String,
}

fn rfc3339(t: time::OffsetDateTime) -> String {
    t.format(&time::format_description::well_known::Rfc3339)
        .unwrap_or_default()
}

/// What a company directory may do here.
#[utoipa::path(get, operation_id = "getCompanyDirectory", path = "/api/v1/admin/directory", tag = "users",
    responses((status = 200, body = CompanyDirectory), (status = 403, body = Problem)))]
pub async fn get_directory(
    State(state): State<AppState>,
    Authed(ctx): Authed,
) -> ApiResult<Json<CompanyDirectory>> {
    Ok(Json(view(&state, &ctx).await?))
}

async fn view(state: &AppState, ctx: &bragnan_identity::AuthContext) -> Result<CompanyDirectory, Error> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let groups = directory::group_roles(&mut tx).await?;
    let known_groups = directory::known_groups(&mut tx).await?;
    let key = scim::key(&mut tx).await?.map(|k| DirectoryKey {
        hint: format!("{}{}…", scim::PREFIX, k.hint),
        created_at: rfc3339(k.created_at),
        last_used_at: k.last_used_at.map(rfc3339),
        created_by: k.created_by,
        stopped: !k.works,
    });
    tx.commit().await.map_err(db_err)?;
    let (recent, has_password) = super::server::sign_in(state, ctx).await?;
    Ok(CompanyDirectory {
        on: state.cfg.features.has(super::scim::FEATURE),
        needs_password: !recent,
        has_password,
        groups,
        known_groups,
        key,
        address: format!(
            "{}{}",
            state.cfg.public_url.trim_end_matches('/'),
            super::scim::PATH
        ),
    })
}

/// Replaces the list of the roles that groups give. Nobody gives a role that allows more than theirs, nor the one
/// of owner.
#[utoipa::path(put, operation_id = "putGroupRoles", path = "/api/v1/admin/directory/groups", tag = "users",
    request_body = GroupRolesInput,
    responses((status = 200, body = CompanyDirectory), (status = 403, body = Problem), (status = 422, body = Problem)))]
pub async fn put_groups(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Json(req): Json<GroupRolesInput>,
) -> ApiResult<Json<CompanyDirectory>> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    directory::set_group_roles(&mut tx, ctx.scope(), &req.groups).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(Json(view(&state, &ctx).await?))
}

/// Makes the key of the directory, in place of the one there was.
#[utoipa::path(post, operation_id = "createDirectoryKey", path = "/api/v1/admin/directory/key", tag = "users",
    request_body = DirectoryKeyRequest,
    responses((status = 201, body = NewDirectoryKey), (status = 403, body = Problem), (status = 422, body = Problem),
              (status = 429, body = Problem)))]
pub async fn create_key(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Json(req): Json<DirectoryKeyRequest>,
) -> ApiResult<Response> {
    super::server::confirm(&state, &ctx, req.password).await?;
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let key = scim::make_key(&mut tx, ctx.scope()).await?;
    tx.commit().await.map_err(db_err)?;
    Ok((
        StatusCode::CREATED,
        [(header::CACHE_CONTROL, "no-store")],
        Json(NewDirectoryKey {
            key: key.expose().clone(),
        }),
    )
        .into_response())
}

#[utoipa::path(delete, operation_id = "revokeDirectoryKey", path = "/api/v1/admin/directory/key", tag = "users",
    responses((status = 204), (status = 403, body = Problem), (status = 404, body = Problem)))]
pub async fn revoke_key(State(state): State<AppState>, Authed(ctx): Authed) -> ApiResult<StatusCode> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    scim::revoke_key(&mut tx, ctx.scope()).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(StatusCode::NO_CONTENT)
}
