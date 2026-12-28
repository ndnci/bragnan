//! Workshops (ADR-0090): a home directory that stays, for the software a person's assistant
//! installs, and the hardened containers that come and go around it.
//!
//! A workshop is named by a UUID, and everything else is decided here: the image, the command (the
//! driver of the image), the volume and its name, the limits. A caller opens it without network,
//! with the package registries only, or with the sites the instance allows; opening it another way
//! closes the container first, so that a process left without network never gains it.
//!
//! A second container, without network and with the home read-only, measures it every few seconds
//! for as long as it is open. Volumes have no quota on common file systems: a workshop over its
//! limit, or a disk nearly full, stops the workshop. The program of an automation (ADR-0234) is opened the
//! same way with a home of its own, and reads the software of its person's workshop without being able to
//! change it: their work there is never stopped nor touched. Snapshots live in a second volume that the
//! workshop's own container never sees.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex as StdMutex, PoisonError};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tokio::io::AsyncReadExt;
use tokio::net::UnixStream;
use tokio::sync::{Mutex, oneshot};
use tokio::task::JoinHandle;
use uuid::Uuid;

use crate::RunError;
use crate::docker::{Demux, Docker, DockerError};
use crate::images::OnDemandImage;
use crate::kits;
use crate::limits::Places;
use crate::runner::{self, Egress, Settings};
use crate::session::{IDLE_WORKSHOP, Launch, MAX_LIFE_WORKSHOP, Sessions};

/// Snapshots kept for each workshop.
pub const SNAPSHOTS: usize = 3;
/// How long the first measure may take (a large home, a cold disk).
const FIRST_MEASURE: Duration = Duration::from_secs(60);
/// How long an archive of the home may take to write or to unpack.
const KEEP_TIMEOUT: Duration = Duration::from_secs(600);
/// What a workshop already over its limit may still write, to be able to clean itself up.
const SLACK: u64 = 16 << 20;
/// How much the program of an automation may keep, at most.
pub const PROGRAM_HOME: u64 = 1 << 30;
/// Where the program of an automation has its own home, beside the workshop it reads.
const OWN: &str = "/home/automation";
/// Processes and open files of a workshop, its container's `/tmp`, and the memory of the helpers.
const PIDS: i64 = 512;
const FILES: i64 = 8192;
const TMP: i64 = 256 << 20;
const KEEPER_MEMORY: i64 = 256 << 20;

/// The workshop image and its limits, from the controller's configuration.
#[derive(Debug, Clone)]
pub struct Workshop {
    pub image: String,
    /// Whether the image is on this host: it is pulled when the workshop is turned on.
    pub on_demand: Arc<OnDemandImage>,
    pub memory_bytes: i64,
    pub nano_cpus: i64,
    /// How much a home may hold.
    pub home_bytes: u64,
    /// The free space of the disk under which no workshop runs.
    pub keep_free_bytes: u64,
    /// The way to the package registries, for installations.
    pub registries: Egress,
}

/// What a workshop may reach while it is open.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Reach {
    /// Nothing at all.
    #[default]
    Nothing,
    /// The package registries of the controller.
    Registries,
    /// The sites runs with network may reach.
    Sites,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OpenRequest {
    #[serde(default)]
    pub reach: Reach,
    /// With [`Reach::Sites`], the sites the instance allows, as for a run.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub allow: Option<Vec<String>>,
    /// With [`Reach::Sites`], the way out everything goes by (ADR-0137). Nothing goes directly in its place.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub out: Option<bragnan_net::way_out::Written>,
    /// The folders of the instance's kits to see, read-only (ADR-0100).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub kits: Vec<String>,
    /// The home opened is that of an automation's program, which sees the software of this workshop, read-only.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub software_of: Option<Uuid>,
}

impl OpenRequest {
    /// What this home may hold.
    fn limit(&self, w: &Workshop) -> u64 {
        match self.software_of {
            Some(_) => w.home_bytes.min(PROGRAM_HOME),
            None => w.home_bytes,
        }
    }
}

/// An archive of the home.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Snapshot {
    pub name: String,
    pub bytes: u64,
}

/// What a workshop holds.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Usage {
    pub used_bytes: u64,
    pub limit_bytes: u64,
    /// Newest first.
    pub snapshots: Vec<Snapshot>,
}

