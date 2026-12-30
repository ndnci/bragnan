//! One run: a fresh hardened container, the program in, the results out, the container removed.

use std::net::IpAddr;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use bragnan_net::proxy::{self, Log, Rules};
use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use tokio::task::JoinHandle;

use crate::archive;
use crate::docker::{Demux, Docker, DockerError};
use crate::{
    DEFAULT_TIMEOUT, MAX_OUTPUT_BYTES, MAX_TIMEOUT, NetworkUse, Outcome, RunError, RunRequest, RunResult,
};

/// The label every sandbox container carries, to clean up after a crash.
pub const LABEL: &str = "bragnan.sandbox=run";
/// The unprivileged user of the runtime image (`nobody`).
const USER: &str = "65534:65534";
/// Time for the container to start, unpack and pack, beyond the program's own limit.
const GRACE: Duration = Duration::from_secs(20);

/// Limits and runtime of every run, from the controller's configuration.
#[derive(Debug, Clone)]
pub struct Settings {
    pub image: String,
    /// `Some("runsc")` for gVisor; `None` for the engine's default runtime.
    pub runtime: Option<String>,
    pub memory_bytes: i64,
    pub nano_cpus: i64,
    pub pids: i64,
    /// Size of `/work` (program, inputs, outputs).
    pub work_bytes: i64,
    /// Network for runs that ask for it, through the egress proxy; `None`: never.
    pub egress: Option<Egress>,
    /// Browser sessions (ADR-0028); `None`: not offered.
    pub browser: Option<Browser>,
    /// App builds (ADR-0032); `None`: not offered.
    pub builds: Option<Builds>,
    /// Workshops (ADR-0090); `None`: not offered.
    pub workshop: Option<crate::workshop::Workshop>,
}

/// The app build image and the room a Rust build needs.
#[derive(Debug, Clone)]
pub struct Builds {
    pub image: String,
    /// Whether the image is on this host: it is pulled when app builds are turned on.
    pub on_demand: std::sync::Arc<crate::images::OnDemandImage>,
    pub memory_bytes: i64,
    pub nano_cpus: i64,
    pub work_bytes: i64,
}

/// Processes and threads of cargo and rustc, and the files they keep open.
const BUILD_PIDS: i64 = 512;
const BUILD_FILES: i64 = 4096;

/// The browsers and what they need beyond a run.
#[derive(Debug, Clone)]
pub struct Browser {
    /// The image the sandbox was given: the complete browser, or somebody's own. Pulled when the browser is
    /// turned on.
    pub on_demand: Arc<crate::images::OnDemandImage>,
    /// Bragnan's other browsers, by their ID (ADR-0153). None beside somebody's own image.
    pub others: Vec<(String, Arc<crate::images::OnDemandImage>)>,
    /// The one for this server, when nobody chose.
    pub recommended: String,
    pub memory_bytes: i64,
}

impl Browser {
    /// The one that is asked for: what the sandbox was given when nothing is said, or when it is the only one.
    pub fn of(&self, engine: Option<&str>) -> Option<&Arc<crate::images::OnDemandImage>> {
        let id = match engine {
            Some(bragnan_core::browser_engines::AUTO) => self.recommended.as_str(),
            Some(id) => id,
            None => GIVEN,
        };
        if self.others.is_empty() || id == GIVEN {
            return Some(&self.on_demand);
        }
        self.others.iter().find(|(i, _)| i == id).map(|(_, image)| image)
    }

    /// Where each of Bragnan's own stands; nothing beside somebody's own image.
    pub fn states(&self) -> std::collections::BTreeMap<String, crate::images::ImageStatus> {
        let given = (!self.others.is_empty()).then(|| (GIVEN.to_owned(), self.on_demand.status()));
        self.others
            .iter()
            .map(|(id, i)| (id.clone(), i.status()))
            .chain(given)
            .collect()
    }
}

/// The browser whose image the sandbox is given.
pub(crate) const GIVEN: &str = "full";

/// Processes and threads Chromium starts, open files it keeps, and its shared memory.
const BROWSER_PIDS: i64 = 512;
const BROWSER_FILES: i64 = 4096;
const BROWSER_SHM: i64 = 256 << 20;
const BROWSER_TMP: i64 = 256 << 20;
/// Where the browser keeps what a person gives to its pages (ADR-0242); its driver bounds it.
const BROWSER_HANDED: &str = "/files";

