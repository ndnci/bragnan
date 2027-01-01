//! Pages shown to others (ADR-0270): to people and spaces of the instance, and on the web to anyone who has the address.

use std::collections::BTreeMap;

use axum::{
    Json,
    extract::{Path, Query, State},
    http::{StatusCode, header},
    response::{IntoResponse, Response},
};
use bragnan_core::error::{Error, ErrorKind};
use bragnan_db::{Tx, db_err, sqlx};
use bragnan_identity::public_address::Key;
use bragnan_notify::{
    Priority,
    text::{fill, texts},
};
use bragnan_pages::public::{self, FEATURE, Opened, PageDomain, Public, Put, Shown};
use bragnan_pages::sharing::{self, ShareRequest, Shares};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use time::OffsetDateTime;
use utoipa::ToSchema;
use uuid::Uuid;

use crate::{
    auth::{Authed, ClientMeta, limit_key},
    error::{ApiResult, Problem},
    rates::Rates,
    routes::{
        domains::main_host,
        files::{SignedParams, audit, signed_page_picture, signed_picture, verified},
        invitations::check_limit,
        pages::{open as pages_open, served},
        runs::rfc3339,
        weather,
    },
    state::AppState,
    weather::Weather,
};

async fn commit(tx: Tx) -> Result<(), Error> {
    tx.commit().await.map_err(db_err)
}

/// Who a page is shared with, and who it can be: for its owner.
#[utoipa::path(get, operation_id = "listPageShares", path = "/api/v1/pages/{id}/shares", tag = "pages",
    params(("id" = Uuid, Path)),
    responses((status = 200, body = Shares), (status = 403, body = Problem), (status = 404, body = Problem)))]
pub async fn list(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<Shares>> {
    let mut tx = pages_open(&state, &ctx).await?;
    let shares = sharing::list(&mut tx, id).await?;
    commit(tx).await?;
    Ok(Json(shares))
}

/// Shares a page with somebody or with a space, or changes what they may do with it.
#[utoipa::path(put, operation_id = "sharePage", path = "/api/v1/pages/{id}/shares", tag = "pages",
    params(("id" = Uuid, Path)), request_body = ShareRequest,
    responses((status = 200, body = Shares), (status = 403, body = Problem), (status = 404, body = Problem),
        (status = 409, body = Problem), (status = 422, body = Problem)))]
pub async fn put(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
    Json(req): Json<ShareRequest>,
) -> ApiResult<Json<Shares>> {
    let mut tx = pages_open(&state, &ctx).await?;
    let share = sharing::put(&mut tx, id, &req).await?;
    audit(&mut tx, ctx.scope(), "page.share", "page_share", share).await?;
    tell(&mut tx, id, share).await?;
    let shares = sharing::list(&mut tx, id).await?;
    commit(tx).await?;
    Ok(Json(shares))
}

/// Says it once to whoever can see the page from now on: another right, later, is not news.
async fn tell(tx: &mut Tx, page: Uuid, share: Uuid) -> Result<(), Error> {
    let who: Vec<(Uuid, String, String, String)> = sqlx::query_as(
        "SELECT u.id, u.locale, p.name, me.display_name
         FROM page_shares s
         JOIN pages p ON p.id = s.page_id
         JOIN users me ON me.id = app_user()
         JOIN users u ON u.id = s.user_id
              OR u.id IN (SELECT m.user_id FROM memberships m WHERE m.workspace_id = s.workspace_id)
         WHERE s.id = $1 AND u.id <> app_user() AND u.disabled_at IS NULL",
    )
    .bind(share)
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)?;
    for (user_id, locale, title, by) in who {
        bragnan_notify::notify(
            tx,
            bragnan_notify::New {
                user_id,
                kind: "page.shared",
                title,
                body: Some(fill(texts(&locale).page_shared, &[("name", &by)])),
                subject: json!({ "kind": "page", "id": page }),
                priority: Priority::Normal,
                group_key: Some(format!("page.shared:{page}")),
                dedup_key: Some(format!("page.shared:{share}:{user_id}")),
            },
        )
        .await?;
    }
    Ok(())
}

/// Stops sharing a page with them.
#[utoipa::path(delete, operation_id = "stopSharingPage", path = "/api/v1/pages/{id}/shares/{share_id}", tag = "pages",
    params(("id" = Uuid, Path), ("share_id" = Uuid, Path)),
    responses((status = 204), (status = 403, body = Problem), (status = 404, body = Problem)))]
