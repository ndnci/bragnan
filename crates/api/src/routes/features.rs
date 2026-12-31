//! What can be turned on or off on this instance, in one list (ADR-0157). Each one keeps the switch it has: a
//! setting of the instance (ADR-0083) or one of the code sandbox (ADR-0045); this says where each stands and moves
//! it, whichever it is.

use std::collections::HashMap;

use axum::{
    Json,
    extract::{Path, State},
};
use bragnan_agent::feature_requests::{self as requests, Feature as Asked};
use bragnan_agent::proposals::{self, Thing};
use bragnan_agent::sandbox_features::Features;
use bragnan_core::config::Config;
use bragnan_core::error::{Error, ErrorKind};
use bragnan_core::features::{self, Feature, Switch};
use bragnan_db::{db_err, sqlx};
use bragnan_identity::session::AuthContext;
use bragnan_sandbox::client::Health;
use bragnan_settings::Unit;
use serde::{Deserialize, Serialize};
use time::OffsetDateTime;
use utoipa::ToSchema;

use super::{instance_settings as settings, sandbox};
use crate::{
    auth::Authed,
    error::{ApiResult, Problem},
    state::AppState,
};

/// Why a feature is not turned on or off from the list.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, ToSchema)]
#[serde(rename_all = "snake_case")]
#[schema(as = FeatureFixed)]
pub enum Fixed {
    /// It has no switch: it is set up on the screen of its section.
    Elsewhere,
    /// It needs the code sandbox, which this server does not have.
    NoSandbox,
    /// The code sandbox of this server cannot offer it: it reaches no site, or has no image for it.
    NotOffered,
    /// The environment of the server says it, or the service that hosts this instance.
    Server,
    /// The role of the person does not cover it.
    Role,
    /// The manager does it, and this install has none.
    NoManager,
    /// It is on because something uses it, and would no longer work: that is removed first (ADR-0238).
    InUse,
}

#[derive(Serialize, ToSchema)]
#[schema(as = InstanceFeature)]
pub struct FeatureDto {
    /// One of `contracts/features.json`.
    pub id: String,
    /// The part of the list it is in: `web`, `work`, `voice` or `access`.
    pub group: String,
    pub on: bool,
    /// Why it cannot be changed here; nothing when it can.
    pub fixed: Option<Fixed>,
    /// It opens a way in, or lets something out.
    pub sensitive: bool,
    /// It could not be tried for real by those who made it.
    pub experimental: bool,
    /// The section of Administration that has its details.
    pub section: String,
}

/// Whether a feature is on. `None`: the contract has one that nothing here knows (a test says so).
fn is_on(cfg: &Config, sandbox: Features, f: &Feature) -> Option<bool> {
    Some(match (f.switch, f.id.as_str()) {
        (Switch::Own, id) => cfg.features.has(id),
        (Switch::Setting, "wake_phrase") => cfg.wake_phrase,
        (Switch::Setting, "thinking") => cfg.thinking_choice,
        (Switch::Sandbox, "internet") => sandbox.internet,
        (Switch::Sandbox, "browser") => sandbox.browser,
        (Switch::Sandbox, "app_builds") => sandbox.app_builds,
        (Switch::Sandbox, "workshop") => sandbox.workshop,
        (Switch::Elsewhere, "web_search") => cfg.research_sources.web.is_some(),
        (Switch::Elsewhere, "voice") => cfg.voice.is_some(),
        (Switch::Elsewhere, "traces") => cfg.traces.is_some(),
        _ => return None,
    })
}

fn unit_of(f: &Feature) -> Option<&'static Unit> {
    bragnan_settings::catalog::unit(&f.setting()?)
}

/// Whether the code sandbox can offer one of its features, as its controller says.
fn offered(h: &Health, id: &str) -> bool {
    match id {
        "internet" => h.network,
        "browser" => h.browser_image.is_some(),
        "app_builds" => h.build_image.is_some(),
        "workshop" => h.workshop_image.is_some(),
        _ => true,
    }
}

/// What would stop working, unseen, if it were off: people who sign in with their company could no longer, and what
/// goes by another address would leave from this server's own.
async fn in_use(state: &AppState) -> Result<Vec<&'static str>, Error> {
    let mut used = Vec::new();
    if state.cfg.oidc.is_some() || state.cfg.saml.is_some() || state.cfg.ldap.is_some() {
        used.push("single_sign_on");
    }
    let ways: bool = sqlx::query_scalar("SELECT EXISTS (SELECT FROM ways_out)")
        .fetch_one(state.db.system())
        .await
        .map_err(db_err)?;
    if ways {
        used.push("ways_out");
    }
    Ok(used)
}