/// How runs with network reach it (ADR-0026).
#[derive(Debug, Clone)]
pub struct Egress {
    pub rules: Arc<Rules>,
    /// The controller's own container (full ID) when it runs in one: it joins each run's network,
    /// which then has no gateway (the host is not reachable from it), and serves the proxy there.
    /// `None`: the proxy listens on the network's gateway address, on the host, which the run can
    /// then reach as well.
    pub container: Option<String>,
    /// Subnets of the networks of runs in progress: the controller's API refuses them.
    pub subnets: RunSubnets,
}

impl Egress {
    /// The rules of one run: the controller's, narrowed by the sites the instance allows.
    pub fn rules_for(&self, allow: Option<&[String]>) -> Result<Arc<Rules>, RunError> {
        let Some(sites) = allow else {
            return Ok(self.rules.clone());
        };
        let inner = Rules::from_sites(sites).map_err(|e| RunError::Invalid(format!("allowed sites: {e}")))?;
        let rules = self.rules.narrowed(inner);
        if rules.is_empty() {
            return Err(RunError::Invalid(
                "None of the sites this instance allows is allowed by the sandbox.".into(),
            ));
        }
        Ok(Arc::new(rules))
    }
}

/// Subnets of the networks of runs in progress.
#[derive(Debug, Clone, Default)]
pub struct RunSubnets(Arc<Mutex<Vec<(IpAddr, u8)>>>);

impl RunSubnets {
    fn add(&self, net: (IpAddr, u8)) {
        self.0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .push(net);
    }

    fn remove(&self, net: (IpAddr, u8)) {
        self.0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .retain(|n| *n != net);
    }

    /// Whether an address belongs to a run's network.
    pub fn contains(&self, ip: IpAddr) -> bool {
        self.0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .iter()
            .any(|(net, len)| in_subnet(ip, *net, *len))
    }
}

fn in_subnet(ip: IpAddr, net: IpAddr, len: u8) -> bool {
    match (ip.to_canonical(), net) {
        (IpAddr::V4(ip), IpAddr::V4(net)) if len <= 32 => {
            let mask = if len == 0 {
                0
            } else {
                u32::MAX << (32 - u32::from(len))
            };
            u32::from(ip) & mask == u32::from(net) & mask
        }
        (IpAddr::V6(ip), IpAddr::V6(net)) if len <= 128 => {
            let mask = if len == 0 {
                0
            } else {
                u128::MAX << (128 - u32::from(len))
            };
            u128::from(ip) & mask == u128::from(net) & mask
        }
        _ => false,
    }
}

fn parse_subnet(s: &str) -> Option<(IpAddr, u8)> {
    let (ip, len) = s.split_once('/')?;
    Some((ip.parse().ok()?, len.parse().ok()?))
}

/// A run's own network and its egress proxy.
pub(crate) struct RunNet {
    id: String,
    name: String,
    proxy_url: String,
    log: Log,
    task: JoinHandle<()>,
    joined: Option<String>,
    subnet: Option<(IpAddr, u8)>,
    subnets: RunSubnets,
}

impl Settings {
    /// Whether an address belongs to the network of a run or of a workshop in progress.
    pub fn from_a_run(&self, ip: IpAddr) -> bool {
        self.egress.as_ref().is_some_and(|e| e.subnets.contains(ip))
            || self
                .workshop
                .as_ref()
                .is_some_and(|w| w.registries.subnets.contains(ip))
    }

    /// The container of a run without network.
    pub fn spec(&self) -> Value {
        self.spec_for(None)
    }

    /// A session's container: the same, running `command` with extra environment variables
    /// (already checked) instead of the run entry point.
    pub(crate) fn session_spec(
        &self,
        net: Option<&RunNet>,
        command: &[String],
        env: &[(String, String)],
    ) -> Value {
        let mut spec = self.spec_for(net);
        spec["Entrypoint"] = json!(command);
        spec["Cmd"] = Value::Null;
        if let Some(list) = spec["Env"].as_array_mut() {
            list.extend(env.iter().map(|(k, v)| json!(format!("{k}={v}"))));
        }
        spec
    }

