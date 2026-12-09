//! `bragnan-sandbox`: the code sandbox controller. The only Bragnan process that reaches the
//! container engine; it runs nothing but sandbox containers. Configuration (environment):
//!
//! - `BRAGNAN_SANDBOX_TOKEN` or `BRAGNAN_SANDBOX_TOKEN_FILE` (required, at least 32 characters):
//!   the worker's bearer token.
//! - `BRAGNAN_SANDBOX_IMAGE` (required): the runtime image.
//! - `BRAGNAN_SANDBOX_BIND` (default `127.0.0.1:8095`).
//! - `BRAGNAN_SANDBOX_DOCKER_SOCKET` (default `/var/run/docker.sock`).
//! - `BRAGNAN_SANDBOX_RUNTIME`: `auto` (default: gVisor when the engine has it), `runsc` (required)
//!   or `runc`.
//! - `BRAGNAN_SANDBOX_MEMORY_MB` (512), `BRAGNAN_SANDBOX_CPUS` (1), `BRAGNAN_SANDBOX_PIDS` (128),
//!   `BRAGNAN_SANDBOX_WORK_MB` (256), `BRAGNAN_SANDBOX_MAX_RUNS` (2).
//! - `BRAGNAN_LOG_FORMAT`: `json` for one JSON object per line.
//!
//! `bragnan-sandbox check` asks the running controller on the bind address whether it is healthy
//! (exit status 0) or not (1): the container health check.

use std::sync::Arc;

use bragnan_sandbox::docker::{Docker, valid_image};
use bragnan_sandbox::runner::{self, Settings};
use bragnan_sandbox::server::{Controller, router};
use tokio::sync::Semaphore;
use zeroize::Zeroizing;

fn var(name: &str) -> Option<String> {
    std::env::var(name).ok().filter(|v| !v.trim().is_empty())
}

fn number<T: std::str::FromStr + PartialOrd>(name: &str, default: T, min: T, max: T) -> Result<T, String> {
    match var(name) {
        None => Ok(default),
        Some(v) => v
            .trim()
            .parse::<T>()
            .ok()
            .filter(|n| *n >= min && *n <= max)
            .ok_or_else(|| format!("{name} is out of range")),
    }
}

fn token() -> Result<Zeroizing<String>, String> {
    let raw = match (var("BRAGNAN_SANDBOX_TOKEN"), var("BRAGNAN_SANDBOX_TOKEN_FILE")) {
        (Some(t), _) => t,
        (None, Some(path)) => {
            std::fs::read_to_string(&path).map_err(|e| format!("BRAGNAN_SANDBOX_TOKEN_FILE ({path}): {e}"))?
        }
        (None, None) => return Err("BRAGNAN_SANDBOX_TOKEN or BRAGNAN_SANDBOX_TOKEN_FILE is required".into()),
    };
    let t = Zeroizing::new(raw.trim().to_owned());
    if t.len() < 32 {
        return Err("the sandbox token must be at least 32 characters".into());
    }
    Ok(t)
}

