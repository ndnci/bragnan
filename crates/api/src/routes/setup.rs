//! First-run setup: status and bootstrap with the one-time token.

use axum::{Json, extract::State, http::StatusCode};
use axum_extra::extract::cookie::CookieJar;
use bragnan_agent::autonomy::Mode;
use bragnan_core::access::Capability;
use bragnan_core::{Error, ErrorKind};
use bragnan_identity::PersonName;
use bragnan_identity::bootstrap::{self, BootstrapInput};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

use crate::{
    auth::{Authed, ClientMeta, limit_key, session_cookies},
    error::{ApiResult, Problem},
    routes::{autonomy, me::MeDto},
    state::AppState,
};

#[derive(Serialize, ToSchema)]
pub struct SetupStatus {
    /// `false` until the first administrator has been created.
    pub initialized: bool,
    /// Until then, how much the assistant does without asking, as the installer was told: what the
    /// first visit shows as chosen.
    pub install_mode: Option<Mode>,
    /// The colour of the interface for who chose none, on the screens before signing in too: one of
    /// `contracts/accents.json`.
    pub accent: String,
}

#[utoipa::path(get, path = "/api/v1/setup/status", tag = "setup", responses((status = 200, body = SetupStatus)))]
pub async fn status(State(state): State<AppState>) -> ApiResult<Json<SetupStatus>> {
    let initialized = bootstrap::is_initialized(&state.db).await?;
    Ok(Json(SetupStatus {
        initialized,
        install_mode: (!initialized).then(|| autonomy::installer(&state)),
        accent: state.cfg.accent.into(),
    }))
}

#[derive(Deserialize, ToSchema)]
pub struct BootstrapRequest {
    /// One-time setup token printed by the server or issued by `bragnan admin bootstrap-token`.
    pub token: String,
    pub email: String,
    pub password: String,
    /// Required, unless `display_name` is sent.
    #[serde(default)]
    pub first_name: Option<String>,
    #[serde(default)]
    pub last_name: Option<String>,
    /// The whole name, from a client that does not know the two others: its first word is the first name.
    #[serde(default)]
    pub display_name: Option<String>,
    #[serde(default = "default_locale")]
    pub locale: String,
    #[serde(default = "default_tz")]
    pub timezone: String,
    /// How much the assistant does without asking (ADR-0097). Without it, what the installer was
    /// told, `careful` when it was told nothing. Everything it sets can be changed afterwards.
    #[serde(default)]
    pub mode: Option<Mode>,
}

fn default_locale() -> String {
    "en".into()
}
fn default_tz() -> String {
    "UTC".into()
}

#[utoipa::path(post, path = "/api/v1/setup/bootstrap", tag = "setup", request_body = BootstrapRequest,
    responses((status = 201, body = MeDto), (status = 401, body = Problem), (status = 409, body = Problem),
              (status = 422, body = Problem), (status = 429, body = Problem)))]
pub async fn bootstrap(
    State(state): State<AppState>,
    ClientMeta(meta): ClientMeta,
    jar: CookieJar,
    Json(req): Json<BootstrapRequest>,
) -> ApiResult<(StatusCode, CookieJar, Json<MeDto>)> {
    if !state.auth_limiter.check(&limit_key(&meta, "bootstrap")) {
        return Err(Error::new(ErrorKind::RateLimited, "Too many attempts. Try again later.").into());
    }
    let out = bootstrap::complete(
        &state.db,
        BootstrapInput {
            token: req.token,
            email: req.email,
            password: req.password,
            name: PersonName::given(
                req.first_name.as_deref(),
                req.last_name.as_deref(),
                req.display_name.as_deref(),
            )?,
            locale: req.locale,
            timezone: req.timezone,
        },
        state.cfg.session_ttl,
        &meta,
    )
    .await?;
    let jar = session_cookies(jar, &out.session, state.cfg.secure_cookies());
    let me = bragnan_identity::profile::me(
        &state.db,
        bragnan_db::Scope {
            tenant_id: out.tenant_id,
            user_id: out.user_id,
        },
    )
    .await?;
    tracing::info!(user = %out.user_id, "instance bootstrapped");
    // The provider the host supplies needs an administrator to exist: it is written now, so the
    // first conversation works without a restart (ADR-0050). Setup itself has already succeeded.
    if let Err(e) = bragnan_agent::providers::ensure_managed(
        &state.db,
        &state.envelope,
        state.cfg.mode,
        state.cfg.managed_provider.as_ref(),
    )
    .await
    {
        tracing::error!(error = %e.message, "the managed model provider could not be set up");
    }
    autonomy::at_setup(&state, out.session.token.expose(), req.mode).await;
    let store = state.embedders.store();
    for missed in bragnan_agent::first_install::ask(&state.cfg, &state.db, store, out.user_id).await {
        tracing::error!("{missed}");
    }
    let owner = bragnan_db::Scope {
        tenant_id: out.tenant_id,
        user_id: out.user_id,
    };
    for missed in bragnan_agent::first_install::settings(&state.cfg, &state.db, &state.envelope, owner).await
    {
        tracing::error!("{missed}");
    }
    Ok((StatusCode::CREATED, jar, Json(me.into())))
}

/// How well this server could run models locally, for the setup assistant's recommendation.
#[derive(Serialize, ToSchema)]
pub struct HardwareDto {
    /// `comfortable` (mid-size models), `small` (small models, slowly without a GPU) or `unlikely`.
    pub local_models: String,
    /// The machine's memory in MiB; administrators only.
    pub memory_total_mb: Option<u64>,
    /// Processor threads; administrators only.
    pub cpu_threads: Option<usize>,
}

/// Memory needed to run small (about 8 billion parameters, quantized) and mid-size models.
const SMALL_MODELS_MB: u64 = 15 * 1024;
const MID_MODELS_MB: u64 = 30 * 1024;

/// What local models this much memory allows.
pub fn local_models(memory_total_mb: u64) -> &'static str {
    if memory_total_mb >= MID_MODELS_MB {
        "comfortable"
    } else if memory_total_mb >= SMALL_MODELS_MB {
        "small"
    } else {
        "unlikely"
    }
}

/// The machine's memory in MiB, not the container's limit, and its processor threads.
pub(super) async fn machine() -> (u64, usize) {
    tokio::task::spawn_blocking(|| {
        let threads = std::thread::available_parallelism().map_or(1, usize::from);
        let memory = sysinfo::System::new().map_or(0, |mut sys| {
            sys.refresh_memory();
            sys.total_memory() / (1024 * 1024)
        });
        (memory, threads)
    })
    .await
    .unwrap_or((0, 1))
}

/// The machine's memory, not the container's limit: a local model server runs beside Bragnan.
#[utoipa::path(get, path = "/api/v1/setup/hardware", tag = "setup",
    responses((status = 200, body = HardwareDto), (status = 401, body = Problem)))]
pub async fn hardware(Authed(ctx): Authed) -> Json<HardwareDto> {
    let (memory, threads) = machine().await;
    let admin = ctx.can(Capability::Models);
    Json(HardwareDto {
        local_models: local_models(memory).into(),
        memory_total_mb: admin.then_some(memory),
        cpu_threads: admin.then_some(threads),
    })
}

#[cfg(test)]
mod tests {
    use super::local_models;

    #[test]
    fn memory_decides_which_local_models_fit() {
        assert_eq!(local_models(8 * 1024), "unlikely");
        assert_eq!(local_models(16 * 1024), "small");
        assert_eq!(local_models(64 * 1024), "comfortable");
    }
}
