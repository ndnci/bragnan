//! What currencies are worth, on the pages people arrange (ADR-0288).

use axum::{Json, extract::State};
use bragnan_core::error::{Error, ErrorKind};

use crate::{
    auth::Authed,
    error::{ApiResult, Problem},
    rates::Rates,
    state::AppState,
};

pub const FEATURE: &str = "currency_rates";

#[utoipa::path(get, operation_id = "getCurrencyRates", path = "/api/v1/rates", tag = "pages",
    responses((status = 200, body = Rates, description = "The reference rates of the European Central Bank, the last ones published"),
        (status = 403, body = Problem), (status = 503, body = Problem)))]
pub async fn get(State(state): State<AppState>, Authed(_ctx): Authed) -> ApiResult<Json<Rates>> {
    if !state.cfg.features.has(FEATURE) {
        return Err(Error::new(
            ErrorKind::Forbidden,
            "Currency rates are turned off on this instance.",
        )
        .into());
    }
    Ok(Json(state.rates.now().await?))
}
