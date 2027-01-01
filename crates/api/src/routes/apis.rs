//! The web APIs a person connects their assistant to (ADR-0089).
//!
//! The key is always an item of the person's vault: chosen there, or saved there when it is typed
//! here. It is never returned. A key and the API's document are tried before anything is saved.
//! What the assistant proposes waits here for the person's decision.

use axum::{
    Json,
    extract::{Path, Query, State},
    http::StatusCode,
};
use bragnan_apis::account::{self, Held};
use bragnan_apis::connect::{self, Checked, Found};
use bragnan_apis::http::{Key, Net};
use bragnan_apis::services::{self, Asks, ListedOperation};
use bragnan_apis::store::{self, Connection, New, Update};
use bragnan_apis::{Auth, Custom, Kind, Operation, SecretHeader, Setup, Target};
use bragnan_core::{Error, ErrorKind};
use bragnan_db::{Tx, db_err};
use bragnan_identity::session::AuthContext;
use bragnan_vault::items;
use bragnan_vault::store::{NewSecret, SecretKind};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use time::OffsetDateTime;
use utoipa::{IntoParams, ToSchema};
use uuid::Uuid;
use zeroize::Zeroizing;

use crate::{
    auth::Authed,
    error::{ApiResult, Problem},
    state::AppState,
};

/// Most operations listed at once.
const PAGE: i64 = 50;

/// Where an API is and how it is signed in to.
#[derive(Serialize, ToSchema)]
#[schema(as = ApiSetup)]
pub struct SetupDto {
    /// The ready-made service, when it is one.
    pub service: Option<String>,
    /// What the person typed to complete its address.
    pub address: Option<String>,
    pub kind: Kind,
    pub base_url: String,
    /// The hosts that receive the key (with their port when it is not the usual one).
    pub key_hosts: Vec<String>,
    pub auth: Auth,
    pub headers: BTreeMap<String, String>,
    /// Headers whose value is in the vault: which item, never what it holds.
    pub secret_headers: BTreeMap<String, SecretHeader>,
    pub openapi_url: Option<String>,
    pub docs_url: Option<String>,
    /// What is read to know whether the key works, for an API described by hand.
    pub test_path: Option<String>,
}

#[derive(Serialize, ToSchema)]
#[schema(as = ApiKeyItem)]
pub struct KeyItem {
    pub id: Uuid,
    pub name: String,
}

#[derive(Serialize, ToSchema)]
#[schema(as = ApiProposal)]
pub struct ProposalDto {
    pub setup: SetupDto,
    /// Why, in the assistant's words.
    pub reason: String,
    /// It also asks to change things there.
    pub allow_changes: bool,
    /// Operations the assistant read in the documentation.
    pub operations: Vec<OperationDto>,
    /// The key would go somewhere it does not go today: it has to be chosen again.
    pub new_host: bool,
}

#[derive(Serialize, ToSchema)]
#[schema(as = ApiOperation)]
pub struct OperationDto {
    /// `rest`, `query`, `mutation` or `type`.
    pub kind: String,
    pub name: String,
    pub method: Option<String>,
    pub path: Option<String>,
    pub summary: String,
    pub detail: String,
}

#[derive(Serialize, ToSchema)]
#[schema(as = ApiConnection)]
pub struct ConnectionDto {
    pub id: Uuid,
    pub name: String,
    /// How the assistant names it.
    pub slug: String,
    /// What is in use; null while a first proposal waits.
    pub setup: Option<SetupDto>,
    /// The item of the vault that holds the key.
    pub key: Option<KeyItem>,
    /// A key is needed and there is none (its item was deleted or is no longer shared).
    pub key_missing: bool,
    /// The assistant may also create, change and delete things there.
    pub allow_changes: bool,
    pub enabled: bool,
    pub proposal: Option<ProposalDto>,
    /// `ok`, `answers` (the API answers, nothing tells whether the key is right), `unchecked`, `proposed`,
    /// `sign_in` (the person signs in on the service's page before anything else), or the code of the last failure.
    pub status: String,
    /// Where the operations came from: `none`, `document`, `schema`, `listed` or `written`.
    pub source: String,
    /// Why the document could not be read; `cut` when it was too long to keep whole.
    pub source_status: Option<String>,
    pub operations: i64,
    #[serde(with = "time::serde::rfc3339::option")]
    #[schema(value_type = Option<String>, format = DateTime)]
    pub checked_at: Option<OffsetDateTime>,
    #[serde(with = "time::serde::rfc3339::option")]
    #[schema(value_type = Option<String>, format = DateTime)]
    pub last_used_at: Option<OffsetDateTime>,
    #[serde(with = "time::serde::rfc3339")]
    #[schema(value_type = String, format = DateTime)]
    pub created_at: OffsetDateTime,
}

#[derive(Serialize, ToSchema)]
#[schema(as = ApiService)]
pub struct ServiceDto {
    pub id: String,
    pub name: String,
    pub kind: Kind,
    pub category: String,
    pub auth: Auth,
    /// What the person types to complete the address.
    pub asks: Asks,
    /// The address, with `{domain}` or `{address}` for that part.
    pub base_url: String,
    /// The only names it can take (a region), when there are few.
    pub choices: Vec<String>,
    /// The usual address of a service people may also host themselves.
    pub default_address: Option<String>,
    /// Where to make a key.
    pub key_url: Option<String>,
    pub docs_url: String,
}

fn setup_dto(setup: &Setup, target: &Target) -> SetupDto {
    let (service, address) = match setup {
        Setup::Service { service, address } => (Some(service.clone()), address.clone()),
        Setup::Custom(_) => (None, None),
    };
    SetupDto {
        service,
        address,
        kind: target.kind,
        base_url: target.base_url.clone(),
        key_hosts: target
            .key_origins()
            .iter()
            .map(|o| {
                o.split_once("://")
                    .map_or(o.as_str(), |(_, host)| host)
                    .to_owned()
            })
            .collect(),
        auth: target.auth.clone(),
        headers: target.headers.clone(),
        secret_headers: target.secret_headers.clone(),
        openapi_url: target.openapi_url.clone(),
        docs_url: target.docs_url.clone(),
        test_path: match setup {
            Setup::Custom(c) => c.test_path.clone(),
            Setup::Service { .. } => None,
        },
    }
}

