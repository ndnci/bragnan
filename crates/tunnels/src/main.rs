//! `bragnan-tunnels`: keeps the tunnels of the ways out open (ADR-0137). It runs without root, without any
//! capability and without a network device of its own. Configuration (environment):
//!
//! - `BRAGNAN_TUNNELS_TOKEN` or `BRAGNAN_TUNNELS_TOKEN_FILE` (required, at least 32 characters): what the core
//!   shows to be let in.
//! - `BRAGNAN_TUNNELS_BIND` (default `127.0.0.1:8098`). The doors of the tunnels listen on the same address, each
//!   on a port of its own: on an internal network only.
//! - `BRAGNAN_TUNNELS_STATE_DIR` (default `/var/lib/bragnan-tunnels`): the identity Tailscale gives to each tunnel.
//! - `BRAGNAN_TUNNELS_RUN_DIR` (default `/run/bragnan-tunnels`): in memory.
//! - `BRAGNAN_TUNNELS_LOGIN_SERVER`: another control server than Tailscale's, such as Headscale.
//! - `BRAGNAN_LOG_FORMAT`: `json` for one JSON object per line.
//!
//! `bragnan-tunnels check` asks the running service whether it is healthy (exit status 0) or not (1).

use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;

use bragnan_core::redact::Secret;
use bragnan_tunnels::server::{Service, Settings, router};

fn var(name: &str) -> Option<String> {
    std::env::var(name).ok().filter(|v| !v.trim().is_empty())
}

fn token() -> Result<Secret<String>, String> {
    let raw = match (var("BRAGNAN_TUNNELS_TOKEN"), var("BRAGNAN_TUNNELS_TOKEN_FILE")) {
        (Some(t), _) => t,
        (None, Some(path)) => {
            std::fs::read_to_string(&path).map_err(|e| format!("BRAGNAN_TUNNELS_TOKEN_FILE ({path}): {e}"))?
        }
        (None, None) => return Err("BRAGNAN_TUNNELS_TOKEN or BRAGNAN_TUNNELS_TOKEN_FILE is required".into()),
    };
    let t = raw.trim().to_owned();
    if t.len() < 32 {
        return Err("the token must be at least 32 characters".into());
    }
    Ok(Secret::new(t))
}

fn bind() -> Result<SocketAddr, String> {
    var("BRAGNAN_TUNNELS_BIND")
        .unwrap_or_else(|| "127.0.0.1:8098".into())
        .parse()
        .map_err(|_| "BRAGNAN_TUNNELS_BIND must be an address and a port".into())
}

async fn start() -> Result<(), String> {
    let at = bind()?;
    let dir = |name: &str, otherwise: &str| PathBuf::from(var(name).unwrap_or_else(|| otherwise.into()));
    let service = Service::new(Settings {
        token: token()?,
        host: at.ip(),
        run_dir: dir("BRAGNAN_TUNNELS_RUN_DIR", "/run/bragnan-tunnels"),
        state_dir: dir("BRAGNAN_TUNNELS_STATE_DIR", "/var/lib/bragnan-tunnels"),
        wireproxy: dir("BRAGNAN_TUNNELS_WIREPROXY", "/usr/local/bin/wireproxy"),
        tailscaled: dir("BRAGNAN_TUNNELS_TAILSCALED", "/usr/local/bin/tailscaled"),
        tailscale: dir("BRAGNAN_TUNNELS_TAILSCALE", "/usr/local/bin/tailscale"),
        login_server: var("BRAGNAN_TUNNELS_LOGIN_SERVER"),
    });
    let listener = tokio::net::TcpListener::bind(at)
        .await
        .map_err(|e| format!("{at}: {e}"))?;
    tracing::info!(%at, "tunnels ready");
    axum::serve(listener, router(Arc::new(service)))
        .with_graceful_shutdown(async {
            let mut term = match tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()) {
                Ok(s) => s,
                Err(_) => return std::future::pending().await,
            };
            term.recv().await;
        })
        .await
        .map_err(|e| e.to_string())
}

/// A request to `/healthz`, for the container's health check.
fn healthy() -> bool {
    use std::io::{Read as _, Write as _};
    let Ok(at) = bind() else { return false };
    let at = SocketAddr::new(std::net::Ipv4Addr::LOCALHOST.into(), at.port());
    let wait = std::time::Duration::from_secs(3);
    let Ok(mut s) = std::net::TcpStream::connect_timeout(&at, wait) else {
        return false;
    };
    let _ = s.set_read_timeout(Some(wait));
    let mut answer = String::new();
    s.write_all(b"GET /healthz HTTP/1.0\r\n\r\n").is_ok()
        && s.read_to_string(&mut answer).is_ok()
        && answer.split(' ').nth(1) == Some("200")
}

#[tokio::main]
async fn main() -> std::process::ExitCode {
    if std::env::args().nth(1).as_deref() == Some("check") {
        return if healthy() { 0 } else { 1 }.into();
    }
    if var("BRAGNAN_LOG_FORMAT").as_deref() == Some("json") {
        tracing_subscriber::fmt().json().init();
    } else {
        tracing_subscriber::fmt().init();
    }
    match start().await {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(e) => {
            tracing::error!("{e}");
            std::process::ExitCode::FAILURE
        }
    }
}
