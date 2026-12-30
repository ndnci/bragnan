//! Jobs: started by the service, each one runs in a container of its own (the same image, the same
//! rights), because an update also replaces the service that started it. Its progress is a file in
//! the install's `manager` folder, which survives both.

use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

use bragnan_core::config::UpdateConfig;
use bragnan_releases::Release;
use sha2::{Digest, Sha256};
use time::OffsetDateTime;
use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncWriteExt, BufReader};
use tokio::process::Command;
use uuid::Uuid;

use crate::install::{Install, docker, native, systemd, unit_runs};
use crate::{Action, Component, Job, Keep, Order, State, Step};

/// The deployment files of a release are a few hundred kilobytes.
const MAX_BUNDLE: usize = 32 * 1024 * 1024;
/// Nothing the manager does takes longer, large images on a slow line included.
const MAX_DURATION: Duration = Duration::from_secs(2 * 3600);

#[derive(Debug, thiserror::Error)]
pub enum StartError {
    #[error("another job is running")]
    Busy,
    #[error("{0}")]
    Failed(String),
}

fn state_file(install: &Install) -> PathBuf {
    install.state_dir().join("job.json")
}

/// What the installer printed during the last job, for the person who looks into a failure.
pub fn log_file(install: &Install) -> PathBuf {
    install.state_dir().join("job.log")
}

fn container_name(install: &Install) -> String {
    format!("{}-manager-job", install.project())
}

/// Whether the last job is still there: its container (one that ended and is not gone yet counts when `ended`), or
/// its unit without containers.
async fn there(install: &Install, ended: bool) -> Result<bool, String> {
    if native() {
        return Ok(unit_runs(&install.unit("manager-job")).await);
    }
    let filter = format!("name=^{}$", container_name(install));
    Ok(
        !docker(&["ps", if ended { "-aq" } else { "-q" }, "--filter", &filter])
            .await?
            .is_empty(),
    )
}

/// The running job or the last one. A job whose container is gone did not finish: the machine
/// restarted, or someone stopped it.
pub async fn current(install: &Install) -> Option<Job> {
    let mut job: Job = serde_json::from_slice(&tokio::fs::read(state_file(install)).await.ok()?).ok()?;
    if job.state == State::Running {
        // It may have ended between the two reads: only its own last word counts then.
        if there(install, false).await.is_ok_and(|there| !there) {
            let last = tokio::fs::read(state_file(install)).await.ok()?;
            job = serde_json::from_slice(&last).ok()?;
            if job.state == State::Running {
                job.finished_at = Some(OffsetDateTime::now_utc());
                if job.action == Action::Reboot && started_since(job.started_at) {
                    job.state = State::Done;
                } else {
                    job.state = State::Failed;
                    job.error = Some("interrupted".into());
                }
                let _ = save(install, &job).await;
            }
        }
    }
    Some(job)
}

/// Whether the machine itself started after `t`.
fn started_since(t: OffsetDateTime) -> bool {
    sysinfo::System::boot_time()
        .ok()
        .and_then(|boot| i64::try_from(boot).ok())
        .is_some_and(|boot| boot >= t.unix_timestamp())
}

async fn save(install: &Install, job: &Job) -> Result<(), String> {
    let target = state_file(install);
    let partial = target.with_extension("partial");
    let bytes = serde_json::to_vec(job).map_err(|e| e.to_string())?;
    tokio::fs::write(&partial, bytes)
        .await
        .map_err(|e| format!("{}: {e}", partial.display()))?;
    tokio::fs::rename(&partial, &target)
        .await
        .map_err(|e| format!("{}: {e}", target.display()))
}

/// This service's own container, as the engine describes it.
pub(crate) async fn own_container() -> Result<serde_json::Value, String> {
    let id = bragnan_core::own_container::id().ok_or("the manager does not run in a container")?;
    let found: Vec<serde_json::Value> = serde_json::from_str(&docker(&["inspect", &id]).await?)
        .map_err(|_| "unexpected answer from the container engine")?;
    found
        .into_iter()
        .next()
        .ok_or_else(|| "the manager cannot find its own container".into())
}