fn operation_dto(o: &Operation) -> OperationDto {
    OperationDto {
        kind: o.kind.as_str().to_owned(),
        name: o.name.clone(),
        method: o.method.clone(),
        path: o.path.clone(),
        summary: o.summary.clone(),
        detail: o.detail.clone(),
    }
}

/// An address an administrator no longer allows is still shown: the rules are read without the
/// check, which each call makes.
fn shown_target(setup: &Setup) -> Option<Target> {
    let any = match setup {
        Setup::Custom(c) => {
            let token_url = match &c.auth {
                Auth::Oauth2 { token_url, .. } | Auth::Account { token_url, .. } => token_url.as_str(),
                _ => "",
            };
            let document = c.openapi_url.as_deref().unwrap_or_default();
            let page = c.auth.sign_in_page().unwrap_or_default();
            vec![c.base_url.as_str(), document, token_url, page]
        }
        Setup::Service { address, .. } => vec![address.as_deref().unwrap_or_default()],
    };
    let origins: Vec<String> = any
        .iter()
        .filter_map(|u| url::Url::parse(u).ok())
        .map(|u| u.origin().ascii_serialization())
        .collect();
    setup.target(&origins).ok()
}

/// A setup as it is shown, `None` when its address is not complete.
pub(crate) fn shown(setup: &Setup) -> Option<SetupDto> {
    shown_target(setup).map(|t| setup_dto(setup, &t))
}

/// The state of an API whose account the person has not signed in to, or must sign in to again.
const SIGN_IN: &str = "sign_in";

/// Whether the service still takes this sign-in, as far as it is known.
async fn signed_in(tx: &mut Tx, account: Option<Uuid>) -> Result<bool, Error> {
    let Some(id) = account else {
        return Ok(false);
    };
    match bragnan_oauth::connections::get(tx, id).await {
        Ok(a) => Ok(!matches!(a.status.as_str(), "needs_reconnect" | "missing_scopes")),
        Err(e) if e.kind == ErrorKind::NotFound => Ok(false),
        Err(e) => Err(e),
    }
}

async fn dto(tx: &mut Tx, c: Connection) -> Result<ConnectionDto, Error> {
    let key = match c.secret_id {
        // Not readable any more (no longer shared): as if it were deleted.
        Some(id) => items::get(tx, id).await.ok().map(|i| KeyItem {
            id: i.meta.id,
            name: i.meta.name,
        }),
        None => None,
    };
    let target = c.setup.as_ref().and_then(|s| shown_target(s));
    let signs_in = target.as_ref().is_some_and(|t| t.auth.sign_in_page().is_some());
    let status = if signs_in && !signed_in(tx, c.oauth_connection_id).await? {
        SIGN_IN.to_owned()
    } else {
        c.status
    };
    let proposal = c.proposal.as_ref().and_then(|p| {
        let proposed = shown_target(&p.setup)?;
        Some(ProposalDto {
            setup: setup_dto(&p.setup, &proposed),
            reason: p.reason.clone(),
            allow_changes: p.allow_changes,
            operations: p
                .operations
                .iter()
                .filter_map(|o| o.operation().ok())
                .map(|o| operation_dto(&o))
                .collect(),
            new_host: !target.as_ref().is_some_and(|t| t.key_stays_with(&proposed)),
        })
    });
    Ok(ConnectionDto {
        key_missing: key.is_none() && target.as_ref().is_some_and(|t| t.auth != Auth::None),
        setup: match (&c.setup, &target) {
            (Some(s), Some(t)) => Some(setup_dto(s, t)),
            _ => None,
        },
        id: c.id,
        name: c.name,
        slug: c.slug,
        key,
        allow_changes: c.allow_changes,
        enabled: c.enabled,
        proposal,
        status,
        source: c.source,
        source_status: c.source_status,
        operations: c.operations,
        checked_at: c.checked_at,
        last_used_at: c.last_used_at,
        created_at: c.created_at,
    })
}

/// Each check reaches another server: limited like sign-in attempts.
fn limit(state: &AppState, ctx: &AuthContext) -> Result<(), Error> {
    if !state.auth_limiter.check(&format!("apis|{}", ctx.user_id)) {
        return Err(Error::new(
            ErrorKind::RateLimited,
            "Too many attempts. Try again in a few minutes.",
        ));
    }
    Ok(())
}

#[utoipa::path(get, operation_id = "listApiServices", path = "/api/v1/apis/services", tag = "apis",
    responses((status = 200, body = Vec<ServiceDto>), (status = 401, body = Problem)))]
pub async fn ready_made(Authed(_ctx): Authed) -> Json<Vec<ServiceDto>> {
    Json(
        services::all()
            .iter()
            .map(|s| ServiceDto {
                id: s.id.clone(),
                name: s.name.clone(),
                kind: s.kind,
                category: s.category.clone(),
                auth: s.auth.clone(),
                asks: s.asks(),
                base_url: s.base_url.clone(),
                choices: s.choices.clone(),
                default_address: s.default_address.clone(),
                key_url: s.key_url.clone(),
                docs_url: s.docs_url.clone(),
            })
            .collect(),
    )
}

#[utoipa::path(get, operation_id = "listApiConnections", path = "/api/v1/apis", tag = "apis",
    responses((status = 200, body = Vec<ConnectionDto>), (status = 401, body = Problem)))]
pub async fn list(State(state): State<AppState>, Authed(ctx): Authed) -> ApiResult<Json<Vec<ConnectionDto>>> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let mut out = Vec::new();
    for c in store::list(&mut tx).await? {
        out.push(dto(&mut tx, c).await?);
    }
    tx.commit().await.map_err(db_err)?;
    Ok(Json(out))
}

