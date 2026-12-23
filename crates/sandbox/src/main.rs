//! `bragnan-sandbox`: the code sandbox controller. The only Bragnan process that reaches the
//! container engine; it runs nothing but sandbox containers. Configuration (environment):
//!
//! - `BRAGNAN_SANDBOX_TOKEN` or `BRAGNAN_SANDBOX_TOKEN_FILE` (required, at least 32 characters):
//!   the worker's bearer token.
//! - `BRAGNAN_SANDBOX_IMAGE` (required): the runtime image.
//! - `BRAGNAN_SANDBOX_BIND` (default `127.0.0.1:8095`).
//! - `BRAGNAN_SANDBOX_DOCKER_SOCKET` (default `/var/run/docker.sock`).
//! - `BRAGNAN_SANDBOX_RUNTIME`: `runsc` (the default: gVisor, required, ADR-0044), `runc` (standard
//!   containers, which share the host's kernel: an explicit choice) or `auto` (gVisor when the
//!   engine has it; for development).
//! - `BRAGNAN_SANDBOX_MEMORY_MB` (512), `BRAGNAN_SANDBOX_CPUS` (1), `BRAGNAN_SANDBOX_PIDS` (128),
//!   `BRAGNAN_SANDBOX_WORK_MB` (256), `BRAGNAN_SANDBOX_MAX_RUNS` (follows the server).
//!
//! A limit that "follows the server" is worked out from its memory and processors until it is set
//! (`bragnan_sandbox::fit`); processors are never more than the server has.
//!
//! - `BRAGNAN_SANDBOX_EGRESS_ALLOW`: hosts runs may reach when they ask for network (ADR-0026),
//!   comma-separated: `pypi.org`, `*.pythonhosted.org` (subdomains), or `*` (any public host);
//!   ports 80 and 443. Empty (the default): runs never get network.
//! - `BRAGNAN_SANDBOX_EGRESS_PRIVATE`: `host:port` destinations on a private network runs may
//!   reach as well (a LAN service), comma-separated.
//! - `BRAGNAN_SANDBOX_PROXY_ON_HOST`: `true` to allow network when the controller does not run in
//!   a container of the engine. The proxy then listens on each run network's gateway, an address
//!   of the host, so runs can also reach the host's services listening on all addresses: firewall
//!   them. In a container (Docker Compose), run networks have no gateway and this is not needed.
//! - `BRAGNAN_SANDBOX_BROWSER_IMAGE`: the browser image (ADR-0028); browser sessions are offered
//!   only when it is set. Pulled when an administrator turns the browser on and removed when they
//!   turn it off (ADR-0045). `BRAGNAN_SANDBOX_BROWSER_MEMORY_MB` (follows the server, 1536 at most).
//! - `BRAGNAN_SANDBOX_BUILD_IMAGE`: the app build image (ADR-0032); app builds are offered only
//!   when it is set. It is pulled when an administrator turns apps in Rust on and removed when
//!   they turn them off (`PUT /v1/images/build`, ADR-0045), not when the controller starts. `BRAGNAN_SANDBOX_BUILD_MEMORY_MB` and
//!   `BRAGNAN_SANDBOX_BUILD_CPUS` (follow the server, 2048 and 2 at most), `BRAGNAN_SANDBOX_BUILD_WORK_MB`
//!   (1024).
//! - `BRAGNAN_SANDBOX_WORKSHOP_IMAGE`: the workshop image (ADR-0090); workshops are offered only when
//!   it is set, and only with gVisor. Pulled when an administrator turns the workshop on and removed
//!   when they turn it off; the homes stay. `BRAGNAN_SANDBOX_WORKSHOP_MEMORY_MB`
//!   and `BRAGNAN_SANDBOX_WORKSHOP_CPUS` (follow the server, 2048 and 4 at most),
//!   `BRAGNAN_SANDBOX_WORKSHOP_DISK_MB` (4096, for each person),
//!   `BRAGNAN_SANDBOX_WORKSHOP_KEEP_FREE_MB` (5120: under this much free disk, workshops stop),
//!   `BRAGNAN_SANDBOX_WORKSHOP_MAX` (open at a time; follows the server), `BRAGNAN_SANDBOX_WORKSHOP_REGISTRIES` (what
//!   installations may reach; PyPI, npm and conda-forge by default).
//! - `BRAGNAN_LOG_FORMAT`: `json` for one JSON object per line.
//!
//! `bragnan-sandbox check` asks the running controller on the bind address whether it is healthy
//! (exit status 0) or not (1): the container health check.

