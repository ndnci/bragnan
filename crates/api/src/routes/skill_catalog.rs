//! Skills that come with Bragnan and skills of the catalog (ADR-0088): the catalog's list and
//! pages, installing, publishing one's own, and putting a shipped skill back.

use std::collections::BTreeMap;

use axum::{
    Json,
    extract::{Path, Query, State},
    http::StatusCode,
};
use bragnan_agent::{shipped_skills, skill_catalog, skills};
use bragnan_apps::{
    manifest::{self, Kind},
    market,
    remote::{self, InstanceSigner, RemoteApp, Search},
};
use bragnan_core::Error;
use bragnan_core::access::Capability;
use bragnan_db::db_err;
use serde::{Deserialize, Serialize};
use utoipa::{IntoParams, ToSchema};
use uuid::Uuid;

use super::app_store::{CatalogDto, catalog_of, media_url};
use super::skills::{SkillDto, full};
use crate::{
    auth::Authed,
    error::{ApiResult, Problem},
    state::AppState,
};

#[derive(Serialize, ToSchema)]
#[schema(as = CatalogSkill)]
pub struct ItemDto {
    /// Its id in the catalog.
    pub id: String,
    pub name: BTreeMap<String, String>,
    pub description: BTreeMap<String, String>,
    pub author: String,
    pub categories: Vec<String>,
    pub icon_url: Option<String>,
    /// The newest version of the catalog.
    pub version: String,
    /// This Bragnan can use it.
    pub compatible: bool,
    /// The version the caller has, and which of their skills it is.
    pub installed: Option<String>,
    pub skill_id: Option<Uuid>,
    /// The catalog has a newer version than theirs.
    pub update: bool,
}

#[derive(Serialize, ToSchema)]
#[schema(as = SkillCatalog)]
pub struct ListDto {
    pub items: Vec<ItemDto>,
    pub page: u32,
    pub more: bool,
    pub catalog: CatalogDto,
    /// The category codes, in display order.
    pub categories: Vec<String>,
}

#[derive(Serialize, ToSchema)]
#[schema(as = CatalogSkillVersion)]
pub struct VersionDto {
    pub version: String,
    pub published_at: String,
    /// The versions of Bragnan it fits.
    pub bragnan: Option<String>,
    pub compatible: bool,
    pub changelog: String,
}

#[derive(Serialize, ToSchema)]
#[schema(as = CatalogSkillPage)]
pub struct PageDto {
    pub item: ItemDto,
    /// The whole procedure, in Markdown.
    pub readme: String,
    pub license: String,
    pub homepage: Option<String>,
    /// Newest first.
    pub versions: Vec<VersionDto>,
}

#[derive(Deserialize, IntoParams)]
pub struct ListQuery {
    #[serde(default)]
    pub q: String,
    pub category: Option<String>,
    pub page: Option<u32>,
}

type Mine = BTreeMap<String, (Uuid, String, String)>;

fn newer(a: &str, b: &str) -> bool {
    match (semver::Version::parse(a), semver::Version::parse(b)) {
        (Ok(a), Ok(b)) => a > b,
        _ => false,
    }
}

fn item(r: &RemoteApp, mine: &Mine) -> ItemDto {
    let have = mine.get(&r.id);
    let compatible = remote::compatible(r.latest.bragnan.as_deref());
    ItemDto {
        id: r.id.clone(),
        name: r.name.clone(),
        description: r.description.clone(),
        author: r.author.name.clone(),
        categories: remote::known_categories(&r.categories),
        icon_url: r.icon.as_deref().map(media_url),
        version: r.latest.version.clone(),
        compatible,
        update: compatible && have.is_some_and(|(_, v, _)| newer(&r.latest.version, v)),
        installed: have.map(|(_, v, _)| v.clone()),
        skill_id: have.map(|(id, _, _)| *id),
    }
}

async fn mine(state: &AppState, scope: bragnan_db::Scope) -> Result<Mine, Error> {
    let mut tx = state.db.scoped(scope).await?;
    let mine = skill_catalog::installed(&mut tx).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(mine)
}

#[utoipa::path(get, operation_id = "listSkillCatalog", path = "/api/v1/skills/catalog", tag = "skills",
    params(ListQuery), responses((status = 200, body = ListDto), (status = 401, body = Problem)))]