/// Where an API is, as a person describes it.
#[derive(Deserialize, ToSchema)]
#[schema(as = ApiSetupInput)]
pub struct SetupInput {
    /// A ready-made service: only `address` is read then.
    pub service: Option<String>,
    pub address: Option<String>,
    pub kind: Option<Kind>,
    /// Empty: the address its document gives.
    pub base_url: Option<String>,
    pub auth: Option<Auth>,
    pub headers: Option<BTreeMap<String, String>>,
    /// Headers whose value is taken from the vault at each call.
    pub secret_headers: Option<BTreeMap<String, SecretHeader>>,
    pub openapi_url: Option<String>,
    pub docs_url: Option<String>,
    /// A path to read to know whether the key works, `/users/@me`. Empty: the address of the API.
    pub test_path: Option<String>,
    /// The OpenAPI document itself (JSON or YAML), instead of its address.
    pub document: Option<String>,
}

/// A key typed here: saved in the person's vault, then used from there.
#[derive(Deserialize, ToSchema)]
#[schema(as = ApiKeyInput)]
pub struct KeyInput {
    /// For an API signed in to with a user name and a password.
    pub username: Option<String>,
    pub secret: String,
}

#[derive(Deserialize, ToSchema)]
#[schema(as = ApiConnectionInput)]
pub struct NewConnection {
    /// Empty: the service's name, or the title of its document.
    pub name: Option<String>,
    pub setup: SetupInput,
    /// An item of the vault: a login or an API key.
    pub secret_id: Option<Uuid>,
    pub key: Option<KeyInput>,
    #[serde(default)]
    pub allow_changes: bool,
}

/// A connection ready to be saved: its rules, whether its key works, and what it can do.
struct Prepared {
    setup: Setup,
    status: &'static str,
    found: Result<Found, &'static str>,
    source: &'static str,
}

/// Why the vault is opened, in its history.
const REASON: &str = "api:check";

/// The key to try: one typed here, or an item of the vault.
struct Chosen<'a> {
    typed: Option<&'a KeyInput>,
    secret_id: Option<Uuid>,
    /// The account the person signed in to with this key, for an API that wants one.
    account: Option<Uuid>,
}

impl Chosen<'_> {
    /// Opened again for each request, so that it stays in memory as briefly as it can.
    async fn open(&self, state: &AppState, ctx: &AuthContext, target: &Target) -> Result<Option<Key>, Error> {
        let auth = &target.auth;
        if auth.sign_in_page().is_none()
            && let Some(k) = self.typed.filter(|_| *auth != Auth::None)
        {
            let (user, secret) = typed_parts(k, auth)?;
            let mut key = Some(Key::new(Some(user), secret));
            if !target.secret_headers.is_empty() {
                let mut tx = state.db.scoped(ctx.scope()).await?;
                store::add_headers(&mut tx, &state.envelope, ctx.scope(), target, &mut key, REASON).await?;
                tx.commit().await.map_err(db_err)?;
            }
            return Ok(key);
        }
        if *auth == Auth::None && target.secret_headers.is_empty() {
            return Ok(None);
        }
        let held = Held {
            secret_id: self.secret_id,
            account: self.account,
        };
        let clients = state.oauth.also_reaching(&state.cfg.api_private);
        account::keys(
            &state.db,
            &state.envelope,
            &clients,
            ctx.scope(),
            target,
            held,
            REASON,
        )
        .await
    }

    /// Whether the person still has to sign in at the service: nothing can be tried before.
    fn waits_for_sign_in(&self, target: &Target) -> bool {
        target.auth.sign_in_page().is_some() && self.account.is_none()
    }

    /// The app to sign in with is complete: an ID and a secret, typed here or in the vault.
    async fn app_is_whole(&self, state: &AppState, ctx: &AuthContext, target: &Target) -> Result<(), Error> {
        if let Some(k) = self.typed {
            return typed_parts(k, &target.auth).map(|_| ());
        }
        let id = self
            .secret_id
            .ok_or_else(|| Error::field("secret_id", "required"))?;
        let mut tx = state.db.scoped(ctx.scope()).await?;
        store::usable_item(&mut tx, id, true).await?;
        tx.commit().await.map_err(db_err)
    }
}

/// The user name and the secret typed here, for this way of signing in.
fn typed_parts<'a>(k: &'a KeyInput, auth: &Auth) -> Result<(&'a str, &'a str), Error> {
    let user = k.username.as_deref().map(str::trim).unwrap_or_default();
    let secret = k.secret.trim();
    if secret.is_empty() || secret.len() > 16 * 1024 {
        return Err(Error::field("key.secret", "required"));
    }
    if auth.needs_login() && user.is_empty() {
        return Err(Error::field("key.username", "required"));
    }
    Ok((user, secret))
}

/// The way out of the calls to APIs (ADR-0137), as the person chose it: a check that went directly would say
/// that a connection does not work when the assistant's calls do, or the other way round.
struct Way {
    /// Taken from the start; the reason when it does not open.
    out: Option<Result<bragnan_net::way_out::Out, ()>>,
    /// Kept for an API that refuses the address of the server.
    spare: Option<bragnan_ways_out::Picked>,
}

impl Way {
    async fn of(state: &AppState, ctx: &AuthContext) -> Result<Self, Error> {
        let mut tx = state.db.scoped(ctx.scope()).await?;
        let picked = bragnan_ways_out::pick(&mut tx, &state.envelope, bragnan_ways_out::Use::Apis).await?;
        drop(tx);
        Ok(match picked {
            Some(p) if p.only_when_refused => Self {
                out: None,
                spare: Some(p),
            },
            Some(p) => Self {
                out: Some(p.open(state.tunnels.as_ref()).await.map_err(|_| ())),
                spare: None,
            },
            None => Self {
                out: None,
                spare: None,
            },
        })
    }

    fn net<'a>(&'a self, private: &'a [String]) -> Net<'a> {
        Net {
            private,
            out: self.out.as_ref().and_then(|o| o.as_ref().ok()),
        }
    }