/// The command line of the job's container: this service's image by its identifier, its user, its
/// groups, its folders, and nothing else of it.
fn run_args(me: &serde_json::Value, name: &str, id: Uuid, env: &[&str]) -> Result<Vec<String>, String> {
    let image = me["Image"].as_str().ok_or("the manager's image is unknown")?;
    let mut args: Vec<String> = [
        "run",
        "-d",
        "--rm",
        "--name",
        name,
        "--label",
        "bragnan.manager=job",
    ]
    .map(str::to_owned)
    .into();
    args.extend(["--read-only", "--tmpfs", "/tmp:exec", "--cap-drop", "ALL"].map(str::to_owned));
    args.extend(["--security-opt", "no-new-privileges:true", "--pids-limit", "256"].map(str::to_owned));
    if let Some(user) = me["Config"]["User"].as_str().filter(|u| !u.is_empty()) {
        args.extend(["--user".to_owned(), user.to_owned()]);
    }
    for group in me["HostConfig"]["GroupAdd"].as_array().into_iter().flatten() {
        if let Some(g) = group.as_str() {
            args.extend(["--group-add".to_owned(), g.to_owned()]);
        }
    }
    for bind in me["HostConfig"]["Binds"].as_array().into_iter().flatten() {
        if let Some(b) = bind.as_str() {
            args.extend(["--volume".to_owned(), b.to_owned()]);
        }
    }
    // Names only: the values come from this process's environment.
    for key in env {
        args.extend(["--env".to_owned(), (*key).to_owned()]);
    }
    args.extend([
        image.to_owned(),
        "bragnan-manager".into(),
        "job".into(),
        id.to_string(),
    ]);
    Ok(args)
}

/// The same without containers: a unit of its own, which an update that replaces this service leaves alone.
fn unit_args(unit: &str, id: Uuid, env: &[&str]) -> Result<Vec<String>, String> {
    let program =
        std::env::var("BRAGNAN_MANAGER_LAUNCHER").map_err(|_| "the manager does not know its own file")?;
    let mut args: Vec<String> = ["--quiet", "--collect", "--unit", unit].map(str::to_owned).into();
    for key in env {
        args.push(format!("--setenv={key}"));
    }
    args.extend(["--".to_owned(), program, "job".into(), id.to_string()]);
    Ok(args)
}

/// What a job's container gets from this service's environment.
const JOB_ENV: [&str; 6] = [
    "BRAGNAN_MANAGER_NATIVE",
    "BRAGNAN_MANAGER_LAUNCHER",
    "BRAGNAN_MANAGER_DIR",
    "BRAGNAN_UPDATE_MANIFEST_URL",
    "BRAGNAN_UPDATE_PUBLIC_KEY",
    "RUST_LOG",
];

/// How long a job waits for the container of the one before to be gone: ten seconds, then it is refused.
const NAME_TRIES: u32 = 20;
const NAME_WAIT: Duration = Duration::from_millis(500);

/// The last job writes how it ended just before its container goes: its name is free a moment later. Waited for
/// before the next job is written down, which would look interrupted without a container of that name.
async fn name_is_free(install: &Install) -> Result<(), StartError> {
    for _ in 0..NAME_TRIES {
        if !there(install, true).await.map_err(StartError::Failed)? {
            return Ok(());
        }
        tokio::time::sleep(NAME_WAIT).await;
    }
    Err(StartError::Busy)
}

/// Starts a job, unless one runs. The container's name is the lock: the engine refuses a second
/// container with the same name.
pub async fn start(install: &Install, order: Order) -> Result<Job, StartError> {
    if current(install).await.is_some_and(|j| j.state == State::Running) {
        return Err(StartError::Busy);
    }
    let me = if native() {
        serde_json::Value::Null
    } else {
        own_container().await.map_err(StartError::Failed)?
    };
    name_is_free(install).await?;
    let previous = tokio::fs::read(state_file(install)).await.ok();
    let job = Job {
        id: Uuid::now_v7(),
        action: order.action,
        keep: order.keep,
        state: State::Running,
        step: Step::Preparing,
        started_at: OffsetDateTime::now_utc(),
        finished_at: None,
        error: None,
    };
    let env: Vec<&str> = JOB_ENV
        .into_iter()
        .filter(|k| std::env::var_os(k).is_some())
        .collect();
    let args = if native() {
        unit_args(&install.unit("manager-job"), job.id, &env)
    } else {
        run_args(&me, &container_name(install), job.id, &env)
    }
    .map_err(StartError::Failed)?;
    // Saved before the container starts, which reads it.
    save(install, &job).await.map_err(StartError::Failed)?;
    let started = if native() {
        systemd("systemd-run", &args).await
    } else {
        docker(&args).await
    };
    if let Err(e) = started {
        if let Some(p) = previous {
            let _ = tokio::fs::write(state_file(install), p).await;
        } else {
            let _ = tokio::fs::remove_file(state_file(install)).await;
        }
        // What Docker says of a name, and systemd of a unit.
        return Err(if e.contains("already in use") || e.contains("already loaded") {
            StartError::Busy
        } else {
            StartError::Failed(e)
        });
    }
    Ok(job)
}

