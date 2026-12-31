//! Science kits (ADR-0100): software environments installed once for the whole instance, then
//! read-only in every workshop that asks for them.
//!
//! All kits live in one volume, one folder each, named after the kit and its version
//! (`data-2026.12`). A kit is installed in a container of its own: the workshop's image, as the
//! same unprivileged user, the package registries as its only way out, and the volume as the only
//! place it writes. Its record (`kit.json`) is written last: a folder without one is an
//! installation that did not end, and is deleted. Workshops get the volume read-only, with the
//! folders their caller names.
//!
//! The caller (the worker) keeps which kits are wanted; the controller only knows the folders.

use std::sync::{Arc, Mutex as StdMutex, PoisonError};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tokio::io::AsyncReadExt;

use crate::RunError;
use crate::docker::{Demux, Docker};
use crate::runner::{self, Settings};
use crate::workshop::{self, Workshop};

/// The volume of the kits.
pub const VOLUME: &str = "bragnan-kits";
/// Where it is in a container.
pub const MOUNT: &str = "/opt/kits";
/// The longest installation: a kit can download more than a gigabyte.
const INSTALL_TIMEOUT: Duration = Duration::from_secs(65 * 60);
/// Listing and deleting folders.
const KEEP_TIMEOUT: Duration = Duration::from_secs(10 * 60);
/// Room an installation needs besides the space the workshops keep free.
pub const ROOM: u64 = 3 << 30;
/// The installing container may hold the solver's index of conda-forge in memory.
const INSTALL_MEMORY: i64 = 3 << 30;

/// A kit's folder: its name, a dash, its version (`data-2026.12`).
pub fn valid_folder(folder: &str) -> bool {
    let Some((name, version)) = folder.split_once('-') else {
        return false;
    };
    let name_ok = (1..=31).contains(&name.len())
        && name.starts_with(|c: char| c.is_ascii_lowercase())
        && name.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit());
    let version_ok = (1..=31).contains(&version.len())
        && version.starts_with(|c: char| c.is_ascii_digit())
        && version
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'.');
    name_ok && version_ok
}

/// What to install: the packages of conda-forge (and bioconda), at fixed versions.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Recipe {
    pub id: String,
    pub version: String,
    pub channels: Vec<String>,
    pub packages: Vec<String>,
}

impl Recipe {
    pub fn folder(&self) -> String {
        format!("{}-{}", self.id, self.version)
    }

    fn check(&self) -> Result<(), RunError> {
        let invalid = |m: &str| Err(RunError::Invalid(m.into()));
        if !valid_folder(&self.folder()) {
            return invalid("The name or the version of the kit is not valid.");
        }
        if self.channels.is_empty()
            || !self
                .channels
                .iter()
                .all(|c| c == "conda-forge" || c == "bioconda")
        {
            return invalid("A kit comes from conda-forge, and bioconda.");
        }
        if !(1..=60).contains(&self.packages.len())
            || !self.packages.iter().all(|p| {
                (1..=120).contains(&p.len())
                    && p.starts_with(|c: char| c.is_ascii_lowercase() || c.is_ascii_digit())
                    && p.bytes()
                        .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b"_.-=*".contains(&b))
            })
        {
            return invalid("The packages of the kit are not valid.");
        }
        Ok(())
    }
}

/// A folder of the volume.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Folder {
    pub folder: String,
    /// Its installation ended.
    pub ready: bool,
    pub bytes: u64,
}

/// The last installation that did not end well.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Failure {
    pub folder: String,
    pub message: String,
}

/// The kits of this server.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct KitsState {
    pub folders: Vec<Folder>,
    /// The folder being installed.
    pub installing: Option<String>,
    pub failed: Option<Failure>,
    pub free_bytes: u64,
}

/// What an installation has written so far: its last lines.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Said {
    pub folder: String,
    pub lines: Vec<String>,
}

/// The lines of an installation that are kept, and what is kept of each.
const LINES: usize = 300;
const LINE: usize = 300;

impl Said {
    /// Takes the whole lines out of what was read, without what only a real terminal understands.
    fn take(&mut self, read: &mut Vec<u8>) {
        let Some(end) = read.iter().rposition(|b| *b == b'\n') else {
            return;
        };
        let whole: Vec<u8> = read.drain(..=end).collect();
        for line in String::from_utf8_lossy(&whole).lines() {
            // A line written over itself: what it ended as.
            let line = line.trim_end().rsplit('\r').next().unwrap_or_default();
            let line: String = plain(line).take(LINE).collect();
            if !line.trim().is_empty() {
                self.lines.push(line);
            }
        }
        let over = self.lines.len().saturating_sub(LINES);
        self.lines.drain(..over);
    }
}

