//! Administration → Subscription (ADR-0148): what the owner of a hosted instance pays for, read at the
//! service that hosts it, beside what the instance uses of it. Nothing is paid or changed from here.

use axum::{Json, extract::State};
use bragnan_core::Error;
use bragnan_db::{db_err, sqlx};
use serde::Serialize;
use utoipa::ToSchema;

use crate::{
    auth::Authed,
    error::{ApiResult, Problem},
    hosting::Subscription,
    state::AppState,
};

/// The subscription of this instance, and what it uses of it.
#[derive(Serialize, ToSchema)]
#[schema(as = InstanceSubscription)]
pub struct View {
    /// The page of the hosting account, where everything can be managed.
    pub account_url: String,
    /// `null` when the hosting service did not answer: the page of the account still does.
    pub subscription: Option<Subscription>,
    /// People with an active account here.
    pub people: i64,
    /// Read on the disk of the server, when the instance has it to itself.
    pub disk: Option<DiskUse>,
}

#[derive(Serialize, ToSchema)]
#[schema(as = InstanceDiskUse)]
pub struct DiskUse {
    pub used_bytes: u64,
    pub total_bytes: u64,
}

#[utoipa::path(get, operation_id = "getInstanceSubscription", path = "/api/v1/admin/subscription", tag = "hosting",
    responses((status = 200, body = View), (status = 403, body = Problem), (status = 404, body = Problem)))]
pub async fn get(State(state): State<AppState>, _: Authed) -> ApiResult<Json<View>> {
    let (Some(cfg), Some(account)) = (&state.cfg.cloud_subscription, &state.cfg.cloud_account_url) else {
        return Err(Error::not_found().into());
    };
    let subscription = match state.hosting.read(cfg, account).await {
        Ok(read) => Some(read),
        Err(e) => {
            tracing::warn!(reason = ?e, "the subscription of this instance could not be read");
            None
        }
    };
    let people = sqlx::query_scalar("SELECT count(*) FROM users WHERE disabled_at IS NULL")
        .fetch_one(state.db.system())
        .await
        .map_err(db_err)?;
    let disk = if subscription.as_ref().is_some_and(|s| s.own_server) {
        let used = state.usage.machine(&state.cfg.storage_dir).await;
        (used.disk_total_bytes > 0).then_some(DiskUse {
            used_bytes: used.disk_bytes,
            total_bytes: used.disk_total_bytes,
        })
    } else {
        None
    };
    Ok(Json(View {
        account_url: account.clone(),
        subscription,
        people,
        disk,
    }))
}
