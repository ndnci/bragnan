//! The install this manager looks after: its folder, its settings and its containers.

use std::path::{Path, PathBuf};
use std::process::Stdio;

use tokio::process::Command;

use crate::memory::{self, Service, ServiceMemory};
use crate::usage::{self, Gpu, Part};
use crate::{Component, ComponentStatus};

/// The install's folder, at the same path inside this container as on the host: the bind mounts
/// of its `compose.yml` are relative to it and resolved by the engine, on the host.
#[derive(Debug, Clone)]
pub struct Install {
    pub dir: PathBuf,
}

impl Install {
    pub fn open(dir: impl Into<PathBuf>) -> Result<Self, String> {
        let dir = dir.into();
        if !dir.is_absolute() {
            return Err("BRAGNAN_MANAGER_DIR must be an absolute path".into());
        }
        for f in ["install.sh", "compose.yml", ".env"] {
            if !dir.join(f).is_file() {
                return Err(format!(
                    "{} has no {f}: is it the folder of a Bragnan install?",
                    dir.display()
                ));
            }
        }
        Ok(Self { dir })
    }

    pub fn script(&self) -> PathBuf {
        self.dir.join("install.sh")
    }

    /// Where the manager keeps its token and its last job.
    pub fn state_dir(&self) -> PathBuf {
        self.dir.join("manager")
    }

    pub fn backups_dir(&self) -> PathBuf {
        self.dir.join("backups")
    }

    /// The backups there are, newest first.
    pub fn backups(&self) -> Vec<crate::backups::BackupFile> {
        crate::backups::list(&self.backups_dir(), machine(&self.dir).2)
    }

    /// A value of `.env`, read as the installer reads it: the last line that sets it.
    pub fn setting(&self, key: &str) -> Option<String> {
        let text = std::fs::read_to_string(self.dir.join(".env")).ok()?;
        setting_in(&text, key)
    }

    /// Whether the folder belongs to root, so that its owner alone runs the installer there.
    pub fn of_root(&self) -> bool {
        use std::os::unix::fs::MetadataExt;
        std::fs::metadata(&self.dir).is_ok_and(|m| m.uid() == 0)
    }

    /// How many backups the installer keeps: its own number when none is set.
    pub fn backups_kept(&self) -> Option<u32> {
        self.setting("BACKUP_KEEP")
            .map_or(Some(7), |n| n.trim().parse().ok())
    }

    /// A setting that is a number; 0 when there is none.
    pub fn number(&self, key: &str) -> u32 {
        self.setting(key).and_then(|n| n.trim().parse().ok()).unwrap_or(0)
    }

    pub fn project(&self) -> String {
        self.setting("COMPOSE_PROJECT_NAME")
            .unwrap_or_else(|| "bragnan".into())
    }

    fn has_profile(&self, name: &str) -> bool {
        self.setting("COMPOSE_PROFILES")
            .is_some_and(|p| p.split(',').any(|p| p.trim() == name))
    }

    /// The unit of one of its services, when it runs without containers (ADR-0262).
    pub fn unit(&self, service: &str) -> String {
        format!("{}-{service}.service", self.project())
    }

    fn installed(&self, c: Component) -> bool {
        self.has_profile(c.name())
    }

    /// An install made before there was a choice runs on Docker.
    pub fn engine(&self) -> crate::Engine {
        match self.setting("BRAGNAN_ENGINE").as_deref() {
            Some("none") => crate::Engine::None,
            Some("podman") => crate::Engine::Podman,
            _ => crate::Engine::Docker,
        }
    }

    /// The memory each service may use, on a machine with `machine_bytes`.
    pub fn memory(&self, machine_bytes: u64) -> Vec<ServiceMemory> {
        memory::read(
            machine_bytes,
            |key| self.setting(key),
            |s| matches!(s, Service::Api | Service::Worker | Service::Web) || self.has_profile(s.name()),
        )
    }

    pub async fn components(&self) -> Vec<ComponentStatus> {
        let project = self.project();
        let mut out = Vec::new();
        for component in Component::ALL {
            let installed = self.installed(component);
            let service = component.service();
            let running = installed
                && if native() && crate::native::CORE.contains(&service) {
                    unit_runs(&self.unit(service)).await
                } else {
                    service_running(&project, service).await
                };
            out.push(ComponentStatus {
                component,
                installed,
                running,
            });
        }
        out
    }
}

