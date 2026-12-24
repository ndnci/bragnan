//! The service: starts the program of a tunnel when it is asked for, watches over it, and closes it when nobody
//! uses it any more.

use std::collections::HashMap;
use std::net::{Ipv4Addr, SocketAddr};
use std::path::{Path as FilePath, PathBuf};
use std::process::Stdio;
use std::sync::Arc;
use std::time::{Duration, Instant};

use axum::extract::{Path, State as Shared};
use axum::http::{HeaderMap, StatusCode, header};
use axum::routing::{get, put};
use axum::{Json, Router};
use bragnan_core::redact::Secret;
use bragnan_core::token::{ct_eq, random_bytes};
use bragnan_net::{Policy, check_ip};
use sha2::{Digest, Sha256};
use tokio::net::{TcpListener, TcpStream};
use tokio::process::{Child, Command};
use tokio::sync::Mutex;
use tokio::task::JoinHandle;
use tokio::time::{sleep, timeout};
use uuid::Uuid;

use crate::gate::{Gate, Leads};
use crate::tailscale::{self, Status};
use crate::{Ask, Device, Kind, MAX_TUNNELS, Opened, State, wireguard};

/// A tunnel nobody asked for in this time is closed.
const IDLE: Duration = Duration::from_secs(30 * 60);
/// A program is started again this many times, with a delay that grows, then not before [`GIVEN_UP`].
const TRIES: u32 = 4;
const GIVEN_UP: Duration = Duration::from_secs(3600);
/// While the person turns a device on, or chooses one.
const PAUSE: Duration = Duration::from_secs(15);
const START: Duration = Duration::from_secs(10);
/// Time for Tailscale to find its devices.
const JOIN: Duration = Duration::from_secs(25);
const MAX_BODY: usize = 64 * 1024;

#[derive(Debug, Clone)]
pub struct Settings {
    pub token: Secret<String>,
    /// Where the doors of the tunnels listen.
    pub host: std::net::IpAddr,
    /// In memory: the files with the keys.
    pub run_dir: PathBuf,
    /// Kept: the identity Tailscale gave to each tunnel.
    pub state_dir: PathBuf,
    pub wireproxy: PathBuf,
    pub tailscaled: PathBuf,
    pub tailscale: PathBuf,
    /// Another control server than Tailscale's (Headscale), for the whole instance.
    pub login_server: Option<String>,
}

struct Running {
    program: Child,
    gate: Arc<Gate>,
    serving: JoinHandle<()>,
    port: u16,
    socket: Option<PathBuf>,
}

impl Drop for Running {
    fn drop(&mut self) {
        // The program itself is killed with its handle.
        self.serving.abort();
    }
}

#[derive(Default)]
struct Slot {
    /// What it was made with: another one is another tunnel.
    mark: Option<[u8; 32]>,
    exit_node: Option<String>,
    running: Option<Running>,
    failures: u32,
    not_before: Option<Instant>,
    /// Why it was not opened the last time, and the devices there were.
    last: Option<(State, Vec<Device>)>,
}

impl Slot {
    fn failed(&mut self, state: State) -> Opened {
        self.running = None;
        self.failures += 1;
        let wait = if self.failures >= TRIES {
            GIVEN_UP
        } else {
            Duration::from_secs(5 * 3u64.pow(self.failures))
        };
        self.not_before = Some(Instant::now() + wait);
        self.last = Some((state, Vec::new()));
        Opened::not(state, Vec::new())
    }

    /// Not a failure of the program: the person has something to do first. Nothing is started again at once for
    /// all the requests that come meanwhile.
    fn waits(&mut self, state: State, devices: Vec<Device>) -> Opened {
        self.running = None;
        self.not_before = Some(Instant::now() + PAUSE);
        self.last = Some((state, devices.clone()));
        Opened::not(state, devices)
    }
}

pub struct Service {
    settings: Settings,
    slots: Mutex<HashMap<Uuid, Arc<Mutex<Slot>>>>,
}