/// `sandbox`: what is on in the code sandbox, and what its controller says when it answers.
fn fixed(
    state: &AppState,
    ctx: &AuthContext,
    f: &Feature,
    sandbox: (Features, Option<&Health>),
    used: &[&str],
) -> Option<Fixed> {
    match f.switch {
        Switch::Elsewhere => Some(Fixed::Elsewhere),
        Switch::Sandbox if state.sandbox.is_none() => Some(Fixed::NoSandbox),
        // What is on can always be turned off.
        Switch::Sandbox => sandbox
            .1
            .is_some_and(|h| !offered(h, &f.id) && is_on(&state.cfg, sandbox.0, f) != Some(true))
            .then_some(Fixed::NotOffered),
        Switch::Own
            if f.id == "server_terminal" && state.manager.is_none() && !state.cfg.features.has(&f.id) =>
        {
            Some(Fixed::NoManager)
        }
        Switch::Own | Switch::Setting => match unit_of(f) {
            Some(u) if !ctx.can(u.capability()) => Some(Fixed::Role),
            Some(_) if used.contains(&f.id.as_str()) && state.cfg.features.has(&f.id) => Some(Fixed::InUse),
            Some(u) if state.environment.editable(u).is_ok() => None,
            _ => Some(Fixed::Server),
        },
    }
}

async fn health(state: &AppState) -> Option<Health> {
    match &state.sandbox {
        Some(c) => c.health().await.ok(),
        None => None,
    }
}

async fn list(state: &AppState, ctx: &AuthContext) -> Result<Vec<FeatureDto>, Error> {
    let sandbox = sandbox::features_on(state, ctx.scope()).await?;
    let health = health(state).await;
    let used = in_use(state).await?;
    Ok(features::all()
        .iter()
        .filter_map(|f| {
            Some(FeatureDto {
                id: f.id.clone(),
                group: f.group.clone(),
                on: is_on(&state.cfg, sandbox, f)?,
                fixed: fixed(state, ctx, f, (sandbox, health.as_ref()), &used),
                sensitive: f.sensitive,
                experimental: f.experimental,
                section: f.section.clone(),
            })
        })
        .collect())
}

#[utoipa::path(get, operation_id = "listInstanceFeatures", path = "/api/v1/admin/features", tag = "settings",
    responses((status = 200, body = Vec<FeatureDto>), (status = 403, body = Problem)))]
pub async fn get_all(State(state): State<AppState>, Authed(ctx): Authed) -> ApiResult<Json<Vec<FeatureDto>>> {
    Ok(Json(list(&state, &ctx).await?))
}

#[derive(Deserialize, ToSchema)]
#[schema(as = InstanceFeatureInput)]
pub struct FeatureInput {
    pub on: bool,
}

/// Turns a feature on or off for everyone, wherever its switch is. 409 when it has none, or when it is not the
/// administrator's to move (`fixed` says why).
#[utoipa::path(put, operation_id = "setInstanceFeature", path = "/api/v1/admin/features/{id}", tag = "settings",
    params(("id" = String, Path)), request_body = FeatureInput,
    responses((status = 200, body = Vec<FeatureDto>), (status = 403, body = Problem), (status = 404, body = Problem),
              (status = 409, body = Problem)))]
pub async fn put_one(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<String>,
    Json(req): Json<FeatureInput>,
) -> ApiResult<Json<Vec<FeatureDto>>> {
    let f = features::get(&id).ok_or_else(Error::not_found)?;
    let sandbox = match f.switch {
        Switch::Sandbox => sandbox::features_on(&state, ctx.scope()).await?,
        _ => Features::default(),
    };
    let health = match f.switch {
        Switch::Sandbox => health(&state).await,
        _ => None,
    };
    match fixed(
        &state,
        &ctx,
        f,
        (sandbox, health.as_ref()),
        &in_use(&state).await?,
    ) {
        None => {}
        Some(Fixed::Role) => return Err(Error::forbidden().into()),
        Some(_) => {
            return Err(
                Error::new(ErrorKind::Conflict, "This is not turned on or off from the list.").into(),
            );
        }
    }
    if f.switch == Switch::Sandbox {
        sandbox::apply(&state, ctx.scope(), sandbox.turned(&id, req.on)).await?;
        return Ok(Json(list(&state, &ctx).await?));
    }
    let unit = unit_of(f).ok_or_else(Error::not_found)?;
    let value = if req.on { "on" } else { "off" };
    let typed = HashMap::from([("value".to_owned(), Some(value.to_owned()))]);
    settings::save(&state, &ctx, unit, &typed, None).await?;
    let now = state
        .live
        .upgrade()
        .map_or_else(|| state.clone(), |live| live.state());
    Ok(Json(list(&now, &ctx).await?))
}

/// A feature as everybody sees it (ADR-0238): what this instance offers, and what it could.
#[derive(Serialize, ToSchema)]
#[schema(as = OfferedFeature)]
pub struct OfferedDto {
    /// One of `contracts/features.json`.
    pub id: String,
    /// The part of the list it is in.
    pub group: String,
    pub on: bool,
    /// It opens a way in, or lets something out.
    pub sensitive: bool,
    /// It could not be tried for real by those who made it.
    pub experimental: bool,
    /// It has screens in the person's menus, which they may hide (`preferences.hidden_features`).
    pub menus: bool,
    /// Whether the person can ask the administrators to change it: to turn it on, or off when it is on.
    pub askable: bool,
    /// When the person asked the administrators to change it, while nobody answered.
    #[serde(with = "time::serde::rfc3339::option")]
    #[schema(value_type = Option<String>, format = DateTime)]
    pub asked_at: Option<OffsetDateTime>,
}