pub async fn stop(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path((id, share)): Path<(Uuid, Uuid)>,
) -> ApiResult<StatusCode> {
    let mut tx = pages_open(&state, &ctx).await?;
    sharing::stop(&mut tx, id, share).await?;
    audit(&mut tx, ctx.scope(), "page.share_stop", "page_share", share).await?;
    commit(tx).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Takes a page somebody shared with the caller off their list.
#[utoipa::path(post, operation_id = "leavePage", path = "/api/v1/pages/{id}/leave", tag = "pages",
    params(("id" = Uuid, Path)),
    responses((status = 204), (status = 404, body = Problem),
        (status = 409, body = Problem, description = "It is shared with a whole space")))]
pub async fn leave(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
) -> ApiResult<StatusCode> {
    let mut tx = pages_open(&state, &ctx).await?;
    sharing::leave(&mut tx, id).await?;
    commit(tx).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// A page on the web, for the person who put it there.
#[derive(Serialize, ToSchema)]
pub struct PublicPage {
    pub page_id: Uuid,
    pub name: String,
    /// The address to give: its domain when it has one that leads here, or `address`.
    pub url: String,
    /// The one on the main domain, which always opens it.
    pub address: String,
    /// The domain chosen for it.
    pub domain_id: Option<Uuid>,
    pub domain: Option<String>,
    /// That domain leads to this server.
    pub domain_reached: bool,
    /// Visitors see each change of the page, a minute later at most.
    pub follows: bool,
    /// It asks for a password.
    pub locked: bool,
    /// Search engines may list it.
    pub listed: bool,
    /// Without it, until it is taken off.
    #[schema(format = DateTime)]
    pub expires_at: Option<String>,
    /// How many times it was opened.
    pub opened: i64,
    /// The page was changed since: visitors still see what it was.
    pub outdated: bool,
    #[schema(format = DateTime)]
    pub created_at: String,
    #[schema(format = DateTime)]
    pub updated_at: String,
}

fn dto(state: &AppState, p: Public) -> PublicPage {
    let address = format!("{}/page/{}", state.cfg.public_url.trim_end_matches('/'), p.slug);
    let reached = p.reached && p.domain.as_deref() != Some(&*main_host(state));
    PublicPage {
        url: match &p.domain {
            Some(domain) if reached => format!("https://{domain}"),
            _ => address.clone(),
        },
        address,
        domain_id: p.domain_id,
        domain: p.domain,
        domain_reached: reached,
        page_id: p.page_id,
        name: p.name,
        follows: p.follows,
        locked: p.locked,
        listed: p.listed,
        expires_at: p.expires_at.map(rfc3339),
        opened: p.opened,
        outdated: p.outdated,
        created_at: rfc3339(p.created_at),
        updated_at: rfc3339(p.updated_at),
    }
}

#[derive(Deserialize, ToSchema)]
pub struct PutPublicPage {
    /// Visitors see each change of the page. Without it, they see what the page is now, until it is put there again.
    #[serde(default)]
    pub follows: bool,
    /// Asks visitors for a password.
    #[serde(default)]
    pub locked: bool,
    /// A new password, 6 characters at least; without it, the page keeps the one it has.
    #[serde(default)]
    #[schema(min_length = 6, max_length = 128)]
    pub password: Option<String>,
    /// Lets search engines list it; never with a password.
    #[serde(default)]
    pub listed: bool,
    /// The moment it stops being there; without it, once it is taken off.
    #[serde(default, with = "time::serde::rfc3339::option")]
    pub expires_at: Option<OffsetDateTime>,
    /// One of the domains kept for pages, which then opens this one; without it, only its address on the main domain does.
    #[serde(default)]
    pub domain_id: Option<Uuid>,
}

/// The domains an administrator keeps for pages: a page on the web can be at one of them.
#[utoipa::path(get, operation_id = "listPageDomains", path = "/api/v1/me/page-domains", tag = "pages",
    responses((status = 200, body = [PageDomain])))]
pub async fn list_domains(
    State(state): State<AppState>,
    Authed(ctx): Authed,
) -> ApiResult<Json<Vec<PageDomain>>> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let mut all = public::domains(&mut tx).await?;
    commit(tx).await?;
    let main = main_host(&state);
    all.retain(|d| d.domain != main);
    Ok(Json(all))
}

/// Puts a page on the web, where anyone who has its address opens it without an account; or puts there what it is now. Its
/// address stays the same. Only the widgets that say something by themselves are shown.
#[utoipa::path(put, operation_id = "putPublicPage", path = "/api/v1/pages/{id}/public", tag = "pages",
    params(("id" = Uuid, Path)), request_body = PutPublicPage,
    responses((status = 200, body = PublicPage), (status = 403, body = Problem), (status = 404, body = Problem),
        (status = 409, body = Problem), (status = 422, body = Problem)))]