/// The job's container: does what the saved job says, and writes how it went.
pub async fn run(install: &Install, id: Uuid, updates: Option<&UpdateConfig>) -> Result<(), String> {
    let bytes = tokio::fs::read(state_file(install))
        .await
        .map_err(|e| e.to_string())?;
    let mut job: Job = serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
    if job.id != id || job.state != State::Running {
        return Err("this job is not the one to run".into());
    }
    let mut log = tokio::fs::File::create(log_file(install))
        .await
        .map_err(|e| e.to_string())?;
    let done = tokio::time::timeout(MAX_DURATION, perform(install, &mut job, &mut log, updates))
        .await
        .unwrap_or_else(|_| Err("it took more than two hours".into()));
    job.finished_at = Some(OffsetDateTime::now_utc());
    match done {
        Ok(()) => job.state = State::Done,
        Err(e) => {
            job.state = State::Failed;
            job.error = Some(e.chars().take(500).collect());
        }
    }
    let _ = log.flush().await;
    save(install, &job).await
}

async fn perform(
    install: &Install,
    job: &mut Job,
    log: &mut tokio::fs::File,
    updates: Option<&UpdateConfig>,
) -> Result<(), String> {
    let dir = install.dir.to_string_lossy().into_owned();
    let mut args: Vec<String> = match &job.action {
        Action::Backup => {
            let mut args = vec!["backup".into(), "--prune".into()];
            args.extend(keep_args(job.keep));
            args
        }
        // The list is read again here: only a backup that is in it, and that nothing blocks.
        Action::Restore { file, with_version } => {
            let (file, with_version) = (file.clone(), *with_version);
            let backup = install.backups().into_iter().find(|b| b.file == file);
            let backup = backup.ok_or("this backup is not there any more")?;
            if backup.blocked.is_some() {
                return Err("this backup cannot be restored from here".into());
            }
            let path = install.backups_dir().join(&backup.file);
            let mut args = vec![
                "restore".into(),
                path.to_string_lossy().into_owned(),
                "--tidy".into(),
            ];
            if with_version {
                let version = backup
                    .version
                    .ok_or("this backup does not say which published version made it")?;
                let files = fetch(install, job, log, updates, &version, Which::Any).await?;
                args.push("--with-version".into());
                args.extend(files.args());
            }
            args
        }
        Action::Restart => vec!["restart".into()],
        Action::Reboot => return reboot(install, job, log).await,
        Action::Install { component } => vec!["component".into(), "add".into(), component.name().into()],
        Action::Uninstall {
            component,
            delete_models,
        } => {
            let mut args = vec!["component".into(), "remove".into(), component.name().into()];
            if *delete_models && *component == Component::Models {
                args.push("--delete-models".into());
            }
            args
        }
        // Checked again here: the job reads the action from a file.
        Action::MainDomain { domain } if bragnan_core::hostname::is_normalized(domain) => {
            vec!["main-domain".into(), domain.clone()]
        }
        Action::MainDomain { .. } => return Err("not a host name".into()),
        Action::Memory { service, mb } if mb.is_none_or(|n| service.accepts(n)) => vec![
            "memory".into(),
            service.name().into(),
            mb.map_or_else(|| "default".to_owned(), |n| n.to_string()),
        ],
        Action::Memory { .. } => return Err("not a limit of memory this service starts with".into()),
        Action::Update { version } => {
            let version = version.clone();
            return update(install, job, log, updates, &version).await;
        }
    };
    args.extend(["--dir".into(), dir, "--yes".into()]);
    installer(install, job, log, &install.script(), &args).await
}

