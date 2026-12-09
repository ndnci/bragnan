//! One run: a fresh hardened container, the program in, the results out, the container removed.

use std::time::{Duration, Instant};

use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

use crate::archive;
use crate::docker::{Demux, Docker};
use crate::{DEFAULT_TIMEOUT, MAX_OUTPUT_BYTES, MAX_TIMEOUT, Outcome, RunError, RunRequest, RunResult};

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
}

impl Settings {
    pub fn isolation(&self) -> &'static str {
        if self.runtime.as_deref() == Some("runsc") {
            "gvisor"
        } else {
            "container"
        }
    }

    /// The container: no network, no capabilities, read-only root, unprivileged user, limits.
    pub fn spec(&self) -> Value {
        let mut host = json!({
            "NetworkMode": "none",
            "ReadonlyRootfs": true,
            "CapDrop": ["ALL"],
            "SecurityOpt": ["no-new-privileges:true"],
            "Privileged": false,
            "Memory": self.memory_bytes,
            "MemorySwap": self.memory_bytes,
            "NanoCpus": self.nano_cpus,
            "PidsLimit": self.pids,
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
        json!({
            "Image": self.image,
            "Cmd": ["/usr/local/bin/bragnan-run"],
            "User": USER,
            "WorkingDir": "/work",
            "Env": [
                "HOME=/tmp",
                "LANG=C.UTF-8",
                "PATH=/usr/local/bin:/usr/bin:/bin",
                "PYTHONDONTWRITEBYTECODE=1",
                "MPLCONFIGDIR=/tmp"
            ],
            "AttachStdin": true,
            "AttachStdout": true,
            "AttachStderr": true,
            "OpenStdin": true,
            "StdinOnce": true,
            "Tty": false,
            "NetworkDisabled": true,
            "Labels": { "bragnan.sandbox": "run" },
            "HostConfig": host,
        })
    }
}

/// Runs a request to the end. The container is removed whatever happens.
pub async fn run(docker: &Docker, s: &Settings, req: &RunRequest) -> Result<RunResult, RunError> {
    let timeout = req.timeout_secs.unwrap_or(DEFAULT_TIMEOUT).clamp(1, MAX_TIMEOUT);
    let input = archive::input(req, timeout)?;
    let name = format!("bragnan-sbx-{}", uuid::Uuid::now_v7().simple());
    let id = docker.create(&name, &s.spec()).await.map_err(|e| {
        tracing::error!(error = %e, "sandbox container not created");
        RunError::Failed
    })?;
    let started = Instant::now();
    let outcome = drive(docker, &id, input, Duration::from_secs(timeout.into())).await;
    if let Err(e) = docker.remove(&id).await {
        tracing::warn!(error = %e, container = %id, "sandbox container not removed (cleaned at restart)");
    }
    let (demux, finished) = outcome?;
    let duration_ms = started.elapsed().as_millis() as u64;

    if !finished {
        return Ok(RunResult {
            outcome: Outcome::TimedOut,
            exit_code: None,
            stdout: String::new(),
            stderr: String::new(),
            stdout_truncated: false,
            stderr_truncated: false,
            files: Vec::new(),
            duration_ms,
            isolation: s.isolation().into(),
        });
    }
    if demux.overflow || demux.stdout.is_empty() {
        // No results archive: the runtime itself failed (bad image, nothing written).
        tracing::warn!(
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
    Ok(RunResult {
        outcome,
        exit_code,
        stdout: String::from_utf8_lossy(&r.stdout).into_owned(),
        stderr: String::from_utf8_lossy(&r.stderr).into_owned(),
        stdout_truncated: r.stdout_truncated,
        stderr_truncated: r.stderr_truncated,
        files: r.files,
        duration_ms,
        isolation: s.isolation().into(),
    })
}

/// Attaches, starts, sends the input, collects the output until the container stops or the
/// deadline passes (then kills it). Returns the output and whether it finished in time.
async fn drive(
    docker: &Docker,
    id: &str,
    input: Vec<u8>,
    limit: Duration,
) -> Result<(Demux, bool), RunError> {
    let failed = |e: crate::docker::DockerError| {
        tracing::error!(error = %e, "sandbox run failed");
        RunError::Failed
    };
    let stream = docker.attach(id).await.map_err(failed)?;
    docker.start(id).await.map_err(failed)?;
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
            let _ = docker.wait(id, Duration::from_secs(10)).await;
            Ok((demux, true))
        }
        Err(_) => {
            let _ = docker.kill(id).await;
            Ok((Demux::default(), false))
        }
    }
}

/// Removes containers left by a previous controller (crash, restart).
pub async fn clean_leftovers(docker: &Docker) {
    match docker.labeled(LABEL).await {
        Ok(ids) => {
            for id in ids {
                let _ = docker.remove(&id).await;
            }
        }
        Err(e) => tracing::warn!(error = %e, "could not list leftover sandbox containers"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn containers_are_locked_down() {
        let s = Settings {
            image: "runtime:test".into(),
            runtime: Some("runsc".into()),
            memory_bytes: 512 << 20,
            nano_cpus: 1_000_000_000,
            pids: 128,
            work_bytes: 256 << 20,
        };
        let spec = s.spec();
        let h = &spec["HostConfig"];
        assert_eq!(h["NetworkMode"], "none");
        assert_eq!(h["ReadonlyRootfs"], true);
        assert_eq!(h["CapDrop"], json!(["ALL"]));
        assert_eq!(h["Privileged"], false);
        assert_eq!(h["Runtime"], "runsc");
        assert_eq!(h["MemorySwap"], h["Memory"]);
        assert!(h.get("Binds").is_none() && h.get("Mounts").is_none());
        assert_eq!(spec["User"], USER);
        assert_eq!(spec["NetworkDisabled"], true);
        assert_eq!(s.isolation(), "gvisor");
        let plain = Settings { runtime: None, ..s };
        assert!(plain.spec()["HostConfig"].get("Runtime").is_none());
        assert_eq!(plain.isolation(), "container");
    }
}
