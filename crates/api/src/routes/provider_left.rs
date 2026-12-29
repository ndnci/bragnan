//! What is left at a model service: the credit, and how much of each limit is used (ADR-0252).

use std::collections::HashMap;
use std::sync::{LazyLock, Mutex, PoisonError};
use std::time::{Duration, Instant};

use axum::{
    Json,
    extract::{Path, State},
};
use bragnan_agent::providers;
use bragnan_core::Error;
use bragnan_core::access::Capability;
use bragnan_providers::ProviderKind;
use bragnan_providers::left::{self, Credit, Left};
use serde::Serialize;
use time::format_description::well_known::Rfc3339;
use utoipa::ToSchema;
use uuid::Uuid;

use crate::{
    auth::Authed,
    error::{ApiResult, Problem},
    state::AppState,
};

/// How long an answer is kept, a refusal included: the services ask not to be asked more than once a minute.
const KEPT: Duration = Duration::from_secs(60);
const PATIENCE: Duration = Duration::from_secs(15);

#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct ProviderCredit {
    pub amount: f64,
    /// ISO 4217.
    pub currency: String,
}

#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct ProviderLimit {
    /// `five_hours`, `day`, `week`, `month`, `plan` (what the plan includes until it is renewed) or `key` (a cap put on
    /// this key).
    pub span: String,
    /// The used part, from 0 to 1.
    pub used: f64,
    /// What is left of it, when it is money.
    pub left: Option<ProviderCredit>,
    pub resets_at: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, ToSchema)]
pub struct ProviderLeft {
    /// What was paid or given, outside of what a plan includes. Absent when the service does not say it.
    pub credit: Option<ProviderCredit>,
    pub limits: Vec<ProviderLimit>,
    /// The service answers nothing more until credit is added or a limit is renewed.
    pub exhausted: bool,
}

fn credit(c: Credit) -> ProviderCredit {
    ProviderCredit {
        amount: c.amount,
        currency: c.currency.into(),
    }
}

impl From<Left> for ProviderLeft {
    fn from(l: Left) -> Self {
        Self {
            exhausted: l.exhausted(),
            credit: l.credit.map(credit),
            limits: l
                .limits
                .into_iter()
                .map(|l| ProviderLimit {
                    span: l.span.as_str().into(),
                    used: l.used,
                    left: l.left.map(credit),
                    resets_at: l.resets_at.and_then(|t| t.format(&Rfc3339).ok()),
                })
                .collect(),
        }
    }
}

/// By provider and end of its key, so that another key is asked about at once.
type Said = HashMap<(Uuid, Option<String>), (Instant, ProviderLeft)>;
static SAID: LazyLock<Mutex<Said>> = LazyLock::new(Mutex::default);

/// What the service says is left. Everything is absent when it says nothing, refuses to say it to this key, or cannot be
/// reached: that breaks nothing. Your own providers, and those lent to everyone for administrators.
#[utoipa::path(get, operation_id = "getProviderLeft", path = "/api/v1/providers/{id}/left", tag = "providers",
    params(("id" = Uuid, Path)),
    responses((status = 200, body = ProviderLeft), (status = 403, body = Problem), (status = 404, body = Problem)))]
pub async fn left(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<ProviderLeft>> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let (row, mut cfg) = providers::config(&mut tx, &state.envelope, ctx.scope(), id).await?;
    if row.owner_user_id.is_none() && !bragnan_db::can(&mut tx, Capability::Models).await? {
        return Err(Error::forbidden().into());
    }
    tx.commit().await.map_err(bragnan_db::db_err)?;
    // The account of the host is the host's own business.
    let here = bragnan_core::isolation::current();
    if row.managed || !bragnan_core::isolation::real_models_allowed(state.cfg.mode, here) {
        return Ok(Json(ProviderLeft::default()));
    }
    let key = (row.id, row.key_hint.clone());
    if let Some((at, said)) = SAID.lock().unwrap_or_else(PoisonError::into_inner).get(&key)
        && at.elapsed() < KEPT
    {
        return Ok(Json(said.clone()));
    }
    // Tests ask a stand-in instead of the service.
    if let Some(url) = state
        .model_stand_in
        .as_ref()
        .filter(|_| cfg.kind != ProviderKind::Fake)
    {
        cfg.base_url = Some(url.clone());
        cfg.allow_private = true;
    }
    let said = match tokio::time::timeout(PATIENCE, left::ask(&cfg)).await {
        Ok(Ok(said)) => said.map(ProviderLeft::from).unwrap_or_default(),
        Ok(Err(e)) => {
            tracing::info!(kind = %row.kind, error = %e.message, "the service does not say what is left");
            ProviderLeft::default()
        }
        Err(_) => ProviderLeft::default(),
    };
    let mut all = SAID.lock().unwrap_or_else(PoisonError::into_inner);
    all.retain(|_, (at, _)| at.elapsed() < KEPT);
    all.insert(key, (Instant::now(), said.clone()));
    Ok(Json(said))
}