    /// A browser session: the browser image and its driver, hardened like a run, with room for
    /// Chromium (memory, processes, open files, shared memory, a larger `/tmp` for its profile).
    pub(crate) fn browser_spec(&self, image: &str, net: Option<&RunNet>, env: &[(String, String)]) -> Value {
        let mut spec = self.spec_for(net);
        let Some(b) = &self.browser else {
            return spec;
        };
        spec["Image"] = json!(image);
        spec["Entrypoint"] = Value::Null;
        spec["Cmd"] = Value::Null;
        spec["WorkingDir"] = json!("/tmp");
        // Files a person gives to a page: on the disk, since a film does not hold in memory. The volume has no name,
        // and goes with the container.
        spec["Volumes"] = json!({ BROWSER_HANDED: {} });
        spec["Labels"] = json!({ "bragnan.sandbox": "run", "bragnan.sandbox.kind": "browser" });
        if let Some(list) = spec["Env"].as_array_mut() {
            list.extend(env.iter().map(|(k, v)| json!(format!("{k}={v}"))));
        }
        let host = &mut spec["HostConfig"];
        host["Memory"] = json!(b.memory_bytes);
        host["MemorySwap"] = json!(b.memory_bytes);
        host["PidsLimit"] = json!(self.pids.max(BROWSER_PIDS));
        host["ShmSize"] = json!(BROWSER_SHM);
        host["Ulimits"] = json!([
            { "Name": "nofile", "Soft": BROWSER_FILES, "Hard": BROWSER_FILES },
            { "Name": "core", "Soft": 0, "Hard": 0 }
        ]);
        host["Tmpfs"]["/tmp"] = json!(format!("rw,nosuid,nodev,noexec,size={BROWSER_TMP},mode=1777"));
        spec
    }

    /// An app build: the build image, never any network, more memory and room in `/work`, which
    /// is executable (build tools and tests run from it).
    pub(crate) fn build_spec(&self) -> Value {
        let mut spec = self.spec_for(None);
        let Some(b) = &self.builds else {
            return spec;
        };
        spec["Image"] = json!(b.image);
        spec["Labels"] = json!({ "bragnan.sandbox": "run", "bragnan.sandbox.kind": "build" });
        let host = &mut spec["HostConfig"];
        host["Memory"] = json!(b.memory_bytes);
        host["MemorySwap"] = json!(b.memory_bytes);
        host["NanoCpus"] = json!(b.nano_cpus);
        host["PidsLimit"] = json!(self.pids.max(BUILD_PIDS));
        host["Ulimits"] = json!([
            { "Name": "nofile", "Soft": BUILD_FILES, "Hard": BUILD_FILES },
            { "Name": "core", "Soft": 0, "Hard": 0 }
        ]);
        host["Tmpfs"]["/work"] = json!(format!("rw,nosuid,nodev,exec,size={},mode=1777", b.work_bytes));
        spec
    }

    pub fn isolation(&self) -> &'static str {
        if self.runtime.as_deref() == Some("runsc") {
            "gvisor"
        } else {
            "container"
        }
    }

    /// The container: no capabilities, read-only root, unprivileged user, limits, and either no
    /// network or the run's own internal network with the proxy as the only way out.
    pub(crate) fn spec_for(&self, net: Option<&RunNet>) -> Value {
        let mut host = json!({
            "NetworkMode": net.map_or("none", |n| n.name.as_str()),
            "ReadonlyRootfs": true,
            "CapDrop": ["ALL"],
            "SecurityOpt": ["no-new-privileges:true"],
            "Privileged": false,
            "Memory": self.memory_bytes,
            "MemorySwap": self.memory_bytes,
            "NanoCpus": self.nano_cpus,
            "PidsLimit": self.pids,
            // Bragnan comes first when the processor or the memory runs short.
            "CpuShares": crate::fit::CPU_SHARES,
            "OomScoreAdj": crate::fit::OOM_SCORE,
            "Ulimits": [
                { "Name": "nofile", "Soft": 256, "Hard": 256 },
                { "Name": "core", "Soft": 0, "Hard": 0 }
            ],
            "Tmpfs": {
                "/work": format!("rw,nosuid,nodev,noexec,size={},mode=1777", self.work_bytes),
                "/tmp": "rw,nosuid,nodev,noexec,size=67108864,mode=1777"
            },
            "LogConfig": { "Type": "none" },
        });
        if let Some(rt) = &self.runtime {
            host["Runtime"] = json!(rt);
        }
        let mut env: Vec<String> = [
            "HOME=/tmp",
            "LANG=C.UTF-8",
            "PATH=/usr/local/bin:/usr/bin:/bin",
            "PYTHONDONTWRITEBYTECODE=1",
            "MPLCONFIGDIR=/tmp",
        ]
        .map(String::from)
        .into();
        if let Some(n) = net {
            // Names are resolved by the proxy; the run itself has no resolver to ask.
            host["Dns"] = json!(["127.0.0.1"]);
            for var in [
                "HTTP_PROXY",
                "HTTPS_PROXY",
                "http_proxy",
                "https_proxy",
                "npm_config_proxy",
                "npm_config_https_proxy",
            ] {
                env.push(format!("{var}={}", n.proxy_url));
            }
            env.extend([
                "NO_PROXY=".into(),
                "no_proxy=".into(),
                "NODE_USE_ENV_PROXY=1".into(),
                // Node.js 20's fetch ignores the variables above (runtime image).
                "NODE_OPTIONS=--require /usr/local/lib/bragnan/node-proxy.cjs".into(),
            ]);
        }
        json!({
            "Image": self.image,
            "Cmd": ["/usr/local/bin/bragnan-run"],
            "User": USER,
            "WorkingDir": "/work",
            "Env": env,
            "AttachStdin": true,
            "AttachStdout": true,
            "AttachStderr": true,
            "OpenStdin": true,
            "StdinOnce": true,
            "Tty": false,
            "NetworkDisabled": net.is_none(),
            "Labels": { "bragnan.sandbox": "run" },
            "HostConfig": host,
        })
    }
}

