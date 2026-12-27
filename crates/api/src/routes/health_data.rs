//! Health data (ADR-0217): what the phone app sends of each day, what the person sees of it, and who may read it. Not the
//! health of the instance, which is `health_center`.

use axum::{
    Json,
    extract::{Query, State},
    http::StatusCode,
};
use bragnan_agent::health_data::{self, Day, FEATURE, MOST_READ, Phone, Source};
use bragnan_core::{Error, ErrorKind};
use bragnan_db::{db_err, sqlx};
use serde::{Deserialize, Serialize};
use time::{Duration, OffsetDateTime};
use utoipa::{IntoParams, ToSchema};
use uuid::Uuid;

use crate::{
    auth::Authed,
    error::{ApiResult, Problem},
    state::AppState,
};

#[derive(Serialize, ToSchema)]
#[schema(as = HealthDataOverview)]
pub struct OverviewDto {
    /// Off: what is there stays, no phone adds to it and the assistant does not read it.
    pub on: bool,
    /// The person lets online models read it.
    pub online_allowed: bool,
    /// The online services that may answer their requests; empty when all their models are on their own network, `null` without
    /// any model.
    pub online_services: Option<Vec<String>>,
    pub phones: Vec<Phone>,
}

#[utoipa::path(get, operation_id = "getHealthData", path = "/api/v1/health-data", tag = "health-data",
    responses((status = 200, body = OverviewDto), (status = 401, body = Problem)))]
pub async fn overview(State(state): State<AppState>, Authed(ctx): Authed) -> ApiResult<Json<OverviewDto>> {
    let scope = ctx.scope();
    let mut tx = state.db.scoped(scope).await?;
    let own: Option<Uuid> = sqlx::query_scalar("SELECT workspace_id FROM agents WHERE owner_user_id = $1")
        .bind(scope.user_id)
        .fetch_optional(&mut *tx)
        .await
        .map_err(db_err)?;
    let online_services = match own {
        Some(place) => health_data::online_services(&mut tx, scope, place, state.cfg.model_failover).await?,
        None => None,
    };
    let out = OverviewDto {
        on: state.cfg.features.has(FEATURE),
        online_allowed: health_data::online_allowed(&mut tx).await?,
        online_services,
        phones: health_data::phones(&mut tx).await?,
    };
    tx.commit().await.map_err(db_err)?;
    Ok(Json(out))
}

#[derive(Deserialize, IntoParams)]
pub struct DaysQuery {
    /// YYYY-MM-DD: 30 days before the last one by default.
    pub from: Option<String>,
    /// YYYY-MM-DD: today by default.
    pub to: Option<String>,
}

fn day_of(said: Option<&str>, field: &'static str) -> Result<Option<time::Date>, Error> {
    said.filter(|s| !s.is_empty())
        .map(|s| health_data::day(s).ok_or_else(|| Error::field(field, "invalid")))
        .transpose()
}

#[utoipa::path(get, operation_id = "listHealthDays", path = "/api/v1/health-data/days", tag = "health-data", params(DaysQuery),
    responses((status = 200, body = Vec<Day>, description = "The latest first, 400 at most"),
        (status = 401, body = Problem), (status = 422, body = Problem)))]
pub async fn days(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Query(q): Query<DaysQuery>,
) -> ApiResult<Json<Vec<Day>>> {
    // Where the person is, tomorrow may have begun.
    let to =
        day_of(q.to.as_deref(), "to")?.unwrap_or_else(|| OffsetDateTime::now_utc().date() + Duration::DAY);
    let from = day_of(q.from.as_deref(), "from")?.unwrap_or(to - Duration::days(30));
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let days = health_data::read(&mut tx, from, to, false, MOST_READ).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(Json(days))
}

#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
#[schema(as = NewHealthDays)]
pub struct NewDays {
    pub source: Source,
    /// 100 at most.
    pub days: Vec<Day>,
}

#[utoipa::path(put, operation_id = "sendHealthDays", path = "/api/v1/health-data/days", tag = "health-data",
    request_body = NewDays,
    responses((status = 204, description = "Kept; a day sent again is brought up to date"), (status = 401, body = Problem),
        (status = 403, body = Problem), (status = 422, body = Problem)))]
pub async fn send(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Json(body): Json<NewDays>,
) -> ApiResult<StatusCode> {
    if !state.cfg.features.has(FEATURE) {
        return Err(Error::new(ErrorKind::Forbidden, "health data is turned off on this instance").into());
    }
    let scope = ctx.scope();
    let mut tx = state.db.scoped(scope).await?;
    health_data::keep(&mut tx, scope, body.source, &body.days).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(delete, operation_id = "deleteHealthData", path = "/api/v1/health-data", tag = "health-data",
    responses((status = 204, description = "All of it is gone from the instance; the phone keeps its own"),
        (status = 401, body = Problem)))]
pub async fn remove(State(state): State<AppState>, Authed(ctx): Authed) -> ApiResult<StatusCode> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    health_data::forget(&mut tx).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(StatusCode::NO_CONTENT)
}