/// The limits of the backups, for the installer, which also writes them down for the backups made
/// by hand. Nothing when nobody chose them in the app.
fn keep_args(keep: Option<Keep>) -> Vec<String> {
    let Some(k) = keep else { return Vec::new() };
    let mut args = vec!["--save-keep".to_owned()];
    for (flag, n) in [
        ("--keep", k.count.max(1)),
        ("--keep-days", k.days),
        ("--keep-gb", k.gb),
    ] {
        args.extend([flag.to_owned(), n.to_string()]);
    }
    args
}

/// Restarts the machine, from a container that sees all of it. This one already controls Docker,
/// which can do as much: it gives the manager nothing it did not have.
async fn reboot(install: &Install, job: &mut Job, log: &mut tokio::fs::File) -> Result<(), String> {
    if crate::install::rootless().await {
        return Err("Docker runs without root here: restart the server from its own console".into());
    }
    let restart = if native() {
        None
    } else {
        let me = own_container().await?;
        let image = me["Image"].as_str().ok_or("the manager's image is unknown")?;
        Some(reboot_args(image))
    };
    let dir = install.dir.to_string_lossy().into_owned();
    let work = |what: &str| ["work", what, "--dir", &dir, "--yes"].map(str::to_owned);
    installer(install, job, log, &install.script(), &work("pause")).await?;
    job.step = Step::Starting;
    save(install, job).await?;
    let restarted = match &restart {
        Some(args) => docker(args).await,
        None => systemd("systemctl", &["reboot"]).await,
    };
    if let Err(e) = restarted {
        let _ = installer(install, job, log, &install.script(), &work("resume")).await;
        return Err(e);
    }
    // The machine goes down with this container; `current` says afterwards that it did.
    tokio::time::sleep(Duration::from_secs(120)).await;
    let _ = installer(install, job, log, &install.script(), &work("resume")).await;
    Err("the server did not restart".into())
}

fn reboot_args(image: &str) -> Vec<String> {
    [
        "run",
        "--rm",
        "--privileged",
        "--pid",
        "host",
        "--network",
        "none",
        "--user",
        "0",
        "--volume",
        "/:/host",
        "--entrypoint",
        "chroot",
        image,
        "/host",
        "systemctl",
        "reboot",
    ]
    .map(str::to_owned)
    .into()
}

/// Which versions of the signed list a job may put in place.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Which {
    /// Those after the one that runs: an update.
    Newer,
    /// Any of them: the one that made a backup.
    Any,
}

/// The checked files of a version, whose images are here already.
struct Files {
    bundle: PathBuf,
    sha256: String,
    /// Its own installer.
    script: PathBuf,
    /// Without containers, what the folder of its programs has to be: the installer downloads it itself.
    folder: Option<String>,
}

impl Files {
    /// What tells the installer to use them. The images are here under this version's tag: pulling again could
    /// fetch others.
    fn args(&self) -> Vec<String> {
        let mut args: Vec<String> = [
            "--bundle",
            &self.bundle.to_string_lossy(),
            "--sha256",
            &self.sha256,
            "--pull",
            "missing",
        ]
        .map(str::to_owned)
        .into();
        if let Some(sum) = &self.folder {
            args.extend(["--folder-sha256".to_owned(), sum.clone()]);
        }
        args
    }
}