/// A snapshot's name: letters, digits and dashes, given by the caller and sorted by name.
pub fn valid_snapshot(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 64
        && !name.starts_with('-')
        && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
}

fn home(id: Uuid) -> String {
    format!("bragnan-workshop-{}", id.simple())
}

fn snapshots(id: Uuid) -> String {
    format!("bragnan-workshop-{}-snapshots", id.simple())
}

/// A volume of a workshop in a container.
fn mount(volume: &str, target: &str, read_only: bool) -> Value {
    json!({ "Type": "volume", "Source": volume, "Target": target, "ReadOnly": read_only })
}

impl Settings {
    /// The container of an open workshop: locked down like a run, but for its home, a volume whose
    /// files can be executed, and the room software needs.
    pub(crate) fn workshop_spec(
        &self,
        w: &Workshop,
        net: Option<&runner::RunNet>,
        id: Uuid,
        req: &OpenRequest,
    ) -> Value {
        let kits = &req.kits;
        let mut spec = self.spec_for(net);
        spec["Image"] = json!(w.image);
        spec["Entrypoint"] = Value::Null;
        spec["Cmd"] = Value::Null;
        spec["WorkingDir"] = json!(if req.software_of.is_some() {
            OWN
        } else {
            "/home/workshop"
        });
        spec["Labels"] = json!({ "bragnan.sandbox": "run", "bragnan.sandbox.kind": "workshop" });
        if let Some(env) = spec["Env"].as_array_mut() {
            // Node.js of this image reads the proxy variables by itself.
            env.retain(|v| !v.as_str().unwrap_or_default().starts_with("NODE_OPTIONS="));
            if !kits.is_empty() {
                env.push(json!(format!("BRAGNAN_KITS={}", kits.join(":"))));
            }
            if req.software_of.is_some() {
                env.push(json!(format!("BRAGNAN_OWN_HOME={OWN}")));
            }
        }
        let host = &mut spec["HostConfig"];
        host["Memory"] = json!(w.memory_bytes);
        host["MemorySwap"] = json!(w.memory_bytes);
        host["NanoCpus"] = json!(w.nano_cpus);
        host["PidsLimit"] = json!(PIDS);
        host["Ulimits"] = json!([
            { "Name": "nofile", "Soft": FILES, "Hard": FILES },
            { "Name": "core", "Soft": 0, "Hard": 0 }
        ]);
        host["Tmpfs"] = json!({ "/tmp": format!("rw,nosuid,nodev,exec,size={TMP},mode=1777") });
        let mut mounts = match req.software_of {
            Some(of) => vec![
                mount(&home(of), "/home/workshop", true),
                mount(&home(id), OWN, false),
            ],
            None => vec![mount(&home(id), "/home/workshop", false)],
        };
        if !kits.is_empty() {
            mounts.push(mount(kits::VOLUME, kits::MOUNT, true));
        }
        host["Mounts"] = json!(mounts);
        spec
    }

    /// A container of the controller's own next to a workshop: measures, snapshots, restores.
    fn keeper_spec(&self, w: &Workshop, args: &[&str], mounts: Value) -> Value {
        let mut spec = self.spec_for(None);
        spec["Image"] = json!(w.image);
        spec["Entrypoint"] = json!(["/usr/local/bin/bragnan-workshop-keep"]);
        spec["Cmd"] = json!(args);
        spec["WorkingDir"] = json!("/");
        spec["Labels"] = json!({ "bragnan.sandbox": "run", "bragnan.sandbox.kind": "keeper" });
        let host = &mut spec["HostConfig"];
        host["Memory"] = json!(KEEPER_MEMORY);
        host["MemorySwap"] = json!(KEEPER_MEMORY);
        host["Tmpfs"] = json!({ "/tmp": "rw,nosuid,nodev,noexec,size=16777216,mode=1777" });
        host["Mounts"] = mounts;
        spec
    }
}

/// An open workshop.
struct Open {
    session: String,
    reach: Reach,
    allow: Option<Vec<String>>,
    kits: Vec<String>,
    software_of: Option<Uuid>,
    limit: u64,
    meter: Meter,
}

/// What the measures of an open workshop said.
#[derive(Default)]
struct Seen {
    used: AtomicU64,
    /// It was stopped because the server's disk ran low.
    low: AtomicBool,
}

/// The container that measures an open workshop, and the task that reads it.
struct Meter {
    container: String,
    task: JoinHandle<()>,
    seen: Arc<Seen>,
    /// When it was opened, in seconds.
    since: u64,
}

