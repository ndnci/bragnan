//! The Apps screen (ADR-0065): one list of cards, whatever the app's state, with the action that
//! fits each one; an app's page; installing (from the instance, or from the catalog when the
//! person may bring apps), updating, asking the administrators, publishing a draft to the catalog,
//! and the administrators' install policy.
//!
//! The actions are decided here, not in the interface, so that every client offers the same ones:
//! `install`, `update`, `enable`, `disable`, `request`, `requested`, `publish`, `in_review`.

use std::collections::{BTreeMap, BTreeSet};

use axum::{
    Json,
    extract::{Path, Query, State},
    http::{HeaderMap, HeaderValue, StatusCode, header},
    response::IntoResponse,
};
use bragnan_apps::{
    catalog::{self, Install, PackageInfo},
    drafts::{self, Draft},
    manifest::{self, Localized},
    market::{self, Policy},
    package,
    remote::{self, AppPage, Catalog, InstanceSigner, Listing, RemoteApp, RemoteError, Search},
};
use bragnan_core::access::Capability;
use bragnan_core::{Error, config::Mode};
use bragnan_db::db_err;
use serde::{Deserialize, Serialize};
use time::OffsetDateTime;
use utoipa::{IntoParams, ToSchema};
use uuid::Uuid;

use crate::{
    auth::Authed,
    error::{ApiResult, Problem},
    routes::apps::data_for,
    state::AppState,
};

pub(crate) fn catalog_of(state: &AppState) -> Option<Catalog<'_>> {
    state.cfg.apps.catalog.as_ref().map(|source| Catalog {
        source,
        production: state.cfg.mode == Mode::Production,
    })
}

/// Why the page of an app or of a skill, or its picture, cannot be shown: "not found" only when the
/// catalog itself says so. A catalog that does not answer is another matter, and worth another try.
pub(crate) fn catalog_error(e: RemoteError) -> Error {
    match e {
        RemoteError::NotFound => Error::not_found(),
        e => market::remote_error(e),
    }
}

#[derive(Serialize, ToSchema)]
#[schema(as = AppStoreItem)]
pub struct ItemDto {
    pub app_id: String,
    /// `app` (other kinds are listed by later versions).
    pub kind: String,
    pub name: BTreeMap<String, String>,
    pub description: BTreeMap<String, String>,
    pub author: String,
    /// Up to three category codes.
    pub categories: Vec<String>,
    /// Where the browser loads the icon from, on this instance.
    pub icon_url: Option<String>,
    /// The newest version known (installed, on the instance or in the catalog).
    pub version: String,
    /// The version the caller installed.
    pub installed: Option<String>,
    pub enabled: bool,
    /// A version of this app is on the instance.
    pub on_instance: bool,
    /// The version an update would bring.
    pub update: Option<String>,
    /// The identifier the app has from that version on, when its publisher changed it: once updated, the
    /// app is there, with its data, its secrets and its settings.
    pub replaced_by: Option<String>,
    /// One of the caller's drafts, when the app is theirs.
    pub draft_id: Option<Uuid>,
    /// Where the caller's last publication of this app stands: `pending`, `accepted`, `refused`.
    pub publication: Option<String>,
    /// The caller asked the administrators for it.
    pub requested: bool,
    /// How many members asked for it (administrators only).
    pub requests: i64,
    /// This Bragnan can run it.
    pub compatible: bool,
    /// Why the instance blocked it.
    pub blocked: Option<String>,
    /// What the caller can do, the main action first.
    pub actions: Vec<String>,
}

#[derive(Serialize, ToSchema)]
#[schema(as = AppInstallPolicy)]
pub struct PolicyDto {
    /// Members may install apps the instance does not have yet.
    pub members_install: bool,
    /// How many apps the members of this workspace may bring.
    pub member_limit: i32,
    /// How many they brought.
    pub member_apps: i32,
    /// The caller may bring one more app from the catalog now.
    pub may_install: bool,
    /// Who may send apps to the catalog: `admins` (the default), `everyone` or `nobody`.
    pub publishers: String,
    /// The caller may send apps to the catalog (each person and the instance also have quotas).
    pub may_publish: bool,
    pub admin: bool,
}

#[derive(Serialize, ToSchema)]
#[schema(as = AppCatalogState)]
pub struct CatalogDto {
    /// A catalog is configured for this instance.
    pub configured: bool,
    /// Why it could not be read just now: `unreachable`, `too_large`, `invalid_response`...
    pub error: Option<String>,
}

#[derive(Serialize, ToSchema)]
#[schema(as = AppStore)]
pub struct StoreDto {
    pub items: Vec<ItemDto>,
    pub page: u32,
    /// The catalog has more results on the next page.
    pub more: bool,
    pub catalog: CatalogDto,
    pub policy: PolicyDto,
    /// The category codes, in display order.
    pub categories: Vec<String>,
}

#[derive(Deserialize, IntoParams)]
pub struct StoreQuery {
    /// Words in the name or description.
    #[serde(default)]
    pub q: String,
    pub category: Option<String>,
    /// `all` (default), `installed` or `updates`.
    pub filter: Option<String>,
    pub page: Option<u32>,
}

/// What the instance holds for one app, and what the caller did with it.
struct Local {
    /// Newest first; the caller's draft packages included.
    versions: Vec<PackageInfo>,
    install: Option<Install>,
}

impl Local {
    /// The newest version that may be installed now.
    fn usable(&self) -> Option<&PackageInfo> {
        self.versions
            .iter()
            .find(|v| v.blocked.is_none() && v.manifest.compatible().is_ok())
    }