/// What the runtime image answers when its input did not arrive whole: the program never started.
const NO_INPUT: i64 = 71;
/// A container whose first process was killed (128 + SIGKILL).
const KILLED: i64 = 137;

/// How gVisor itself ends when a program takes every process its container may have: its own threads
/// count among them. It says nothing on the container's output.
const GVISOR_GONE: i64 = 2;

/// Runs a request to the end. The container is removed whatever happens.
pub async fn run(docker: &Docker, s: &Settings, req: &RunRequest) -> Result<RunResult, RunError> {
    match attempt(docker, s, req).await? {
        Attempt::Ran(result) => Ok(*result),
        // Seen once on a loaded server. Nothing ran, so nothing can be done twice.
        Attempt::NeverStarted => {
            tracing::warn!("the input of a sandbox run was lost: running it again");
            match attempt(docker, s, req).await? {
                Attempt::Ran(result) => Ok(*result),
                Attempt::NeverStarted => Err(RunError::Failed),
            }
        }
    }
}

impl Settings {
    /// The images pulled on demand.
    pub fn images(&self) -> impl Iterator<Item = &Arc<crate::images::OnDemandImage>> {
        let browsers = self.browser.iter().flat_map(|b| b.others.iter().map(|(_, i)| i));
        [
            self.browser.as_ref().map(|b| &b.on_demand),
            self.builds.as_ref().map(|b| &b.on_demand),
            self.workshop.as_ref().map(|w| &w.on_demand),
        ]
        .into_iter()
        .flatten()
        .chain(browsers)
    }
}

enum Attempt {
    Ran(Box<RunResult>),
    NeverStarted,
}