pub(crate) fn setting_in(text: &str, key: &str) -> Option<String> {
    text.lines()
        .filter_map(|l| l.strip_prefix(key)?.strip_prefix('='))
        .next_back()
        .map(str::to_owned)
        .filter(|v| !v.is_empty())
}

/// Why Docker refused: its last line, without the advice to read its help that recent versions end with.
fn why(said: &str) -> String {
    said.lines()
        .map(str::trim)
        .rfind(|l| !l.is_empty() && !(l.starts_with("Run 'docker ") && l.contains("--help")))
        .unwrap_or("docker failed")
        .to_owned()
}

/// Runs the Docker command line and returns what it printed.
pub async fn docker<S: AsRef<std::ffi::OsStr>>(args: &[S]) -> Result<String, String> {
    let out = Command::new("docker")
        .args(args)
        .stdin(Stdio::null())
        .kill_on_drop(true)
        .output()
        .await
        .map_err(|e| format!("docker: {e}"))?;
    if !out.status.success() {
        return Err(why(&String::from_utf8_lossy(&out.stderr)));
    }
    Ok(String::from_utf8_lossy(&out.stdout).trim().to_owned())
}

/// Whether this manager runs on the machine itself, for an install without containers (ADR-0262).
pub fn native() -> bool {
    std::env::var_os("BRAGNAN_MANAGER_NATIVE").is_some()
}

/// Runs a command of systemd and returns what it printed.
pub async fn systemd<S: AsRef<std::ffi::OsStr>>(command: &str, args: &[S]) -> Result<String, String> {
    let out = Command::new(command)
        .args(args)
        .stdin(Stdio::null())
        .kill_on_drop(true)
        .output()
        .await
        .map_err(|e| format!("{command}: {e}"))?;
    if !out.status.success() {
        return Err(String::from_utf8_lossy(&out.stderr).trim().to_owned());
    }
    Ok(String::from_utf8_lossy(&out.stdout).trim().to_owned())
}

pub async fn unit_runs(unit: &str) -> bool {
    // "activating" as well: a job is, until it ends.
    systemd("systemctl", &["show", "-p", "ActiveState", "--value", unit])
        .await
        .is_ok_and(|s| matches!(s.as_str(), "active" | "activating" | "reloading"))
}

/// What each service without a container uses now: its memory, and the processor over one second.
async fn units_in_use(project: &str, processors: u32) -> Vec<Part> {
    let names: Vec<String> = crate::native::CORE
        .iter()
        .map(|s| format!("{project}-{s}.service"))
        .collect();
    let read = async || {
        let mut args = vec!["show", "-p", "Id,MemoryCurrent,CPUUsageNSec"];
        args.extend(names.iter().map(String::as_str));
        usage::units(project, &systemd("systemctl", &args).await.unwrap_or_default())
    };
    let before = read().await;
    let started = std::time::Instant::now();
    tokio::time::sleep(std::time::Duration::from_secs(1)).await;
    let now = read().await;
    usage::between(&before, &now, started.elapsed(), processors)
}

async fn service_running(project: &str, service: &str) -> bool {
    let found = docker(&[
        "ps",
        "--filter",
        &format!("label=com.docker.compose.project={project}"),
        "--filter",
        &format!("label=com.docker.compose.service={service}"),
        "--format",
        "{{.Status}}",
    ])
    .await;
    found
        .is_ok_and(|s| s.starts_with("Up") && !s.contains("(unhealthy)") && !s.contains("(health: starting)"))
}

/// What each container of the machine uses now, Bragnan's or not: what weighs on it may be a neighbour.
pub async fn containers(project: &str, processors: u32) -> Vec<Part> {
    if !native() {
        return only_containers(project, processors).await;
    }
    // Podman is there only for the optional parts.
    let (mut units, others) = tokio::join!(
        units_in_use(project, processors),
        only_containers(project, processors)
    );
    units.extend(others);
    units
}

async fn only_containers(project: &str, processors: u32) -> Vec<Part> {
    let listed = docker(&[
        "ps",
        "--format",
        "{{.ID}}\t{{.Names}}\t{{.Label \"com.docker.compose.project\"}}\t{{.Label \"com.docker.compose.service\"}}\t{{.Label \"bragnan.sandbox\"}}",
    ]);
    let stats = docker(&[
        "stats",
        "--no-stream",
        "--format",
        "{{.ID}}\t{{.CPUPerc}}\t{{.MemUsage}}",
    ]);
    match tokio::join!(listed, stats) {
        (Ok(listed), Ok(stats)) => usage::parts(project, &listed, &stats, processors),
        (Err(e), _) | (_, Err(e)) => {
            tracing::warn!(error = %e, "the containers could not be measured");
            Vec::new()
        }
    }
}

