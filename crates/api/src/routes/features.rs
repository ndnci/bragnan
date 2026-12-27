//! What can be turned on or off on this instance, in one list (ADR-0157). Each one keeps the switch it has: a
//! setting of the instance (ADR-0083) or one of the code sandbox (ADR-0045); this says where each stands and moves
//! it, whichever it is.

use std::collections::HashMap;

use axum::{
    Json,
    extract::{Path, State},
};
use bragnan_agent::sandbox_features::Features;
use bragnan_core::config::Config;
use bragnan_core::error::{Error, ErrorKind};
use bragnan_core::features::{self, Feature, Switch};
use bragnan_identity::session::AuthContext;
use bragnan_sandbox::client::Health;
use bragnan_settings::Unit;
use serde::{Deserialize, Serialize};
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

/// `sandbox`: what is on in the code sandbox, and what its controller says when it answers.
fn fixed(
    state: &AppState,
    ctx: &AuthContext,
    f: &Feature,
    sandbox: (Features, Option<&Health>),
) -> Option<Fixed> {
    match f.switch {
        Switch::Elsewhere => Some(Fixed::Elsewhere),
        Switch::Sandbox if state.sandbox.is_none() => Some(Fixed::NoSandbox),
        // What is on can always be turned off.
        Switch::Sandbox => sandbox
            .1
            .is_some_and(|h| !offered(h, &f.id) && is_on(&state.cfg, sandbox.0, f) != Some(true))
            .then_some(Fixed::NotOffered),
        Switch::Own | Switch::Setting => match unit_of(f) {
            Some(u) if !ctx.can(u.capability()) => Some(Fixed::Role),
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
    Ok(features::all()
        .iter()
        .filter_map(|f| {
            Some(FeatureDto {
                id: f.id.clone(),
                group: f.group.clone(),
                on: is_on(&state.cfg, sandbox, f)?,
                fixed: fixed(state, ctx, f, (sandbox, health.as_ref())),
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
    match fixed(&state, &ctx, f, (sandbox, health.as_ref())) {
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
        for f in features::all() {
            assert!(is_on(&cfg, Features::default(), f).is_some(), "{}", f.id);
            if f.switch == Switch::Sandbox {
                let on = Features::default().turned(&f.id, true);
                assert_eq!(is_on(&cfg, on, f), Some(true), "{}", f.id);
            }
        }
    }
}