    fn shown(&self) -> &PackageInfo {
        self.usable().unwrap_or(&self.versions[0])
    }

    fn current(&self) -> Option<&PackageInfo> {
        let i = self.install.as_ref()?;
        self.versions.iter().find(|v| v.checksum == i.checksum)
    }

    fn shared(&self) -> bool {
        self.versions.iter().any(|v| v.source != "draft")
    }
}

fn semver(v: &str) -> semver::Version {
    semver::Version::parse(v).unwrap_or_else(|_| semver::Version::new(0, 0, 0))
}

fn file_url(checksum: &str, path: &str) -> String {
    let path: Vec<String> = path
        .split('/')
        .map(|s| url::form_urlencoded::byte_serialize(s.as_bytes()).collect())
        .collect();
    format!("/api/v1/apps/files/{checksum}/{}", path.join("/"))
}

pub(crate) fn media_url(path: &str) -> String {
    let p: String = url::form_urlencoded::byte_serialize(path.as_bytes()).collect();
    format!("/api/v1/apps/store/media?path={p}")
}

async fn locals(state: &AppState, scope: bragnan_db::Scope) -> Result<BTreeMap<String, Local>, Error> {
    let mut tx = state.db.scoped(scope).await?;
    let packages = catalog::packages(&mut tx).await?;
    let mut installs: BTreeMap<String, Install> = catalog::installs(&mut tx)
        .await?
        .into_iter()
        .map(|i| (i.app_id.clone(), i))
        .collect();
    tx.commit().await.map_err(db_err)?;
    let mut out: BTreeMap<String, Local> = BTreeMap::new();
    for p in packages {
        out.entry(p.app_id.clone())
            .or_insert_with(|| Local {
                versions: Vec::new(),
                install: None,
            })
            .versions
            .push(p);
    }
    for (id, l) in &mut out {
        l.install = installs.remove(id);
    }
    Ok(out)
}

/// Everything the list and the page need about the caller.
struct Context {
    admin: bool,
    policy: Policy,
    /// Open requests: the caller's own, or all of them for administrators.
    requests: Vec<market::Request>,
    drafts: Vec<Draft>,
    publications: Vec<market::Publication>,
}

async fn context(state: &AppState, ctx: &bragnan_identity::session::AuthContext) -> Result<Context, Error> {
    let scope = ctx.scope();
    let mut tx = state.db.scoped(scope).await?;
    let policy = market::policy(&mut tx).await?;
    let requests = market::requests(&mut tx).await?;
    tx.commit().await.map_err(db_err)?;
    let drafts = drafts::list(&state.db, scope).await?;
    let publications = market::publications(&state.db, scope, None, None).await?;
    Ok(Context {
        admin: ctx.can(Capability::Apps),
        policy,
        requests,
        drafts,
        publications,
    })
}

impl Context {
    fn me(&self, user: Uuid, app_id: &str) -> bool {
        self.requests
            .iter()
            .any(|r| r.user_id == user && r.app_id == app_id)
    }

    fn count(&self, app_id: &str) -> i64 {
        if self.admin {
            self.requests.iter().filter(|r| r.app_id == app_id).count() as i64
        } else {
            0
        }
    }

    fn draft(&self, app_id: &str) -> Option<&Draft> {
        self.drafts.iter().find(|d| d.app_id.as_deref() == Some(app_id))
    }

    fn publication(&self, app_id: &str) -> Option<&market::Publication> {
        self.publications.iter().find(|p| p.app_id == app_id)
    }

    fn may_bring(&self) -> bool {
        self.policy.may_bring(self.admin)
    }
}

/// The app that took the place of another one, under a new identifier.
struct Heir {
    app_id: String,
    version: String,
}

/// By former identifier: the apps the instance has, or the catalog when the caller may bring one. Only for
/// what they installed, which becomes the new one, and never for a version they keep on purpose.
fn heirs(
    locals: &BTreeMap<String, Local>,
    known: &BTreeMap<String, RemoteApp>,
    c: &Context,
) -> BTreeMap<String, Heir> {
    let mut out: BTreeMap<String, Heir> = BTreeMap::new();
    for (old, l) in locals {
        let Some(current) = l
            .current()
            .filter(|_| l.install.as_ref().is_some_and(|i| !i.pinned))
        else {
            continue;
        };
        let here = locals.values().filter_map(|n| {
            n.usable()
                .filter(|p| p.source != "draft" && current.replaced_by(p))
                .map(|p| (p.app_id.clone(), p.version.clone()))
        });
        let there = known
            .values()
            .filter(|a| a.replaces.as_ref() == Some(old) && c.may_bring())
            .filter(|a| remote::compatible(a.latest.bragnan.as_deref()))
            .map(|a| (a.id.clone(), a.latest.version.clone()));
        if let Some((app_id, version)) = here.chain(there).max_by_key(|(_, v)| semver(v)) {
            out.insert(old.clone(), Heir { app_id, version });
        }
    }
    out
}

