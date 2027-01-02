//! What sites publish, on the pages people arrange (ADR-0305), read by the server so that the device of the person asks no other
//! service.

use axum::{
    Json,
    extract::{Query, State},
};
use bragnan_agent::news::{FEATURE, News};
use bragnan_core::error::{Error, ErrorKind};
use serde::Deserialize;
use utoipa::IntoParams;

use crate::{
    auth::Authed,
    error::{ApiResult, Problem},
    state::AppState,
};

#[derive(Deserialize, IntoParams)]
pub struct Of {
    /// The address of a feed, or of the site that has one.
    pub url: String,
}

#[utoipa::path(get, operation_id = "getNews", path = "/api/v1/news", tag = "pages", params(Of),
    responses((status = 200, body = News, description = "Read at most twice an hour for an address"),
        (status = 403, body = Problem), (status = 422, body = Problem, description = "Not an address, or a site without a feed"),
        (status = 503, body = Problem)))]
pub async fn get(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Query(of): Query<Of>,
) -> ApiResult<Json<News>> {
    if !state.cfg.features.has(FEATURE) {
        return Err(Error::new(ErrorKind::Forbidden, "News are turned off on this instance.").into());
    }
    if !state.app_call_limiter.check(&format!("news|{}", ctx.user_id)) {
        return Err(Error::new(
            ErrorKind::RateLimited,
            "Too many sites asked at once. Try again in a minute.",
        )
        .into());
    }
    Ok(Json(state.news.of(&of.url).await?))
}
