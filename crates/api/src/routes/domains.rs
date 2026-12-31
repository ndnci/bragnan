//! The instance's own domains (ADR-0075), for instance administrators: add one, prove it through
//! DNS, serve it next to the main domain, make it the main one, use it for email. And the one
//! question asked without a session: is this name a verified domain of the instance (Caddy, before
//! it gets a certificate; the web app, before it redirects).

use axum::{
    Json,
    extract::{Path, Query, State},
    http::StatusCode,
};
use bragnan_core::{Error, hostname};
use bragnan_db::{AuditEntry, audit, db_err};
use bragnan_domains::{Checked, Domain, Row, Status, moves};
use bragnan_identity::session::AuthContext;
use bragnan_manager::{Action, Job};
use bragnan_platforms::Domains;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use utoipa::{IntoParams, ToSchema};
use uuid::Uuid;

use crate::{
    auth::Authed,
    error::{ApiResult, Problem},
    routes::{
        domain_moves::{self, FormerMain, ToChange},
        page_sharing, platform,
    },
    state::AppState,
};

/// The host of `BRAGNAN_PUBLIC_URL`.
pub fn main_host(state: &AppState) -> String {
    hostname::host_of(&state.cfg.public_url).unwrap_or_default()
}

async fn record(
    state: &AppState,
    ctx: &AuthContext,
    action: &str,
    domain: &str,
    metadata: Value,
) -> Result<(), Error> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let entry = AuditEntry {
        tenant_id: Some(ctx.tenant_id),
        actor_type: "user",
        actor_id: Some(ctx.user_id),
        target_type: Some("domain"),
        target_id: Some(domain.to_owned()),
        metadata,
        ..AuditEntry::new(action, "success")
    };
    audit(&mut tx, entry).await?;
    tx.commit().await.map_err(db_err)
}

/// Who serves the domains of this instance, and so what Bragnan can do about them itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, ToSchema)]
#[serde(rename_all = "snake_case")]
#[schema(as = DomainServing)]
pub enum Serving {
    /// `install.sh` with Caddy in front: certificates for verified domains come by themselves.
    Caddy,
    /// Coolify or Dokploy, connected in Administration → Updates: Bragnan adds the domain there.
    Platform,
    /// Another reverse proxy, or a platform Bragnan cannot drive: the guide says what to do.
    Manual,
    /// A hosting service runs this instance: its account manages the domains.
    Cloud,
}

/// How people reach a server without an open port: `install.sh way-in` (ADR-0210).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, ToSchema)]
#[serde(rename_all = "snake_case")]
#[schema(as = DomainWayIn)]
pub enum WayIn {
    /// Only the devices signed in to the Tailscale of whoever runs the server.
    Tailscale,
    /// Anyone who has the address, through Tailscale.
    TailscalePublic,
    /// Anyone who has the address, through a tunnel of a Cloudflare account.
    Cloudflare,
}

impl From<bragnan_core::config::WayIn> for WayIn {
    fn from(way: bragnan_core::config::WayIn) -> Self {
        use bragnan_core::config::WayIn as Set;
        match way {
            Set::Tailscale => Self::Tailscale,
            Set::TailscalePublic => Self::TailscalePublic,
            Set::Cloudflare => Self::Cloudflare,
        }
    }
}

/// The domains of the instance, as administrators see them.
#[derive(Serialize, ToSchema)]
#[schema(as = InstanceDomains)]
pub struct DomainsView {
    /// The main domain: the host of `BRAGNAN_PUBLIC_URL`.
    pub main: String,
    pub main_url: String,
    /// The addresses the main domain resolves to: what the A and AAAA records of the others point
    /// to. Empty when it is not a public name.
    pub main_addresses: Vec<String>,
    pub serving: Serving,
    /// The way in the installer opened without a port, if it did.
    pub way_in: Option<WayIn>,
    /// `coolify`, `dokploy` or `openship`, when Bragnan runs on one.
    pub platform: Option<String>,
    /// Bragnan can make a domain the main one by itself (the manager, or the platform's API).
    pub can_make_main: bool,
    /// The hosting account's page for domains (`serving` is `cloud`).
    pub cloud_url: Option<String>,
    /// Making a domain the main one needs the password typed again (the sign-in is not recent).
    pub needs_password: bool,
    pub has_password: bool,
    /// The domain of people's own addresses, when one is set up (ADR-0074).
    pub mail_domain: Option<String>,
    /// Relaynest is there, so a domain can be used for email.
    pub mail_available: bool,
    pub domains: Vec<Domain>,
    /// The domain that was the main one until lately, while something that knew it is still to be changed.
    pub former: Option<FormerMain>,
    /// Everything here that knows the main address, and changes with it.
    pub to_change: Vec<ToChange>,
}