pub async fn list(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Query(q): Query<ListQuery>,
) -> ApiResult<Json<ListDto>> {
    let page = q.page.unwrap_or(1).clamp(1, 1000);
    let mine = mine(&state, ctx.scope()).await?;
    let cat = catalog_of(&state);
    let mut error = None;
    let mut items = Vec::new();
    let mut more = false;
    if let Some(cat) = cat {
        let category = q
            .category
            .as_deref()
            .filter(|c| manifest::CATEGORIES.contains(c))
            .map(str::to_owned);
        match cat
            .search(&Search {
                kind: Kind::Skill,
                query: q.q.clone(),
                category,
                page,
                ..Search::default()
            })
            .await
        {
            Ok(l) => {
                more = u64::from(l.page) * u64::from(l.per_page) < l.total;
                items = l.items.iter().map(|r| item(r, &mine)).collect();
            }
            Err(e) => error = Some(e.code().to_owned()),
        }
    }
    Ok(Json(ListDto {
        items,
        page,
        more,
        catalog: CatalogDto {
            configured: cat.is_some(),
            error,
        },
        categories: manifest::CATEGORIES.iter().map(|c| (*c).to_owned()).collect(),
    }))
}

#[utoipa::path(get, operation_id = "getCatalogSkill", path = "/api/v1/skills/catalog/{id}", tag = "skills",
    params(("id" = String, Path)),
    responses((status = 200, body = PageDto), (status = 404, body = Problem)))]
pub async fn page(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<String>,
) -> ApiResult<Json<PageDto>> {
    let cat = catalog_of(&state).ok_or_else(Error::not_found)?;
    let p = skill_catalog::page(cat, &id).await?;
    let mine = mine(&state, ctx.scope()).await?;
    let latest = p.newest_compatible().or(p.versions.first());
    let summary = RemoteApp {
        id: p.id.clone(),
        kind: p.kind,
        name: p.name.clone(),
        description: p.description.clone(),
        author: p.author.clone(),
        categories: p.categories.clone(),
        icon: p.icon.clone(),
        latest: remote::Latest {
            version: latest.map(|v| v.version.clone()).unwrap_or_default(),
            bragnan: latest.and_then(|v| v.bragnan.clone()),
            published_at: String::new(),
        },
        replaces: None,
    };
    Ok(Json(PageDto {
        item: item(&summary, &mine),
        readme: p.readme,
        license: p.license,
        homepage: p.homepage,
        versions: p
            .versions
            .into_iter()
            .map(|v| VersionDto {
                compatible: remote::compatible(v.bragnan.as_deref()),
                bragnan: v.bragnan,
                version: v.version,
                published_at: v.published_at,
                changelog: v.changelog,
            })
            .collect(),
    }))
}

/// Installs a skill of the catalog, or brings the caller's copy up to date: it waits for their
/// review before the assistant may use it.
#[utoipa::path(post, operation_id = "installCatalogSkill", path = "/api/v1/skills/catalog/{id}/install", tag = "skills",
    params(("id" = String, Path)),
    responses((status = 201, body = SkillDto), (status = 404, body = Problem), (status = 422, body = Problem)))]
pub async fn install(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<String>,
) -> ApiResult<(StatusCode, Json<SkillDto>)> {
    let cat = catalog_of(&state).ok_or_else(|| Error::field("skill", "catalog_off"))?;
    let s = skill_catalog::install(&state.db, ctx.scope(), cat, &id).await?;
    Ok((StatusCode::CREATED, Json(full(&state, &ctx, s).await?)))
}

#[derive(Deserialize, ToSchema)]
#[schema(as = SkillPublishBody)]
pub struct PublishBody {
    /// The person read the skill and wants it public once reviewed.
    pub confirm: bool,
    /// The name people read, such as "Weekly review".
    pub title: String,
    pub version: String,
    /// One to three category codes.
    pub categories: Vec<String>,
    /// SPDX identifier.
    pub license: String,
    pub author: String,
    /// For the catalog's reviewers.
    #[serde(default)]
    pub notes: String,
}

#[derive(Serialize, ToSchema)]
#[schema(as = SkillPublication)]
pub struct PublicationDto {
    pub id: Uuid,
    pub skill_id: Option<Uuid>,
    pub version: String,
    /// `pending`, `accepted` or `refused`.
    pub status: String,
    /// Why it was refused.
    pub reason: Option<String>,
    #[serde(with = "time::serde::rfc3339")]
    #[schema(value_type = String, format = DateTime)]
    pub created_at: time::OffsetDateTime,
}

fn publication(p: market::Publication) -> PublicationDto {
    PublicationDto {
        id: p.id,
        skill_id: p.skill_id,
        version: p.version,
        status: p.status,
        reason: p.reason,
        created_at: p.created_at,
    }
}