async fn start() -> Result<(), String> {
    let token = token()?;
    let image = var("BRAGNAN_SANDBOX_IMAGE").ok_or("BRAGNAN_SANDBOX_IMAGE is required")?;
    if !valid_image(&image) {
        return Err("BRAGNAN_SANDBOX_IMAGE is not a valid image reference".into());
    }
    let bind = var("BRAGNAN_SANDBOX_BIND").unwrap_or_else(|| "127.0.0.1:8095".into());
    let socket = var("BRAGNAN_SANDBOX_DOCKER_SOCKET").unwrap_or_else(|| "/var/run/docker.sock".into());
    let memory_mb: i64 = number("BRAGNAN_SANDBOX_MEMORY_MB", 512, 64, 16384)?;
    let cpus: f64 = number("BRAGNAN_SANDBOX_CPUS", 1.0, 0.1, 16.0)?;
    let pids: i64 = number("BRAGNAN_SANDBOX_PIDS", 128, 16, 4096)?;
    let work_mb: i64 = number("BRAGNAN_SANDBOX_WORK_MB", 256, 16, 4096)?;
    let max_runs: usize = number("BRAGNAN_SANDBOX_MAX_RUNS", 2, 1, 64)?;

    let docker = Docker::new(socket);
    docker
        .ping()
        .await
        .map_err(|e| format!("container engine: {e}"))?;
    let has_gvisor = docker.has_runtime("runsc").await.map_err(|e| e.to_string())?;
    let runtime = match var("BRAGNAN_SANDBOX_RUNTIME").as_deref().unwrap_or("auto") {
        "auto" => has_gvisor.then(|| "runsc".to_owned()),
        "runsc" if has_gvisor => Some("runsc".to_owned()),
        "runsc" => return Err("BRAGNAN_SANDBOX_RUNTIME=runsc but the engine has no runsc runtime".into()),
        "runc" => None,
        other => return Err(format!("BRAGNAN_SANDBOX_RUNTIME: unknown value {other}")),
    };
    if runtime.is_none() {
        tracing::warn!(
            "gVisor (runsc) is not available: runs use hardened standard containers, which share the \
             host kernel. Install gVisor for stronger isolation (docs/operations/sandbox.md)."
        );
    }
    if !docker.image_exists(&image).await.map_err(|e| e.to_string())? {
        tracing::info!(%image, "pulling the sandbox runtime image");
        docker
            .pull(&image)
            .await
            .map_err(|e| format!("pulling {image}: {e}"))?;
    }
    runner::clean_leftovers(&docker).await;

    let settings = Settings {
        image,
        runtime,
        memory_bytes: memory_mb << 20,
        nano_cpus: (cpus * 1e9) as i64,
        pids,
        work_bytes: work_mb << 20,
    };
    tracing::info!(isolation = settings.isolation(), %bind, max_runs, "sandbox controller ready");
    let controller = Arc::new(Controller {
        docker,
        settings,
        token,
        slots: Semaphore::new(max_runs),
    });
    let listener = tokio::net::TcpListener::bind(&bind)
        .await
        .map_err(|e| format!("binding {bind}: {e}"))?;
    axum::serve(listener, router(controller))
        .with_graceful_shutdown(shutdown())
        .await
        .map_err(|e| e.to_string())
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

/// `bragnan-sandbox check`: whether the controller on the bind address answers 200 on /healthz.
async fn check() -> bool {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let bind = var("BRAGNAN_SANDBOX_BIND").unwrap_or_else(|| "127.0.0.1:8095".into());
    let Ok(addr) = bind.parse::<std::net::SocketAddr>() else {
        return false;
    };
    let target = if addr.ip().is_unspecified() {
        std::net::SocketAddr::new(std::net::Ipv4Addr::LOCALHOST.into(), addr.port())
    } else {
        addr
    };
    let probe = async {
        let mut s = tokio::net::TcpStream::connect(target).await.ok()?;
        s.write_all(b"GET /healthz HTTP/1.0\r\nHost: localhost\r\n\r\n")
            .await
            .ok()?;
        let mut head = [0u8; 12];
        s.read_exact(&mut head).await.ok()?;
        Some(head.ends_with(b" 200"))
    };
    tokio::time::timeout(std::time::Duration::from_secs(3), probe)
        .await
        .ok()
        .flatten()
        .unwrap_or(false)
}

#[tokio::main]
async fn main() {
    if std::env::args().nth(1).as_deref() == Some("check") {
        std::process::exit(if check().await { 0 } else { 1 });
    }
    let filter = tracing_subscriber::EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info"));
    if var("BRAGNAN_LOG_FORMAT").as_deref() == Some("json") {
        tracing_subscriber::fmt().json().with_env_filter(filter).init();
    } else {
        tracing_subscriber::fmt().with_env_filter(filter).init();
    }
    if let Err(e) = start().await {
        tracing::error!(error = %e, "the sandbox controller cannot start");
        std::process::exit(1);
    }
}