async fn serving(state: &AppState, ctx: &AuthContext) -> Result<(Serving, bool), Error> {
    if state.cfg.cloud_domains_url.is_some() {
        return Ok((Serving::Cloud, false));
    }
    if let Some(i) = &state.cfg.platform {
        let connected =
            bragnan_platforms::sets_domains(i.platform) && platform::open(state, ctx, i).await?.is_some();
        return Ok(if connected {
            (Serving::Platform, true)
        } else {
            (Serving::Manual, false)
        });
    }
    // Tailscale serves the address it gave, and no other.
    if state.cfg.way_in.is_some_and(|w| w.gives_the_address()) {
        return Ok((Serving::Manual, false));
    }
    if let Some(m) = &state.manager {
        let tls = m.status().await.is_ok_and(|s| s.tls);
        return Ok((if tls { Serving::Caddy } else { Serving::Manual }, true));
    }
    Ok((Serving::Manual, false))
}

async fn view(state: &AppState, ctx: &AuthContext) -> Result<DomainsView, Error> {
    let main = main_host(state);
    let addresses = bragnan_domains::check::main_addresses(&state.addresses.dns_json_url, &main)
        .await
        .unwrap_or_default();
    let (serving, can_make_main) = serving(state, ctx).await?;
    let (recent, has_password) = crate::routes::server::sign_in(state, ctx).await?;
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let rows = bragnan_domains::list(&mut tx, &main).await?;
    let mail_domain = bragnan_addresses::domain(&mut tx).await?.map(|d| d.2);
    let former = moves::former(&mut tx, &main).await?;
    let called = moves::called(&mut tx, &main).await?;
    let github = bragnan_github::app::get(&mut tx, &state.github).await?;
    tx.commit().await.map_err(db_err)?;
    let to_change = domain_moves::to_change(state, github, &called).await?;
    Ok(DomainsView {
        former: former.map(|(id, domain, until)| FormerMain { id, domain, until }),
        to_change,
        main_url: state.cfg.public_url.clone(),
        main_addresses: addresses.clone(),
        serving,
        way_in: state.cfg.way_in.map(WayIn::from),
        platform: state
            .cfg
            .platform
            .as_ref()
            .map(|i| i.platform.as_str().to_owned()),
        can_make_main,
        cloud_url: state.cfg.cloud_domains_url.clone(),
        needs_password: !recent,
        has_password,
        mail_domain,
        mail_available: state.addresses.relaynest.is_some(),
        domains: rows.iter().map(|r| r.view(&main, &addresses)).collect(),
        main,
    })
}

fn not_in_the_cloud(state: &AppState) -> Result<(), Error> {
    if state.cfg.cloud_domains_url.is_some() {
        return Err(platform::conflict(
            "domain",
            "in_cloud",
            "The domains of this instance are managed in the hosting account.",
        ));
    }
    Ok(())
}

#[utoipa::path(get, operation_id = "listInstanceDomains", path = "/api/v1/admin/domains", tag = "domains",
    responses((status = 200, body = DomainsView), (status = 403, body = Problem)))]
pub async fn list(State(state): State<AppState>, Authed(ctx): Authed) -> ApiResult<Json<DomainsView>> {
    Ok(Json(view(&state, &ctx).await?))
}

#[derive(Deserialize, ToSchema)]
#[schema(as = NewInstanceDomain)]
pub struct NewDomain {
    /// The name as typed: capitals, a final dot or `https://` are fine; Unicode names are kept
    /// in punycode.
    pub domain: String,
}