#[utoipa::path(post, operation_id = "publishSkill", path = "/api/v1/skills/{id}/publish", tag = "skills",
    params(("id" = Uuid, Path)), request_body = PublishBody,
    responses((status = 201, body = PublicationDto), (status = 404, body = Problem), (status = 422, body = Problem)))]
pub async fn publish(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
    Json(body): Json<PublishBody>,
) -> ApiResult<(StatusCode, Json<PublicationDto>)> {
    if !body.confirm {
        return Err(Error::field("confirm", "required").into());
    }
    let cat = catalog_of(&state).ok_or_else(|| Error::field("skill", "catalog_off"))?;
    let identity = bragnan_identity::pairing::identity(&state.db, &state.envelope).await?;
    let sign = |m: &[u8]| identity.sign(m);
    let signer = InstanceSigner {
        public_key: identity.public_key(),
        sign: &sign,
    };
    let p = skill_catalog::publish(
        &state.db,
        &state.envelope,
        ctx.scope(),
        cat,
        &signer,
        id,
        &skill_catalog::Details {
            title: body.title,
            version: body.version,
            categories: body.categories,
            license: body.license,
            author: body.author,
            notes: body.notes,
        },
    )
    .await?;
    Ok((StatusCode::CREATED, Json(publication(p))))
}

#[derive(Serialize, ToSchema)]
#[schema(as = SkillPublications)]
pub struct PublicationsDto {
    /// The caller's, newest first, with where each one stands.
    pub items: Vec<PublicationDto>,
    /// The instance has a catalog.
    pub catalog: bool,
    /// The caller may send skills to it.
    pub may_publish: bool,
    /// By skill already sent: the version to propose next (1.0.0 for the others).
    pub next_versions: BTreeMap<Uuid, String>,
}

/// The skills the caller sent to the catalog, and whether they may send more.
#[utoipa::path(get, operation_id = "listSkillPublications", path = "/api/v1/skills/publications", tag = "skills",
    responses((status = 200, body = PublicationsDto)))]
pub async fn publications(
    State(state): State<AppState>,
    Authed(ctx): Authed,
) -> ApiResult<Json<PublicationsDto>> {
    let mut list = super::app_store::my_publications(&state, ctx.scope()).await?;
    list.retain(|p| p.kind == "skill");
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let policy = market::policy(&mut tx).await?;
    tx.commit().await.map_err(db_err)?;
    let catalog = catalog_of(&state).is_some();
    Ok(Json(PublicationsDto {
        catalog,
        may_publish: catalog && policy.may_publish(ctx.can(Capability::Apps)),
        next_versions: list
            .iter()
            .filter_map(|p| p.skill_id)
            .map(|id| (id, skill_catalog::next_version(&list, id)))
            .collect(),
        items: list.into_iter().map(publication).collect(),
    }))
}

#[derive(Serialize, ToSchema)]
#[schema(as = ShippedSkill)]
pub struct ShippedDto {
    pub name: String,
    /// In English; the interface translates the skills it knows.
    pub description: String,
    pub category: String,
}

/// The skills that come with Bragnan and that the caller does not have (they deleted them, or have
/// one of their own with the name).
#[utoipa::path(get, operation_id = "listMissingShippedSkills", path = "/api/v1/skills/shipped", tag = "skills",
    responses((status = 200, body = Vec<ShippedDto>)))]
pub async fn missing(State(state): State<AppState>, Authed(ctx): Authed) -> ApiResult<Json<Vec<ShippedDto>>> {
    shipped_skills::sync(&state.db, ctx.scope()).await?;
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let list = shipped_skills::missing(&mut tx).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(Json(
        list.into_iter()
            .map(|s| ShippedDto {
                name: s.draft.name.clone(),
                description: s.draft.description.clone(),
                category: s.origin["category"].as_str().unwrap_or_default().to_owned(),
            })
            .collect(),
    ))
}

/// Puts a skill back as Bragnan ships it: one the caller deleted, or over their changes.
#[utoipa::path(post, operation_id = "restoreShippedSkill", path = "/api/v1/skills/shipped/{name}/restore", tag = "skills",
    params(("name" = String, Path)),
    responses((status = 200, body = SkillDto), (status = 404, body = Problem), (status = 422, body = Problem)))]
pub async fn restore(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(name): Path<String>,
) -> ApiResult<Json<SkillDto>> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let s: skills::Skill = shipped_skills::restore(&mut tx, ctx.scope(), &name).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(Json(full(&state, &ctx, s).await?))
}