    /// Whether the API answers and the key works; once more by the other way when it refuses the server.
    async fn check(
        &mut self,
        state: &AppState,
        ctx: &AuthContext,
        target: &Target,
        refused_at: Option<&str>,
        key: &Chosen<'_>,
    ) -> Result<Checked, Error> {
        let private = &state.cfg.api_private;
        // An address of the person's own network is always reached directly.
        let public = matches!(
            bragnan_apis::endpoint(&target.base_url, private),
            Ok((_, bragnan_net::Policy::PublicOnly))
        );
        if public && matches!(self.out, Some(Err(()))) {
            return Ok(Checked::Failed("way_out"));
        }
        let opened = key.open(state, ctx, target).await?;
        let first = connect::check(target, refused_at, opened, None, self.net(private)).await;
        let Some(spare) = self
            .spare
            .take()
            .filter(|_| first == Checked::Failed("address_refused"))
        else {
            return Ok(first);
        };
        self.out = Some(spare.open(state.tunnels.as_ref()).await.map_err(|_| ()));
        if matches!(self.out, Some(Err(()))) {
            return Ok(Checked::Failed("way_out"));
        }
        let opened = key.open(state, ctx, target).await?;
        Ok(connect::check(target, refused_at, opened, None, self.net(private)).await)
    }

    /// The same key, sent the way the service at this address wants it, once the API refused it as `setup`
    /// sends it: the setup to keep when it works so.
    async fn sent_otherwise(
        &mut self,
        state: &AppState,
        ctx: &AuthContext,
        setup: &Setup,
        key: &Chosen<'_>,
    ) -> Option<Setup> {
        let private = &state.cfg.api_private;
        let other = setup.signed_as_its_service(private)?;
        let target = other.target(private).ok()?;
        let tried = self.check(state, ctx, &target, None, key).await;
        matches!(tried, Ok(Checked::Works)).then_some(other)
    }
}

/// The rules a person describes. Without an address, the one its document gives; the document is
/// returned when it was read.
async fn described(
    state: &AppState,
    ctx: &AuthContext,
    input: SetupInput,
) -> Result<(Setup, Option<String>, Option<String>), Error> {
    let blank = |v: Option<String>| v.map(|v| v.trim().to_owned()).filter(|v| !v.is_empty());
    let private = &state.cfg.api_private;
    if let Some(service) = blank(input.service) {
        let address = blank(input.address);
        let setup = Setup::Service { service, address };
        // Private addresses of these services: the field is `address`.
        setup.target(private).map_err(|mut e| {
            for f in &mut e.fields {
                if f.field == "base_url" {
                    f.field = "address".into();
                }
            }
            e
        })?;
        return Ok((setup, None, None));
    }
    let mut document = blank(input.document);
    let openapi_url = blank(input.openapi_url);
    let mut title = None;
    let base_url = match blank(input.base_url) {
        Some(url) => url,
        None => {
            let text = match (&document, &openapi_url) {
                (Some(text), _) => text.clone(),
                (None, Some(url)) => {
                    let out = Way::of(state, ctx).await?;
                    connect::document(url, out.net(private))
                        .await
                        .map_err(|code| Error::field("openapi_url", code))?
                }
                (None, None) => return Err(Error::field("base_url", "required")),
            };
            let (doc, text) = connect::parse(text, openapi_url.clone())
                .await
                .map_err(|code| Error::field(document_field(&document), code))?;
            title = doc.title;
            document = Some(text);
            doc.server.ok_or_else(|| Error::field("base_url", "required"))?
        }
    };
    let setup = Setup::Custom(Custom {
        kind: input.kind.unwrap_or(Kind::Rest),
        base_url: base_url.trim_end_matches('/').to_owned(),
        auth: input.auth.ok_or_else(|| Error::field("auth", "required"))?,
        headers: input.headers.unwrap_or_default(),
        secret_headers: input.secret_headers.unwrap_or_default(),
        openapi_url,
        docs_url: blank(input.docs_url),
        test_path: blank(input.test_path),
    });
    setup.target(private)?;
    Ok((setup, title, document))
}

fn document_field(document: &Option<String>) -> &'static str {
    if document.is_some() {
        "document"
    } else {
        "openapi_url"
    }
}

/// Tries the key and reads what the API can do. A refused key, an address nobody answers at or a
/// document that cannot be read stops here, next to the field to correct.
async fn prepare(
    state: &AppState,
    ctx: &AuthContext,
    mut setup: Setup,
    document: Option<String>,
    key: &Chosen<'_>,
    current: Option<&Connection>,
    written: &[ListedOperation],
) -> Result<Prepared, Error> {
    let private = &state.cfg.api_private;
    let mut target = setup.target(private)?;
    // Where this API, at the same address, refused a key before.
    let refused_at = current
        .filter(|c| {
            let before = c.setup.as_ref().and_then(|s| shown_target(s));
            target.check.is_none() && before.is_some_and(|b| b.base_url == target.base_url)
        })
        .and_then(|c| c.refused_path.as_deref());
    // Where what does not answer is corrected.
    let address = match &setup {
        Setup::Service { address: Some(_), .. } => "address",
        _ => "base_url",
    };
    let tried = match &setup {
        Setup::Custom(c) if c.test_path.is_some() => "test_path",
        _ => address,
    };
    let mut way = Way::of(state, ctx).await?;
    let waits = key.waits_for_sign_in(&target);
    let mut checked = if waits {
        key.app_is_whole(state, ctx, &target).await?;
        Checked::Failed(SIGN_IN)
    } else {
        way.check(state, ctx, &target, refused_at, key).await?
    };
    if checked == Checked::Failed("unauthorized")
        && let Some(other) = way.sent_otherwise(state, ctx, &setup, key).await
    {
        target = other.target(private)?;
        setup = other;
        checked = Checked::Works;
    }
    let status = match checked {
        // Refused at an address nobody gave: it may ask for more than this key opens. Kept, and shown so.
        Checked::Failed(code @ "unauthorized") if refused_at.is_some() => code,
        Checked::Failed(code @ ("unauthorized" | "login_needed" | "empty_key" | "not_a_header")) => {
            let field = if key.typed.is_some() {
                "key.secret"
            } else {
                "secret_id"
            };
            return Err(Error::field(field, code));
        }
        Checked::Failed("not_found") => return Err(Error::field(tried, "not_found")),
        // Described by hand: it may not run yet. Kept, and shown with what is wrong.
        Checked::Failed(code @ ("unreachable" | "timeout")) if matches!(&setup, Setup::Custom(c) if c.kind == Kind::Rest && c.test_path.is_none()) => {
            code
        }
        Checked::Failed(
            code
            @ ("not_allowed" | "unreachable" | "timeout" | "not_graphql" | "way_out" | "address_refused"),
        ) => {
            return Err(Error::field(address, code));
        }
        other => other.status(),
    };
    let custom = matches!(setup, Setup::Custom(_));
    let field = document_field(&document);
    let mut found = if waits && target.kind == Kind::Graphql {
        // Its schema is read once the person has signed in.
        Ok(Found::default())
    } else {
        let opened = if waits {
            None
        } else {
            key.open(state, ctx, &target).await?
        };
        connect::discover(&target, document.as_deref(), opened, None, way.net(private)).await
    };
    let mut source = match target.kind {
        Kind::Graphql => "schema",
        Kind::Rest if document.is_some() || target.openapi_url.is_some() => "document",
        Kind::Rest => "listed",
    };
    if let Err(code) = found
        && custom
        && source == "document"
    {
        return Err(Error::field(field, code));
    }
    if found.as_ref().is_ok_and(|f| f.operations.is_empty()) && !written.is_empty() {
        source = "written";
        found = Ok(Found {
            operations: written.iter().filter_map(|o| o.operation().ok()).collect(),
            ..Found::default()
        });
    }
    Ok(Prepared {
        setup,
        status,
        found,
        source,
    })
}