pub async fn publish(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
    Json(req): Json<PutPublicPage>,
) -> ApiResult<Json<PublicPage>> {
    if !state.cfg.features.has(FEATURE) {
        return Err(Error::field("page", "feature_off").into());
    }
    let mut tx = pages_open(&state, &ctx).await?;
    let locale: String = sqlx::query_scalar("SELECT locale FROM users WHERE id = app_user()")
        .fetch_one(&mut *tx)
        .await
        .map_err(db_err)?;
    commit(tx).await?;
    let how = Put {
        follows: req.follows,
        locked: req.locked,
        password: req.password,
        listed: req.listed,
        expires_at: req.expires_at,
        domain_id: req.domain_id,
    };
    let page = public::put(&state.db, ctx.scope(), id, how, &texts(&locale).views).await?;
    let mut tx = state.db.scoped(ctx.scope()).await?;
    audit(&mut tx, ctx.scope(), "page.public", "public_page", id).await?;
    commit(tx).await?;
    Ok(Json(dto(&state, page)))
}

/// Takes a page off the web: its address opens nothing any more, and what it showed is deleted.
#[utoipa::path(delete, operation_id = "removePublicPage", path = "/api/v1/pages/{id}/public", tag = "pages",
    params(("id" = Uuid, Path)), responses((status = 204), (status = 404, body = Problem)))]
pub async fn unpublish(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
) -> ApiResult<StatusCode> {
    // Possible while the feature is off: what is on the web can always be taken off.
    let mut tx = state.db.scoped(ctx.scope()).await?;
    public::remove(&mut tx, id).await?;
    audit(&mut tx, ctx.scope(), "page.public_stop", "public_page", id).await?;
    commit(tx).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// The person's pages on the web.
#[utoipa::path(get, operation_id = "listPublicPages", path = "/api/v1/me/public-pages", tag = "pages",
    responses((status = 200, body = [PublicPage])))]
pub async fn list_public(
    State(state): State<AppState>,
    Authed(ctx): Authed,
) -> ApiResult<Json<Vec<PublicPage>>> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let all = public::list(&mut tx).await?;
    commit(tx).await?;
    Ok(Json(all.into_iter().map(|p| dto(&state, p)).collect()))
}

#[derive(Deserialize, ToSchema)]
pub struct OpenPublicPage {
    /// What its address ends with.
    pub slug: String,
    #[serde(default)]
    pub password: Option<String>,
    /// What an opening with the password gave: it opens the page again without it.
    #[serde(default)]
    pub pass: Option<String>,
}

/// What a visitor sees.
#[derive(Serialize, ToSchema)]
pub struct OpenedPublicPage {
    /// It asks for its password, and says nothing else.
    pub locked: bool,
    pub page: Option<VisitedPage>,
}

#[derive(Serialize, ToSchema)]
pub struct VisitedPage {
    /// The language of whoever put it there.
    pub locale: String,
    pub shown: Shown,
    /// Where the pictures are, for five minutes, by the id of their widget.
    pub pictures: BTreeMap<Uuid, String>,
    /// Where the picture behind the page is, for five minutes; none for one that comes with Bragnan.
    pub behind: Option<String>,
    /// The weather, by the id of its widget.
    pub weather: BTreeMap<Uuid, Weather>,
    /// What currencies are worth, when a widget converts them.
    pub rates: Option<Rates>,
    /// Search engines may list it.
    pub listed: bool,
    #[schema(format = DateTime)]
    pub copied_at: String,
    pub pass: Option<String>,
}

/// Public: the page at this address.
#[utoipa::path(post, operation_id = "openPublicPage", path = "/api/v1/shared/page", tag = "pages", request_body = OpenPublicPage,
    responses((status = 200, body = OpenedPublicPage), (status = 404, body = Problem), (status = 422, body = Problem),
              (status = 429, body = Problem)))]