async fn attempt(docker: &Docker, s: &Settings, req: &RunRequest) -> Result<Attempt, RunError> {
    let timeout = req.timeout_secs.unwrap_or(DEFAULT_TIMEOUT).clamp(1, MAX_TIMEOUT);
    let input = archive::input(req, timeout)?;
    let name = format!("bragnan-sbx-{}", uuid::Uuid::now_v7().simple());
    let build = req.language == crate::Language::App;
    if build {
        match &s.builds {
            None => return Err(RunError::Invalid("This sandbox does not build apps.".into())),
            Some(b) => {
                if let Some(why) = b.on_demand.missing("The app build image", "apps in Rust") {
                    return Err(RunError::Invalid(why));
                }
            }
        }
    }
    if build && req.network {
        return Err(RunError::Invalid("App builds never have network access.".into()));
    }
    let net = match (req.network, &s.egress) {
        (false, _) => None,
        (true, None) => return Err(RunError::Invalid("This sandbox has no network access.".into())),
        (true, Some(egress)) => {
            let rules = egress.rules_for(req.allow.as_deref())?;
            Some(open_network(docker, egress, rules, req.out.clone(), &name).await?)
        }
    };
    let spec = if build {
        s.build_spec()
    } else {
        s.spec_for(net.as_ref())
    };
    let id = match docker.create(&name, &spec).await {
        Ok(id) => id,
        Err(e) => {
            if let Some(n) = net {
                close_network(docker, n).await;
            }
            return Err(refused("sandbox container not created")(e));
        }
    };
    let started = Instant::now();
    let outcome = drive(docker, &id, input, Duration::from_secs(timeout.into())).await;
    if let Err(e) = docker.remove(&id).await {
        tracing::warn!(error = %e, container = %id, "sandbox container not removed (cleaned at restart)");
    }
    let network = match net {
        Some(n) => close_network(docker, n).await,
        None => Vec::new(),
    };
    let (demux, finished, status) = outcome?;
    let duration_ms = started.elapsed().as_millis() as u64;

    if let Some((outcome, exit_code)) =
        cut_short(finished, demux.stdout.is_empty(), demux.stderr.is_empty(), status)
    {
        return Ok(Attempt::Ran(Box::new(RunResult {
            outcome,
            exit_code,
            stdout: String::new(),
            stderr: String::new(),
            stdout_truncated: false,
            stderr_truncated: false,
            files: Vec::new(),
            duration_ms,
            isolation: s.isolation().into(),
            network,
        })));
    }
    if demux.stdout.is_empty() && status == Some(NO_INPUT) {
        return Ok(Attempt::NeverStarted);
    }
    if demux.overflow || demux.stdout.is_empty() {
        // No results archive: the runtime itself failed (bad image, nothing written).
        tracing::warn!(
            ?status,
            diagnostic = %String::from_utf8_lossy(&demux.stderr).chars().take(300).collect::<String>(),
            "sandbox run produced no results"
        );
        return Err(RunError::Failed);
    }
    let r = archive::results(&demux.stdout)?;
    let (outcome, exit_code) = match r.exit {
        Some(124) => (Outcome::TimedOut, None),
        Some(137) => (Outcome::Killed, Some(137)),
        Some(code) => (Outcome::Exited, Some(code)),
        None => (Outcome::Killed, None),
    };
    Ok(Attempt::Ran(Box::new(RunResult {
        outcome,
        exit_code,
        stdout: String::from_utf8_lossy(&r.stdout).into_owned(),
        stderr: String::from_utf8_lossy(&r.stderr).into_owned(),
        stdout_truncated: r.stdout_truncated,
        stderr_truncated: r.stderr_truncated,
        files: r.files,
        duration_ms,
        isolation: s.isolation().into(),
        network,
    })))
}

/// How a run ended when its launcher could not say it: past the time limit, or killed with its
/// program. Out of memory, the system picks what to kill in the container, and that is sometimes
/// the launcher: the person is told the program was killed, not that the sandbox is broken. The
/// launcher never ends without a word on either output, so gVisor's own end is told from its errors.
fn cut_short(
    finished: bool,
    no_results: bool,
    no_words: bool,
    status: Option<i64>,
) -> Option<(Outcome, Option<i32>)> {
    match status {
        _ if !finished => Some((Outcome::TimedOut, None)),
        Some(KILLED) if no_results => Some((Outcome::Killed, Some(137))),
        Some(GVISOR_GONE) if no_results && no_words => Some((Outcome::Killed, None)),
        _ => None,
    }
}

/// What a failure of the engine is for who asked. A sandbox that is off said why when it turned
/// itself off: it is not written again at every request.
pub(crate) fn refused(what: &'static str) -> impl Fn(DockerError) -> RunError {
    move |e| {
        if let DockerError::Off(_) = e {
            tracing::debug!("{what}: the sandbox is off");
            return RunError::NotStarted;
        }
        tracing::error!(error = %e, "{what}");
        RunError::Failed
    }
}

/// Listens on an address of a run's network. When the controller is not a container of that network, the
/// address is the host's own, which Podman gives it only once the first container is there: `early`
/// listens before that.
fn listen(ip: IpAddr, early: bool) -> std::io::Result<TcpListener> {
    let socket = match ip {
        IpAddr::V4(_) => tokio::net::TcpSocket::new_v4()?,
        IpAddr::V6(_) => tokio::net::TcpSocket::new_v6()?,
    };
    #[cfg(target_os = "linux")]
    if early && ip.is_ipv4() {
        rustix::net::sockopt::set_ip_freebind(&socket, true)?;
    }
    #[cfg(not(target_os = "linux"))]
    let _ = early;
    socket.bind((ip, 0).into())?;
    socket.listen(1024)
}