/// Keeps a typed key in the vault and returns the item to use. One the vault has already is used from there;
/// one that replaces the key this connection made there takes its place, so that a key changed ten times is
/// still one item; else it is a new item, named after the API. It has been tried before.
async fn keep_key(
    state: &AppState,
    tx: &mut Tx,
    ctx: &AuthContext,
    name: &str,
    target: &Target,
    key: &Chosen<'_>,
    current: Option<&Connection>,
) -> Result<Option<Uuid>, Error> {
    if target.auth == Auth::None {
        return Ok(None);
    }
    let Some(typed) = key.typed else {
        return Ok(key.secret_id);
    };
    let user = typed.username.as_deref().map(str::trim).filter(|u| !u.is_empty());
    let (kind, fields) = match user {
        Some(user) => (
            SecretKind::Login,
            serde_json::json!({ "username": user, "password": typed.secret.trim() }),
        ),
        None => (
            SecretKind::ApiKey,
            serde_json::json!({ "key": typed.secret.trim() }),
        ),
    };
    let fields = items::check_fields(kind, &fields)?;
    let metadata = items::metadata_of(kind, Some(&target.base_url), &fields)?;
    let url = metadata.get("url").and_then(|u| u.as_str());
    if let Some(same) =
        bragnan_vault::store::same_as(tx, &state.envelope, ctx.scope(), kind, &fields, url).await?
    {
        return Ok(Some(same));
    }
    let seal = |fields: &serde_json::Map<String, serde_json::Value>| {
        serde_json::to_string(fields)
            .map(Zeroizing::new)
            .map_err(|_| Error::field("key.secret", "invalid"))
    };
    if let Some(c) = current
        && let Some(made) = made_here(tx, c, kind, url).await?
    {
        // The new key takes the place of the old one: what the person wrote beside it stays.
        let held = bragnan_vault::store::reveal(tx, &state.envelope, ctx.scope(), made, "user.edit").await;
        let mut whole = held
            .ok()
            .and_then(|plain| super::vault::opened(&plain).ok())
            .unwrap_or_default();
        whole.extend(fields);
        let metadata = items::metadata_of(kind, url, &whole)?;
        let sealed = seal(&whole)?;
        bragnan_vault::store::replace_fields(tx, &state.envelope, ctx.scope(), made, sealed).await?;
        let shown = bragnan_vault::store::MetaUpdate {
            metadata: Some(metadata),
            ..Default::default()
        };
        bragnan_vault::store::update_meta(tx, ctx.scope(), made, shown).await?;
        return Ok(Some(made));
    }
    let sealed = seal(&fields)?;
    let workspace_id = super::vault::personal_workspace(tx).await?;
    let new = NewSecret {
        workspace_id,
        kind,
        name: name.to_owned(),
        metadata,
        tags: vec![KEY_TAG.to_owned()],
        fields: sealed,
        expires_at: None,
        rotate_after: None,
    };
    let meta = bragnan_vault::store::create(tx, &state.envelope, ctx.scope(), new).await?;
    Ok(Some(meta.id))
}

/// On the items this screen makes.
const KEY_TAG: &str = "api";

/// The item that holds the key of this connection, when it was made for it alone: for the same API, and
/// nothing else signs in with it.
async fn made_here(
    tx: &mut Tx,
    c: &Connection,
    kind: SecretKind,
    url: Option<&str>,
) -> Result<Option<Uuid>, Error> {
    let Some(id) = c.secret_id else {
        return Ok(None);
    };
    let Ok(item) = items::get(tx, id).await else {
        return Ok(None);
    };
    let same = !item.shared_with_me
        && item.source_id.is_none()
        && item.meta.kind == kind.as_str()
        && item.meta.tags.iter().any(|t| t == KEY_TAG)
        && item.meta.metadata.get("url").and_then(|u| u.as_str()) == url;
    if !same || store::shares_key(tx, c.id, id).await? {
        return Ok(None);
    }
    Ok(Some(id))
}

/// `before`: the rules it replaces. A document given once, or operations the assistant wrote, are
/// kept as long as the API is at the same place and nothing new says what it can do.
async fn record(
    tx: &mut Tx,
    ctx: &AuthContext,
    id: Uuid,
    p: &Prepared,
    before: Option<&Setup>,
) -> Result<(), Error> {
    store::record_check(tx, id, p.status).await?;
    let host = |s: &Setup| shown_target(s).map(|t| (t.kind, t.host()));
    let silent = p.found.as_ref().is_ok_and(|f| f.operations.is_empty());
    if silent && before.is_some_and(|b| host(b) == host(&p.setup)) {
        return Ok(());
    }
    match &p.found {
        Ok(f) => store::replace_operations(tx, ctx.scope(), id, p.source, &f.operations, f.cut).await,
        Err(code) => store::record_source_failure(tx, id, code).await,
    }
}