/// The card of an app: from the instance, the catalog, or both.
fn item(
    app_id: &str,
    local: Option<&Local>,
    remote: Option<&RemoteApp>,
    heir: Option<&Heir>,
    c: &Context,
    user: Uuid,
    catalog_on: bool,
) -> Option<ItemDto> {
    let draft = c.draft(app_id);
    let (name, description, author, categories, icon_url, kind) = match (local, remote, draft) {
        (Some(l), _, _) => {
            let p = l.shown();
            let m = &p.manifest;
            (
                m.name.clone(),
                m.description.clone(),
                m.author.name.clone(),
                m.categories.clone(),
                m.icon.as_ref().map(|i| file_url(&p.checksum, i)),
                m.kind.as_str().to_owned(),
            )
        }
        (None, Some(r), _) => (
            r.name.clone(),
            r.description.clone(),
            r.author.name.clone(),
            remote::known_categories(&r.categories),
            r.icon.as_deref().map(media_url),
            r.kind.as_str().to_owned(),
        ),
        (None, None, Some(d)) => {
            let m = d.manifest().ok()?;
            (
                m.name.clone(),
                m.description.clone(),
                m.author.name.clone(),
                m.categories.clone(),
                None,
                m.kind.as_str().to_owned(),
            )
        }
        (None, None, None) => return None,
    };
    let install = local.and_then(|l| l.install.as_ref());
    let current = local.and_then(Local::current);
    let local_best = local.and_then(Local::usable);
    let remote_version = remote
        .filter(|r| remote::compatible(r.latest.bragnan.as_deref()))
        .map(|r| r.latest.version.clone());
    let newest_local = local.map(|l| l.versions[0].version.clone());
    let version = [
        newest_local.clone(),
        remote.map(|r| r.latest.version.clone()),
        draft.and_then(|d| d.version.clone()),
    ]
    .into_iter()
    .flatten()
    .max_by_key(|v| semver(v))
    .unwrap_or_default();
    let compatible = local_best.is_some()
        || remote_version.is_some()
        || (local.is_none() && remote.is_none() && draft.is_some());
    let blocked = local.and_then(|l| {
        let shown = l.shown();
        shown.blocked.clone()
    });

    // An update: a newer version on the instance, or in the catalog when the caller may bring it.
    let update = match (install, current) {
        (Some(_), Some(_)) if heir.is_some() => heir.map(|h| h.version.clone()),
        (Some(i), Some(cur)) if !i.pinned => {
            let on_instance = local_best
                .filter(|b| b.manifest.semver() > cur.manifest.semver())
                .map(|b| b.version.clone());
            let from_catalog = remote_version
                .clone()
                .filter(|v| semver(v) > cur.manifest.semver() && c.may_bring())
                .filter(|v| local.is_none_or(|l| l.versions.iter().all(|p| semver(&p.version) < semver(v))));
            from_catalog.or(on_instance)
        }
        _ => None,
    };
    let publication = c.publication(app_id).map(|p| p.status.clone());
    let requested = c.me(user, app_id);

    let mut actions: Vec<String> = Vec::new();
    if update.is_some() {
        actions.push("update".into());
    }
    match install {
        Some(i) if i.enabled => actions.push("disable".into()),
        Some(_) => actions.push("enable".into()),
        None if blocked.is_some() || !compatible => {}
        None if local_best.is_some_and(|b| b.source != "draft") => actions.push("install".into()),
        None if remote_version.is_some() && c.may_bring() => actions.push("install".into()),
        None if remote_version.is_some() && requested => actions.push("requested".into()),
        None if remote_version.is_some() => actions.push("request".into()),
        None => {}
    }
    if let Some(d) = draft {
        if publication.as_deref() == Some("pending") {
            actions.push("in_review".into());
        } else if d.built() && catalog_on && c.policy.may_publish(c.admin) {
            actions.push("publish".into());
        }
    }
    Some(ItemDto {
        app_id: app_id.to_owned(),
        kind,
        name,
        description,
        author,
        categories,
        icon_url,
        version,
        installed: current.map(|p| p.version.clone()),
        enabled: install.is_some_and(|i| i.enabled),
        on_instance: local.is_some_and(Local::shared),
        update,
        replaced_by: heir.map(|h| h.app_id.clone()),
        draft_id: draft.map(|d| d.id),
        publication,
        requested,
        requests: c.count(app_id),
        compatible,
        blocked,
        actions,
    })
}

fn matches(i: &ItemDto, q: &str, category: Option<&str>) -> bool {
    let q = q.trim().to_lowercase();
    let words = format!(
        "{} {} {}",
        i.app_id,
        i.name.values().cloned().collect::<Vec<_>>().join(" "),
        i.description.values().cloned().collect::<Vec<_>>().join(" ")
    )
    .to_lowercase();
    (q.is_empty() || words.contains(&q)) && category.is_none_or(|c| i.categories.iter().any(|x| x == c))
}

fn policy_dto(c: &Context) -> PolicyDto {
    PolicyDto {
        members_install: c.policy.members_install,
        member_limit: c.policy.member_limit,
        member_apps: c.policy.member_apps,
        may_install: c.may_bring(),
        publishers: c.policy.publishers.as_str().into(),
        may_publish: c.policy.may_publish(c.admin),
        admin: c.admin,
    }
}

#[utoipa::path(get, operation_id = "listAppStore", path = "/api/v1/apps/store", tag = "apps",
    params(StoreQuery), responses((status = 200, body = StoreDto)))]