/// The graphics cards the models of this server were given: only their container can ask the driver.
pub async fn graphics_cards(project: &str) -> Vec<Gpu> {
    let service = Component::Models.service();
    let Ok(id) = docker(&[
        "ps",
        "--quiet",
        "--filter",
        &format!("label=com.docker.compose.project={project}"),
        "--filter",
        &format!("label=com.docker.compose.service={service}"),
    ])
    .await
    else {
        return Vec::new();
    };
    let Some(id) = id.lines().next().filter(|i| !i.is_empty()) else {
        return Vec::new();
    };
    docker(&[
        "exec",
        id,
        "nvidia-smi",
        "--query-gpu=name,utilization.gpu,memory.used,memory.total",
        "--format=csv,noheader,nounits",
    ])
    .await
    .map(|text| usage::gpus(&text))
    .unwrap_or_default() // No card, or not one of NVIDIA.
}

/// Docker runs without root (unknown counts as such): what it starts has no hold on the machine.
pub async fn rootless() -> bool {
    if native() {
        return false; // It is a service of the machine, run by root.
    }
    docker(&["info", "--format", "{{json .SecurityOptions}}"])
        .await
        .map_or(true, |o| o.contains("rootless"))
}

pub async fn has_gvisor(install: &Install) -> bool {
    // Podman names gVisor whether it is there or not: the installer writes this once a container started under it.
    if install.setting("BRAGNAN_ENGINE").is_some_and(|e| e != "docker") {
        return install.setting("BRAGNAN_SANDBOX_ENGINE_SOCKET").is_some();
    }
    docker(&["info", "--format", "{{json .Runtimes}}"])
        .await
        .is_ok_and(|r| r.contains("\"runsc\""))
}

/// Memory of the machine (total, available) and what is free where `dir` is; 0 when unknown.
pub fn machine(dir: &Path) -> (u64, u64, u64) {
    let (total, available) = sysinfo::System::new().map_or((0, 0), |mut sys| {
        sys.refresh_memory();
        (sys.total_memory(), sys.available_memory())
    });
    let free = sysinfo::Disks::new_with_refreshed_list().map_or(0, |disks| {
        disks
            .iter()
            .filter(|d| dir.starts_with(d.mount_point()))
            .max_by_key(|d| d.mount_point().as_os_str().len())
            .map_or(0, sysinfo::Disk::available_space)
    });
    (total, available, free)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;

    #[test]
    fn what_docker_refused_is_said_and_not_its_advice() {
        let conflict = "docker: Error response from daemon: Conflict. The container name \"/a\" is already in use.\n\n\
                        Run 'docker run --help' for more information\n";
        assert!(why(conflict).ends_with("is already in use."));
        assert_eq!(why("one\ntwo\n"), "two");
        assert_eq!(why(""), "docker failed");
    }

    #[test]
    fn settings_are_read_like_the_installer_does() {
        let env = "# A=1\nA=old\nAB=no\nA=new=er\nEMPTY=\n";
        assert_eq!(setting_in(env, "A").as_deref(), Some("new=er"));
        assert_eq!(setting_in(env, "EMPTY"), None);
        assert_eq!(setting_in(env, "B"), None);
    }

    #[test]
    fn it_says_whose_folder_it_is_and_how_many_backups_are_kept() {
        let dir = std::env::temp_dir().join(format!("bragnan-manager-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        for (f, text) in [("install.sh", ""), ("compose.yml", ""), (".env", "A=1\n")] {
            std::fs::write(dir.join(f), text).unwrap();
        }
        let install = Install::open(&dir).unwrap();
        let mine = std::process::Command::new("id")
            .arg("-u")
            .output()
            .unwrap()
            .stdout;
        assert_eq!(install.of_root(), mine == b"0\n");
        assert_eq!(install.backups_kept(), Some(7));
        std::fs::write(dir.join(".env"), "BACKUP_KEEP=14\n").unwrap();
        assert_eq!(install.backups_kept(), Some(14));
        std::fs::write(dir.join(".env"), "BACKUP_KEEP=many\n").unwrap();
        assert_eq!(install.backups_kept(), None);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn only_the_folder_of_an_install_is_opened() {
        assert!(Install::open("relative").is_err());
        assert!(Install::open(std::env::temp_dir().join("no-such-bragnan")).is_err());
    }
}