#[utoipa::path(post, operation_id = "addInstanceDomain", path = "/api/v1/admin/domains", tag = "domains",
    request_body = NewDomain,
    responses((status = 201, body = Domain), (status = 403, body = Problem), (status = 409, body = Problem),
              (status = 422, body = Problem)))]
pub async fn add(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Json(req): Json<NewDomain>,
) -> ApiResult<(StatusCode, Json<Domain>)> {
    not_in_the_cloud(&state)?;
    let main = main_host(&state);
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let row = bragnan_domains::add(&mut tx, ctx.scope(), &req.domain, &main).await?;
    tx.commit().await.map_err(db_err)?;
    record(&state, &ctx, "admin.domains.add", &row.domain, json!({})).await?;
    let addresses = bragnan_domains::check::main_addresses(&state.addresses.dns_json_url, &main)
        .await
        .unwrap_or_default();
    Ok((StatusCode::CREATED, Json(row.view(&main, &addresses))))
}

/// A domain after a check, with what the resolver found for each record.
#[derive(Serialize, ToSchema)]
#[schema(as = InstanceDomainCheck)]
pub struct CheckResult {
    pub domain: Domain,
    pub checks: Vec<Checked>,
}

#[utoipa::path(post, operation_id = "checkInstanceDomain", path = "/api/v1/admin/domains/{id}/check", tag = "domains",
    params(("id" = Uuid, Path)),
    responses((status = 200, body = CheckResult), (status = 403, body = Problem), (status = 404, body = Problem)))]
pub async fn check(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<CheckResult>> {
    let main = main_host(&state);
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let row = bragnan_domains::get(&mut tx, id).await?;
    tx.commit().await.map_err(db_err)?;
    let dns = &state.addresses.dns_json_url;
    let addresses = bragnan_domains::check::main_addresses(dns, &main).await;
    let outcome = bragnan_domains::check::check(
        dns,
        &row.domain,
        &row.token,
        &main,
        addresses.as_deref(),
        row.status == Status::Pending,
    )
    .await;
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let after = bragnan_domains::record(&mut tx, id, &outcome).await?;
    tx.commit().await.map_err(db_err)?;
    if row.status != Status::Verified && after.status == Status::Verified {
        record(&state, &ctx, "admin.domains.verify", &after.domain, json!({})).await?;
    }
    Ok(Json(CheckResult {
        domain: after.view(&main, addresses.as_deref().unwrap_or_default()),
        checks: outcome.records,
    }))
}

#[utoipa::path(post, operation_id = "useInstanceDomainForMail", path = "/api/v1/admin/domains/{id}/mail", tag = "domains",
    params(("id" = Uuid, Path)),
    description = "Chooses a verified domain for people's own addresses: the email domain's assistant offers it first. \
                   Its mail records are still checked there.",
    responses((status = 200, body = Domain), (status = 403, body = Problem), (status = 404, body = Problem),
              (status = 409, body = Problem)))]
pub async fn use_for_mail(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<Domain>> {
    let main = main_host(&state);
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let wanted = bragnan_domains::get(&mut tx, id).await?;
    if let Some((_, _, set_up)) = bragnan_addresses::domain(&mut tx).await?
        && set_up != wanted.domain
    {
        return Err(platform::conflict(
            "domain",
            "mail_domain_set",
            "People's addresses are already on another domain.",
        )
        .into());
    }
    let row = bragnan_domains::use_for_mail(&mut tx, id).await?;
    tx.commit().await.map_err(db_err)?;
    record(&state, &ctx, "admin.domains.mail", &row.domain, json!({})).await?;
    Ok(Json(row.view(&main, &[])))
}

#[derive(Deserialize, ToSchema)]
#[schema(as = DomainForPages)]
pub struct ForPages {
    /// Whether people can put a page there. Off, the page that was there keeps its other address.
    pub on: bool,
}

#[utoipa::path(put, operation_id = "keepInstanceDomainForPages", path = "/api/v1/admin/domains/{id}/pages", tag = "domains",
    params(("id" = Uuid, Path)), request_body = ForPages,
    description = "Lets the people of the instance put one page on the web at a verified domain, or stops.",
    responses((status = 200, body = Domain), (status = 403, body = Problem), (status = 404, body = Problem),
              (status = 409, body = Problem)))]