pub async fn list(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Query(q): Query<StoreQuery>,
) -> ApiResult<Json<StoreDto>> {
    let scope = ctx.scope();
    let c = context(&state, &ctx).await?;
    let locals = locals(&state, scope).await?;
    let filter = q.filter.as_deref().unwrap_or("all");
    let category = q.category.as_deref().filter(|c| manifest::CATEGORIES.contains(c));
    let page = q.page.unwrap_or(1).clamp(1, 1000);
    let cat = catalog_of(&state);

    let mut error = None;
    let mut remote_page: Option<Listing> = None;
    let mut known: BTreeMap<String, RemoteApp> = BTreeMap::new();
    if let Some(cat) = cat {
        // The newest version of the apps the instance has, for updates.
        let ids: Vec<String> = locals
            .iter()
            .filter(|(_, l)| l.shared())
            .map(|(id, _)| id.clone())
            .take(100)
            .collect();
        if !ids.is_empty() {
            match cat.newest(manifest::Kind::App, &ids).await {
                Ok(l) => known.extend(l.into_iter().map(|a| (a.id.clone(), a))),
                Err(e) => error = Some(e.code().to_owned()),
            }
        }
        if filter == "all" && error.is_none() {
            match cat
                .search(&Search {
                    query: q.q.clone(),
                    category: category.map(str::to_owned),
                    page,
                    ..Search::default()
                })
                .await
            {
                Ok(l) => remote_page = Some(l),
                Err(e) => error = Some(e.code().to_owned()),
            }
        }
    }

    let heirs = heirs(&locals, &known, &c);
    let taken: BTreeSet<&str> = heirs.values().map(|h| h.app_id.as_str()).collect();
    let former: BTreeSet<&str> = locals
        .values()
        .filter_map(Local::usable)
        .filter(|p| p.source != "draft")
        .filter_map(|p| p.manifest.replaces.as_deref())
        .chain(known.values().filter_map(|a| a.replaces.as_deref()))
        .collect();

    let mut items: Vec<ItemDto> = Vec::new();
    let mut seen = BTreeSet::new();
    let catalog_on = cat.is_some();
    // What the instance has (and the caller's drafts) comes first, on the first page only.
    if page == 1 {
        let mut ids: Vec<&String> = locals.keys().collect();
        let draft_ids: Vec<String> = c.drafts.iter().filter_map(|d| d.app_id.clone()).collect();
        for d in &draft_ids {
            if !locals.contains_key(d) {
                ids.push(d);
            }
        }
        for id in ids {
            let remote = known.get(id).or_else(|| {
                remote_page
                    .as_ref()
                    .and_then(|p| p.items.iter().find(|a| &a.id == id))
            });
            // One card for an app that changed its name: the one the person has, or the new one.
            let local = locals.get(id);
            if taken.contains(id.as_str())
                || (former.contains(id.as_str()) && local.is_none_or(|l| l.install.is_none()))
            {
                continue;
            }
            if let Some(i) = item(id, local, remote, heirs.get(id), &c, scope.user_id, catalog_on)
                && matches(&i, &q.q, category)
            {
                seen.insert(id.clone());
                items.push(i);
            }
        }
        items.sort_by(|a, b| {
            b.installed
                .is_some()
                .cmp(&a.installed.is_some())
                .then_with(|| manifest::localized(&a.name, "en").cmp(manifest::localized(&b.name, "en")))
        });
    }
    if let Some(p) = &remote_page {
        for r in &p.items {
            if seen.contains(&r.id) || locals.contains_key(&r.id) || taken.contains(r.id.as_str()) {
                continue;
            }
            if let Some(i) = item(&r.id, None, Some(r), None, &c, scope.user_id, catalog_on) {
                items.push(i);
            }
        }
    }
    items.retain(|i| match filter {
        "installed" => i.installed.is_some(),
        "updates" => i.update.is_some(),
        _ => true,
    });
    let more = remote_page
        .as_ref()
        .is_some_and(|p| u64::from(p.page) * u64::from(p.per_page) < p.total);
    Ok(Json(StoreDto {
        items,
        page,
        more,
        catalog: CatalogDto {
            configured: catalog_on,
            error,
        },
        policy: policy_dto(&c),
        categories: manifest::CATEGORIES.iter().map(|c| (*c).to_owned()).collect(),
    }))
}

#[derive(Serialize, ToSchema)]
#[schema(as = AppStoreVersion)]
pub struct VersionDto {
    pub version: String,
    /// When the catalog published it (RFC 3339), if known.
    pub published_at: Option<String>,
    /// The Bragnan versions it works with.
    pub bragnan: Option<String>,
    pub compatible: bool,
    /// What changed, in Markdown.
    pub changelog: String,
    /// The version is on this instance.
    pub on_instance: bool,
}

#[derive(Serialize, ToSchema)]
#[schema(as = AppStoreRequest)]
pub struct RequestDto {
    pub id: Uuid,
    pub user_name: String,
    pub note: String,
    #[serde(with = "time::serde::rfc3339")]
    #[schema(value_type = String, format = DateTime)]
    pub created_at: OffsetDateTime,
}

#[derive(Serialize, ToSchema)]
#[schema(as = AppStorePage)]
pub struct PageDto {
    pub item: ItemDto,
    /// The README, in Markdown.
    pub readme: String,
    pub cover_url: Option<String>,
    /// Up to ten pictures.
    pub screenshot_urls: Vec<String>,
    pub license: Option<String>,
    pub homepage: Option<String>,
    pub author_url: Option<String>,
    /// Newest first.
    pub versions: Vec<VersionDto>,
    /// What the version an install would bring may do (or what the caller accepted).
    pub permissions: Vec<String>,
    /// What an update would add, to accept again.
    pub new_permissions: Vec<String>,
    /// The version Install would bring: the instance's copy when it has one, else the catalog's
    /// newest compatible version. None once installed.
    pub installs: Option<String>,
    /// The title of each tool these permissions name, by tool name.
    pub tool_titles: BTreeMap<String, BTreeMap<String, String>>,
    /// Members waiting for it (administrators only).
    pub requests: Vec<RequestDto>,
    /// Why the catalog could not be read: what is shown is what the instance has.
    pub catalog_error: Option<String>,
}

#[utoipa::path(get, operation_id = "getAppStorePage", path = "/api/v1/apps/store/{app_id}", tag = "apps",
    params(("app_id" = String, Path)),
    responses((status = 200, body = PageDto), (status = 404, body = Problem)))]
