//! The manager's binary (ADR-0063, docs/operations/manager.md).
//!
//! - `bragnan-manager`: the service. `BRAGNAN_MANAGER_DIR` is the install's folder,
//!   `BRAGNAN_MANAGER_BIND` its address (default 127.0.0.1:8097); the token is read from
//!   `manager/token` in that folder.
//! - `bragnan-manager job ID`: one job, in a container the service starts.
//! - `bragnan-manager terminal on|off|state`: allows terminals of the machine from Bragnan (ADR-0263), typed on the server.
//! - `bragnan-manager native --dir DIR COMMAND`: what the installer asks of an install without containers.
//! - `bragnan-manager check`: whether the service on the bind address answers (container health).

use std::sync::Arc;

use bragnan_manager::{MIN_TOKEN, install::Install, job, proof::Proof, server, terminal::Terminals};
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
    if !bragnan_manager::install::native() {
        bragnan_manager::install::docker(&["version", "--format", "{{.Server.Version}}"])
            .await
            .map_err(|e| format!("container engine: {e}"))?;
    }
    let bind = bind();
    let listener = tokio::net::TcpListener::bind(&bind)
        .await
        .map_err(|e| format!("binding {bind}: {e}"))?;
    tracing::info!(dir = %install.dir.display(), %bind, "manager ready");
    let terminals = Terminals::new(install.clone());
    terminals.tidy().await;
    let manager = Arc::new(server::Manager {
        terminals: terminals.clone(),
        usage: Default::default(),
        reading_disk: Default::default(),
        install,
        token,
        starting: tokio::sync::Mutex::new(()),
    });
    axum::serve(listener, server::router(manager))
        .with_graceful_shutdown(async move {
            shutdown().await;
            // Who looks at one keeps a connection open until it ends.
            terminals.stop().await;
        })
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

/// Allows or forbids terminals: the one thing that Bragnan cannot ask, since it needs somebody on the server.
fn terminal(what: Option<&str>) -> Result<(), String> {
    let install = install()?;
    let proof = Proof::of(&install);
    match what {
        Some("on") => {
            let name = install
                .setting("BRAGNAN_PUBLIC_URL")
                .and_then(|u| bragnan_core::hostname::host_of(&u))
                .unwrap_or_else(|| "server".into());
            let link = proof.allow(&name)?;
            let code = qrcode::QrCode::new(link.as_bytes()).map_err(|e| e.to_string())?;
            // Light on dark, as most terminals are: an app reads both.
            let drawn = code
                .render::<qrcode::render::unicode::Dense1x2>()
                .dark_color(qrcode::render::unicode::Dense1x2::Light)
                .light_color(qrcode::render::unicode::Dense1x2::Dark)
                .build();
            let key = link
                .split_once("secret=")
                .and_then(|(_, k)| k.split('&').next())
                .unwrap_or_default();
            println!("{drawn}\n\nOr type this key in the app: {key}");
            Ok(())
        }
        Some("off") => proof.forbid(),
        Some("state") => {
            println!("{}", if proof.allowed() { "on" } else { "off" });
            Ok(())
        }
        _ => Err("usage: bragnan-manager terminal on|off|state".into()),
    }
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
/// Where the service that listens on `bind` is reached from its own machine.
fn reached_at(bind: &str) -> String {
    match bind.rsplit_once(':') {
        Some(("" | "0.0.0.0" | "[::]", port)) => format!("127.0.0.1:{port}"),
        _ => bind.to_owned(),
    }
}

async fn check() -> bool {
    bragnan_net::download(
        &format!("http://{}/healthz", reached_at(&bind())),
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
    if command.as_deref() == Some("terminal") {
        if let Err(e) = terminal(args.next().as_deref()) {
            eprintln!("{e}");
            std::process::exit(1);
        }
        return;
    }
    #[cfg(target_os = "linux")]
    if command.as_deref() == Some("native") {
        let args: Vec<String> = args.collect();
        std::process::exit(bragnan_manager::services::run(&args).unwrap_or_else(|e| {
            eprintln!("{e}");
            1
        }));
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

#[cfg(test)]
mod tests {
    #[test]
    fn a_service_is_asked_where_it_listens() {
        assert_eq!(super::reached_at("0.0.0.0:8097"), "127.0.0.1:8097");
        assert_eq!(super::reached_at("[::]:8097"), "127.0.0.1:8097");
        assert_eq!(super::reached_at("127.83.4.6:8097"), "127.83.4.6:8097");
    }
}
