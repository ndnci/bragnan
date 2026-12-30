//! The weather on the pages people arrange (ADR-0260), read by the server so that the device of the person asks no
//! other service.

use axum::{
    Json,
    extract::{Query, State},
};
use bragnan_core::error::{Error, ErrorKind};
use bragnan_core::locale;
use serde::Deserialize;
use utoipa::IntoParams;

use crate::{
    auth::Authed,
    error::{ApiResult, Problem},
    state::AppState,
    weather::{self, Place, Weather},
};

pub const FEATURE: &str = "weather";

fn allowed(state: &AppState, ctx: &bragnan_identity::session::AuthContext) -> Result<(), Error> {
    if !state.cfg.features.has(FEATURE) {
        return Err(Error::new(
            ErrorKind::Forbidden,
            "The weather is turned off on this instance.",
        ));
    }
    if !state.app_call_limiter.check(&format!("weather|{}", ctx.user_id)) {
        return Err(Error::new(
            ErrorKind::RateLimited,
            "Too many places asked at once. Try again in a minute.",
        ));
    }
    Ok(())
}

#[derive(Deserialize, IntoParams)]
pub struct At {
    pub lat: f64,
    pub lon: f64,
}

#[utoipa::path(get, operation_id = "getWeather", path = "/api/v1/weather", tag = "pages", params(At),
    responses((status = 200, body = Weather, description = "Read at most twice an hour for a place"),
        (status = 403, body = Problem), (status = 422, body = Problem), (status = 503, body = Problem)))]
pub async fn get(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Query(at): Query<At>,
) -> ApiResult<Json<Weather>> {
    allowed(&state, &ctx)?;
    Ok(Json(state.weather.at(at.lat, at.lon).await?))
}

#[derive(Deserialize, IntoParams)]
pub struct Named {
    /// The beginning of its name.
    pub q: String,
    /// The language the names are wanted in.
    pub language: Option<String>,
}

#[utoipa::path(get, operation_id = "findWeatherPlaces", path = "/api/v1/weather/places", tag = "pages", params(Named),
    responses((status = 200, body = Vec<Place>), (status = 403, body = Problem), (status = 422, body = Problem),
        (status = 503, body = Problem)))]
pub async fn places(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Query(named): Query<Named>,
) -> ApiResult<Json<Vec<Place>>> {
    allowed(&state, &ctx)?;
    let language = locale::supported(named.language.as_deref().unwrap_or("en"));
    Ok(Json(weather::places(&named.q, language).await?))
}