pub async fn page(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(app_id): Path<String>,
) -> ApiResult<Json<PageDto>> {
    let scope = ctx.scope();
    let c = context(&state, &ctx).await?;
    let mut locals = locals(&state, scope).await?;
    let asked = async {
        match catalog_of(&state) {
            Some(cat) => cat.app(&app_id).await.map(Some),
            None => Ok(None),
        }
    };
    // Both at once: a catalog that does not answer is waited for once.
    let (heir, asked) = tokio::join!(heir_of(&state, &c, &locals, &app_id), asked);
    let heir_local = heir.as_ref().and_then(|h| locals.remove(&h.app_id));
    let heir_remote = match (catalog_of(&state), &heir) {
        (Some(cat), Some(h)) if c.may_bring() => cat.app(&h.app_id).await.ok(),
        _ => None,
    };
    let local = locals.remove(&app_id);
    // An app the instance has is shown without the catalog; another one only with it.
    let (remote, failed): (Option<AppPage>, Option<RemoteError>) = match asked {
        Ok(page) => (page, None),
        Err(e) => (None, Some(e)),
    };
    // Not in the catalog: nothing is wrong with an app of this instance alone, or a draft.
    let catalog_down = failed
        .as_ref()
        .filter(|e| **e != RemoteError::NotFound)
        .map(|e| e.code().to_owned());
    let summary = remote.as_ref().map(|p| RemoteApp {
        id: p.id.clone(),
        kind: p.kind,
        name: p.name.clone(),
        description: p.description.clone(),
        author: p.author.clone(),
        categories: p.categories.clone(),
        icon: p.icon.clone(),
        latest: remote::Latest {
            version: p
                .newest_compatible()
                .or(p.versions.first())
                .map(|v| v.version.clone())
                .unwrap_or_default(),
            bragnan: p
                .newest_compatible()
                .or(p.versions.first())
                .and_then(|v| v.bragnan.clone()),
            published_at: String::new(),
        },
        replaces: None,
    });
    let item = item(
        &app_id,
        local.as_ref(),
        summary.as_ref(),
        heir.as_ref(),
        &c,
        scope.user_id,
        catalog_of(&state).is_some(),
    )
    .ok_or_else(|| failed.map_or_else(Error::not_found, catalog_error))?;

    // The README, pictures and versions: the instance's copy when it has one, else the catalog's.
    let mut readme = String::new();
    let mut cover_url = None;
    let mut screenshot_urls = Vec::new();
    let (mut license, mut homepage, mut author_url) = (None, None, None);
    let mut versions: BTreeMap<String, VersionDto> = BTreeMap::new();
    if let Some(r) = &remote {
        readme.clone_from(&r.readme);
        cover_url = r.cover.as_deref().map(media_url);
        screenshot_urls = r.screenshots.iter().map(|s| media_url(s)).collect();
        license = Some(r.license.clone());
        homepage.clone_from(&r.homepage);
        author_url.clone_from(&r.author.url);
    }
    // The versions of an app that changed its name go on under the new one.
    for r in [&remote, &heir_remote].into_iter().flatten() {
        for v in &r.versions {
            versions.insert(
                v.version.clone(),
                VersionDto {
                    version: v.version.clone(),
                    published_at: Some(v.published_at.clone()),
                    bragnan: v.bragnan.clone(),
                    compatible: remote::compatible(v.bragnan.as_deref()),
                    changelog: v.changelog.clone(),
                    on_instance: false,
                },
            );
        }
    }
    if let Some(l) = &local {
        let shown = l.shown();
        let pkg = catalog::package_bytes(&state.db, &shown.checksum).await?;
        let m = &shown.manifest;
        if remote.is_none() || item.on_instance {
            readme = pkg
                .file(manifest::README)
                .map(|b| String::from_utf8_lossy(b).into_owned())
                .unwrap_or_else(|| manifest::localized(&m.description, "en").to_owned());
            cover_url = m.cover.as_ref().map(|p| file_url(&shown.checksum, p));
            screenshot_urls = m
                .screenshots
                .iter()
                .take(manifest::MAX_SCREENSHOTS)
                .map(|p| file_url(&shown.checksum, p))
                .collect();
            license = Some(m.license.clone());
            homepage.clone_from(&m.homepage);
            author_url.clone_from(&m.author.url);
        }
    }
    for l in [&local, &heir_local].into_iter().flatten() {
        let shown = l.shown();
        let pkg = catalog::package_bytes(&state.db, &shown.checksum).await?;
        for p in &l.versions {
            let changelog = match (&p.manifest.changelog, p.checksum == shown.checksum) {
                (Some(path), true) => pkg
                    .file(path)
                    .map(|b| package::changelog_entry(&String::from_utf8_lossy(b), &p.version))
                    .unwrap_or_default(),
                _ => String::new(),
            };
            let entry = versions.entry(p.version.clone()).or_insert_with(|| VersionDto {
                version: p.version.clone(),
                published_at: None,
                bragnan: p.manifest.bragnan.clone(),
                compatible: p.manifest.compatible().is_ok(),
                changelog: String::new(),
                on_instance: false,
            });
            entry.on_instance = true;
            if entry.changelog.is_empty() {
                entry.changelog = changelog;
            }
        }
    }
    if readme.is_empty()
        && let Some(d) = c.draft(&app_id)
    {
        readme = d
            .files
            .get(manifest::README)
            .cloned()
            .unwrap_or_else(|| manifest::localized(&item.description, "en").to_owned());
    }
    let mut versions: Vec<VersionDto> = versions.into_values().collect();
    versions.sort_by_key(|v| std::cmp::Reverse(semver(&v.version)));

    // Permissions: what the caller accepted, or what the next install would ask.
    let current = local.as_ref().and_then(Local::current);
    let target_permissions = |version: &str| -> Option<Vec<String>> {
        // The new name first: it is what an update brings.
        [&heir_local, &local]
            .into_iter()
            .flatten()
            .find_map(|l| l.versions.iter().find(|p| p.version == version))
            .map(|p| p.manifest.permission_list())
            .or_else(|| {
                [&heir_remote, &remote]
                    .into_iter()
                    .flatten()
                    .find_map(|r| r.version(version))
                    .map(|v| v.permissions.clone())
            })
    };
    // What Install brings (`install` below): the instance's copy first, never a draft.
    let installs = local
        .as_ref()
        .and_then(Local::usable)
        .filter(|p| p.source != "draft")
        .map(|p| p.version.clone())
        .or_else(|| {
            remote
                .as_ref()
                .and_then(AppPage::newest_compatible)
                .map(|v| v.version.clone())
        });
    let installed = local.as_ref().and_then(|l| l.install.as_ref()).is_some();
    let (permissions, new_permissions) = match (local.as_ref().and_then(|l| l.install.as_ref()), current) {
        (Some(i), Some(cur)) => {
            let new = item
                .update
                .as_deref()
                .and_then(target_permissions)
                .map(|list| {
                    let before = cur.manifest.permission_list();
                    list.into_iter().filter(|p| !before.contains(p)).collect()
                })
                .unwrap_or_default();
            (i.granted.clone(), new)
        }
        _ => (
            installs
                .as_deref()
                .and_then(target_permissions)
                .unwrap_or_default(),
            Vec::new(),
        ),
    };
    // Tool titles: the instance's versions, then the catalog's.
    let mut tool_titles: BTreeMap<String, BTreeMap<String, String>> = BTreeMap::new();
    for r in [&heir_remote, &remote].into_iter().flatten() {
        for v in &r.versions {
            for t in &v.tools {
                tool_titles
                    .entry(t.name.clone())
                    .or_insert_with(|| t.title.clone());
            }
        }
    }
    for l in [&heir_local, &local].into_iter().flatten() {
        for p in &l.versions {
            for t in &p.manifest.tools {
                tool_titles.insert(t.name.clone(), t.title.clone());
            }
        }
    }
    let requests = if c.admin {
        c.requests
            .iter()
            .filter(|r| r.app_id == app_id)
            .map(|r| RequestDto {
                id: r.id,
                user_name: r.user_name.clone(),
                note: r.note.clone(),
                created_at: r.created_at,
            })
            .collect()
    } else {
        Vec::new()
    };
    Ok(Json(PageDto {
        item,
        readme,
        cover_url,
        screenshot_urls,
        license,
        homepage,
        author_url,
        versions,
        permissions,
        new_permissions,
        installs: if installed { None } else { installs },
        tool_titles,
        requests,
        catalog_error: catalog_down,
    }))
}