/// Creates the run's internal network and starts its egress proxy on an address of that network
/// the controller owns.
pub(crate) async fn open_network(
    docker: &Docker,
    egress: &Egress,
    rules: Arc<Rules>,
    out: Option<bragnan_net::way_out::Written>,
    name: &str,
) -> Result<RunNet, RunError> {
    let out = out
        .map(bragnan_net::way_out::Out::try_from)
        .transpose()
        .map_err(|_| RunError::Invalid("This way out cannot be used.".into()))?
        .map(Arc::new);
    let id = docker
        .create_network(
            name,
            &json!({ "bragnan.sandbox": "run" }),
            egress.container.is_none(),
        )
        .await
        .map_err(refused("sandbox network not created"))?;
    let mut joined = None;
    let mut subnet = None;
    let bound: Result<TcpListener, RunError> = async {
        if let Some(me) = &egress.container {
            docker
                .connect_network(&id, me)
                .await
                .map_err(refused("sandbox network not joined"))?;
            joined = Some(me.clone());
        }
        let v = docker
            .inspect_network(&id)
            .await
            .map_err(refused("sandbox network not inspected"))?;
        subnet = v["IPAM"]["Config"][0]["Subnet"].as_str().and_then(parse_subnet);
        if let Some(s) = subnet {
            egress.subnets.add(s);
        }
        let ip = match &egress.container {
            None => v["IPAM"]["Config"][0]["Gateway"]
                .as_str()
                .and_then(|g| g.parse::<IpAddr>().ok()),
            Some(me) => v["Containers"][me.as_str()]["IPv4Address"]
                .as_str()
                .and_then(|a| a.split('/').next())
                .and_then(|a| a.parse::<IpAddr>().ok()),
        };
        let ip = ip.ok_or_else(|| {
            tracing::error!("sandbox network: no address for the proxy");
            RunError::Failed
        })?;
        listen(ip, joined.is_none()).map_err(|e| {
            tracing::error!(error = %e, "sandbox network: the proxy cannot listen");
            RunError::Failed
        })
    }
    .await;
    let listener = match bound {
        Ok(l) => l,
        Err(e) => {
            if let Some(me) = &joined {
                let _ = docker.disconnect_network(&id, me).await;
            }
            let _ = docker.remove_network(&id).await;
            if let Some(s) = subnet {
                egress.subnets.remove(s);
            }
            return Err(e);
        }
    };
    let proxy_url = match listener.local_addr() {
        Ok(a) => format!("http://{a}"),
        Err(_) => return Err(RunError::Failed),
    };
    let log = Log::default();
    let service = proxy::Service {
        rules,
        out,
        login: None,
        log: Some(log.clone()),
    };
    let task = tokio::spawn(proxy::serve_by(listener, service));
    Ok(RunNet {
        id,
        name: name.to_owned(),
        proxy_url,
        log,
        task,
        joined,
        subnet,
        subnets: egress.subnets.clone(),
    })
}

/// Stops the proxy, removes the network (after the container) and returns what the run asked for.
pub(crate) async fn close_network(docker: &Docker, n: RunNet) -> Vec<NetworkUse> {
    n.task.abort();
    let _ = n.task.await;
    if let Some(me) = &n.joined {
        let _ = docker.disconnect_network(&n.id, me).await;
    }
    if let Err(e) = docker.remove_network(&n.id).await {
        tracing::warn!(error = %e, network = %n.id, "sandbox network not removed (cleaned at restart)");
    }
    if let Some(s) = n.subnet {
        n.subnets.remove(s);
    }
    let log = n.log.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    log.iter()
        .map(|d| NetworkUse {
            host: d.host.clone(),
            port: d.port,
            refused: d.refused.map(|r| r.as_str().to_owned()),
            sent: d.sent,
            received: d.received,
        })
        .collect()
}