/// What people ask the administrators for: a switch, or something to set up on a screen of theirs. Nothing for what
/// only concerns those who run the server.
fn asked_as(f: &Feature) -> Option<Thing> {
    if let Some(unit) = unit_of(f) {
        return Some(Thing::Instance(unit));
    }
    let id = if f.id == "web_search" {
        "search"
    } else {
        f.id.as_str()
    };
    Asked::parse(id).map(Thing::Feature)
}

async fn offered_list(state: &AppState, ctx: &AuthContext) -> Result<Vec<OfferedDto>, Error> {
    let sandbox = sandbox::features_on(state, ctx.scope()).await?;
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let waiting: HashMap<(String, String), OffsetDateTime> = proposals::sent(&mut tx).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(features::all()
        .iter()
        .filter_map(|f| {
            let thing = asked_as(f)?;
            let on = is_on(&state.cfg, sandbox, f)?;
            Some(OfferedDto {
                id: f.id.clone(),
                group: f.group.clone(),
                on,
                menus: f.menus,
                askable: !on || matches!(thing, Thing::Instance(_)),
                sensitive: f.sensitive,
                experimental: f.experimental,
                asked_at: waiting
                    .get(&(thing.kind().to_owned(), thing.target().to_owned()))
                    .copied(),
            })
        })
        .collect())
}

/// Everything Bragnan can do here, on or off, for anybody who is signed in.
#[utoipa::path(get, operation_id = "listFeatures", path = "/api/v1/features", tag = "settings",
    responses((status = 200, body = Vec<OfferedDto>)))]
pub async fn offered_to_all(
    State(state): State<AppState>,
    Authed(ctx): Authed,
) -> ApiResult<Json<Vec<OfferedDto>>> {
    Ok(Json(offered_list(&state, &ctx).await?))
}

#[derive(Deserialize, ToSchema)]
#[schema(as = FeatureWish)]
pub struct WishBody {
    /// What it is for, at most 500 characters.
    #[serde(default)]
    pub note: String,
}

/// Asks those whose role covers it to turn a feature on, or off when it is on: they are notified, and the person is told
/// of the answer. 409 for what is on and is only turned off on a screen of its own.
#[utoipa::path(post, operation_id = "askForFeature", path = "/api/v1/features/{id}/ask", tag = "settings",
    params(("id" = String, Path)), request_body = WishBody,
    responses((status = 200, body = Vec<OfferedDto>), (status = 404, body = Problem), (status = 409, body = Problem),
              (status = 422, body = Problem)))]
pub async fn ask_for(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<String>,
    Json(req): Json<WishBody>,
) -> ApiResult<Json<Vec<OfferedDto>>> {
    if req.note.chars().count() > requests::MAX_NOTE {
        return Err(Error::field("note", "too_long").into());
    }
    let f = features::get(&id).ok_or_else(Error::not_found)?;
    let thing = asked_as(f).ok_or_else(Error::not_found)?;
    let sandbox = sandbox::features_on(&state, ctx.scope()).await?;
    let on = is_on(&state.cfg, sandbox, f) == Some(true);
    if on && !matches!(thing, Thing::Instance(_)) {
        return Err(Error::new(ErrorKind::Conflict, "This feature is on already.").into());
    }
    match thing {
        Thing::Feature(asked) => {
            requests::ask(&state.db, ctx.scope(), asked, &req.note).await?;
        }
        _ => {
            let value = if on { "off" } else { "on" };
            let wanted = proposals::Wanted::from([("value".to_owned(), value.to_owned())]);
            let made =
                proposals::propose(&state.db, ctx.scope(), None, thing, &wanted, &req.note, false).await?;
            // None: they asked already, and wait for the answer.
            if let Some(id) = made {
                let mut tx = state.db.scoped(ctx.scope()).await?;
                let p = proposals::get(&mut tx, id).await?.ok_or_else(Error::not_found)?;
                tx.commit().await.map_err(db_err)?;
                proposals::ask(&state.db, ctx.scope(), &p).await?;
            }
        }
    }
    Ok(Json(offered_list(&state, &ctx).await?))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    #[test]
    fn every_feature_of_the_contract_says_whether_it_is_on() {
        let cfg = Config::from_lookup(|k| match k {
            "BRAGNAN_MODE" => Some("test".into()),
            "BRAGNAN_PUBLIC_URL" => Some("http://localhost:3000".into()),
            "DATABASE_URL" => Some("postgres://unused".into()),
            _ => None,
        })
        .unwrap();
        let nobody_asks: Vec<_> = features::all().iter().filter(|f| asked_as(f).is_none()).collect();
        assert_eq!(
            nobody_asks.iter().map(|f| f.id.as_str()).collect::<Vec<_>>(),
            ["traces"]
        );
        for f in features::all() {
            assert!(is_on(&cfg, Features::default(), f).is_some(), "{}", f.id);
            if f.switch == Switch::Sandbox {
                let on = Features::default().turned(&f.id, true);
                assert_eq!(is_on(&cfg, on, f), Some(true), "{}", f.id);
            }
        }
    }
}