#[derive(Deserialize, ToSchema)]
#[schema(as = AppStoreInstallBody)]
pub struct InstallBody {
    /// The permission list the person saw and accepted.
    pub accepted_permissions: Vec<String>,
}

/// The app that takes the place of `app_id`, when the caller has that one. Two apps of the same name in two
/// lists are one publisher's only when both packages carry the same key: the catalog's page says it before
/// anything is downloaded, and [`catalog::switch_version`] checks it on the packages.
async fn heir_of(
    state: &AppState,
    c: &Context,
    locals: &BTreeMap<String, Local>,
    app_id: &str,
) -> Option<Heir> {
    let current = locals.get(app_id)?.current()?;
    let mut known = BTreeMap::new();
    if let Some(cat) = catalog_of(state)
        && c.may_bring()
        && let Ok(found) = cat.newest(manifest::Kind::App, &[app_id.to_owned()]).await
    {
        for a in found {
            if a.replaces.as_deref() == Some(app_id)
                && let Ok(page) = cat.app(&a.id).await
                && page.newest_compatible().map(|v| &v.signer) == current.signer.as_ref()
            {
                known.insert(a.id.clone(), a);
            }
        }
    }
    heirs(locals, &known, c).remove(app_id)
}

/// The newest usable version on the instance, if any.
async fn usable_local(
    state: &AppState,
    scope: bragnan_db::Scope,
    app_id: &str,
) -> Result<Option<PackageInfo>, Error> {
    let mut l = locals(state, scope).await?;
    Ok(l.remove(app_id)
        .and_then(|l| l.usable().filter(|p| p.source != "draft").cloned()))
}

#[utoipa::path(post, operation_id = "installFromAppStore", path = "/api/v1/apps/store/{app_id}/install", tag = "apps",
    params(("app_id" = String, Path)), request_body = InstallBody,
    responses((status = 204), (status = 400, body = Problem), (status = 403, body = Problem), (status = 409, body = Problem)))]
pub async fn install(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(app_id): Path<String>,
    Json(body): Json<InstallBody>,
) -> ApiResult<StatusCode> {
    let scope = ctx.scope();
    let target = match usable_local(&state, scope, &app_id).await? {
        Some(p) => p,
        None => {
            let cat = catalog_of(&state).ok_or_else(Error::not_found)?;
            let runtime = state.app_runtime()?;
            market::bring(
                &state.db,
                scope,
                ctx.can(Capability::Apps),
                &runtime,
                cat,
                &app_id,
                None,
            )
            .await?
        }
    };
    let data = data_for(&state, scope, &target.manifest)?;
    catalog::install(
        &state.db,
        scope,
        &target.checksum,
        &body.accepted_permissions,
        data.as_ref(),
    )
    .await?;
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(post, operation_id = "updateFromAppStore", path = "/api/v1/apps/store/{app_id}/update", tag = "apps",
    params(("app_id" = String, Path)), request_body = InstallBody,
    responses((status = 204), (status = 400, body = Problem), (status = 403, body = Problem), (status = 404, body = Problem), (status = 409, body = Problem)))]