#[utoipa::path(post, operation_id = "createApiConnection", path = "/api/v1/apis", tag = "apis",
    request_body = NewConnection,
    responses((status = 201, body = ConnectionDto), (status = 422, body = Problem), (status = 429, body = Problem)))]
pub async fn create(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Json(body): Json<NewConnection>,
) -> ApiResult<(StatusCode, Json<ConnectionDto>)> {
    limit(&state, &ctx)?;
    if let Some(name) = body.name.as_deref().filter(|n| !n.trim().is_empty()) {
        store::clean_name(name)?;
    }
    let key = Chosen {
        typed: body.key.as_ref(),
        secret_id: body.secret_id,
        account: None,
    };
    let (setup, title, document) = described(&state, &ctx, body.setup).await?;
    let prepared = prepare(&state, &ctx, setup, document, &key, None, &[]).await?;
    let title = title.or_else(|| prepared.found.as_ref().ok().and_then(|f| f.title.clone()));
    let target = prepared.setup.target(&state.cfg.api_private)?;
    let known = match &prepared.setup {
        Setup::Service { service, .. } => services::find(service).map(|s| s.name.clone()),
        Setup::Custom(_) => title,
    };
    let name = body
        .name
        .filter(|n| !n.trim().is_empty())
        .or(known)
        .unwrap_or_else(|| target.host());
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let secret_id = keep_key(&state, &mut tx, &ctx, &name, &target, &key, None).await?;
    let new = New {
        name: &name,
        setup: &prepared.setup,
        secret_id,
        allow_changes: body.allow_changes,
    };
    let c = store::create(&mut tx, ctx.scope(), new).await?;
    record(&mut tx, &ctx, c.id, &prepared, None).await?;
    let c = store::get(&mut tx, c.id).await?;
    let out = dto(&mut tx, c).await?;
    tx.commit().await.map_err(db_err)?;
    Ok((StatusCode::CREATED, Json(out)))
}

#[derive(Deserialize, ToSchema)]
#[schema(as = ApiConnectionUpdate)]
pub struct ConnectionPatch {
    pub name: Option<String>,
    pub enabled: Option<bool>,
    pub allow_changes: Option<bool>,
    /// Another address or another way to sign in; tried before it is kept.
    pub setup: Option<SetupInput>,
    /// Another item of the vault; tried before it is kept.
    pub secret_id: Option<Uuid>,
    pub key: Option<KeyInput>,
}

#[utoipa::path(patch, operation_id = "updateApiConnection", path = "/api/v1/apis/{id}", tag = "apis",
    params(("id" = Uuid, Path)), request_body = ConnectionPatch,
    responses((status = 200, body = ConnectionDto), (status = 404, body = Problem), (status = 422, body = Problem)))]
pub async fn update(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
    Json(body): Json<ConnectionPatch>,
) -> ApiResult<Json<ConnectionDto>> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let current = store::get(&mut tx, id).await?;
    tx.commit().await.map_err(db_err)?;
    let Some(in_use) = current.setup.as_ref().map(|s| s.0.clone()) else {
        return Err(Error::new(ErrorKind::Conflict, "Approve this connection first.").into());
    };
    let tries = body.setup.is_some() || body.secret_id.is_some() || body.key.is_some();
    let mut prepared = None;
    if tries {
        limit(&state, &ctx)?;
        let (setup, document) = match body.setup {
            Some(input) => {
                let (setup, _, document) = described(&state, &ctx, input).await?;
                (setup, document)
            }
            None => (in_use.clone(), None),
        };
        let key = kept_key(&body.key, body.secret_id, &current, Some(&in_use), &setup)?;
        let p = prepare(&state, &ctx, setup, document, &key, Some(&current), &[]).await?;
        prepared = Some((p, key));
    }
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let mut change = Update {
        name: body.name.as_deref(),
        enabled: body.enabled,
        allow_changes: body.allow_changes,
        ..Update::default()
    };
    if let Some((p, key)) = &prepared {
        let target = p.setup.target(&state.cfg.api_private)?;
        let name = body.name.as_deref().unwrap_or(&current.name);
        change.secret_id = Some(keep_key(&state, &mut tx, &ctx, name, &target, key, Some(&current)).await?);
        change.setup = (p.setup != in_use).then_some(&p.setup);
    }
    store::update(&mut tx, ctx.scope(), "user", id, change).await?;
    let mut left = None;
    if let Some((p, key)) = &prepared {
        left = leave_account(&mut tx, &ctx, &current, key).await?;
        record(&mut tx, &ctx, id, p, Some(&in_use)).await?;
    }
    let c = store::get(&mut tx, id).await?;
    let out = dto(&mut tx, c).await?;
    tx.commit().await.map_err(db_err)?;
    forget_account(&state, &ctx, left).await;
    Ok(Json(out))
}

/// Takes the account the person signed in to away from a connection whose key or address no longer go with it.
/// Returns it, to be forgotten once this is saved.
async fn leave_account(
    tx: &mut Tx,
    ctx: &AuthContext,
    current: &Connection,
    key: &Chosen<'_>,
) -> Result<Option<Uuid>, Error> {
    let left = current.oauth_connection_id.filter(|_| key.account.is_none());
    if left.is_some() {
        store::use_account(tx, ctx.scope(), current.id, None).await?;
    }
    Ok(left)
}

/// Deletes a sign-in nothing uses any more.
async fn forget_account(state: &AppState, ctx: &AuthContext, account: Option<Uuid>) {
    if let Some(id) = account {
        super::oauth::drop_connection(state, ctx.scope(), id).await;
    }
}

/// The key to use after a change: the one given, else today's, which never follows the connection
/// to another place by itself.
fn kept_key<'a>(
    typed: &'a Option<KeyInput>,
    secret_id: Option<Uuid>,
    current: &Connection,
    in_use: Option<&Setup>,
    next: &Setup,
) -> Result<Chosen<'a>, Error> {
    let places = in_use.and_then(shown_target).zip(shown_target(next));
    let stays = places
        .as_ref()
        .is_some_and(|(now, next)| now.key_stays_with(next));
    // Signed in with this very app, for the same rights: nothing to do again.
    let same_app = typed.is_none() && secret_id.is_none_or(|id| Some(id) == current.secret_id);
    let account = current
        .oauth_connection_id
        .filter(|_| same_app && places.is_some_and(|(now, next)| now.account_stays_with(&next)));
    let secret_id = match (typed, secret_id) {
        (Some(_), _) => None,
        (None, Some(id)) => Some(id),
        (None, None) if stays => current.secret_id,
        (None, None) => None,
    };
    Ok(Chosen {
        typed: typed.as_ref(),
        secret_id,
        account,
    })
}