/// The workshops of one controller.
pub struct Workshops {
    /// One lock per workshop: opening, saving and restoring never overlap.
    open: StdMutex<HashMap<Uuid, Arc<Mutex<Option<Open>>>>>,
    /// Open workshops have their own places: one left open never keeps a run waiting.
    pub(crate) places: Places,
}

impl Workshops {
    pub fn new(places: usize) -> Self {
        Workshops {
            open: StdMutex::default(),
            places: Places::new(places),
        }
    }

    fn slot(&self, id: Uuid) -> Arc<Mutex<Option<Open>>> {
        self.open
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .entry(id)
            .or_default()
            .clone()
    }

    /// Opens a workshop and returns its session: the one already open when it reaches the same
    /// places. The home is created the first time.
    pub async fn open(
        &self,
        docker: &Docker,
        settings: &Settings,
        sessions: &Sessions,
        id: Uuid,
        req: &OpenRequest,
        wait: Duration,
    ) -> Result<String, RunError> {
        let w = ready(settings)?;
        if req.kits.len() > 30 || !req.kits.iter().all(|k| kits::valid_folder(k)) {
            return Err(RunError::Invalid("The kits asked for are not valid.".into()));
        }
        if req.software_of == Some(id) {
            return Err(RunError::Invalid("A program has a home of its own.".into()));
        }
        let slot = self.slot(id);
        let mut slot = slot.lock().await;
        if let Some(o) = slot.as_ref()
            && o.reach == req.reach
            && o.allow == req.allow
            && o.kits == req.kits
            && o.software_of == req.software_of
            && sessions.renew(&o.session)
        {
            return Ok(o.session.clone());
        }
        self.finish(docker, settings, sessions, id, slot.take()).await;

        let permit = tokio::time::timeout(wait, self.places.semaphore().clone().acquire_owned())
            .await
            .map_err(|_| RunError::Busy)?
            .map_err(|_| RunError::Busy)?;
        for home in [Some(id), req.software_of].into_iter().flatten().map(home) {
            docker
                .create_volume(&home, &json!({ "bragnan.sandbox": "workshop" }))
                .await
                .map_err(failed("workshop: home not created"))?;
        }
        if !req.kits.is_empty() {
            docker
                .create_volume(kits::VOLUME, &json!({ "bragnan.sandbox": "kits" }))
                .await
                .map_err(failed("workshop: kits volume not created"))?;
        }
        let session = Uuid::new_v4().simple().to_string();
        let name = format!("bragnan-sbx-{session}");
        let net = match req.reach {
            Reach::Nothing => None,
            Reach::Registries => Some(
                runner::open_network(docker, &w.registries, w.registries.rules.clone(), None, &name).await?,
            ),
            Reach::Sites => {
                let egress = settings
                    .egress
                    .as_ref()
                    .ok_or_else(|| RunError::Invalid("This sandbox has no network access.".into()))?;
                let rules = egress.rules_for(req.allow.as_deref())?;
                Some(runner::open_network(docker, egress, rules, req.out.clone(), &name).await?)
            }
        };
        let spec = settings.workshop_spec(w, net.as_ref(), id, req);
        let container = sessions
            .launch(
                docker,
                Launch {
                    id: session.clone(),
                    name,
                    spec,
                    net,
                    permit,
                    idle: IDLE_WORKSHOP,
                    max_life: MAX_LIFE_WORKSHOP,
                },
            )
            .await?;
        let limit = req.limit(w);
        let meter = match self.measure(docker, settings, w, id, container, limit).await {
            Ok(m) => m,
            Err(e) => {
                let _ = sessions.close(docker, &session).await;
                return Err(e);
            }
        };
        *slot = Some(Open {
            session: session.clone(),
            reach: req.reach,
            allow: req.allow.clone(),
            kits: req.kits.clone(),
            software_of: req.software_of,
            limit,
            meter,
        });
        Ok(session)
    }