pub async fn update(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(app_id): Path<String>,
    Json(body): Json<InstallBody>,
) -> ApiResult<StatusCode> {
    let scope = ctx.scope();
    let c = context(&state, &ctx).await?;
    let mut all = locals(&state, scope).await?;
    let heir = heir_of(&state, &c, &all, &app_id).await;
    let local = all.remove(&app_id).ok_or_else(Error::not_found)?;
    let current = local.current().ok_or_else(Error::not_found)?.clone();
    // The app goes on under another name: its versions are the ones that count from now on.
    let from = heir.map_or_else(|| app_id.clone(), |h| h.app_id);
    let renamed = from != app_id;
    let mut target = if renamed { all.remove(&from) } else { Some(local) }
        .as_ref()
        .and_then(Local::usable)
        .filter(|p| renamed || p.manifest.semver() > current.manifest.semver())
        .cloned();
    // A newer version in the catalog, when the caller may bring it.
    if let Some(cat) = catalog_of(&state)
        && c.may_bring()
        && let Some(page) = match cat.app(&from).await {
            Ok(page) => Some(page),
            // The instance may hold a newer version itself; without one, say why there is none.
            Err(RemoteError::NotFound) => None,
            Err(_) if target.is_some() => None,
            Err(e) => return Err(market::remote_error(e).into()),
        }
        && let Some(v) = page.newest_compatible()
        && target.as_ref().map_or_else(
            || renamed || semver(&v.version) > current.manifest.semver(),
            |t| semver(&v.version) > t.manifest.semver(),
        )
    {
        let runtime = state.app_runtime()?;
        target = Some(
            market::bring(
                &state.db,
                scope,
                ctx.can(Capability::Apps),
                &runtime,
                cat,
                &from,
                Some(&v.version),
            )
            .await?,
        );
    }
    let target = target.ok_or_else(|| Error::field("app", "up_to_date"))?;
    let data = data_for(&state, scope, &target.manifest)?;
    catalog::switch_version(
        &state.db,
        scope,
        &app_id,
        &target.checksum,
        &body.accepted_permissions,
        data.as_ref(),
    )
    .await?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize, ToSchema)]
#[schema(as = AppRequestBody)]
pub struct RequestBody {
    /// Why the member needs it (shown to the administrators).
    #[serde(default)]
    pub note: String,
}

#[utoipa::path(post, operation_id = "requestApp", path = "/api/v1/apps/store/{app_id}/request", tag = "apps",
    params(("app_id" = String, Path)), request_body = RequestBody,
    responses((status = 201, body = RequestDto), (status = 400, body = Problem), (status = 404, body = Problem)))]
pub async fn request(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(app_id): Path<String>,
    Json(body): Json<RequestBody>,
) -> ApiResult<(StatusCode, Json<RequestDto>)> {
    let scope = ctx.scope();
    // Only an app the catalog lists can be asked for.
    let cat = catalog_of(&state).ok_or_else(Error::not_found)?;
    let page = cat.app(&app_id).await.map_err(market::remote_error)?;
    let name: Localized = page.name.clone();
    let r = market::request(&state.db, scope, &app_id, &name, &body.note).await?;
    Ok((
        StatusCode::CREATED,
        Json(RequestDto {
            id: r.id,
            user_name: r.user_name,
            note: r.note,
            created_at: r.created_at,
        }),
    ))
}

#[utoipa::path(post, operation_id = "declineAppRequests", path = "/api/v1/admin/apps/store/{app_id}/decline", tag = "apps",
    params(("app_id" = String, Path)),
    responses((status = 204), (status = 403, body = Problem)))]
pub async fn decline(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(app_id): Path<String>,
) -> ApiResult<StatusCode> {
    market::decline(&state.db, ctx.scope(), &app_id).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize, IntoParams)]
pub struct MediaQuery {
    /// The picture's path under the catalog, as the catalog gave it.
    pub path: String,
}

#[utoipa::path(get, operation_id = "getAppStoreMedia", path = "/api/v1/apps/store/media", tag = "apps",
    params(MediaQuery),
    responses((status = 200, description = "A picture from the catalog"), (status = 404, body = Problem)))]
pub async fn media(
    State(state): State<AppState>,
    Authed(_ctx): Authed,
    Query(q): Query<MediaQuery>,
) -> ApiResult<impl IntoResponse> {
    let cat = catalog_of(&state).ok_or_else(Error::not_found)?;
    let (bytes, kind) = cat.media(&q.path).await.map_err(catalog_error)?;
    Ok((picture_headers(kind), bytes))
}

/// A picture that came from outside: only a picture, whatever it holds, and it never changes.
pub(crate) fn picture_headers(kind: &'static str) -> HeaderMap {
    let mut h = HeaderMap::new();
    h.insert(header::CONTENT_TYPE, HeaderValue::from_static(kind));
    h.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    h.insert(
        header::CACHE_CONTROL,
        // Its address holds the version of the app, or its digest: another picture has another address.
        HeaderValue::from_static("private, max-age=604800, immutable"),
    );
    h.insert(
        header::CONTENT_SECURITY_POLICY,
        HeaderValue::from_static("default-src 'none'; style-src 'unsafe-inline'; sandbox"),
    );
    h
}