#[derive(Deserialize, ToSchema)]
#[schema(as = ApiApproval)]
pub struct Approval {
    pub name: Option<String>,
    /// The key to use: an item of the vault, or one typed here. Not needed for an open API, nor
    /// for a change that sends it nowhere new.
    pub secret_id: Option<Uuid>,
    pub key: Option<KeyInput>,
    /// The person's decision, whatever the assistant asked.
    #[serde(default)]
    pub allow_changes: bool,
}

#[utoipa::path(post, operation_id = "approveApiConnection", path = "/api/v1/apis/{id}/approve", tag = "apis",
    params(("id" = Uuid, Path)), request_body = Approval,
    responses((status = 200, body = ConnectionDto), (status = 404, body = Problem), (status = 409, body = Problem), (status = 422, body = Problem)))]
pub async fn approve(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
    Json(body): Json<Approval>,
) -> ApiResult<Json<ConnectionDto>> {
    limit(&state, &ctx)?;
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let current = store::get(&mut tx, id).await?;
    tx.commit().await.map_err(db_err)?;
    let Some(proposal) = current.proposal.as_ref().map(|p| p.0.clone()) else {
        return Err(Error::new(
            ErrorKind::Conflict,
            "There is nothing to decide on this connection.",
        )
        .into());
    };
    let in_use = current.setup.as_ref().map(|s| &s.0);
    let key = kept_key(&body.key, body.secret_id, &current, in_use, &proposal.setup)?;
    let prepared = prepare(
        &state,
        &ctx,
        proposal.setup.clone(),
        None,
        &key,
        Some(&current),
        &proposal.operations,
    )
    .await?;
    let target = prepared.setup.target(&state.cfg.api_private)?;
    let mut tx = state.db.scoped(ctx.scope()).await?;
    // Changed by the assistant while the person was reading: they decide on what they read.
    let now = store::get(&mut tx, id).await?;
    if now.proposal.as_ref().map(|p| &p.0) != Some(&proposal) {
        return Err(Error::new(
            ErrorKind::Conflict,
            "This proposal has just changed. Read it again.",
        )
        .into());
    }
    let name = body.name.as_deref().unwrap_or(&current.name);
    let secret_id = keep_key(&state, &mut tx, &ctx, name, &target, &key, Some(&current)).await?;
    let change = Update {
        name: body.name.as_deref(),
        setup: Some(&prepared.setup),
        secret_id: Some(secret_id),
        allow_changes: Some(body.allow_changes),
        ..Update::default()
    };
    store::update(&mut tx, ctx.scope(), "user", id, change).await?;
    bragnan_notify::follow::settled(&mut tx, &store::told(id)).await?;
    let left = leave_account(&mut tx, &ctx, &current, &key).await?;
    record(&mut tx, &ctx, id, &prepared, in_use).await?;
    let c = store::get(&mut tx, id).await?;
    let out = dto(&mut tx, c).await?;
    tx.commit().await.map_err(db_err)?;
    forget_account(&state, &ctx, left).await;
    Ok(Json(out))
}

#[utoipa::path(post, operation_id = "declineApiConnection", path = "/api/v1/apis/{id}/decline", tag = "apis",
    params(("id" = Uuid, Path)),
    responses((status = 204), (status = 404, body = Problem), (status = 409, body = Problem)))]
pub async fn decline(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
) -> ApiResult<StatusCode> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    store::decline(&mut tx, ctx.scope(), id).await?;
    bragnan_notify::follow::settled(&mut tx, &store::told(id)).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(StatusCode::NO_CONTENT)
}

/// Tries the key again and reads the API's document again. A failure is shown on the connection,
/// which keeps what it knew.
#[utoipa::path(post, operation_id = "checkApiConnection", path = "/api/v1/apis/{id}/check", tag = "apis",
    params(("id" = Uuid, Path)),
    responses((status = 200, body = ConnectionDto), (status = 404, body = Problem), (status = 409, body = Problem), (status = 429, body = Problem)))]
pub async fn check(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<ConnectionDto>> {
    limit(&state, &ctx)?;
    Ok(Json(run_check(&state, &ctx, id).await?))
}

async fn run_check(state: &AppState, ctx: &AuthContext, id: Uuid) -> Result<ConnectionDto, Error> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let current = store::get(&mut tx, id).await?;
    tx.commit().await.map_err(db_err)?;
    let Some(setup) = current.setup.as_ref().map(|s| &s.0) else {
        return Err(Error::new(ErrorKind::Conflict, "Approve this connection first."));
    };
    let private = &state.cfg.api_private;
    let target = setup.target(private);
    let mut way = Way::of(state, ctx).await?;
    let key = Chosen {
        typed: None,
        secret_id: current.secret_id,
        account: current.oauth_connection_id,
    };
    let mut corrected = None;
    let (status, found) = match &target {
        Err(_) => (Checked::Failed("not_allowed"), None),
        Ok(target) => match way
            .check(state, ctx, target, current.refused_path.as_deref(), &key)
            .await
        {
            Err(e) if target.auth.sign_in_page().is_some() => {
                // The token could not be renewed: the service is not there, or it wants a new sign-in.
                let gone = e.kind == ErrorKind::Unavailable;
                (Checked::Failed(if gone { "unreachable" } else { SIGN_IN }), None)
            }
            Err(_) => (Checked::Failed("no_key"), None),
            Ok(mut status) => {
                if status == Checked::Failed("unauthorized") {
                    corrected = way.sent_otherwise(state, ctx, setup, &key).await;
                }
                if corrected.is_some() {
                    status = Checked::Works;
                }
                let again_with = corrected.as_ref().and_then(|s| s.target(private).ok());
                let target = again_with.as_ref().unwrap_or(target);
                // A document given as a file, or operations the assistant wrote, are not read again.
                let again = target.kind == Kind::Graphql
                    || target.openapi_url.is_some()
                    || !target.operations.is_empty();
                let usable = !matches!(status, Checked::Failed(_));
                let found = if again && usable {
                    let opened = key.open(state, ctx, target).await?;
                    Some(connect::discover(target, None, opened, None, way.net(private)).await)
                } else {
                    None
                };
                (status, found)
            }
        },
    };
    let mut tx = state.db.scoped(ctx.scope()).await?;
    if let Some(to) = &corrected {
        store::correct(&mut tx, ctx.scope(), id, setup, to).await?;
    }
    // An answer that proves nothing does not take back a refusal.
    let status = match status {
        Checked::Answers if current.status == "unauthorized" => "unauthorized",
        other => other.status(),
    };
    store::record_check(&mut tx, id, status).await?;
    match found {
        Some(Ok(f)) => {
            let source = match &target {
                Ok(t) if t.kind == Kind::Graphql => "schema",
                Ok(t) if t.openapi_url.is_some() => "document",
                _ => "listed",
            };
            store::replace_operations(&mut tx, ctx.scope(), id, source, &f.operations, f.cut).await?;
        }
        Some(Err(code)) => store::record_source_failure(&mut tx, id, code).await?,
        None => {}
    }
    let c = store::get(&mut tx, id).await?;
    let out = dto(&mut tx, c).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(out)
}