use std::sync::Arc;

use bragnan_sandbox::docker::{Docker, valid_image};
use bragnan_sandbox::fit::{self, Machine};
use bragnan_sandbox::gate;
use bragnan_sandbox::images::OnDemandImage;
use bragnan_sandbox::runner::{self, Browser, Builds, Egress, Settings};
use bragnan_sandbox::server::{Controller, router};
use bragnan_sandbox::workshop::Workshop;
use zeroize::Zeroizing;

/// Where installations of a workshop download from: PyPI, npm, conda-forge.
const REGISTRIES: &str = "pypi.org, files.pythonhosted.org, registry.npmjs.org, conda.anaconda.org";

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

/// The controller's own container, when it runs in one of this engine: the ID in the path the
/// engine mounts `/etc/hostname` from, confirmed by the engine.
async fn own_container(docker: &Docker) -> Option<String> {
    let mounts = std::fs::read_to_string("/proc/self/mountinfo").ok()?;
    let id = mounts.split("/containers/").skip(1).find_map(|rest| {
        let id: String = rest.chars().take_while(char::is_ascii_hexdigit).collect();
        (id.len() == 64).then_some(id)
    })?;
    let v = docker.inspect(&id).await.ok()?;
    (v["Id"].as_str() == Some(id.as_str())).then_some(id)
}

/// A limit on processors, in the engine's unit: what is set, never more than the server has (the
/// engine would refuse every container).
fn processors(name: &str, default: f64, min: f64, max: f64, machine: Machine) -> Result<i64, String> {
    let wanted = number(name, default, min, max)?;
    let given = fit::cpus(wanted, machine);
    if given < wanted {
        tracing::warn!(name, wanted, given, "this server has fewer processors");
    }
    Ok((given * 1e9) as i64)
}

/// An image pulled only when its feature is turned on (ADR-0045).
async fn on_demand(docker: &Docker, image: &str) -> Result<Arc<OnDemandImage>, String> {
    let it = OnDemandImage::new(docker, image.to_owned())
        .await
        .map_err(|e| e.to_string())?;
    tracing::info!(%image, state = ?it.status().state, "image on demand");
    Ok(Arc::new(it))
}

const NO_GVISOR: &str = "gVisor (runsc) is required and the container engine has no runsc runtime. \
                         Install it (`install.sh install --sandbox` does, or see \
                         docs/operations/sandbox.md), or set BRAGNAN_SANDBOX_RUNTIME=runc to accept \
                         standard containers, which share the host's kernel.";

/// The group of the engine's socket, when this process is not in it: what `BRAGNAN_DOCKER_GID`
/// must be (it varies from one server to another).
fn socket_group(socket: &str) -> Option<u32> {
    use std::os::unix::fs::MetadataExt as _;
    let gid = std::fs::metadata(socket).ok()?.gid();
    let status = std::fs::read_to_string("/proc/self/status").ok()?;
    (!in_group(gid, &status)).then_some(gid)
}