/// The characters of a line, without its colours (`ESC [ … letter`) and what else is not written.
fn plain(line: &str) -> impl Iterator<Item = char> + '_ {
    let mut chars = line.chars().peekable();
    std::iter::from_fn(move || {
        loop {
            let c = chars.next()?;
            if c == '\u{1b}' && chars.next_if_eq(&'[').is_some() {
                // Up to the letter that ends it.
                chars.by_ref().find(|c| ('@'..='~').contains(c));
            } else if !c.is_control() {
                return Some(c);
            }
        }
    })
}

/// The disk that holds the kits.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Space {
    pub free_bytes: u64,
}

/// The installations of one controller: one at a time.
#[derive(Default)]
pub struct Kits {
    installing: Arc<StdMutex<Option<String>>>,
    failed: Arc<StdMutex<Option<Failure>>>,
    said: Arc<StdMutex<Said>>,
}

fn lock<T>(m: &StdMutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

fn mount(read_only: bool) -> Value {
    json!({ "Type": "volume", "Source": VOLUME, "Target": MOUNT, "ReadOnly": read_only })
}

impl Settings {
    /// The container that installs a kit: a workshop's, writing in the kits' volume only.
    fn kit_spec(&self, w: &Workshop, net: &runner::RunNet, recipe: &Recipe) -> Value {
        let mut spec = self.spec_for(Some(net));
        spec["Image"] = json!(w.image);
        spec["Entrypoint"] = json!(["/usr/bin/python3", "-I", "/usr/local/lib/bragnan/workshop.py"]);
        spec["Cmd"] = json!([
            "kit-install",
            recipe.folder(),
            serde_json::to_string(recipe).unwrap_or_default()
        ]);
        spec["WorkingDir"] = json!(MOUNT);
        spec["Labels"] = json!({ "bragnan.sandbox": "run", "bragnan.sandbox.kind": "kit" });
        let host = &mut spec["HostConfig"];
        let memory = w.memory_bytes.max(INSTALL_MEMORY);
        host["Memory"] = json!(memory);
        host["MemorySwap"] = json!(memory);
        host["NanoCpus"] = json!(w.nano_cpus);
        host["PidsLimit"] = json!(512);
        host["Tmpfs"] = json!({ "/tmp": "rw,nosuid,nodev,noexec,size=268435456,mode=1777" });
        host["Mounts"] = json!([mount(false)]);
        spec
    }

    /// A keeper on the kits' volume: lists the folders, or deletes one.
    fn kit_keeper_spec(&self, w: &Workshop, args: &[&str]) -> Value {
        let mut spec = self.spec_for(None);
        spec["Image"] = json!(w.image);
        spec["Entrypoint"] = json!(["/usr/local/bin/bragnan-workshop-keep"]);
        spec["Cmd"] = json!(args);
        spec["WorkingDir"] = json!("/");
        spec["Labels"] = json!({ "bragnan.sandbox": "run", "bragnan.sandbox.kind": "keeper" });
        let host = &mut spec["HostConfig"];
        host["Memory"] = json!(256 << 20);
        host["MemorySwap"] = json!(256 << 20);
        host["Tmpfs"] = json!({ "/tmp": "rw,nosuid,nodev,noexec,size=16777216,mode=1777" });
        host["Mounts"] = json!([mount(args[0] == "kits")]);
        spec
    }
}

impl Kits {
    /// The folders of the volume, and the installation in progress or the last one that failed.
    pub async fn state(&self, docker: &Docker, settings: &Settings) -> Result<KitsState, RunError> {
        let w = workshop::ready(settings)?;
        volume(docker).await?;
        let out = keep(docker, &settings.kit_keeper_spec(w, &["kits"])).await?;
        let mut lines = out.lines();
        let free_kb: u64 = lines.next().and_then(|l| l.trim().parse().ok()).unwrap_or(0);
        let folders = lines
            .filter_map(|l| {
                let mut parts = l.split_whitespace();
                let folder = parts.next()?.to_owned();
                let ready = parts.next()? == "1";
                let kb: u64 = parts.next()?.parse().ok()?;
                valid_folder(&folder).then_some(Folder {
                    folder,
                    ready,
                    bytes: kb.saturating_mul(1024),
                })
            })
            .collect();
        Ok(KitsState {
            folders,
            installing: lock(&self.installing).clone(),
            failed: lock(&self.failed).clone(),
            free_bytes: free_kb.saturating_mul(1024),
        })
    }

    /// The free space on the disk that holds the kits, as the engine says it: a screen asks for it every
    /// few seconds, so no container is started for it.
    pub async fn free(&self, docker: &Docker, settings: &Settings) -> Result<Space, RunError> {
        workshop::ready(settings)?;
        docker
            .free_bytes()
            .await
            .map(|free_bytes| Space { free_bytes })
            .ok_or(RunError::Failed)
    }

    /// What the installation in progress has written, or the last one: read from memory, as a screen asks for it
    /// every few seconds.
    pub fn said(&self) -> Said {
        lock(&self.said).clone()
    }

    /// Starts installing a kit, and returns: [`Kits::state`] says when it ends.
    pub async fn install(
        &self,
        docker: &Docker,
        settings: &Settings,
        recipe: Recipe,
    ) -> Result<(), RunError> {
        let w = workshop::ready(settings)?;
        recipe.check()?;
        let folder = recipe.folder();
        {
            let mut installing = lock(&self.installing);
            if installing.is_some() {
                return Err(RunError::Busy);
            }
            *installing = Some(folder.clone());
        }
        let started = async {
            if docker
                .free_bytes()
                .await
                .is_some_and(|free| free < w.keep_free_bytes.saturating_add(ROOM))
            {
                return Err(RunError::Invalid(
                    "The server's disk has too little free space to install a kit.".into(),
                ));
            }
            volume(docker).await?;
            let name = format!("bragnan-sbx-kit-{}", uuid::Uuid::new_v4().simple());
            let net =
                runner::open_network(docker, &w.registries, w.registries.rules.clone(), None, &name).await?;
            let spec = settings.kit_spec(w, &net, &recipe);
            match workshop::start(docker, &name, &spec).await {
                Ok(started) => Ok((started, net)),
                Err(e) => {
                    runner::close_network(docker, net).await;
                    Err(e)
                }
            }
        }
        .await;
        let ((container, mut stream), net) = match started {
            Ok(s) => s,
            Err(e) => {
                *lock(&self.installing) = None;
                return Err(e);
            }
        };
        *lock(&self.failed) = None;
        *lock(&self.said) = Said {
            folder: folder.clone(),
            ..Said::default()
        };
        let said = self.said.clone();
        let (docker, installing, failed) = (docker.clone(), self.installing.clone(), self.failed.clone());
        tokio::spawn(async move {
            let read = async {
                let mut demux = Demux::default();
                let mut buf = vec![0u8; 16 * 1024];
                while let Ok(n) = stream.read(&mut buf).await {
                    if n == 0 {
                        break;
                    }
                    demux.feed(&buf[..n], 64 * 1024, 64 * 1024);
                    lock(&said).take(&mut demux.stderr);
                }
                let status = docker.wait(&container, Duration::from_secs(30)).await;
                (demux, status)
            };
            let done = tokio::time::timeout(INSTALL_TIMEOUT, read).await;
            let _ = docker.remove(&container).await;
            runner::close_network(&docker, net).await;
            let message = match &done {
                Ok((demux, _)) => outcome(&String::from_utf8_lossy(&demux.stdout)),
                Err(_) => Some("The installation took more than an hour.".to_owned()),
            };
            match &message {
                None => tracing::info!(folder, "a kit was installed"),
                Some(m) => tracing::warn!(folder, error = %m, "a kit was not installed"),
            }
            *lock(&failed) = message.map(|message| Failure {
                folder: folder.clone(),
                message,
            });
            *lock(&installing) = None;
        });
        Ok(())
    }

    /// Deletes a kit's folder. Workshops open with it keep their files until they close.
    pub async fn remove(&self, docker: &Docker, settings: &Settings, folder: &str) -> Result<(), RunError> {
        let w = workshop::ready(settings)?;
        if !valid_folder(folder) {
            return Err(RunError::Invalid("The folder of the kit is not valid.".into()));
        }
        if lock(&self.installing).as_deref() == Some(folder) {
            return Err(RunError::Busy);
        }
        volume(docker).await?;
        keep(docker, &settings.kit_keeper_spec(w, &["kits-remove", folder]))
            .await
            .map(|_| ())
    }
}

/// What the installing container's last line says: nothing when the kit was installed.
fn outcome(stdout: &str) -> Option<String> {
    let Some(last) = stdout.lines().rev().find(|l| l.trim_start().starts_with('{')) else {
        return Some("The installation stopped without an answer.".into());
    };
    let Ok(v) = serde_json::from_str::<Value>(last) else {
        return Some("The installation gave an answer that could not be read.".into());
    };
    if v["installed"].as_bool() == Some(true) {
        return None;
    }
    if let Some(e) = v["error"].as_str() {
        return Some(e.chars().take(500).collect());
    }
    if v["timed_out"].as_bool() == Some(true) {
        return Some("The installation took more than an hour.".into());
    }
    // micromamba says why at the end of what it wrote.
    let said: String = v["stderr"]
        .as_str()
        .unwrap_or_default()
        .lines()
        .rev()
        .filter(|l| !l.trim().is_empty())
        .take(4)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect::<Vec<_>>()
        .join("\n");
    Some(if said.is_empty() {
        "The packages could not be installed.".into()
    } else {
        said.chars().take(500).collect()
    })
}

async fn volume(docker: &Docker) -> Result<(), RunError> {
    docker
        .create_volume(VOLUME, &json!({ "bragnan.sandbox": "kits" }))
        .await
        .map_err(workshop::failed("workshop: kits volume not created"))
}

/// Runs a keeper to its end; returns what it wrote.
async fn keep(docker: &Docker, spec: &Value) -> Result<String, RunError> {
    let name = format!("bragnan-sbx-{}", uuid::Uuid::new_v4().simple());
    let (container, mut stream) = workshop::start(docker, &name, spec).await?;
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
                ?status,
                diagnostic = %String::from_utf8_lossy(&demux.stderr).chars().take(300).collect::<String>(),
                "the keeper of the kits failed"
            );
            Err(RunError::Failed)
        }
        Err(_) => Err(RunError::Failed),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folders_are_a_name_and_a_version() {
        for ok in ["data-2026.12", "r-1", "maths2-2026.12.1"] {
            assert!(valid_folder(ok), "{ok}");
        }
        for bad in [
            "data",
            "-2026",
            "Data-1",
            "data-x1",
            "data-1/..",
            "data-1 x",
            "a-b-1",
            "",
        ] {
            assert!(!valid_folder(bad), "{bad}");
        }
    }

    #[test]
    fn a_recipe_is_checked_before_anything_runs() {
        let good = Recipe {
            id: "data".into(),
            version: "2026.12".into(),
            channels: vec!["conda-forge".into()],
            packages: vec!["pandas=3.1.2".into(), "python=3.14.11".into()],
        };
        assert!(good.check().is_ok());
        let with = |f: &dyn Fn(&mut Recipe)| {
            let mut r = good.clone();
            f(&mut r);
            r.check().is_err()
        };
        assert!(with(&|r| r.channels = vec!["defaults".into()]));
        assert!(with(&|r| r.packages = vec!["pandas; rm -rf /".into()]));
        assert!(with(&|r| r.packages.clear()));
        assert!(with(&|r| r.packages = vec!["--channel=evil".into()]));
        assert!(with(&|r| r.version = "latest".into()));
    }

    #[test]
    fn what_an_installation_writes_is_read_line_by_line_and_only_its_end_kept() {
        let mut said = Said::default();
        let mut read = b"Linking numpy\n10%\r90%\rDownloaded scipy\n\nLink".to_vec();
        said.take(&mut read);
        assert_eq!(said.lines, ["Linking numpy", "Downloaded scipy"]);
        // The rest of the line comes later.
        assert_eq!(read, b"Link");
        read.extend(b"ing \x1b[1;32mscipy\x1b[0m\n");
        said.take(&mut read);
        assert_eq!(said.lines[2], "Linking scipy");
        for n in 0..LINES + 5 {
            said.take(&mut format!("{n} {}\n", "x".repeat(LINE * 2)).into_bytes());
        }
        assert_eq!(said.lines.len(), LINES);
        assert!(said.lines[0].starts_with("5 ") && said.lines[0].chars().count() == LINE);
    }

    #[test]
    fn the_installation_says_why_it_failed() {
        assert_eq!(outcome(r#"{"installed": true}"#), None);
        assert_eq!(
            outcome(r#"{"installed": false, "error": "A kit has 1 to 60 packages."}"#).as_deref(),
            Some("A kit has 1 to 60 packages.")
        );
        let said = outcome(
            r#"{"installed": false, "exit_code": 1, "stderr": "a\nb\n\ncritical: nothing provides x\n"}"#,
        );
        assert_eq!(said.as_deref(), Some("a\nb\ncritical: nothing provides x"));
        assert!(outcome("").is_some());
    }
}