/// Attaches, starts, sends the input, collects the output until the container stops or the
/// deadline passes (then kills it). Returns the output, whether it finished in time, and the
/// status the container ended with.
async fn drive(
    docker: &Docker,
    id: &str,
    input: Vec<u8>,
    limit: Duration,
) -> Result<(Demux, bool, Option<i64>), RunError> {
    let failed = |e: crate::docker::DockerError| {
        tracing::error!(error = %e, "sandbox run failed");
        RunError::Failed
    };
    let stream = docker.attach(id).await.map_err(failed)?;
    docker.start(id).await.map_err(|e| {
        tracing::error!(error = %e, "sandbox container not started");
        RunError::NotStarted
    })?;
    let (mut rd, mut wr) = stream.into_split();
    let deadline = limit + GRACE;

    let writer = async move {
        // The program never reads standard input: once the archive is in, it is closed.
        let sent = wr.write_all(&input).await;
        let _ = wr.shutdown().await;
        sent
    };
    let reader = async {
        let mut demux = Demux::default();
        let mut buf = vec![0u8; 64 * 1024];
        // The archive holds at most the work directory; anything bigger is not ours to read.
        let cap = MAX_OUTPUT_BYTES + 4 * crate::MAX_STREAM + 64 * 1024 * 1024;
        loop {
            match rd.read(&mut buf).await {
                Ok(0) | Err(_) => break,
                Ok(n) => demux.feed(&buf[..n], cap, 16 * 1024),
            }
            if demux.overflow {
                break;
            }
        }
        demux
    };
    let both = async {
        let (sent, demux) = tokio::join!(writer, reader);
        if sent.is_err() {
            tracing::warn!("sandbox input not fully written (the program may have ended early)");
        }
        demux
    };
    match tokio::time::timeout(deadline, both).await {
        Ok(demux) => {
            // The streams closed: the container has stopped or is about to.
            let status = docker.wait(id, Duration::from_secs(10)).await.ok();
            Ok((demux, true, status))
        }
        Err(_) => {
            let _ = docker.kill(id).await;
            Ok((Demux::default(), false, None))
        }
    }
}

