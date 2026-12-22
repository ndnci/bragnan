//! How much the assistant does without asking (ADR-0097): what applies to everyone here, and the
//! modes that set it at once.

use axum::{Json, extract::State};
use bragnan_agent::autonomy::{self, Mode, Settings};
use bragnan_agent::sandbox_features::Features;
use bragnan_core::Error;
use bragnan_db::db_err;
use bragnan_identity::session::AuthContext;
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

use super::{instance_settings, sandbox};
use crate::{
    auth::Authed,
    error::{ApiResult, Problem},
    state::AppState,
};

/// What a mode sets.
#[derive(Serialize, ToSchema)]
pub struct AutonomyPreset {
    pub mode: Mode,
    pub settings: Settings,
    /// What the assistant does with what it learns: `mode`, as free with it as with the rest.
    pub learning: String,
    /// It opens internet access, the browser and the workshop, where there is a code sandbox.
    pub opens_features: bool,
}

#[derive(Serialize, ToSchema)]
#[schema(as = InstanceAutonomy)]
pub struct AutonomyDto {
    pub settings: Settings,
    /// The mode these settings are; none once one of them was changed by hand.
    pub mode: Option<Mode>,
    pub modes: Vec<AutonomyPreset>,
    /// What the assistant does with what it learns now: `mode`, or the same for everyone: `off`,
    /// `propose`, `apply` or `all`.
    pub learning: String,
    /// Choosing a mode changes it too: the role of the person covers it, and the server does not
    /// set it.
    pub learning_changeable: bool,
    /// The features of the code sandbox on now; none without a code sandbox.
    pub features: Option<Features>,
}

async fn view(state: &AppState, ctx: &AuthContext) -> Result<AutonomyDto, Error> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let settings = autonomy::read(&mut tx).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(AutonomyDto {
        settings,
        mode: settings.mode(),
        modes: Mode::ALL
            .into_iter()
            .map(|mode| AutonomyPreset {
                mode,
                settings: mode.settings(),
                learning: mode.learning().as_str().into(),
                opens_features: mode.opens_features(),
            })
            .collect(),
        learning: state.cfg.learning.as_str().into(),
        learning_changeable: instance_settings::editable(state, ctx, instance_settings::LEARNING).is_ok(),
        features: match &state.sandbox {
            Some(_) => Some(sandbox::features_on(state, ctx.scope()).await?),
            None => None,
        },
    })
}

#[utoipa::path(get, operation_id = "getAutonomy", path = "/api/v1/admin/autonomy", tag = "agent",
    responses((status = 200, body = AutonomyDto), (status = 403, body = Problem)))]
pub async fn get_settings(
    State(state): State<AppState>,
    Authed(ctx): Authed,
) -> ApiResult<Json<AutonomyDto>> {
    Ok(Json(view(&state, &ctx).await?))
}

/// Changes what the assistant may do without asking, for everyone here. It applies at once, to the
/// requests at work too.
#[utoipa::path(put, operation_id = "setAutonomy", path = "/api/v1/admin/autonomy", tag = "agent",
    request_body = Settings, responses((status = 200, body = AutonomyDto), (status = 403, body = Problem)))]
pub async fn set_settings(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Json(req): Json<Settings>,
) -> ApiResult<Json<AutonomyDto>> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    autonomy::save(&mut tx, ctx.scope(), req).await?;
    tx.commit().await.map_err(db_err)?;
    tracing::warn!(
        admins = req.admins.as_str(),
        others = req.others.as_str(),
        "autonomy changed"
    );
    Ok(Json(view(&state, &ctx).await?))
}

#[derive(Deserialize, ToSchema)]
#[schema(as = AutonomyModeRequest)]
pub struct ModeRequest {
    pub mode: Mode,
    /// Also open the features of the code sandbox that the mode opens. They stay as they are
    /// otherwise.
    #[serde(default)]
    pub open_features: bool,
}

/// Sets everything a mode sets. Each part can be changed afterwards.
#[utoipa::path(put, operation_id = "setAutonomyMode", path = "/api/v1/admin/autonomy/mode", tag = "agent",
    request_body = ModeRequest, responses((status = 200, body = AutonomyDto), (status = 403, body = Problem)))]
pub async fn set_mode(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Json(req): Json<ModeRequest>,
) -> ApiResult<Json<AutonomyDto>> {
    let now = apply(&state, &ctx, req.mode, req.open_features).await?;
    Ok(Json(view(&now, &ctx).await?))
}

/// The mode the installer was told; careful when it was told nothing.
pub fn installer(state: &AppState) -> Mode {
    Mode::parse(state.cfg.install_mode).unwrap_or(Mode::Careful)
}

/// Sets the mode of a new instance, as the owner who was just created and whose session this is: the
/// one they chose, or the installer's. Their account exists either way, so a failure is only said:
/// the assistant then asks before acting.
pub async fn at_setup(state: &AppState, session: &str, chosen: Option<Mode>) {
    let mode = chosen.unwrap_or_else(|| installer(state));
    // The careful mode is what a new instance already is.
    if mode == Mode::Careful {
        return;
    }
    let outcome = async {
        let ctx = bragnan_identity::session::authenticate(&state.db, session)
            .await?
            .ok_or_else(Error::forbidden)?;
        apply(state, &ctx, mode, true).await.map(|_| ())
    };
    if let Err(e) = outcome.await {
        tracing::error!(error = %e.message, mode = mode.as_str(), "the mode could not be set whole: see Administration, Autonomy");
    }
}

/// Applies a mode, and returns the state of the instance with it.
async fn apply(
    state: &AppState,
    ctx: &AuthContext,
    mode: Mode,
    open_features: bool,
) -> Result<AppState, Error> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    autonomy::save(&mut tx, ctx.scope(), mode.settings()).await?;
    tx.commit().await.map_err(db_err)?;
    let now = instance_settings::set_learning(state, ctx, mode.learning().as_str()).await?;
    if open_features && mode.opens_features() && now.sandbox.is_some() {
        let on = sandbox::features_on(&now, ctx.scope()).await?;
        let open = Features {
            internet: true,
            browser: true,
            workshop: true,
            ..on
        };
        if open != on {
            sandbox::apply(&now, ctx.scope(), open).await?;
        }
    }
    tracing::warn!(mode = mode.as_str(), "autonomy mode chosen");
    Ok(now)
}
