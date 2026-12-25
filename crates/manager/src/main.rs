//! The manager's binary (ADR-0063, docs/operations/manager.md).
//!
//! - `bragnan-manager`: the service. `BRAGNAN_MANAGER_DIR` is the install's folder,
//!   `BRAGNAN_MANAGER_BIND` its address (default 127.0.0.1:8097); the token is read from
//!   `manager/token` in that folder.
//! - `bragnan-manager job ID`: one job, in a container the service starts.
//! - `bragnan-manager check`: whether the service on the bind address answers (container health).

use std::sync::Arc;

use bragnan_manager::{MIN_TOKEN, install::Install, job, server};
use zeroize::Zeroizing;

fn var(name: &str) -> Option<String> {
    std::env::var(name).ok().filter(|v| !v.trim().is_empty())
}

fn install() -> Result<Install, String> {
    Install::open(var("BRAGNAN_MANAGER_DIR").ok_or("BRAGNAN_MANAGER_DIR is required")?)
}

fn bind() -> String {
    var("BRAGNAN_MANAGER_BIND").unwrap_or_else(|| "127.0.0.1:8097".into())
}

async fn serve() -> Result<(), String> {
    let install = install()?;
    let path = install.state_dir().join("token");
    let raw = std::fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    let token = Zeroizing::new(raw.trim().to_owned());
    if token.len() < MIN_TOKEN {
        return Err(format!(
            "the manager's token must be at least {MIN_TOKEN} characters"
        ));
    }
    bragnan_manager::install::docker(&["version", "--format", "{{.Server.Version}}"])
        .await
        .map_err(|e| format!("container engine: {e}"))?;
    let bind = bind();
    let listener = tokio::net::TcpListener::bind(&bind)
        .await
        .map_err(|e| format!("binding {bind}: {e}"))?;
    tracing::info!(dir = %install.dir.display(), %bind, "manager ready");
    let manager = Arc::new(server::Manager {
        usage: Default::default(),
        reading_disk: Default::default(),
        install,
        token,
        starting: tokio::sync::Mutex::new(()),
    });
    axum::serve(listener, server::router(manager))
        .with_graceful_shutdown(shutdown())
        .await
        .map_err(|e| e.to_string())
}

async fn run_job(id: Option<String>) -> Result<(), String> {
    let id = id
        .and_then(|i| i.parse().ok())
        .ok_or("usage: bragnan-manager job ID")?;
    let updates = bragnan_core::config::updates(|k| std::env::var(k).ok()).map_err(|e| e.to_string())?;
    job::run(&install()?, id, updates.as_ref()).await
}

/// Ctrl-C or SIGTERM (what `docker stop` sends).
async fn shutdown() {
    let term = async {
        #[cfg(unix)]
        if let Ok(mut s) = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()) {
            s.recv().await;
            return;
        }
        std::future::pending::<()>().await
    };
    tokio::select! {
        _ = tokio::signal::ctrl_c() => {}
        _ = term => {}
    }
}

/// Whether the service on the bind address answers 200 on `/healthz`.
async fn check() -> bool {
    let Some(port) = bind().rsplit(':').next().map(str::to_owned) else {
        return false;
    };
    let url = format!("http://127.0.0.1:{port}/healthz");
    bragnan_net::download(
        &url,
        bragnan_net::Policy::AllowPrivate,
        std::time::Duration::from_secs(3),
        1024,
    )
    .await
    .is_ok()
}

#[tokio::main]
async fn main() {
    let mut args = std::env::args().skip(1);
    let command = args.next();
    if command.as_deref() == Some("check") {
        std::process::exit(i32::from(!check().await));
    }
    let filter = tracing_subscriber::EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info"));
    if var("BRAGNAN_LOG_FORMAT").as_deref() == Some("json") {
        tracing_subscriber::fmt().json().with_env_filter(filter).init();
    } else {
        tracing_subscriber::fmt().with_env_filter(filter).init();
    }
    let done = match command.as_deref() {
        None => serve().await,
        Some("job") => run_job(args.next()).await,
        Some(other) => Err(format!("unknown command: {other}")),
    };
    if let Err(e) = done {
        tracing::error!(error = %e, "the manager stopped");
        std::process::exit(1);
    }
}