#[utoipa::path(get, operation_id = "getAppInstallPolicy", path = "/api/v1/admin/apps/policy", tag = "apps",
    responses((status = 200, body = PolicyDto), (status = 403, body = Problem)))]
pub async fn get_policy(State(state): State<AppState>, Authed(ctx): Authed) -> ApiResult<Json<PolicyDto>> {
    let c = context(&state, &ctx).await?;
    Ok(Json(policy_dto(&c)))
}

#[derive(Deserialize, ToSchema)]
#[schema(as = AppInstallPolicyBody)]
pub struct PolicyBody {
    pub members_install: bool,
    /// 0 to 1000.
    pub member_limit: i32,
    /// Who may send apps to the catalog: `admins`, `everyone` or `nobody`. Unchanged when absent.
    pub publishers: Option<String>,
}

#[utoipa::path(put, operation_id = "setAppInstallPolicy", path = "/api/v1/admin/apps/policy", tag = "apps",
    request_body = PolicyBody,
    responses((status = 200, body = PolicyDto), (status = 400, body = Problem), (status = 403, body = Problem)))]
pub async fn set_policy(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Json(body): Json<PolicyBody>,
) -> ApiResult<Json<PolicyDto>> {
    let publishers = body
        .publishers
        .as_deref()
        .map(|p| {
            bragnan_apps::limits::Publishers::parse(p).ok_or_else(|| Error::field("publishers", "invalid"))
        })
        .transpose()?;
    market::set_policy(
        &state.db,
        ctx.scope(),
        body.members_install,
        body.member_limit,
        publishers,
    )
    .await?;
    let c = context(&state, &ctx).await?;
    Ok(Json(policy_dto(&c)))
}

#[derive(Serialize, ToSchema)]
#[schema(as = AppPublication)]
pub struct PublicationDto {
    pub id: Uuid,
    pub draft_id: Option<Uuid>,
    pub app_id: String,
    pub version: String,
    /// `pending`, `accepted` or `refused`.
    pub status: String,
    /// Why the catalog's reviewers refused it.
    pub reason: Option<String>,
    #[serde(with = "time::serde::rfc3339")]
    #[schema(value_type = String, format = DateTime)]
    pub created_at: OffsetDateTime,
}

fn publication_dto(p: market::Publication) -> PublicationDto {
    PublicationDto {
        id: p.id,
        draft_id: p.draft_id,
        app_id: p.app_id,
        version: p.version,
        status: p.status,
        reason: p.reason,
        created_at: p.created_at,
    }
}

#[derive(Deserialize, ToSchema)]
#[schema(as = AppPublishBody)]
pub struct PublishBody {
    /// The person read the draft's files and wants it public once reviewed.
    pub confirm: bool,
    /// For the catalog's reviewers: what the app does and how to try it.
    #[serde(default)]
    pub notes: String,
    /// Another license than the manifest's (SPDX): the draft takes it before it is sent.
    pub license: Option<String>,
    /// The review found something personal in it, and the person wants it sent as it is.
    #[serde(default)]
    pub keep_personal: bool,
}

#[utoipa::path(post, operation_id = "publishAppDraft", path = "/api/v1/apps/drafts/{id}/publish", tag = "apps",
    params(("id" = Uuid, Path)), request_body = PublishBody,
    responses((status = 201, body = PublicationDto), (status = 400, body = Problem), (status = 404, body = Problem)))]
pub async fn publish(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
    Json(body): Json<PublishBody>,
) -> ApiResult<(StatusCode, Json<PublicationDto>)> {
    if !body.confirm {
        return Err(Error::field("confirm", "required").into());
    }
    let cat = catalog_of(&state).ok_or_else(|| Error::field("app", "catalog_off"))?;
    if let Some(l) = &body.license {
        drafts::set_license(&state.db, ctx.scope(), id, l).await?;
    }
    let identity = bragnan_identity::pairing::identity(&state.db, &state.envelope).await?;
    let sign = |m: &[u8]| identity.sign(m);
    let signer = InstanceSigner {
        public_key: identity.public_key(),
        sign: &sign,
    };
    let p = market::publish(
        &state.db,
        &state.envelope,
        ctx.scope(),
        cat,
        &signer,
        id,
        &body.notes,
        body.keep_personal,
    )
    .await?;
    Ok((StatusCode::CREATED, Json(publication_dto(p))))
}

#[utoipa::path(get, operation_id = "listAppPublications", path = "/api/v1/apps/publications", tag = "apps",
    responses((status = 200, body = Vec<PublicationDto>)))]
pub async fn publications(
    State(state): State<AppState>,
    Authed(ctx): Authed,
) -> ApiResult<Json<Vec<PublicationDto>>> {
    let list = my_publications(&state, ctx.scope()).await?;
    Ok(Json(
        list.into_iter()
            .filter(|p| p.kind == "app")
            .map(publication_dto)
            .collect(),
    ))
}

/// What a person sent to the catalog, apps and skills, read again from it when it is configured.
pub(crate) async fn my_publications(
    state: &AppState,
    scope: bragnan_db::Scope,
) -> Result<Vec<market::Publication>, Error> {
    let Some(cat) = catalog_of(state) else {
        return market::publications(&state.db, scope, None, None).await;
    };
    let identity = bragnan_identity::pairing::identity(&state.db, &state.envelope).await?;
    let sign = |m: &[u8]| identity.sign(m);
    let signer = InstanceSigner {
        public_key: identity.public_key(),
        sign: &sign,
    };
    market::publications(&state.db, scope, Some(cat), Some(&signer)).await
}
