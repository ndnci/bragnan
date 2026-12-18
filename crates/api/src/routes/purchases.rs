//! Purchase rules, card limits and the record of purchases (ADR-0054): the person writes the rules
//! that let the assistant pay without asking and the limits it can never go over, and sees every
//! payment it tried. Only the person, on screen: no tool writes a rule or a limit.

use axum::{
    Json,
    extract::{Path, Query, State},
    http::StatusCode,
};
use bragnan_agent::card_limits::{self, CardLimits, NewLimits};
use bragnan_agent::purchases::{self, Attempt, NewRule, Rule};
use bragnan_db::db_err;
use serde::Deserialize;
use time::OffsetDateTime;
use utoipa::{IntoParams, ToSchema};
use uuid::Uuid;

use crate::{
    auth::Authed,
    error::{ApiResult, Problem},
    state::AppState,
};

#[utoipa::path(get, operation_id = "listPurchaseRules", path = "/api/v1/vault/purchase-rules", tag = "vault",
    responses((status = 200, body = [Rule])))]
pub async fn list(State(state): State<AppState>, Authed(ctx): Authed) -> ApiResult<Json<Vec<Rule>>> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let all = purchases::list(&mut tx).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(Json(all))
}

/// A purchase rule: payments the assistant may make without asking.
#[derive(Deserialize, ToSchema)]
#[schema(as = NewPurchaseRule)]
pub struct NewRuleDto {
    /// The shop's site (a host or an address); its subdomains are included.
    pub merchant: String,
    /// Words the checkout page or its address must show; any product when absent.
    pub product: Option<String>,
    /// The largest payment, a decimal number such as 30 or 24.90.
    pub max_amount: String,
    /// ISO 4217 code, such as EUR.
    pub currency: String,
    /// What the rule may pay in a calendar month (UTC), at least the largest payment.
    pub monthly_cap: Option<String>,
    /// After this time the rule covers nothing.
    #[serde(default, with = "time::serde::rfc3339::option")]
    pub expires_at: Option<OffsetDateTime>,
}

#[utoipa::path(post, operation_id = "createPurchaseRule", path = "/api/v1/vault/purchase-rules", tag = "vault",
    request_body = NewRuleDto,
    responses((status = 201, body = Rule), (status = 409, body = Problem), (status = 422, body = Problem)))]
pub async fn create(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Json(req): Json<NewRuleDto>,
) -> ApiResult<(StatusCode, Json<Rule>)> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let rule = purchases::create(
        &mut tx,
        ctx.scope(),
        NewRule {
            merchant: req.merchant,
            product: req.product,
            max_amount: req.max_amount,
            currency: req.currency,
            monthly_cap: req.monthly_cap,
            expires_at: req.expires_at,
        },
    )
    .await?;
    tx.commit().await.map_err(db_err)?;
    Ok((StatusCode::CREATED, Json(rule)))
}

#[utoipa::path(delete, operation_id = "deletePurchaseRule", path = "/api/v1/vault/purchase-rules/{id}", tag = "vault",
    params(("id" = Uuid, Path)), responses((status = 204), (status = 404, body = Problem)))]
pub async fn delete(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
) -> ApiResult<StatusCode> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    purchases::delete(&mut tx, ctx.scope(), id).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize, IntoParams)]
pub struct AttemptsQuery {
    /// At most 500 (default 100).
    pub limit: Option<i64>,
}

#[utoipa::path(get, operation_id = "listPurchases", path = "/api/v1/vault/purchases", tag = "vault",
    params(AttemptsQuery), responses((status = 200, body = [Attempt])))]
pub async fn attempts(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Query(q): Query<AttemptsQuery>,
) -> ApiResult<Json<Vec<Attempt>>> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let all = purchases::attempts(&mut tx, q.limit.unwrap_or(100)).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(Json(all))
}

#[utoipa::path(get, operation_id = "listCardLimits", path = "/api/v1/vault/card-limits", tag = "vault",
    responses((status = 200, body = [CardLimits])))]
pub async fn card_limits(
    State(state): State<AppState>,
    Authed(ctx): Authed,
) -> ApiResult<Json<Vec<CardLimits>>> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let all = card_limits::list(&mut tx).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(Json(all))
}

/// What the assistant may pay with one card. Every period left out or empty has no limit; none
/// at all removes the card's limits. A payment over one is refused, never asked.
#[derive(Deserialize, ToSchema)]
#[schema(as = CardLimitsInput)]
pub struct CardLimitsDto {
    /// ISO 4217 code of every limit, such as EUR.
    pub currency: String,
    /// The largest single payment, a decimal number such as 30 or 24.90.
    pub payment: Option<String>,
    /// Since midnight, in the person's time zone.
    pub day: Option<String>,
    /// Since Monday.
    pub week: Option<String>,
    /// Since the first of the month.
    pub month: Option<String>,
    /// In all.
    pub total: Option<String>,
}

#[utoipa::path(put, operation_id = "setCardLimits", path = "/api/v1/vault/cards/{id}/limits", tag = "vault",
    params(("id" = Uuid, Path)), request_body = CardLimitsDto,
    responses((status = 200, body = CardLimits), (status = 404, body = Problem), (status = 422, body = Problem)))]
pub async fn set_card_limits(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
    Json(req): Json<CardLimitsDto>,
) -> ApiResult<Json<CardLimits>> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let limits = card_limits::set(
        &mut tx,
        ctx.scope(),
        id,
        NewLimits {
            currency: req.currency,
            payment: req.payment,
            day: req.day,
            week: req.week,
            month: req.month,
            total: req.total,
        },
    )
    .await?;
    tx.commit().await.map_err(db_err)?;
    Ok(Json(limits))
}