    /// Starts measuring the home. Returns after the first measure; from then on, a home that
    /// grows past its limit, or a disk nearly full, stops the workshop's container.
    async fn measure(
        &self,
        docker: &Docker,
        settings: &Settings,
        w: &Workshop,
        id: Uuid,
        container: String,
        limit: u64,
    ) -> Result<Meter, RunError> {
        let spec = settings.keeper_spec(w, &["watch"], json!([mount(&home(id), "/home/workshop", false)]));
        let name = format!("bragnan-sbx-{}", Uuid::new_v4().simple());
        let (keeper, stream) = start(docker, &name, &spec).await?;
        let seen = Arc::new(Seen::default());
        let (first, measured) = oneshot::channel();
        let task = tokio::spawn(watch(
            docker.clone(),
            container,
            stream,
            limit,
            w.keep_free_bytes,
            seen.clone(),
            first,
        ));
        let meter = Meter {
            container: keeper,
            task,
            seen,
            since: std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.as_secs()),
        };
        match tokio::time::timeout(FIRST_MEASURE, measured).await {
            Ok(Ok(free)) if free >= w.keep_free_bytes => Ok(meter),
            Ok(Ok(_)) => {
                stop_meter(docker, meter).await;
                Err(RunError::Invalid(
                    "The server's disk is nearly full: no workshop can be opened until an administrator \
                     frees some space."
                        .into(),
                ))
            }
            _ => {
                tracing::error!("the home of a workshop could not be measured");
                stop_meter(docker, meter).await;
                Err(RunError::Failed)
            }
        }
    }

    /// What the workshop holds. Never creates it.
    pub async fn usage(&self, docker: &Docker, settings: &Settings, id: Uuid) -> Result<Usage, RunError> {
        let w = ready(settings)?;
        let mut usage = Usage {
            limit_bytes: w.home_bytes,
            ..Usage::default()
        };
        if !docker
            .volume_exists(&home(id))
            .await
            .map_err(failed("workshop: home not found"))?
        {
            return Ok(usage);
        }
        let out = self.keep(docker, settings, w, id, &["measure"]).await?;
        let mut lines = out.lines();
        let (used, _) = lines.next().and_then(numbers).ok_or(RunError::Failed)?;
        usage.used_bytes = used;
        usage.snapshots = lines
            .filter_map(|l| {
                let (name, bytes) = l.split_once(' ')?;
                valid_snapshot(name).then_some(())?;
                Some(Snapshot {
                    name: name.to_owned(),
                    bytes: bytes.trim().parse().ok()?,
                })
            })
            .collect();
        usage.snapshots.sort_by(|a, b| b.name.cmp(&a.name));
        Ok(usage)
    }

    /// Archives the home under `name`, keeping the latest [`SNAPSHOTS`]. Closes the workshop.
    pub async fn snapshot(
        &self,
        docker: &Docker,
        settings: &Settings,
        sessions: &Sessions,
        id: Uuid,
        name: &str,
    ) -> Result<(), RunError> {
        let w = ready(settings)?;
        let name = checked(name)?;
        let slot = self.slot(id);
        let mut slot = slot.lock().await;
        self.finish(docker, settings, sessions, id, slot.take()).await;
        let out = self.keep(docker, settings, w, id, &["measure"]).await?;
        let (used, free) = out.lines().next().and_then(numbers).ok_or(RunError::Failed)?;
        if free < w.keep_free_bytes.saturating_add(used) {
            return Err(RunError::Invalid(
                "The server's disk has no room for a snapshot of the workshop: an administrator has to free \
                 some space."
                    .into(),
            ));
        }
        let keep = SNAPSHOTS.to_string();
        self.keep(docker, settings, w, id, &["snapshot", name, &keep])
            .await
            .map(|_| ())
    }

    /// Puts the home back as it was. Closes the workshop.
    pub async fn restore(
        &self,
        docker: &Docker,
        settings: &Settings,
        sessions: &Sessions,
        id: Uuid,
        name: &str,
    ) -> Result<(), RunError> {
        let w = ready(settings)?;
        let name = checked(name)?;
        let slot = self.slot(id);
        let mut slot = slot.lock().await;
        close(docker, sessions, slot.take()).await;
        self.keep(docker, settings, w, id, &["restore", name])
            .await
            .map(|_| ())
    }

    /// Deletes a workshop, its snapshots included. Works with the feature off: the homes outlive it.
    pub async fn delete(&self, docker: &Docker, sessions: &Sessions, id: Uuid) -> Result<(), RunError> {
        let slot = self.slot(id);
        let mut slot = slot.lock().await;
        close(docker, sessions, slot.take()).await;
        for volume in [home(id), snapshots(id)] {
            docker
                .remove_volume(&volume)
                .await
                .map_err(failed("workshop: volume not removed"))?;
        }
        Ok(())
    }

    /// Stops measuring the workshops whose session has ended.
    pub async fn reap(&self, docker: &Docker, settings: &Settings, sessions: &Sessions) {
        let all: Vec<_> = self
            .open
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .iter()
            .map(|(id, slot)| (*id, slot.clone()))
            .collect();
        for (id, slot) in all {
            // One being opened or saved is busy, not idle.
            let Ok(mut slot) = slot.try_lock() else { continue };
            if slot.as_ref().is_some_and(|o| !sessions.alive(&o.session)) {
                self.finish(docker, settings, sessions, id, slot.take()).await;
            }
        }
    }

    /// Closes a workshop. One that was stopped because the server's disk ran low, and that holds more
    /// than its limit, loses the largest files it had just written, down to its limit: left there, they
    /// would keep every workshop of the server closed.
    async fn finish(
        &self,
        docker: &Docker,
        settings: &Settings,
        sessions: &Sessions,
        id: Uuid,
        open: Option<Open>,
    ) {
        let Some(o) = open else { return };
        let (low, since, limit) = (o.meter.seen.low.load(Ordering::Relaxed), o.meter.since, o.limit);
        close(docker, sessions, Some(o)).await;
        if let (true, Ok(w)) = (low, ready(settings)) {
            let (limit, since) = ((limit / 1024).to_string(), since.to_string());
            match self
                .keep(docker, settings, w, id, &["trim", &limit, &since])
                .await
            {
                Ok(_) => {
                    tracing::warn!("a workshop that took the server's space was brought back to its limit")
                }
                Err(e) => tracing::error!(error = %e, "a workshop could not be brought back to its limit"),
            }
        }
    }

    /// Closes every workshop (when the controller stops).
    pub async fn close_all(&self, docker: &Docker, sessions: &Sessions) {
        let all: Vec<_> = self
            .open
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .drain()
            .map(|(_, s)| s)
            .collect();
        for slot in all {
            close(docker, sessions, slot.lock().await.take()).await;
        }
    }

    /// Runs the keeper of the image to its end; returns what it wrote.
    async fn keep(
        &self,
        docker: &Docker,
        settings: &Settings,
        w: &Workshop,
        id: Uuid,
        args: &[&str],
    ) -> Result<String, RunError> {
        let mounts = json!([
            mount(&home(id), "/home/workshop", false),
            mount(&snapshots(id), "/snapshots", args[0] != "snapshot"),
        ]);
        docker
            .create_volume(&snapshots(id), &json!({ "bragnan.sandbox": "workshop" }))
            .await
            .map_err(failed("workshop: snapshots not created"))?;
        let spec = settings.keeper_spec(w, args, mounts);
        let name = format!("bragnan-sbx-{}", Uuid::new_v4().simple());
        let (container, mut stream) = start(docker, &name, &spec).await?;
        let read = async {
            let mut demux = Demux::default();
            let mut buf = vec![0u8; 16 * 1024];
            while let Ok(n) = stream.read(&mut buf).await {
                if n == 0 {
                    break;
                }
                demux.feed(&buf[..n], 64 * 1024, 16 * 1024);
            }
            let status = docker.wait(&container, Duration::from_secs(30)).await;
            (demux, status)
        };
        let done = tokio::time::timeout(KEEP_TIMEOUT, read).await;
        let _ = docker.remove(&container).await;
        match done {
            Ok((demux, Ok(0))) => Ok(String::from_utf8_lossy(&demux.stdout).into_owned()),
            Ok((demux, status)) => {
                tracing::error!(
                    action = args[0],
                    ?status,
                    diagnostic = %String::from_utf8_lossy(&demux.stderr).chars().take(300).collect::<String>(),
                    "the keeper of a workshop failed"
                );
                Err(RunError::Failed)
            }
            Err(_) => {
                tracing::error!(action = args[0], "the keeper of a workshop took too long");
                Err(RunError::Failed)
            }
        }
    }
}

