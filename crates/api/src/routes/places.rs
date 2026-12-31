//! Addresses and places by their name, for the map of a page (ADR-0288): asked by the server, so that the service of OpenStreetMap
//! never sees who looks for them.

use axum::{
    Json,
    extract::{Query, State},
};
use bragnan_agent::tools::ToolError;
use bragnan_core::error::{Error, ErrorKind};
use serde::{Deserialize, Serialize};
use utoipa::{IntoParams, ToSchema};

use crate::{
    auth::Authed,
    error::{ApiResult, Problem},
    state::AppState,
};

const FEATURE: &str = "maps";

#[derive(Deserialize, IntoParams)]
pub struct Named {
    /// An address, or the name of a place.
    pub q: String,
}

#[derive(Serialize, ToSchema)]
pub struct FoundPlace {
    pub name: String,
    pub address: String,
    pub lat: f64,
    pub lon: f64,
}

#[utoipa::path(get, operation_id = "findPlaces", path = "/api/v1/places", tag = "pages", params(Named),
    responses((status = 200, body = Vec<FoundPlace>), (status = 403, body = Problem), (status = 422, body = Problem),
        (status = 429, body = Problem), (status = 503, body = Problem)))]
pub async fn find(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Query(named): Query<Named>,
) -> ApiResult<Json<Vec<FoundPlace>>> {
    if !state.cfg.features.has(FEATURE) {
        return Err(Error::new(ErrorKind::Forbidden, "Maps are turned off on this instance.").into());
    }
    let words = named.q.split_whitespace().collect::<Vec<_>>().join(" ");
    if !(2..=200).contains(&words.chars().count()) {
        return Err(Error::field("q", "invalid").into());
    }
    if !state.app_call_limiter.check(&format!("places|{}", ctx.user_id)) {
        return Err(Error::new(
            ErrorKind::RateLimited,
            "Too many places asked at once. Try again in a minute.",
        )
        .into());
    }
    let found = state.places.named(&words).await.map_err(|e| {
        Error::new(
            ErrorKind::Unavailable,
            match e {
                ToolError::Failed(why) | ToolError::Invalid(why) => why,
                _ => "The search of places did not answer. Try again later.".into(),
            },
        )
    })?;
    Ok(Json(
        found
            .into_iter()
            .map(|p| FoundPlace {
                name: p.name,
                address: p.address,
                lat: p.lat,
                lon: p.lon,
            })
            .collect(),
    ))
}