/// Starts a sign-in on the service's own page, for an API that acts for somebody once they signed in there
/// (ADR-0272). The browser comes back to `/oauth/callback`.
#[utoipa::path(post, operation_id = "signInApiConnection", path = "/api/v1/apis/{id}/sign-in", tag = "apis",
    params(("id" = Uuid, Path)),
    responses((status = 201, body = super::oauth::StartDto, description = "Where to send the browser"),
        (status = 404, body = Problem), (status = 409, body = Problem), (status = 422, body = Problem),
        (status = 429, body = Problem)))]
pub async fn sign_in(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
) -> ApiResult<(StatusCode, Json<super::oauth::StartDto>)> {
    limit(&state, &ctx)?;
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let current = store::get(&mut tx, id).await?;
    tx.commit().await.map_err(db_err)?;
    let Some(setup) = current.setup.as_ref().map(|s| &s.0) else {
        return Err(Error::new(ErrorKind::Conflict, "Approve this connection first.").into());
    };
    let target = setup.target(&state.cfg.api_private)?;
    let clients = state.oauth.also_reaching(&state.cfg.api_private);
    let url = account::begin(
        &state.db,
        &state.envelope,
        &clients,
        ctx.scope(),
        &current,
        &target,
    )
    .await?;
    Ok(super::oauth::started(url))
}

/// Back from the service's page: the API uses this account from now on, and is tried with it.
pub(crate) async fn finish_sign_in(
    state: &AppState,
    ctx: &AuthContext,
    done: &bragnan_oauth::flow::Completed,
) -> Result<(), String> {
    let expired = || "expired".to_owned();
    let linked: Result<Uuid, Error> = async {
        let id = done.target_id.ok_or_else(Error::not_found)?;
        let mut tx = state.db.scoped(ctx.scope()).await?;
        let current = store::get(&mut tx, id).await?;
        let target = current.setup.as_ref().and_then(|s| shown_target(s));
        // Changed while the person was at the service: this sign-in is for another app, or other rights.
        if !target.is_some_and(|t| account::is_for(done, &current, &t)) {
            return Err(Error::not_found());
        }
        store::use_account(&mut tx, ctx.scope(), id, Some(done.connection_id)).await?;
        tx.commit().await.map_err(db_err)?;
        Ok(id)
    }
    .await;
    let Ok(id) = linked else {
        super::oauth::drop_connection(state, ctx.scope(), done.connection_id).await;
        return Err(expired());
    };
    match run_check(state, ctx, id).await {
        Ok(c) if matches!(c.status.as_str(), "ok" | "answers" | "unchecked") => Ok(()),
        Ok(c) => Err(c.status),
        Err(_) => Err("unreachable".into()),
    }
}

#[utoipa::path(delete, operation_id = "deleteApiConnection", path = "/api/v1/apis/{id}", tag = "apis",
    params(("id" = Uuid, Path)),
    responses((status = 204), (status = 404, body = Problem)))]
pub async fn delete(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
) -> ApiResult<StatusCode> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let account = store::get(&mut tx, id).await?.oauth_connection_id;
    store::delete(&mut tx, ctx.scope(), "user", id).await?;
    bragnan_notify::follow::settled(&mut tx, &store::told(id)).await?;
    tx.commit().await.map_err(db_err)?;
    forget_account(&state, &ctx, account).await;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct OperationsQuery {
    /// A few words; all of them without it.
    pub q: Option<String>,
    /// Only those with this method, such as `GET`.
    pub method: Option<String>,
}

#[derive(Serialize, ToSchema)]
#[schema(as = ApiOperations)]
pub struct OperationsDto {
    pub operations: Vec<OperationDto>,
    /// Everything that matches, beyond what is listed.
    pub total: i64,
}

#[utoipa::path(get, operation_id = "listApiOperations", path = "/api/v1/apis/{id}/operations", tag = "apis",
    params(("id" = Uuid, Path), OperationsQuery),
    responses((status = 200, body = OperationsDto), (status = 404, body = Problem)))]
pub async fn operations(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
    Query(q): Query<OperationsQuery>,
) -> ApiResult<Json<OperationsDto>> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    store::get(&mut tx, id).await?;
    let method = q.method.map(|m| m.to_ascii_uppercase());
    let q: String = q.q.unwrap_or_default().chars().take(200).collect();
    let (rows, total) = store::search(&mut tx, id, &q, method.as_deref(), PAGE).await?;
    tx.commit().await.map_err(db_err)?;
    let operations = rows
        .into_iter()
        .map(|r| OperationDto {
            kind: r.kind,
            name: r.name,
            method: r.method,
            path: r.path,
            summary: r.summary,
            detail: r.detail,
        })
        .collect();
    Ok(Json(OperationsDto { operations, total }))
}