/// The workshop's settings, once its image is on this host.
pub(crate) fn ready(settings: &Settings) -> Result<&Workshop, RunError> {
    let w = settings
        .workshop
        .as_ref()
        .ok_or_else(|| RunError::Invalid("This sandbox has no workshop.".into()))?;
    if let Some(why) = w.on_demand.missing("The workshop's image", "the workshop") {
        return Err(RunError::Invalid(why));
    }
    Ok(w)
}

fn checked(name: &str) -> Result<&str, RunError> {
    if valid_snapshot(name) {
        Ok(name)
    } else {
        Err(RunError::Invalid("The name of the snapshot is not valid.".into()))
    }
}

pub(crate) fn failed(what: &'static str) -> impl Fn(DockerError) -> RunError {
    runner::refused(what)
}

/// Creates, attaches and starts a container; removes it when it does not start.
pub(crate) async fn start(
    docker: &Docker,
    name: &str,
    spec: &Value,
) -> Result<(String, UnixStream), RunError> {
    let id = docker
        .create(name, spec)
        .await
        .map_err(failed("workshop: container not created"))?;
    let started = async {
        let stream = docker.attach(&id).await?;
        docker.start(&id).await?;
        Ok::<_, DockerError>(stream)
    }
    .await;
    match started {
        Ok(stream) => Ok((id, stream)),
        Err(e) => {
            let _ = docker.remove(&id).await;
            tracing::error!(error = %e, "workshop: container not started");
            Err(RunError::NotStarted)
        }
    }
}