/// Downloads a version, files and images, checked against the signed release list. The list is read and verified
/// again here: a version the API or a backup names is only a name. Nothing that runs is touched.
async fn fetch(
    install: &Install,
    job: &mut Job,
    log: &mut tokio::fs::File,
    updates: Option<&UpdateConfig>,
    version: &str,
    which: Which,
) -> Result<Files, String> {
    job.step = Step::Verifying;
    save(install, job).await?;
    // The channel is chosen in the app, which offered this version: here a version of the signed
    // list is enough, whatever its channel.
    let updates = &UpdateConfig {
        channel: "beta".into(),
        ..updates.ok_or("update checks are not set up")?.clone()
    };
    let running = install.setting("BRAGNAN_VERSION").unwrap_or_default();
    // An install on `latest` or `edge` runs the version of this very image.
    let running = semver::Version::parse(&running)
        .map(|v| v.to_string())
        .unwrap_or_else(|_| env!("CARGO_PKG_VERSION").into());
    let list = bragnan_releases::read(updates, true, &running)
        .await
        .map_err(|e| format!("the release list could not be trusted: {}", e.code()))?;
    let (among, what) = match which {
        Which::Newer => (list.newer, "a newer version"),
        Which::Any => (list.all, "a version"),
    };
    let release = among
        .into_iter()
        .find(|r| r.version == version)
        .ok_or_else(|| format!("{version} is not {what} of the signed release list"))?;
    let bundle = release
        .bundle
        .as_ref()
        .ok_or("this version can only be installed by hand")?;
    let work = std::env::temp_dir().join(format!("bragnan-{}", job.id));
    tokio::fs::create_dir_all(&work)
        .await
        .map_err(|e| e.to_string())?;
    let file = work.join(format!("bragnan-deploy-{version}.tar.gz"));
    let bytes = bragnan_net::download(
        &bundle.url,
        bragnan_net::Policy::PublicOnly,
        Duration::from_secs(300),
        MAX_BUNDLE,
    )
    .await
    .map_err(|e| format!("the files of {version} could not be downloaded: {e}"))?;
    if sha256(&bytes) != bundle.sha256 {
        return Err(format!(
            "the files of {version} do not match the signed release list"
        ));
    }
    tokio::fs::write(&file, &bytes).await.map_err(|e| e.to_string())?;
    let script = unpack(&file, &work, version).await?;

    job.step = Step::Downloading;
    save(install, job).await?;
    let images = pull_images(install, &release, version).await?;
    // The installer downloads the version's folder itself, and checks it against the signed list.
    let folder = if native() {
        let of = std::env::consts::ARCH;
        let sum = release.native.get(of);
        Some(
            sum.cloned()
                .ok_or_else(|| format!("the release list has no version without containers for {of}"))?,
        )
    } else {
        None
    };
    log.write_all(format!("{images} images match the signed release list\n").as_bytes())
        .await
        .map_err(|e| e.to_string())?;

    Ok(Files {
        bundle: file,
        sha256: bundle.sha256.clone(),
        script,
        folder,
    })
}

async fn update(
    install: &Install,
    job: &mut Job,
    log: &mut tokio::fs::File,
    updates: Option<&UpdateConfig>,
    version: &str,
) -> Result<(), String> {
    let files = fetch(install, job, log, updates, version, Which::Newer).await?;
    let mut args: Vec<String> = [
        "update",
        "--dir",
        &install.dir.to_string_lossy(),
        "--version",
        version,
        // The backup made first takes the place of the oldest one, as any other backup does.
        "--prune",
        "--yes",
    ]
    .map(str::to_owned)
    .into();
    args.extend(files.args());
    args.extend(keep_args(job.keep));
    installer(install, job, log, &files.script, &args).await
}

fn sha256(bytes: &[u8]) -> String {
    Sha256::digest(bytes).iter().map(|b| format!("{b:02x}")).collect()
}

/// Unpacks the verified deployment files and returns the installer among them.
async fn unpack(file: &Path, work: &Path, version: &str) -> Result<PathBuf, String> {
    let out = Command::new("tar")
        .arg("-xzf")
        .arg(file)
        .arg("-C")
        .arg(work)
        .args(["--no-same-owner", "--no-same-permissions"])
        .output()
        .await
        .map_err(|e| format!("tar: {e}"))?;
    let script = work.join(format!("bragnan-deploy-{version}/install.sh"));
    if !out.status.success() || !script.is_file() {
        return Err(format!("the files of {version} are incomplete"));
    }
    Ok(script)
}