pub async fn for_pages(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
    Json(req): Json<ForPages>,
) -> ApiResult<Json<Domain>> {
    let main = main_host(&state);
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let row = bragnan_domains::get(&mut tx, id).await?;
    if req.on && row.domain == main {
        return Err(platform::conflict("domain", "is_main", "The main domain opens Bragnan itself.").into());
    }
    let row = bragnan_domains::keep_for_pages(&mut tx, id, req.on).await?;
    tx.commit().await.map_err(db_err)?;
    record(
        &state,
        &ctx,
        "admin.domains.pages",
        &row.domain,
        json!({ "on": req.on }),
    )
    .await?;
    Ok(Json(row.view(&main, &[])))
}

#[derive(Deserialize, ToSchema)]
#[schema(as = MainDomainRequest)]
pub struct MainRequest {
    /// The administrator's password, when their sign-in is not recent (`needs_password`).
    pub password: Option<String>,
}

/// How the change of main domain goes on.
#[derive(Serialize, ToSchema)]
#[schema(as = MainDomainChange)]
pub struct MainChange {
    /// `manager` (the job below) or `platform` (a deployment the platform runs).
    pub through: String,
    pub job: Option<Job>,
}

/// The platform's client and the domains it serves now, or why not.
async fn platform_client(
    state: &AppState,
    ctx: &AuthContext,
) -> Result<Box<dyn bragnan_platforms::PlatformApi>, Error> {
    let i = state.cfg.platform.as_ref().ok_or_else(manual)?;
    if !bragnan_platforms::sets_domains(i.platform) {
        return Err(manual());
    }
    let (c, token) = platform::open(state, ctx, i).await?.ok_or_else(manual)?;
    bragnan_platforms::connect(i.platform, &c.address, token, &c.resource_id).map_err(platform_error)
}

fn manual() -> Error {
    platform::conflict(
        "domain",
        "not_automatic",
        "Bragnan cannot change this by itself here: follow the steps shown.",
    )
}

fn platform_error(e: bragnan_platforms::Error) -> Error {
    platform::conflict(
        "platform",
        platform::field_code(e),
        "The platform refused the change.",
    )
}

/// The domains the platform should serve: the main one, then the ones it serves already, with or
/// without one.
async fn platform_domains(
    state: &AppState,
    ctx: &AuthContext,
    main: &str,
    plus: Option<&str>,
    minus: Option<&str>,
) -> Result<Domains, Error> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let rows = bragnan_domains::list(&mut tx, main).await?;
    tx.commit().await.map_err(db_err)?;
    let mut extra: Vec<String> = rows
        .iter()
        .filter(|r| r.on_platform && Some(r.domain.as_str()) != minus)
        .map(|r| r.domain.clone())
        .collect();
    extra.extend(plus.map(str::to_owned));
    Domains::new(main, &extra).map_err(platform_error)
}

#[utoipa::path(post, operation_id = "makeInstanceDomainMain", path = "/api/v1/admin/domains/{id}/main", tag = "domains",
    params(("id" = Uuid, Path)), request_body = MainRequest,
    description = "Makes a verified domain the main one, through the manager or the platform. The former main domain \
                   stays as a verified domain that redirects.",
    responses((status = 202, body = MainChange), (status = 403, body = Problem), (status = 404, body = Problem),
              (status = 409, body = Problem), (status = 422, body = Problem), (status = 429, body = Problem),
              (status = 503, body = Problem)))]
