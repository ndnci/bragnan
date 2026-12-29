//! macOS: a small Linux machine with Lima, whose version and checksums are those of the development machine
//! (deploy/vm/lima.lock). Nothing of the Mac is shared with it, and only the port of Bragnan comes back.

use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use anyhow::Context as _;
use sha2::{Digest as _, Sha256};

use super::{Job, Next, Stop, quiet};

const LOCK: &str = include_str!("../../../../../deploy/vm/lima.lock");
const NAME: &str = "bragnan";

fn locked(name: &str) -> Option<&'static str> {
    LOCK.lines()
        .find_map(|line| line.strip_prefix(name)?.strip_prefix('='))
}

/// Short: the names of sockets have a limit, which the folder of the app would pass.
fn folder() -> PathBuf {
    std::env::home_dir().unwrap_or_default().join(".bragnan")
}

fn program() -> PathBuf {
    folder()
        .join(format!("lima-{}", locked("LIMA_VERSION").unwrap_or_default()))
        .join("bin")
        .join("limactl")
}

fn lima(args: &[&str]) -> Command {
    let mut command = quiet(program());
    command.env("LIMA_HOME", folder().join("lima")).args(args);
    command
}

pub fn inside(args: &[&str]) -> Command {
    let mut command = lima(&["shell", "--workdir", "/", NAME, "sudo"]);
    command.args(args);
    command
}

pub fn stop() -> Command {
    lima(&["stop", NAME])
}

pub fn start() -> std::io::Result<bool> {
    lima(&["start", "--tty=false", NAME])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map(|s| s.success())
}

/// The machine, sized from the Mac: half of its memory, 8 GB at most, half of its processors, and a disk of 60 GB at most
/// that grows with what it holds.
fn machine(memory_gb: u64, room_gb: u64, processors: usize, port: u16) -> String {
    format!(
        "minimumLimaVersion: 2.0.0
base:
  - template:_images/ubuntu-24.04
cpus: {}
memory: {}GiB
disk: {}GiB
mounts: []
ssh:
  forwardAgent: false
  loadDotSSHPubKeys: false
containerd:
  system: false
  user: false
portForwards:
  - guestPort: {port}
    hostIP: 127.0.0.1
    hostPort: {port}
  - guestIP: 0.0.0.0
    guestIPMustBeZero: false
    proto: any
    ignore: true
",
        (processors / 2).clamp(2, 8),
        (memory_gb / 2).clamp(2, 8),
        room_gb.min(60),
    )
}

pub fn prepare(job: &Job, port: u16, room_gb: u64) -> Result<Next, Stop> {
    job.part("linux");
    if !program().exists() {
        download(job).map_err(|e| Stop {
            why: "here_mac",
            said: Some(format!("{e:#}")),
        })?;
    }
    let (_, all) = job.ask(lima(&["list", "--format", "{{.Name}}"]));
    if all.lines().any(|name| name.trim() == NAME) {
        // One that runs answers that it does.
        job.run(lima(&["start", "--tty=false", NAME]), None)?;
    } else {
        let processors = std::thread::available_parallelism().map_or(2, usize::from);
        let file = folder().join("machine.yaml");
        std::fs::write(
            &file,
            machine(super::memory().unwrap_or(4), room_gb, processors, port),
        )
        .map_err(anyhow::Error::from)?;
        let name = format!("--name={NAME}");
        let file = file.to_string_lossy().into_owned();
        job.run(
            lima(&["start", "--tty=false", &name, "--timeout=30m", &file]),
            None,
        )?;
    }
    Ok(Next::Go)
}

/// Lima, from its releases, only when it is the file whose checksum is known here.
fn download(job: &Job) -> anyhow::Result<()> {
    let version = locked("LIMA_VERSION").context("no version of Lima")?;
    let system = if cfg!(target_os = "macos") {
        "Darwin"
    } else {
        "Linux"
    };
    let processor = match (std::env::consts::ARCH, system) {
        ("aarch64", "Darwin") => "arm64",
        (other, _) => other,
    };
    let want = locked(&format!("LIMA_SHA256_{system}_{processor}")).context("no Lima for this processor")?;
    let place = folder().join(format!("lima-{version}"));
    let part = folder().join(format!("lima-{version}.part"));
    std::fs::remove_dir_all(&part).ok();
    std::fs::create_dir_all(&part)?;
    let archive = part.join("lima.tar.gz");
    let url = format!(
        "https://github.com/lima-vm/lima/releases/download/v{version}/lima-{version}-{system}-{processor}.tar.gz"
    );
    let mut curl = Command::new("curl");
    curl.args(["-fsSL", "--proto", "=https", "--tlsv1.2", "-o"])
        .arg(&archive)
        .arg(&url);
    job.run(curl, None)
        .map_err(|e| anyhow::anyhow!("{}", e.said.unwrap_or_default()))?;
    anyhow::ensure!(sum(&archive)? == want, "{url} is not the file that is expected");
    let mut tar = Command::new("tar");
    tar.arg("-xzf").arg(&archive).arg("-C").arg(&part);
    job.run(tar, None)
        .map_err(|e| anyhow::anyhow!("{}", e.said.unwrap_or_default()))?;
    std::fs::remove_file(&archive)?;
    std::fs::rename(&part, &place)?;
    Ok(())
}

fn sum(file: &Path) -> anyhow::Result<String> {
    Ok(Sha256::digest(std::fs::read(file)?)
        .iter()
        .fold(String::new(), |mut all, b| {
            write!(all, "{b:02x}").ok();
            all
        }))
}

/// The machine and all it holds, and Lima.
pub fn remove(job: &Job) -> Result<(), Stop> {
    if program().exists() {
        job.run(lima(&["delete", "--force", NAME]), None)?;
    }
    std::fs::remove_dir_all(folder()).ok();
    Ok(())
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn lima_is_the_one_that_is_locked() {
        assert!(locked("LIMA_VERSION").unwrap().split('.').count() == 3);
        for processor in ["arm64", "x86_64"] {
            assert_eq!(
                locked(&format!("LIMA_SHA256_Darwin_{processor}")).unwrap().len(),
                64
            );
        }
    }

    #[test]
    fn the_machine_leaves_half_to_the_mac_and_shares_nothing() {
        let small = machine(8, 40, 4, 3000);
        assert!(small.contains("memory: 4GiB") && small.contains("cpus: 2") && small.contains("disk: 40GiB"));
        assert!(small.contains("mounts: []") && small.contains("hostPort: 3000"));
        let large = machine(64, 900, 24, 3000);
        assert!(large.contains("memory: 8GiB") && large.contains("disk: 60GiB"));
    }
}