/// Pulls each image of the release that this install uses by the digest the signed list gives,
/// then names it like Compose will ask for it. Nothing that runs is touched.
async fn pull_images(install: &Install, release: &Release, version: &str) -> Result<usize, String> {
    let server = install
        .setting("BRAGNAN_SERVER_IMAGE")
        .ok_or("the settings name no server image")?;
    let prefix = server.rsplit_once('/').map_or("", |(p, _)| p);
    let mut n = 0;
    for name in used_images(&install.setting("COMPOSE_PROFILES").unwrap_or_default(), native()) {
        let digest = release
            .images
            .get(name)
            .ok_or_else(|| format!("the release list has no digest for the image {name}"))?;
        let key = match name {
            "server" => "BRAGNAN_SERVER_IMAGE",
            "web" => "BRAGNAN_WEB_IMAGE",
            "voice" => "BRAGNAN_VOICE_IMAGE",
            "tunnels" => "BRAGNAN_TUNNELS_IMAGE",
            "manager" => "BRAGNAN_MANAGER_IMAGE",
            _ => "",
        };
        // The sandbox's runtime image follows the release, under the server image's owner.
        let repository = install
            .setting(key)
            .unwrap_or_else(|| format!("{prefix}/bragnan-{name}"));
        let pinned = format!("{repository}@{digest}");
        docker(&["pull", "--quiet", &pinned])
            .await
            .map_err(|e| format!("{repository}: {e}"))?;
        docker(&["tag", &pinned, &format!("{repository}:{version}")]).await?;
        n += 1;
    }
    Ok(n)
}

fn used_images(profiles: &str, native: bool) -> Vec<&'static str> {
    let on = |p: &str| profiles.split(',').any(|x| x.trim() == p);
    // Without containers, only what stays in one: the sandbox's controller is a program of the server's image.
    let mut images = match native {
        false => vec!["server", "web"],
        true if on("sandbox") => vec!["server"],
        true => vec![],
    };
    for (profile, image) in [
        ("manager", "manager"),
        ("voice", "voice"),
        ("tunnels", "tunnels"),
        ("sandbox", "sandbox-runtime"),
    ] {
        if on(profile) && !(native && profile == "manager") {
            images.push(image);
        }
    }
    images
}

/// Which step a line of the installer announces (`==> Backing up`).
fn step_of(line: &str) -> Option<Step> {
    let said = line.strip_prefix("==> ")?;
    [
        ("Letting what is under way finish", Step::Finishing),
        ("Backing up", Step::BackingUp),
        ("Downloading", Step::Downloading),
        ("Restoring bragnan-", Step::Verifying),
        ("Restoring the ", Step::Restoring),
        ("Going back", Step::GoingBack),
        ("Starting Bragnan", Step::Starting),
    ]
    .into_iter()
    .find_map(|(start, step)| said.starts_with(start).then_some(step))
}

/// Whether a job goes from one step to another. Once the previous version comes back, its own restart is part of going
/// back; and the backup checked after its version was downloaded is not a step backwards.
fn follows(at: Step, said: Step) -> bool {
    at != said && at != Step::GoingBack && (at, said) != (Step::Downloading, Step::Verifying)
}