pub async fn make_main(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
    Json(req): Json<MainRequest>,
) -> ApiResult<(StatusCode, Json<MainChange>)> {
    not_in_the_cloud(&state)?;
    let main = main_host(&state);
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let row = bragnan_domains::get(&mut tx, id).await?;
    tx.commit().await.map_err(db_err)?;
    if row.status != Status::Verified {
        return Err(platform::conflict(
            "domain",
            "not_verified",
            "Only a verified domain can become the main one.",
        )
        .into());
    }
    if row.domain == main {
        return Err(platform::conflict("domain", "is_main", "This is already the main domain.").into());
    }
    if row.for_pages {
        return Err(platform::conflict(
            "domain",
            "for_pages",
            "This domain is kept for a page: stop that first.",
        )
        .into());
    }
    if state.manager.is_none() && state.cfg.platform.is_none() {
        return Err(manual().into());
    }
    crate::routes::server::confirm(&state, &ctx, req.password).await?;
    let change = if let Some(manager) = &state.manager {
        let job = manager
            .start(
                &Action::MainDomain {
                    domain: row.domain.clone(),
                },
                None,
            )
            .await?;
        MainChange {
            through: "manager".into(),
            job: Some(job),
        }
    } else {
        let client = platform_client(&state, &ctx).await?;
        let mut domains = platform_domains(&state, &ctx, &row.domain, None, Some(&row.domain)).await?;
        if hostname::is_normalized(&main) {
            let extra: Vec<String> = domains
                .all()
                .skip(1)
                .map(str::to_owned)
                .chain([main.clone()])
                .collect();
            domains = Domains::new(&row.domain, &extra).map_err(platform_error)?;
        }
        client.domains(&domains).await.map_err(platform_error)?;
        MainChange {
            through: "platform".into(),
            job: None,
        }
    };
    let mut tx = state.db.scoped(ctx.scope()).await?;
    bragnan_domains::keep_former_main(&mut tx, ctx.scope(), &main).await?;
    if change.through == "platform" {
        let former: Vec<Uuid> = bragnan_domains::list(&mut tx, &row.domain)
            .await?
            .iter()
            .filter(|r| r.domain == main)
            .map(|r| r.id)
            .collect();
        bragnan_domains::set_on_platform(&mut tx, &former, true).await?;
    }
    tx.commit().await.map_err(db_err)?;
    record(
        &state,
        &ctx,
        "admin.domains.main",
        &row.domain,
        json!({ "former": main, "through": change.through }),
    )
    .await?;
    Ok((StatusCode::ACCEPTED, Json(change)))
}

#[utoipa::path(post, operation_id = "settleFormerMainDomain", path = "/api/v1/admin/domains/{id}/settled", tag = "domains",
    params(("id" = Uuid, Path)),
    description = "Everything that knew the former main domain was changed. The list comes back if something calls it again.",
    responses((status = 200, body = DomainsView), (status = 403, body = Problem), (status = 404, body = Problem)))]
pub async fn settle(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<DomainsView>> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let row = bragnan_domains::get(&mut tx, id).await?;
    moves::settle(&mut tx, id).await?;
    tx.commit().await.map_err(db_err)?;
    record(&state, &ctx, "admin.domains.settled", &row.domain, json!({})).await?;
    Ok(Json(view(&state, &ctx).await?))
}

#[utoipa::path(post, operation_id = "serveInstanceDomainOnPlatform", path = "/api/v1/admin/domains/{id}/platform", tag = "domains",
    params(("id" = Uuid, Path)),
    description = "Adds a verified domain to the web service on Coolify or Dokploy, which then redeploys Bragnan.",
    responses((status = 200, body = Domain), (status = 403, body = Problem), (status = 404, body = Problem),
              (status = 409, body = Problem)))]
pub async fn serve_on_platform(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<Domain>> {
    let main = main_host(&state);
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let row = bragnan_domains::get(&mut tx, id).await?;
    tx.commit().await.map_err(db_err)?;
    if row.status != Status::Verified {
        return Err(platform::conflict("domain", "not_verified", "Only a verified domain is served.").into());
    }
    let client = platform_client(&state, &ctx).await?;
    let domains = platform_domains(&state, &ctx, &main, Some(&row.domain), None).await?;
    client.domains(&domains).await.map_err(platform_error)?;
    let mut tx = state.db.scoped(ctx.scope()).await?;
    bragnan_domains::set_on_platform(&mut tx, &[id], true).await?;
    let row = bragnan_domains::get(&mut tx, id).await?;
    tx.commit().await.map_err(db_err)?;
    record(&state, &ctx, "admin.domains.platform", &row.domain, json!({})).await?;
    Ok(Json(row.view(&main, &[])))
}

#[utoipa::path(delete, operation_id = "removeInstanceDomain", path = "/api/v1/admin/domains/{id}", tag = "domains",
    params(("id" = Uuid, Path)),
    responses((status = 204), (status = 403, body = Problem), (status = 404, body = Problem), (status = 409, body = Problem)))]
