//! `bragnan-api` binary: loads configuration, migrates the database, prints the one-time setup link
//! when the instance is not initialized, and serves HTTP until SIGINT/SIGTERM.

use std::net::SocketAddr;

use anyhow::Context;
use bragnan_api::{AppState, live::Live};
use bragnan_core::config::{Config, Mode};
use bragnan_db::Db;
use bragnan_identity::bootstrap::{self, BootstrapState};

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    // A local .env is a development convenience; production passes real environment variables.
    let _ = dotenvy::dotenv();
    let cfg = Config::from_env().context("invalid configuration")?;
    let _log_guard = bragnan_core::telemetry::init_for(&cfg, "bragnan-api");
    tracing::info!(mode = %cfg.mode, bind = %cfg.bind_addr, version = env!("CARGO_PKG_VERSION"), "starting bragnan-api");

    let db = Db::connect_patiently(
        cfg.database_url.expose(),
        cfg.db_max_connections,
        bragnan_db::STARTUP_PATIENCE,
    )
    .await
    .context("database connection failed")?;
    db.migrate().await.context("database migration failed")?;

    announce_bootstrap(&db, &cfg).await?;

    let listener = tokio::net::TcpListener::bind(cfg.bind_addr)
        .await
        .with_context(|| format!("cannot bind {}", cfg.bind_addr))?;
    // The vault keyring is required: refuse to start rather than run without encryption keys.
    let keyring =
        bragnan_vault::Keyring::load(&cfg.master_key_file).map_err(|e| anyhow::anyhow!(e.message))?;
    let envelope = bragnan_vault::Envelope::new(std::sync::Arc::new(keyring));
    // With the settings an administrator saved in the app (ADR-0083).
    let saved = bragnan_settings::version(db.system())
        .await
        .map_err(|e| anyhow::anyhow!(e.message))?;
    let cfg = bragnan_settings::Environment::default()
        .load(db.system(), &envelope)
        .await
        .map_err(|e| anyhow::anyhow!(e.message))
        .context("the saved settings could not be read")?;
    let state = AppState::new(cfg, db, envelope);
    // The model provider the host supplies, if any (ADR-0050). A failure here must not keep the
    // instance down: people can still add their own provider.
    match bragnan_agent::providers::ensure_managed(
        &state.db,
        &state.envelope,
        state.cfg.mode,
        state.cfg.managed_provider.as_ref(),
    )
    .await
    {
        Ok(outcome) => tracing::info!(?outcome, "managed model provider"),
        Err(e) => tracing::error!(error = %e.message, "the managed model provider could not be set up"),
    }
    // Script runtimes compiled now, not on an app's first call (ADR-0049).
    match state.app_runtime() {
        Ok(rt) => rt.keep_warm(),
        Err(e) => tracing::warn!(error = %e.message, "app runtimes are compiled on first use"),
    }
    if let Some(r) = &state.cfg.apps.registry {
        let signer = bragnan_apps::publish::Signer {
            name: r.name.clone(),
            key: r.signing_key.expose().clone(),
        };
        bragnan_apps::publish::prepare(&state.db, &signer)
            .await
            .map_err(|e| anyhow::anyhow!(e.message))
            .context("cannot sign the app registry index (check BRAGNAN_REGISTRY_KEY)")?;
        tracing::info!(name = %r.name, "serving an app registry at /api/v1/registry/");
    }
    if state.cfg.metrics_enabled {
        let addr = state.cfg.metrics_addr;
        let metrics = tokio::net::TcpListener::bind(addr)
            .await
            .with_context(|| format!("cannot bind the metrics address {addr}"))?;
        if !addr.ip().is_loopback() {
            tracing::warn!(%addr, "metrics are served beyond this machine; keep that address on a private network");
        }
        tracing::info!(%addr, "serving Prometheus metrics at /metrics");
        let app = bragnan_api::metrics::router(state.clone());
        tokio::spawn(async move {
            if let Err(e) = axum::serve(metrics, app).await {
                tracing::error!(error = %e, "metrics listener stopped");
            }
        });
    }
    let live = Live::new(state);
    let stop = tokio_util::sync::CancellationToken::new();
    tokio::spawn(live.clone().follow(saved, stop.clone()));
    axum::serve(
        listener,
        live.service().into_make_service_with_connect_info::<SocketAddr>(),
    )
    .with_graceful_shutdown(shutdown_signal())
    .await
    .context("server error")?;
    stop.cancel();
    tracing::info!("bragnan-api stopped");
    Ok(())
}

/// Prints the one-time setup link. The token travels in the URL fragment so it is never sent to
/// servers in Referer headers or access logs.
async fn announce_bootstrap(db: &Db, cfg: &Config) -> anyhow::Result<()> {
    match bootstrap::ensure_token(db, cfg.bootstrap_ttl).await? {
        BootstrapState::Initialized => {}
        BootstrapState::Issued { token, expires_at } => {
            eprintln!(
                "\n  Bragnan is not set up yet. Open this one-time link to create the first administrator:\n\n    {}/setup#token={}\n\n  It expires at {} UTC. Run `bragnan admin bootstrap-token` to issue a new one.\n",
                cfg.public_url,
                token.expose(),
                expires_at
                    .format(&time::format_description::well_known::Rfc3339)
                    .unwrap_or_default()
            );
        }
        BootstrapState::Pending { expires_at } => {
            tracing::warn!(%expires_at, "instance not set up; a setup link was already issued. Run `bragnan admin bootstrap-token` for a new one");
        }
    }
    if cfg.mode == Mode::Production && !cfg.secure_cookies() {
        tracing::warn!(
            "serving over plain HTTP on loopback; put an HTTPS reverse proxy in front for remote access"
        );
    }
    Ok(())
}

async fn shutdown_signal() {
    let ctrl_c = async {
        let _ = tokio::signal::ctrl_c().await;
    };
    #[cfg(unix)]
    let term = async {
        if let Ok(mut s) = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()) {
            s.recv().await;
        }
    };
    #[cfg(not(unix))]
    let term = std::future::pending::<()>();
    tokio::select! { _ = ctrl_c => {}, _ = term => {} }
    tracing::info!("shutdown signal received");
}