/// Whether `/proc/self/status` names `gid` among the process's groups (`Gid:` and `Groups:`).
fn in_group(gid: u32, status: &str) -> bool {
    status
        .lines()
        .filter_map(|l| l.strip_prefix("Gid:").or_else(|| l.strip_prefix("Groups:")))
        .flat_map(str::split_whitespace)
        .any(|g| g.parse() == Ok(gid))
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
    let pids: i64 = number("BRAGNAN_SANDBOX_PIDS", 128, 16, 4096)?;
    let work_mb: i64 = number("BRAGNAN_SANDBOX_WORK_MB", 256, 16, 4096)?;
    let rules = bragnan_net::proxy::Rules::parse(
        &var("BRAGNAN_SANDBOX_EGRESS_ALLOW").unwrap_or_default(),
        &var("BRAGNAN_SANDBOX_EGRESS_PRIVATE").unwrap_or_default(),
    )
    .map_err(|e| format!("BRAGNAN_SANDBOX_EGRESS_*: {e}"))?;

    let docker = Docker::new(&socket);
    if let Err(e) = docker.ping().await {
        return Err(match socket_group(&socket) {
            Some(gid) => format!(
                "container engine: {e}. Its socket belongs to group {gid}, which this service is not in: \
                 set BRAGNAN_DOCKER_GID={gid}"
            ),
            None => format!("container engine: {e}"),
        });
    }
    let machine = docker.machine().await.map_err(|e| e.to_string())?;
    let limits = fit::limits(machine);
    tracing::info!(?machine, ?limits, "limits that follow the server");
    let nano_cpus = processors("BRAGNAN_SANDBOX_CPUS", 1.0, 0.1, 16.0, machine)?;
    let max_runs: usize = number("BRAGNAN_SANDBOX_MAX_RUNS", limits.runs, 1, 64)?;
    let has_gvisor = docker.has_runtime("runsc").await.map_err(|e| e.to_string())?;
    let runtime = match var("BRAGNAN_SANDBOX_RUNTIME").as_deref().unwrap_or("runsc") {
        "runsc" => {
            if !has_gvisor {
                tracing::error!("{NO_GVISOR}");
            }
            Some("runsc".to_owned())
        }
        "auto" => has_gvisor.then(|| "runsc".to_owned()),
        "runc" => None,
        other => return Err(format!("BRAGNAN_SANDBOX_RUNTIME: unknown value {other}")),
    };
    if runtime.is_none() {
        tracing::warn!(
            "gVisor (runsc) is not available: runs use hardened standard containers, which share the \
             host kernel. Install gVisor for stronger isolation (docs/operations/sandbox.md)."
        );
    }
    // Without it or without gVisor, this controller stays up and says so: leaving would only have the
    // engine start it again, for ever. Both are looked for when the engine is tried.
    let incomplete = (runtime.is_some() && !has_gvisor)
        || !docker.image_exists(&image).await.map_err(|e| e.to_string())?;
    let browser = match var("BRAGNAN_SANDBOX_BROWSER_IMAGE") {
        None => None,
        Some(image) => {
            if !valid_image(&image) {
                return Err("BRAGNAN_SANDBOX_BROWSER_IMAGE is not a valid image reference".into());
            }
            let on_demand = on_demand(&docker, &image).await?;
            let memory_mb: i64 = number(
                "BRAGNAN_SANDBOX_BROWSER_MEMORY_MB",
                limits.browser_memory_mb,
                512,
                16384,
            )?;
            Some(Browser {
                image,
                on_demand,
                memory_bytes: memory_mb << 20,
            })
        }
    };
    let builds = match var("BRAGNAN_SANDBOX_BUILD_IMAGE") {
        None => None,
        Some(image) => {
            if !valid_image(&image) {
                return Err("BRAGNAN_SANDBOX_BUILD_IMAGE is not a valid image reference".into());
            }
            // Large, and needed only for apps in Rust: pulled when an administrator turns them
            // on, not here (ADR-0045).
            let on_demand = on_demand(&docker, &image).await?;
            let memory_mb: i64 = number(
                "BRAGNAN_SANDBOX_BUILD_MEMORY_MB",
                limits.build_memory_mb,
                768,
                16384,
            )?;
            let nano_cpus = processors(
                "BRAGNAN_SANDBOX_BUILD_CPUS",
                limits.build_cpus,
                0.5,
                16.0,
                machine,
            )?;
            let work_mb: i64 = number("BRAGNAN_SANDBOX_BUILD_WORK_MB", 1024, 512, 8192)?;
            Some(Builds {
                image,
                on_demand,
                memory_bytes: memory_mb << 20,
                nano_cpus,
                work_bytes: work_mb << 20,
            })
        }
    };
    let workshop_image = var("BRAGNAN_SANDBOX_WORKSHOP_IMAGE");
    let registries = bragnan_net::proxy::Rules::parse(
        &var("BRAGNAN_SANDBOX_WORKSHOP_REGISTRIES").unwrap_or_else(|| REGISTRIES.into()),
        "",
    )
    .map_err(|e| format!("BRAGNAN_SANDBOX_WORKSHOP_REGISTRIES: {e}"))?;
    let max_workshops: usize = number("BRAGNAN_SANDBOX_WORKSHOP_MAX", limits.workshops, 1, 64)?;
    let me = own_container(&docker).await;
    runner::clean_leftovers(&docker, me.as_deref()).await;
    if !rules.is_empty() && me.is_none() && var("BRAGNAN_SANDBOX_PROXY_ON_HOST").as_deref() != Some("true") {
        return Err(
            "runs with network need the controller in a container, or BRAGNAN_SANDBOX_PROXY_ON_HOST=true \
                    (runs can then reach the host's services: docs/operations/sandbox.md)"
                .into(),
        );
    }
    let on_host = var("BRAGNAN_SANDBOX_PROXY_ON_HOST").as_deref() == Some("true");
    let workshop = match workshop_image {
        None => None,
        // Software downloaded and kept is never run on the host's own kernel.
        Some(_) if runtime.as_deref() != Some("runsc") => {
            tracing::warn!("the workshop needs gVisor (runsc): it is not offered");
            None
        }
        Some(_) if me.is_none() && !on_host => {
            tracing::warn!(
                "the workshop needs the controller in a container, or BRAGNAN_SANDBOX_PROXY_ON_HOST=true: it \
                 is not offered"
            );
            None
        }
        Some(image) => {
            if !valid_image(&image) {
                return Err("BRAGNAN_SANDBOX_WORKSHOP_IMAGE is not a valid image reference".into());
            }
            let on_demand = on_demand(&docker, &image).await?;
            let memory_mb: i64 = number(
                "BRAGNAN_SANDBOX_WORKSHOP_MEMORY_MB",
                limits.workshop_memory_mb,
                512,
                65536,
            )?;
            let nano_cpus = processors(
                "BRAGNAN_SANDBOX_WORKSHOP_CPUS",
                limits.workshop_cpus,
                0.5,
                64.0,
                machine,
            )?;
            let disk_mb: u64 = number("BRAGNAN_SANDBOX_WORKSHOP_DISK_MB", 4096, 256, 1_048_576)?;
            let free_mb: u64 = number("BRAGNAN_SANDBOX_WORKSHOP_KEEP_FREE_MB", 5120, 512, 1_048_576)?;
            Some(Workshop {
                image,
                on_demand,
                memory_bytes: memory_mb << 20,
                nano_cpus,
                home_bytes: disk_mb << 20,
                keep_free_bytes: free_mb << 20,
                registries: Egress {
                    rules: Arc::new(registries),
                    container: me.clone(),
                    subnets: Default::default(),
                },
            })
        }
    };
    let egress = (!rules.is_empty()).then(|| Egress {
        rules: Arc::new(rules),
        container: me,
        subnets: Default::default(),
    });
    if let Some(e) = &egress {
        tracing::info!(
            proxy_on = if e.container.is_some() {
                "own container"
            } else {
                "network gateway"
            },
            "runs may ask for network through the egress proxy"
        );
    }

    let settings = Settings {
        image,
        runtime,
        memory_bytes: memory_mb << 20,
        nano_cpus,
        pids,
        work_bytes: work_mb << 20,
        egress,
        browser,
        builds,
        workshop,
    };
    tracing::info!(isolation = settings.isolation(), %bind, max_runs, "sandbox controller ready");
    let controller = Arc::new(Controller::new(docker, settings, token, max_runs, max_workshops));
    let listener = tokio::net::TcpListener::bind(&bind)
        .await
        .map_err(|e| format!("binding {bind}: {e}"))?;
    let trying = {
        let c = controller.clone();
        tokio::spawn(async move {
            let first = async {
                if !incomplete {
                    tokio::time::sleep(gate::FIRST_LOOK).await;
                }
                c.docker.gate.first_look();
            };
            tokio::join!(first, gate::guard(&c.docker, &c.settings));
        })
    };
    let served = axum::serve(
        listener,
        router(controller.clone()).into_make_service_with_connect_info::<std::net::SocketAddr>(),
    )
    .with_graceful_shutdown(shutdown())
    .await
    .map_err(|e| e.to_string());
    trying.abort();
    // Programs, browsers and workshops stop with the controller.
    controller
        .workshops
        .close_all(&controller.docker, &controller.sessions)
        .await;
    controller.sessions.close_all(&controller.docker).await;
    served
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

#[cfg(test)]
mod tests {
    use super::in_group;

    #[test]
    fn the_group_of_the_socket_is_found_among_the_process_groups() {
        let status = "Name:\tbragnan-sandbox\nUid:\t10001\t10001\t10001\t10001\nGid:\t10001\t10001\t10001\t10001\nGroups:\t988 \n";
        assert!(in_group(988, status));
        assert!(in_group(10001, status));
        assert!(
            !in_group(999, status),
            "BRAGNAN_DOCKER_GID=999 on a server whose socket is 988"
        );
        assert!(!in_group(98, status));
    }
}