/// Removes containers and networks left by a previous controller (crash, restart).
pub async fn clean_leftovers(docker: &Docker, me: Option<&str>) {
    match docker.labeled(LABEL).await {
        Ok(ids) => {
            for id in ids {
                let _ = docker.remove(&id).await;
            }
        }
        Err(e) => tracing::warn!(error = %e, "could not list leftover sandbox containers"),
    }
    match docker.labeled_networks(LABEL).await {
        Ok(ids) => {
            for id in ids {
                if let Some(me) = me {
                    let _ = docker.disconnect_network(&id, me).await;
                }
                let _ = docker.remove_network(&id).await;
            }
        }
        Err(e) => tracing::warn!(error = %e, "could not list leftover sandbox networks"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_launcher_killed_with_its_program_is_not_a_broken_sandbox() {
        assert_eq!(
            cut_short(true, true, false, Some(137)),
            Some((Outcome::Killed, Some(137)))
        );
        // It wrote its results first: they say how the program ended.
        assert_eq!(cut_short(true, false, true, Some(137)), None);
        // gVisor without a process left for itself, and a launcher that failed and said so.
        assert_eq!(
            cut_short(true, true, true, Some(2)),
            Some((Outcome::Killed, None))
        );
        assert_eq!(cut_short(true, true, false, Some(2)), None);
        assert_eq!(
            cut_short(false, true, true, None),
            Some((Outcome::TimedOut, None))
        );
        // Nothing written for another reason: the runtime failed.
        assert_eq!(cut_short(true, true, true, Some(1)), None);
        assert_eq!(cut_short(true, true, true, Some(NO_INPUT)), None);
    }

    #[test]
    fn containers_are_locked_down() {
        let s = Settings {
            image: "runtime:test".into(),
            runtime: Some("runsc".into()),
            memory_bytes: 512 << 20,
            nano_cpus: 1_000_000_000,
            pids: 128,
            work_bytes: 256 << 20,
            egress: None,
            browser: None,
            builds: None,
            workshop: None,
        };
        let spec = s.spec();
        let h = &spec["HostConfig"];
        assert_eq!(h["NetworkMode"], "none");
        assert_eq!(h["ReadonlyRootfs"], true);
        assert_eq!(h["CapDrop"], json!(["ALL"]));
        assert_eq!(h["Privileged"], false);
        assert_eq!(h["Runtime"], "runsc");
        assert_eq!(h["MemorySwap"], h["Memory"]);
        assert!(h["CpuShares"].as_i64().unwrap_or(1024) < 1024);
        assert!(h["OomScoreAdj"].as_i64().unwrap_or_default() > 0);
        assert!(h.get("Binds").is_none() && h.get("Mounts").is_none());
        assert_eq!(spec["User"], USER);
        assert_eq!(spec["NetworkDisabled"], true);
        assert_eq!(s.isolation(), "gvisor");
        let plain = Settings { runtime: None, ..s };
        assert!(plain.spec()["HostConfig"].get("Dns").is_none());
        assert!(plain.spec()["HostConfig"].get("Runtime").is_none());
        assert_eq!(plain.isolation(), "container");

        // A browser session: its image and room for Chromium, locked down the same way.
        let with_browser = Settings {
            browser: Some(Browser {
                on_demand: std::sync::Arc::new(crate::images::OnDemandImage::with_state(
                    "browser:test".into(),
                    crate::images::ImageState::Ready,
                )),
                others: Vec::new(),
                recommended: String::new(),
                memory_bytes: 1536 << 20,
            }),
            ..plain
        };
        let spec = with_browser.browser_spec("browser:test", None, &[]);
        let h = &spec["HostConfig"];
        assert_eq!(spec["Image"], "browser:test");
        assert_eq!(spec["Entrypoint"], Value::Null);
        assert_eq!(spec["User"], USER);
        assert_eq!(h["Memory"], json!(1536_i64 << 20));
        assert_eq!(h["MemorySwap"], h["Memory"]);
        assert_eq!(h["ReadonlyRootfs"], true);
        assert_eq!(h["CapDrop"], json!(["ALL"]));
        assert_eq!(h["NetworkMode"], "none");
        assert_eq!(h["PidsLimit"], json!(BROWSER_PIDS));
        assert_eq!(h["ShmSize"], json!(BROWSER_SHM));
        // One volume of its own without a name, and nothing of the host.
        assert_eq!(spec["Volumes"], json!({ "/files": {} }));
        assert!(h.get("Binds").is_none() && h.get("Mounts").is_none());
        assert!(h["Tmpfs"]["/tmp"].as_str().unwrap_or_default().contains("noexec"));
        assert_eq!(spec["Labels"]["bragnan.sandbox"], "run");

        // An app build: its image, more room, an executable /work, and never a network.
        let with_builds = Settings {
            builds: Some(Builds {
                image: "build:test".into(),
                on_demand: std::sync::Arc::new(crate::images::OnDemandImage::with_state(
                    "build:test".into(),
                    crate::images::ImageState::Ready,
                )),
                memory_bytes: 2048 << 20,
                nano_cpus: 2_000_000_000,
                work_bytes: 1024 << 20,
            }),
            ..with_browser
        };
        let spec = with_builds.build_spec();
        let h = &spec["HostConfig"];
        assert_eq!(spec["Image"], "build:test");
        assert_eq!(spec["User"], USER);
        assert_eq!(spec["NetworkDisabled"], true);
        assert_eq!(h["NetworkMode"], "none");
        assert_eq!(h["Memory"], json!(2048_i64 << 20));
        assert_eq!(h["MemorySwap"], h["Memory"]);
        assert_eq!(h["ReadonlyRootfs"], true);
        assert_eq!(h["CapDrop"], json!(["ALL"]));
        let work = h["Tmpfs"]["/work"].as_str().unwrap_or_default();
        assert!(work.contains(",exec,") && work.contains("nosuid"));
        assert!(h["Tmpfs"]["/tmp"].as_str().unwrap_or_default().contains("noexec"));
        assert_eq!(spec["Labels"]["bragnan.sandbox.kind"], "build");
    }

    #[test]
    fn run_networks_are_recognised() {
        let subnets = RunSubnets::default();
        let net = parse_subnet("172.20.0.0/16").unwrap_or_else(|| panic!("subnet"));
        subnets.add(net);
        let ip = |s: &str| s.parse::<IpAddr>().unwrap_or_else(|_| panic!("{s}"));
        assert!(subnets.contains(ip("172.20.3.4")));
        assert!(subnets.contains(ip("::ffff:172.20.0.9")));
        assert!(!subnets.contains(ip("172.21.0.1")));
        assert!(!subnets.contains(ip("10.0.0.1")));
        subnets.remove(net);
        assert!(!subnets.contains(ip("172.20.3.4")));
        assert!(in_subnet(ip("fd00::5"), ip("fd00::"), 64));
        assert!(parse_subnet("nonsense").is_none());
    }
}