pub async fn remove(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
) -> ApiResult<StatusCode> {
    let main = main_host(&state);
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let row: Row = bragnan_domains::get(&mut tx, id).await?;
    tx.commit().await.map_err(db_err)?;
    if row.domain == main {
        return Err(platform::conflict(
            "domain",
            "is_main",
            "This is the main domain: make another domain the main one first.",
        )
        .into());
    }
    // The platform stops serving it first: a domain removed here and still routed there would
    // keep reaching the app.
    if row.on_platform {
        let client = platform_client(&state, &ctx).await?;
        let domains = platform_domains(&state, &ctx, &main, None, Some(&row.domain)).await?;
        client.domains(&domains).await.map_err(platform_error)?;
    }
    let mut tx = state.db.scoped(ctx.scope()).await?;
    bragnan_domains::remove(&mut tx, id, &main).await?;
    tx.commit().await.map_err(db_err)?;
    record(
        &state,
        &ctx,
        "admin.domains.remove",
        &row.domain,
        json!({ "status": row.status.as_str() }),
    )
    .await?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize, IntoParams)]
pub struct AllowedQuery {
    /// The name asked about, as Caddy sends it.
    pub domain: String,
}

/// Where a verified domain redirects.
#[derive(Serialize, ToSchema)]
#[schema(as = AllowedDomain)]
pub struct Allowed {
    /// The main address: `BRAGNAN_PUBLIC_URL`.
    pub main: String,
    /// The page on the web this domain opens at its root (what its address ends with); everything else there still
    /// redirects.
    pub page: Option<String>,
}

#[utoipa::path(get, operation_id = "isInstanceDomainAllowed", path = "/api/v1/domains/allowed", tag = "domains",
    params(AllowedQuery),
    description = "Answers 200 for a verified domain of the instance other than the main one, 404 for any other name. \
                   Caddy asks before it gets a certificate (on-demand TLS); the web app before it redirects. \
                   Says nothing else but the page the domain opens, if there is one, and is rate limited.",
    responses((status = 200, body = Allowed), (status = 404), (status = 429)))]
pub async fn allowed(
    State(state): State<AppState>,
    Query(q): Query<AllowedQuery>,
) -> Result<Json<Allowed>, StatusCode> {
    let name = q.domain.trim().to_ascii_lowercase();
    if name.len() > hostname::MAX_NAME {
        return Err(StatusCode::NOT_FOUND);
    }
    // Per name and as a whole: certificate issuance cannot be driven by a flood of names.
    if !state.domain_name_limiter.check(&name) || !state.domains_limiter.check("all") {
        return Err(StatusCode::TOO_MANY_REQUESTS);
    }
    let main = main_host(&state);
    match bragnan_domains::is_served(state.db.system(), &name, &main).await {
        Ok(true) => {
            // Without an answer about the page, visitors go to the main domain, as for any other domain.
            let page = if page_sharing::on(&state) {
                bragnan_pages::public::at_domain(&state.db, &name)
                    .await
                    .unwrap_or_else(|e| {
                        tracing::warn!(error = %e.message, "the page of a domain could not be read");
                        None
                    })
            } else {
                None
            };
            Ok(Json(Allowed {
                main: state.cfg.public_url.clone(),
                page,
            }))
        }
        Ok(false) => Err(StatusCode::NOT_FOUND),
        Err(e) => {
            tracing::warn!(error = %e.message, "the domain question could not be answered");
            Err(StatusCode::SERVICE_UNAVAILABLE)
        }
    }
}