/// Runs the installer, keeps what it says, and follows its steps.
async fn installer(
    install: &Install,
    job: &mut Job,
    log: &mut tokio::fs::File,
    script: &Path,
    args: &[String],
) -> Result<(), String> {
    let mut child = Command::new("bash")
        .arg(script)
        .args(args)
        .env("NO_COLOR", "1")
        .env("HOME", "/tmp")
        .current_dir(&install.dir)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .map_err(|e| format!("bash: {e}"))?;
    let (tx, mut rx) = tokio::sync::mpsc::channel::<String>(64);
    for stream in [
        child
            .stdout
            .take()
            .map(|s| Box::new(s) as Box<dyn AsyncRead + Send + Unpin>),
        child.stderr.take().map(|s| Box::new(s) as _),
    ]
    .into_iter()
    .flatten()
    {
        let tx = tx.clone();
        tokio::spawn(async move {
            let mut lines = BufReader::new(stream).lines();
            while let Ok(Some(line)) = lines.next_line().await {
                if tx.send(line).await.is_err() {
                    break;
                }
            }
        });
    }
    drop(tx);
    let mut error = None;
    while let Some(line) = rx.recv().await {
        let _ = log.write_all(format!("{line}\n").as_bytes()).await;
        if let Some(e) = line.strip_prefix("error: ") {
            error = Some(e.to_owned());
        }
        if let Some(step) = step_of(&line).filter(|s| follows(job.step, *s)) {
            job.step = step;
            let _ = save(install, job).await;
        }
    }
    let status = child.wait().await.map_err(|e| e.to_string())?;
    if status.success() {
        Ok(())
    } else {
        Err(error.unwrap_or_else(|| "the installer stopped without saying why".into()))
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use serde_json::json;

    use super::*;

    #[test]
    fn a_job_gets_the_rights_of_the_manager_and_no_more() {
        let me = json!({
            "Image": "sha256:abc",
            "Config": { "User": "1000:1000", "Env": ["SECRET=x"] },
            "HostConfig": { "GroupAdd": ["984"], "Binds": ["/var/run/docker.sock:/var/run/docker.sock", "/opt/b:/opt/b"] }
        });
        let args = run_args(&me, "b-manager-job", Uuid::nil(), &["BRAGNAN_MANAGER_DIR"])
            .unwrap()
            .join(" ");
        for part in [
            "--user 1000:1000",
            "--group-add 984",
            "--volume /opt/b:/opt/b",
            "--cap-drop ALL",
            "--read-only",
            "--env BRAGNAN_MANAGER_DIR",
            "sha256:abc bragnan-manager job 00000000-0000-0000-0000-000000000000",
        ] {
            assert!(args.contains(part), "{part} in {args}");
        }
        assert!(!args.contains("SECRET") && !args.contains("--privileged"));
        assert!(run_args(&json!({}), "x", Uuid::nil(), &[]).is_err());
    }

    #[test]
    fn only_the_images_in_use_are_pulled() {
        assert_eq!(used_images("", false), ["server", "web"]);
        assert_eq!(
            used_images("tls,manager,sandbox", false),
            ["server", "web", "manager", "sandbox-runtime"]
        );
        // Without containers, only what stays in one.
        assert!(used_images("tls,manager", true).is_empty());
        assert_eq!(
            used_images("manager,sandbox", true),
            ["server", "sandbox-runtime"]
        );
    }

    #[test]
    fn the_limits_of_the_backups_reach_the_installer_only_when_someone_chose_them() {
        assert!(keep_args(None).is_empty());
        let keep = Keep {
            count: 0,
            days: 30,
            gb: 0,
        };
        assert_eq!(
            keep_args(Some(keep)).join(" "),
            "--save-keep --keep 1 --keep-days 30 --keep-gb 0"
        );
    }

    #[test]
    fn the_machine_restarts_with_one_fixed_command() {
        let args = reboot_args("sha256:abc").join(" ");
        assert!(
            args.ends_with("--entrypoint chroot sha256:abc /host systemctl reboot"),
            "{args}"
        );
        // It runs since long before now, and started after 1970.
        assert!(!started_since(
            OffsetDateTime::now_utc() + time::Duration::hours(1)
        ));
        assert!(started_since(OffsetDateTime::UNIX_EPOCH));
    }

    #[test]
    fn the_installer_says_which_step_it_is_at() {
        assert_eq!(
            step_of("==> Letting what is under way finish"),
            Some(Step::Finishing)
        );
        assert_eq!(
            step_of("==> Backing up (before the update)"),
            Some(Step::BackingUp)
        );
        assert_eq!(step_of("==> Going back to 0.2.0"), Some(Step::GoingBack));
        assert_eq!(
            step_of("==> Restoring bragnan-20270110T031500Z.tar"),
            Some(Step::Verifying)
        );
        assert_eq!(step_of("==> Restoring the files"), Some(Step::Restoring));
        assert_eq!(
            step_of("==> Going back to the data of before"),
            Some(Step::GoingBack)
        );
        assert_eq!(step_of("==> Writing the settings"), None);
        assert_eq!(step_of("  Backing up"), None);
    }

    #[test]
    fn a_job_never_seems_to_go_backwards() {
        assert!(follows(Step::Verifying, Step::Downloading));
        // The backup is checked once the version that made it is here.
        assert!(!follows(Step::Downloading, Step::Verifying));
        assert!(follows(Step::Downloading, Step::Finishing));
        assert!(!follows(Step::GoingBack, Step::Starting));
        assert!(!follows(Step::Starting, Step::Starting));
    }
}