pub async fn visit(
    State(state): State<AppState>,
    ClientMeta(meta): ClientMeta,
    Json(req): Json<OpenPublicPage>,
) -> ApiResult<Response> {
    // A page many people open from one network, such as a class: more than what guards a sign-in.
    if !state.app_call_limiter.check(&limit_key(&meta, "public-page")) {
        return Err(Error::new(ErrorKind::RateLimited, "Too many attempts. Try again later.").into());
    }
    if !on(&state) {
        return Err(Error::not_found().into());
    }
    let found = public::find(&state.db, &req.slug).await?;
    let key = Key {
        password: req.password,
        pass: req.pass,
    };
    if found.tries(&key) {
        check_limit(&state, &meta, "public-page-password")?;
    }
    let (locale, listed) = (found.locale().to_owned(), found.listed());
    let opened = found.open(&state.db, key, &texts(&locale).views).await?;
    let body = match opened {
        Opened::Locked => OpenedPublicPage {
            locked: true,
            page: None,
        },
        Opened::Page {
            shown,
            copied_at,
            pass,
        } => {
            let (pictures, weather) = around(&state, &shown).await?;
            // When the bank does not answer, the page opens without them.
            let converts = shown.tiles.iter().any(|t| t.kind == "currencies");
            let rates = if converts && state.cfg.features.has(super::rates::FEATURE) {
                state.rates.now().await.ok()
            } else {
                None
            };
            let behind = match &shown.picture {
                // One that comes with Bragnan is served by the web app to anyone.
                Some(p) if p.ready.is_none() => Some(signed_page_picture(&state, p.id).await?),
                _ => None,
            };
            OpenedPublicPage {
                locked: false,
                page: Some(VisitedPage {
                    locale,
                    shown: *shown,
                    pictures,
                    behind,
                    weather,
                    rates,
                    listed,
                    copied_at: rfc3339(copied_at),
                    pass,
                }),
            }
        }
    };
    Ok(([(header::CACHE_CONTROL, "no-store")], Json(body)).into_response())
}

/// What may be said of a page before it is opened.
#[derive(Serialize, ToSchema)]
pub struct PublicPageHead {
    /// Search engines may list it.
    pub listed: bool,
    /// Its name; nothing when it asks for a password.
    pub name: Option<String>,
}

/// Public: what search engines and the preview of a link may say of a page. It is not an opening.
#[utoipa::path(get, operation_id = "publicPageHead", path = "/api/v1/shared/page/{slug}", tag = "pages",
    params(("slug" = String, Path)),
    responses((status = 200, body = PublicPageHead), (status = 404, body = Problem)))]
pub async fn head(
    State(state): State<AppState>,
    Path(slug): Path<String>,
) -> ApiResult<Json<PublicPageHead>> {
    if !on(&state) {
        return Err(Error::not_found().into());
    }
    let found = public::find(&state.db, &slug).await?;
    Ok(Json(PublicPageHead {
        listed: found.listed(),
        name: found.name().map(str::to_owned),
    }))
}

/// Public: the picture behind a page on the web, at the address that came with the page.
#[utoipa::path(get, operation_id = "publicPagePicture", path = "/api/v1/shared/page-picture/{id}", tag = "pages",
    params(("id" = Uuid, Path), SignedParams),
    responses((status = 200, content_type = "image/jpeg", body = Vec<u8>), (status = 404, body = Problem)))]
pub async fn picture(
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
    Query(q): Query<SignedParams>,
) -> ApiResult<Response> {
    if !on(&state) || !verified(&state, id, &q).await? {
        return Err(Error::not_found().into());
    }
    Ok(served(bragnan_pages::picture::read_public(&state.db, id).await?)?)
}

pub(super) fn on(state: &AppState) -> bool {
    state.cfg.features.has(FEATURE) && state.cfg.features.has(bragnan_pages::FEATURE)
}

/// What the page shows besides its words: visitors have no account to ask for it with.
async fn around(
    state: &AppState,
    shown: &Shown,
) -> Result<(BTreeMap<Uuid, String>, BTreeMap<Uuid, Weather>), Error> {
    let (mut pictures, mut skies) = (BTreeMap::new(), BTreeMap::new());
    let sky = state.cfg.features.has(weather::FEATURE);
    for tile in &shown.tiles {
        let number = |key: &str| tile.config.get(key).and_then(Value::as_f64);
        match tile.kind.as_str() {
            "image" => {
                let file = tile
                    .config
                    .get("file_id")
                    .and_then(Value::as_str)
                    .and_then(|id| Uuid::parse_str(id).ok());
                let version = tile
                    .config
                    .get("version")
                    .and_then(Value::as_i64)
                    .and_then(|v| i32::try_from(v).ok());
                if let (Some(file), Some(version)) = (file, version) {
                    pictures.insert(tile.id, signed_picture(state, file, version).await?);
                }
            }
            "weather" if sky => {
                // Kept for half an hour for everyone; when the service does not answer, the page opens without it.
                if let (Some(lat), Some(lon)) = (number("lat"), number("lon"))
                    && let Ok(now) = state.weather.at(lat, lon).await
                {
                    skies.insert(tile.id, now);
                }
            }
            _ => {}
        }
    }
    Ok((pictures, skies))
}