fn mark(ask: &Ask) -> [u8; 32] {
    let mut h = Sha256::new();
    h.update([ask.kind as u8]);
    h.update(ask.secret.trim().as_bytes());
    h.finalize().into()
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// A file only this service reads.
async fn private_file(path: &FilePath, text: &str) -> std::io::Result<()> {
    let (path, text) = (path.to_owned(), zeroize::Zeroizing::new(text.to_owned()));
    tokio::task::spawn_blocking(move || {
        use std::io::Write as _;
        use std::os::unix::fs::OpenOptionsExt as _;
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let mut f = std::fs::OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .mode(0o600)
            .open(&path)?;
        f.write_all(text.as_bytes())
    })
    .await
    .map_err(std::io::Error::other)?
}

/// A port of the loopback nobody uses.
async fn free_port() -> std::io::Result<SocketAddr> {
    TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await?.local_addr()
}

async fn answers(at: SocketAddr, program: &mut Child) -> bool {
    let until = Instant::now() + START;
    while Instant::now() < until {
        if !matches!(program.try_wait(), Ok(None)) {
            return false;
        }
        if TcpStream::connect(at).await.is_ok() {
            return true;
        }
        sleep(Duration::from_millis(100)).await;
    }
    false
}

/// Nothing of this service's environment, its token first, is given to a program.
fn command(program: &FilePath) -> Command {
    let mut c = Command::new(program);
    c.env_clear()
        .env("PATH", "/usr/local/bin:/usr/bin:/bin")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .kill_on_drop(true);
    if let Some(ca) = std::env::var_os("SSL_CERT_FILE") {
        c.env("SSL_CERT_FILE", ca);
    }
    c
}

/// The first address of the other end, all of them being on the internet.
async fn resolved(host: &str, port: u16) -> Option<SocketAddr> {
    let found: Vec<SocketAddr> = timeout(START, tokio::net::lookup_host((host, port)))
        .await
        .ok()?
        .ok()?
        .collect();
    if found
        .iter()
        .any(|a| check_ip(a.ip(), Policy::PublicOnly).is_err())
    {
        return None;
    }
    found.iter().find(|a| a.is_ipv4()).or(found.first()).copied()
}

impl Service {
    pub fn new(settings: Settings) -> Self {
        Self {
            settings,
            slots: Mutex::default(),
        }
    }

    /// Opens a tunnel, or says that it is still there.
    pub async fn open(&self, id: Uuid, ask: &Ask) -> Opened {
        let slot = {
            let mut slots = self.slots.lock().await;
            // A tunnel being opened is locked: it is in use.
            slots.retain(|other, s| {
                *other == id
                    || s.try_lock()
                        .map_or(true, |s| s.running.as_ref().is_some_and(|r| r.gate.idle() < IDLE))
            });
            if slots.len() >= MAX_TUNNELS && !slots.contains_key(&id) {
                return Opened::not(State::Full, Vec::new());
            }
            slots.entry(id).or_default().clone()
        };
        let mut slot = slot.lock().await;
        let wanted = mark(ask);
        if slot.mark != Some(wanted) || slot.exit_node != ask.exit_node {
            *slot = Slot {
                mark: Some(wanted),
                exit_node: ask.exit_node.clone(),
                ..Slot::default()
            };
        }
        let alive = slot
            .running
            .as_mut()
            .is_some_and(|r| matches!(r.program.try_wait(), Ok(None)));
        if !alive {
            if let (Some(at), Some((state, devices))) = (slot.not_before, &slot.last)
                && Instant::now() < at
            {
                return Opened::not(*state, devices.clone());
            }
            slot.running = None;
        }
        match ask.kind {
            Kind::Wireguard => self.wireguard(id, ask, &mut slot).await,
            Kind::Tailscale => self.tailscale(id, ask, &mut slot).await,
        }
    }

    /// Lets a program that works start again as often as a new one.
    fn up(slot: &mut Slot) -> Opened {
        (slot.failures, slot.not_before, slot.last) = (0, None, None);
        match &slot.running {
            Some(r) => {
                r.gate.touch();
                Opened {
                    state: State::Up,
                    port: r.port,
                    password: r.gate.password.expose().clone(),
                    devices: Vec::new(),
                }
            }
            None => Opened::not(State::Failed, Vec::new()),
        }
    }

    async fn serve(
        &self,
        program: Child,
        inner: SocketAddr,
        leads: Leads,
        socket: Option<PathBuf>,
    ) -> std::io::Result<Running> {
        let listener = TcpListener::bind((self.settings.host, 0)).await?;
        let port = listener.local_addr()?.port();
        let password = Secret::new(hex(&random_bytes::<24>()));
        let gate = Arc::new(Gate::new(inner, leads, password));
        Ok(Running {
            program,
            serving: tokio::spawn(gate.clone().serve(listener)),
            gate,
            port,
            socket,
        })
    }

    async fn wireguard(&self, id: Uuid, ask: &Ask, slot: &mut Slot) -> Opened {
        if slot.running.is_some() {
            return Self::up(slot);
        }
        let Ok(file) = wireguard::read(&ask.secret) else {
            return slot.failed(State::Login);
        };
        let Some(end) = resolved(&file.host, file.port).await else {
            return slot.failed(State::DeviceOff);
        };
        let started: std::io::Result<Option<Running>> = async {
            let inner = free_port().await?;
            let path = self.settings.run_dir.join(format!("{id}.conf"));
            private_file(&path, &file.written(end, inner)).await?;
            let mut program = command(&self.settings.wireproxy)
                .arg("-s")
                .arg("-c")
                .arg(&path)
                .spawn()?;
            let ready = answers(inner, &mut program).await;
            // Read once, at the start.
            let _ = tokio::fs::remove_file(&path).await;
            if !ready {
                return Ok(None);
            }
            self.serve(program, inner, Leads::Always, None).await.map(Some)
        }
        .await;
        self.started(slot, started)
    }

    fn started(&self, slot: &mut Slot, started: std::io::Result<Option<Running>>) -> Opened {
        match started {
            Ok(Some(r)) => {
                slot.running = Some(r);
                Self::up(slot)
            }
            Ok(None) => slot.failed(State::Failed),
            Err(error) => {
                tracing::warn!(%error, "a tunnel did not start");
                slot.failed(State::Failed)
            }
        }
    }

    async fn tailscale(&self, id: Uuid, ask: &Ask, slot: &mut Slot) -> Opened {
        // Still there, and still by the same device: the usual case.
        if let Some(r) = &slot.running {
            if r.gate.leads.now().await {
                return Self::up(slot);
            }
            let status = match &r.socket {
                Some(socket) => tailscale::status(socket).await.unwrap_or_default(),
                None => Status::default(),
            };
            if status.state == "Running" {
                r.gate.touch();
                return Opened::not(State::DeviceOff, status.devices);
            }
            slot.running = None;
        }
        let dir = self.settings.state_dir.join(id.to_string());
        let socket = self
            .settings
            .run_dir
            .join(format!("{}.sock", &id.simple().to_string()[20..]));
        match self.join(id, ask, &dir, &socket).await {
            Ok((program, inner, status)) => {
                let device = match &ask.exit_node {
                    Some(d) => status.devices.iter().find(|x| x.address == *d),
                    None => match status.devices.as_slice() {
                        [only] => Some(only),
                        _ => None,
                    },
                };
                let Some(device) = device.cloned() else {
                    let state = if ask.exit_node.is_some() {
                        State::DeviceOff
                    } else {
                        State::Choose
                    };
                    return slot.waits(state, status.devices);
                };
                if !self.go_out_by(&socket, &device.address).await {
                    return slot.waits(State::DeviceOff, status.devices);
                }
                let leads = Leads::By {
                    socket: socket.clone(),
                    device: device.address,
                };
                let running = self.serve(program, inner, leads, Some(socket)).await.map(Some);
                self.started(slot, running)
            }
            Err(state) => slot.failed(state),
        }
    }

    /// Starts `tailscaled` and joins the person's network with their key, or with the identity it was given.
    async fn join(
        &self,
        id: Uuid,
        ask: &Ask,
        dir: &FilePath,
        socket: &FilePath,
    ) -> Result<(Child, SocketAddr, Status), State> {
        let failed = |error: std::io::Error| {
            tracing::warn!(%error, "tailscaled did not start");
            State::Failed
        };
        // Another key is another account, perhaps: the identity of the one before goes away with it.
        let named = dir.join("key");
        let key = hex(&mark(ask));
        if tokio::fs::read_to_string(&named).await.ok().as_deref() != Some(key.as_str()) {
            let _ = tokio::fs::remove_dir_all(dir).await;
        }
        private_file(&named, &key).await.map_err(failed)?;
        let _ = tokio::fs::remove_file(socket).await;
        let inner = free_port().await.map_err(failed)?;
        let mut program = command(&self.settings.tailscaled)
            .env("TS_NO_LOGS_NO_SUPPORT", "true")
            .env("HOME", dir)
            .arg("--tun=userspace-networking")
            .arg("--port=0")
            .arg(format!("--statedir={}", dir.display()))
            .arg(format!("--state={}", dir.join("tailscaled.state").display()))
            .arg(format!("--socket={}", socket.display()))
            .arg(format!("--outbound-http-proxy-listen={inner}"))
            .spawn()
            .map_err(failed)?;
        if !answers(inner, &mut program).await {
            return Err(State::Failed);
        }
        let secret = self.settings.run_dir.join(format!("{id}.key"));
        private_file(&secret, ask.secret.trim()).await.map_err(failed)?;
        let mut up = command(&self.settings.tailscale);
        up.arg(format!("--socket={}", socket.display()))
            .args(["up", "--reset", "--hostname=bragnan", "--accept-dns=false"])
            // By a file: what is on a command line is seen by every program.
            .arg(format!("--auth-key=file:{}", secret.display()))
            .arg(format!("--timeout={}s", JOIN.as_secs()));
        if let Some(server) = &self.settings.login_server {
            up.arg(format!("--login-server={server}"));
        }
        let joined = timeout(JOIN + Duration::from_secs(5), up.status()).await;
        let _ = tokio::fs::remove_file(&secret).await;
        let status = tailscale::status(socket).await.unwrap_or_default();
        if status.needs_login() {
            return Err(State::Login);
        }
        if !matches!(joined, Ok(Ok(s)) if s.success()) || status.state != "Running" {
            return Err(State::Failed);
        }
        // The devices come a moment after the program is in.
        let until = Instant::now() + START;
        let mut status = status;
        while status.devices.is_empty() && Instant::now() < until {
            sleep(Duration::from_millis(500)).await;
            status = tailscale::status(socket).await.unwrap_or_default();
        }
        Ok((program, inner, status))
    }

    async fn go_out_by(&self, socket: &FilePath, device: &str) -> bool {
        let set = command(&self.settings.tailscale)
            .arg(format!("--socket={}", socket.display()))
            .args(["set", &format!("--exit-node={device}")])
            .status();
        if !matches!(timeout(START, set).await, Ok(Ok(s)) if s.success()) {
            return false;
        }
        let until = Instant::now() + START;
        while Instant::now() < until {
            if tailscale::status(socket)
                .await
                .is_some_and(|s| s.leads_out_by(device))
            {
                return true;
            }
            sleep(Duration::from_millis(300)).await;
        }
        false
    }

    /// Closes a tunnel and forgets the identity it had.
    pub async fn forget(&self, id: Uuid) {
        let slot = self.slots.lock().await.remove(&id);
        if let Some(slot) = slot {
            slot.lock().await.running = None;
        }
        let _ = tokio::fs::remove_dir_all(self.settings.state_dir.join(id.to_string())).await;
    }

    pub async fn count(&self) -> usize {
        self.slots.lock().await.len()
    }

    fn known(&self, headers: &HeaderMap) -> Result<(), StatusCode> {
        headers
            .get(header::AUTHORIZATION)
            .and_then(|v| v.to_str().ok()?.strip_prefix("Bearer "))
            .is_some_and(|t| ct_eq(t.trim().as_bytes(), self.settings.token.expose().as_bytes()))
            .then_some(())
            .ok_or(StatusCode::UNAUTHORIZED)
    }
}

pub fn router(service: Arc<Service>) -> Router {
    Router::new()
        .route("/healthz", get(|| async { "ok" }))
        .route("/v1/tunnels", get(count))
        .route("/v1/tunnels/{id}", put(open).delete(forget))
        .layer(axum::extract::DefaultBodyLimit::max(MAX_BODY))
        .with_state(service)
}

async fn open(
    Shared(s): Shared<Arc<Service>>,
    Path(id): Path<Uuid>,
    headers: HeaderMap,
    Json(ask): Json<Ask>,
) -> Result<Json<Opened>, StatusCode> {
    s.known(&headers)?;
    // To its end, even if who asked has left: the next request finds it open.
    tokio::spawn(async move { s.open(id, &ask).await })
        .await
        .map(Json)
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)
}

async fn forget(
    Shared(s): Shared<Arc<Service>>,
    Path(id): Path<Uuid>,
    headers: HeaderMap,
) -> Result<StatusCode, StatusCode> {
    s.known(&headers)?;
    s.forget(id).await;
    Ok(StatusCode::NO_CONTENT)
}

async fn count(
    Shared(s): Shared<Arc<Service>>,
    headers: HeaderMap,
) -> Result<Json<serde_json::Value>, StatusCode> {
    s.known(&headers)?;
    Ok(Json(
        serde_json::json!({ "open": s.count().await, "most": MAX_TUNNELS }),
    ))
}