async fn close(docker: &Docker, sessions: &Sessions, open: Option<Open>) {
    if let Some(o) = open {
        // Waits for the command in progress, if any.
        let _ = sessions.close(docker, &o.session).await;
        stop_meter(docker, o.meter).await;
    }
}

async fn stop_meter(docker: &Docker, meter: Meter) {
    meter.task.abort();
    tracing::debug!(
        used = meter.seen.used.load(Ordering::Relaxed),
        "a workshop is no longer measured"
    );
    if let Err(e) = docker.remove(&meter.container).await {
        tracing::warn!(error = %e, "the container measuring a workshop was not removed (cleaned at restart)");
    }
}

/// Two numbers of kilobytes, in bytes.
fn numbers(line: &str) -> Option<(u64, u64)> {
    let (a, b) = line.trim().split_once(' ')?;
    Some((
        a.parse::<u64>().ok()?.saturating_mul(1024),
        b.trim().parse::<u64>().ok()?.saturating_mul(1024),
    ))
}

/// Whether a workshop must stop, given what it held when it was opened.
fn too_much(first: u64, used: u64, limit: u64) -> bool {
    used > limit.max(first.saturating_add(SLACK))
}

/// Reads the measures of a workshop until they end, and stops its container when it holds too much
/// or the disk is nearly full. A meter that stops by itself stops the workshop: nothing runs
/// unmeasured.
async fn watch(
    docker: Docker,
    container: String,
    mut stream: UnixStream,
    limit: u64,
    keep_free: u64,
    seen: Arc<Seen>,
    first: oneshot::Sender<u64>,
) {
    let mut first = Some(first);
    let mut at_start = 0;
    let mut demux = Demux::default();
    let mut buf = vec![0u8; 4096];
    let why = loop {
        match stream.read(&mut buf).await {
            Ok(0) | Err(_) => break "it is no longer measured",
            Ok(n) => demux.feed(&buf[..n], 64 * 1024, 4096),
        }
        let Some(end) = demux.stdout.iter().rposition(|b| *b == b'\n') else {
            continue;
        };
        let lines: Vec<u8> = demux.stdout.drain(..=end).collect();
        let text = String::from_utf8_lossy(&lines);
        let Some((now, free)) = text.lines().next_back().and_then(numbers) else {
            continue;
        };
        seen.used.store(now, Ordering::Relaxed);
        if let Some(tx) = first.take() {
            at_start = now;
            let _ = tx.send(free);
        }
        if free < keep_free {
            seen.low.store(true, Ordering::Relaxed);
            break "the disk is nearly full";
        }
        if too_much(at_start, now, limit) {
            break "it is over its limit";
        }
    };
    tracing::warn!(why, "a workshop was stopped");
    let _ = docker.kill(&container).await;
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::images::ImageState;

    fn settings() -> Settings {
        Settings {
            image: "runtime:test".into(),
            runtime: Some("runsc".into()),
            memory_bytes: 512 << 20,
            nano_cpus: 1_000_000_000,
            pids: 128,
            work_bytes: 256 << 20,
            egress: None,
            browser: None,
            builds: None,
            workshop: Some(Workshop {
                image: "workshop:test".into(),
                on_demand: Arc::new(OnDemandImage::with_state(
                    "workshop:test".into(),
                    ImageState::Ready,
                )),
                memory_bytes: 2048 << 20,
                nano_cpus: 2_000_000_000,
                home_bytes: 4 << 30,
                keep_free_bytes: 5 << 30,
                registries: Egress {
                    rules: Arc::default(),
                    container: None,
                    subnets: Default::default(),
                },
            }),
        }
    }

    #[test]
    fn a_workshop_is_locked_down_like_a_run_but_for_its_home() {
        let s = settings();
        let w = ready(&s).unwrap_or_else(|e| panic!("{e}"));
        let id = Uuid::nil();
        let req = |software_of| OpenRequest {
            reach: Reach::Nothing,
            allow: None,
            out: None,
            kits: vec![],
            software_of,
        };
        let spec = s.workshop_spec(w, None, id, &req(None));
        let h = &spec["HostConfig"];
        assert_eq!(spec["Image"], "workshop:test");
        assert_eq!(spec["User"], "65534:65534");
        assert_eq!(spec["NetworkDisabled"], true);
        assert_eq!(h["NetworkMode"], "none");
        assert_eq!(h["Runtime"], "runsc");
        assert_eq!(h["ReadonlyRootfs"], true);
        assert_eq!(h["CapDrop"], json!(["ALL"]));
        assert_eq!(h["Privileged"], false);
        assert_eq!(h["MemorySwap"], h["Memory"]);
        assert!(h.get("Binds").is_none());
        // One volume, its own; the snapshots are not there.
        assert_eq!(
            h["Mounts"],
            json!([{
                "Type": "volume",
                "Source": "bragnan-workshop-00000000000000000000000000000000",
                "Target": "/home/workshop",
                "ReadOnly": false
            }])
        );
        // The program of an automation: it reads the workshop, and writes in its own home alone.
        let own = Uuid::max();
        let program = s.workshop_spec(w, None, own, &req(Some(id)));
        assert_eq!(program["WorkingDir"], OWN);
        assert_eq!(
            program["HostConfig"]["Mounts"],
            json!([
                mount(&home(id), "/home/workshop", true),
                mount(&home(own), OWN, false)
            ])
        );
        for same in [
            "NetworkMode",
            "Runtime",
            "ReadonlyRootfs",
            "CapDrop",
            "Memory",
            "PidsLimit",
        ] {
            assert_eq!(program["HostConfig"][same], h[same], "{same}");
        }
        let keeper = s.keeper_spec(w, &["watch"], json!([mount(&home(id), "/home/workshop", false)]));
        assert_eq!(keeper["HostConfig"]["NetworkMode"], "none");
        assert_eq!(keeper["HostConfig"]["CapDrop"], json!(["ALL"]));
        assert_eq!(keeper["User"], "65534:65534");
    }

    #[test]
    fn a_workshop_needs_its_image() {
        let mut s = settings();
        if let Some(w) = &mut s.workshop {
            w.on_demand = Arc::new(OnDemandImage::with_state("x".into(), ImageState::Absent));
        }
        assert!(matches!(ready(&s), Err(RunError::Invalid(m)) if m.contains("administrator")));
        s.workshop = None;
        assert!(matches!(ready(&s), Err(RunError::Invalid(_))));
    }

    #[test]
    fn snapshots_have_plain_names() {
        for ok in ["20261220-081500", "a", "019a-b"] {
            assert!(valid_snapshot(ok), "{ok}");
        }
        for bad in ["", "-x", "a/b", "../x", "a b", "a.b", "é", &"a".repeat(65)] {
            assert!(!valid_snapshot(bad), "{bad}");
        }
    }

    #[test]
    fn a_workshop_over_its_limit_can_still_clean_itself_up() {
        let limit = 1 << 30;
        assert!(!too_much(0, limit, limit));
        assert!(too_much(0, limit + 1, limit));
        let over = limit + (200 << 20);
        assert!(!too_much(over, over, limit));
        assert!(!too_much(over, over + SLACK, limit));
        assert!(too_much(over, over + SLACK + 1, limit));
    }

    #[test]
    fn measures_are_read_in_bytes() {
        assert_eq!(numbers("12 34\n"), Some((12 * 1024, 34 * 1024)));
        assert_eq!(numbers("12"), None);
        assert_eq!(numbers("x 1"), None);
    }
}
