//! Whether the engine starts containers, and what happens when it does not (ADR-0127).
//!
//! A container that is refused is not free: gVisor may leave its process and its shim running on
//! the server, where the engine no longer shows them. So the sandbox turns itself off instead of
//! trying for ever. Every creation of a container passes here:
//!
//! - a refused start, or an engine that stops answering, puts the engine **in doubt**: requests wait
//!   while one empty program is tried, because the refusal may be about one program only (a command
//!   that does not exist);
//! - when that one does not start either, the sandbox is **off**: every request is refused at once,
//!   without asking the engine anything. It is tried again [`AGAIN`] times, later and later;
//! - then nothing is tried until something changes: the controller restarts, the engine is another
//!   one ([`crate::docker::Docker::fingerprint`]), or an administrator asks.

use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tokio::sync::watch;

use crate::docker::{Docker, DockerError};
use crate::runner::Settings;

/// When an engine that starts nothing is tried again by itself: twice, then no more.
pub const AGAIN: [Duration; 2] = [Duration::from_secs(15 * 60), Duration::from_secs(2 * 3600)];
/// How long a controller has been up before it tries the engine by itself: one that restarts in a
/// loop tries nothing.
pub const FIRST_LOOK: Duration = Duration::from_secs(60);
/// How often an engine that is off is looked at, to see whether it is another one. One question, no
/// container.
const LOOK: Duration = Duration::from_secs(300);
/// When an engine that is off is tried again and looked at.
#[derive(Debug, Clone, Copy)]
pub struct Pace {
    pub again: [Duration; 2],
    pub look: Duration,
}

impl Default for Pace {
    fn default() -> Self {
        Pace {
            again: AGAIN,
            look: LOOK,
        }
    }
}

/// Unanswered calls in a row that put the engine in doubt.
const SILENCES: u32 = 2;
/// How long the empty program may take to end.
const PROOF: Duration = Duration::from_secs(60);
/// How long a request waits for the outcome of a doubt.
const SETTLE: Duration = Duration::from_secs(90);

/// What is wrong with an engine that is off.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Trouble {
    /// It refuses to start containers.
    Refused,
    /// It does not answer in time.
    Silent,
    /// The image of the sandbox could not be downloaded.
    Image,
    /// The engine has no gVisor, which this sandbox needs.
    NoGvisor,
}

/// Why the sandbox is off.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Off {
    pub trouble: Trouble,
    /// The engine's own words.
    pub why: String,
    /// Since when, in seconds.
    pub since: u64,
    /// When it is tried again, in seconds; absent: only when something changes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub next_try: Option<u64>,
    /// Programs of the runtime still running on the server that the engine no longer knows; absent
    /// when they could not be counted.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub left_running: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum State {
    /// Nothing was started yet: requests go through.
    Untried,
    On,
    /// An empty program is about to be tried.
    Doubt,
    Off(Off),
}

#[derive(Debug)]
struct Inner {
    /// Proofs that failed in a row.
    tries: u32,
    silences: u32,
    /// The engine that failed.
    engine: Option<String>,
    /// When it is tried again by itself.
    next: Option<Instant>,
}

#[derive(Debug)]
pub struct Gate {
    state: watch::Sender<State>,
    inner: Mutex<Inner>,
    pace: Pace,
}

impl Default for Gate {
    fn default() -> Self {
        Gate::paced(Pace::default())
    }
}

impl Gate {
    /// A gate that tries again at another pace, for tests.
    pub fn paced(pace: Pace) -> Self {
        Gate {
            pace,
            state: watch::Sender::new(State::Untried),
            inner: Mutex::new(Inner {
                tries: 0,
                silences: 0,
                engine: None,
                next: None,
            }),
        }
    }
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

impl Gate {
    fn inner(&self) -> std::sync::MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Lets a creation through; waits while the engine is in doubt.
    pub(crate) async fn pass(&self) -> Result<(), DockerError> {
        let mut seen = self.state.subscribe();
        let settled = async {
            seen.wait_for(|s| *s != State::Doubt)
                .await
                .map_or(State::Untried, |s| s.clone())
        };
        match tokio::time::timeout(SETTLE, settled).await {
            Ok(State::Off(off)) => Err(DockerError::Off(off.why)),
            Ok(_) => Ok(()),
            Err(_) => Err(DockerError::Off(
                "it is being checked, which takes longer than usual".into(),
            )),
        }
    }

    /// What a creation or a start said of the engine.
    pub(crate) fn heard(&self, what: Heard<'_>) {
        let doubt = match what {
            Heard::Started => {
                self.inner().silences = 0;
                self.state.send_if_modified(|s| {
                    let new = *s == State::Untried;
                    if new {
                        *s = State::On;
                    }
                    new
                });
                false
            }
            Heard::Failed(DockerError::Refused { status, .. }) => *status >= 500,
            Heard::Failed(DockerError::Timeout) => {
                let mut i = self.inner();
                i.silences += 1;
                i.silences >= SILENCES
            }
            // No engine to ask, or a program removed meanwhile: it says nothing about starting.
            Heard::Failed(_) => false,
        };
        if doubt {
            self.state.send_if_modified(|s| {
                let new = matches!(s, State::Untried | State::On);
                if new {
                    *s = State::Doubt;
                }
                new
            });
        }
    }

    /// Tries the engine again whatever it said before: an administrator asks, or it is another one.
    pub fn again(&self) {
        self.inner().tries = 0;
        self.state.send_replace(State::Doubt);
    }

    /// Tries it if nobody did.
    pub fn first_look(&self) {
        self.state.send_if_modified(|s| {
            let new = *s == State::Untried;
            if new {
                *s = State::Doubt;
            }
            new
        });
    }

    /// Waits for the end of a doubt; whether containers start.
    pub async fn settled(&self) -> bool {
        self.pass().await.is_ok()
    }

    /// Whether containers start; `None` before the first one, or while it is being checked.
    pub fn starts(&self) -> Option<bool> {
        match &*self.state.borrow() {
            State::Untried | State::Doubt => None,
            State::On => Some(true),
            State::Off(_) => Some(false),
        }
    }

    pub fn off(&self) -> Option<Off> {
        match &*self.state.borrow() {
            State::Off(off) => Some(off.clone()),
            _ => None,
        }
    }

    /// Records the outcome of a proof.
    fn proved(&self, outcome: Result<(), (Trouble, String)>, engine: Option<String>, left: Option<u64>) {
        let next = {
            let mut i = self.inner();
            i.silences = 0;
            match &outcome {
                Ok(()) => i.tries = 0,
                Err(_) => {
                    i.tries += 1;
                    i.engine = engine;
                }
            }
            let next = self.pace.again.get(i.tries.saturating_sub(1) as usize).copied();
            i.next = next.map(|d| Instant::now() + d);
            next
        };
        let state = match outcome {
            Ok(()) => State::On,
            Err((trouble, why)) => State::Off(Off {
                trouble,
                why,
                since: now(),
                next_try: next.map(|d| now() + d.as_secs()),
                left_running: left,
            }),
        };
        self.state.send_replace(state);
    }
}

/// What the engine answered.
pub(crate) enum Heard<'a> {
    Started,
    Failed(&'a DockerError),
}

/// Settles every doubt, one empty program at a time, for as long as the controller lives.
pub async fn guard(docker: &Docker, settings: &Settings) {
    let gate = docker.gate.clone();
    let mut state = gate.state.subscribe();
    loop {
        let now_state = state.borrow_and_update().clone();
        match now_state {
            State::Doubt => {
                let outcome = prove(docker, settings).await;
                let (engine, left) = match &outcome {
                    Ok(()) => {
                        tracing::info!("the sandbox starts programs");
                        (None, None)
                    }
                    Err((trouble, why)) => {
                        let left = match trouble {
                            Trouble::Refused => left_running(docker, settings).await,
                            _ => None,
                        };
                        tracing::error!(
                            ?trouble,
                            %why,
                            left_running = left,
                            "the sandbox starts no program: it is off, and refuses every request until \
                             something changes"
                        );
                        (docker.fingerprint().await.ok(), left)
                    }
                };
                gate.proved(outcome, engine, left);
            }
            State::Off(_) => {
                let next = gate.inner().next;
                let wait = next.map_or(gate.pace.look, |at| {
                    at.saturating_duration_since(Instant::now()).min(gate.pace.look)
                });
                tokio::select! {
                    r = state.changed() => if r.is_err() { return },
                    () = tokio::time::sleep(wait) => {
                        if next.is_some_and(|at| at <= Instant::now()) {
                            gate.state.send_replace(State::Doubt);
                        } else if let Ok(engine) = docker.fingerprint().await {
                            let before = gate.inner().engine.clone();
                            match before {
                                Some(b) if b != engine => {
                                    tracing::info!("the container engine changed: trying the sandbox again");
                                    gate.again();
                                }
                                Some(_) => {}
                                // It did not answer when it failed: this one is the first known.
                                None => gate.inner().engine = Some(engine),
                            }
                        }
                    }
                }
            }
            State::Untried | State::On => {
                if state.changed().await.is_err() {
                    return;
                }
            }
        }
    }
}

/// Starts one empty program, exactly as a run without network would, and waits for its end.
async fn prove(docker: &Docker, s: &Settings) -> Result<(), (Trouble, String)> {
    let trouble = |e: DockerError| match e {
        DockerError::Refused { message, status } if message.is_empty() => {
            (Trouble::Refused, format!("the engine answered {status}"))
        }
        DockerError::Refused { message, .. } => (Trouble::Refused, message),
        other => (Trouble::Silent, other.to_string()),
    };
    let docker = docker.unguarded();
    if let Some(runtime) = &s.runtime
        && !docker.has_runtime(runtime).await.map_err(trouble)?
    {
        return Err((
            Trouble::NoGvisor,
            format!("the engine has no runtime named {runtime}"),
        ));
    }
    if !docker.image_exists(&s.image).await.map_err(trouble)? {
        tracing::info!(image = %s.image, "pulling the sandbox runtime image");
        docker
            .pull(&s.image)
            .await
            .map_err(|e| (Trouble::Image, format!("{}: {e}", s.image)))?;
    }
    let mut spec = s.spec_for(None);
    spec["Entrypoint"] = json!(["/bin/true"]);
    spec["Cmd"] = Value::Null;
    quietly(&docker, &spec).await.map_err(trouble).map(|_| ())
}

/// Runs a container of the controller's own to its end, and removes it whatever happens.
async fn quietly(docker: &Docker, spec: &Value) -> Result<i64, DockerError> {
    let name = format!("bragnan-sbx-{}", uuid::Uuid::now_v7().simple());
    let id = docker.create(&name, spec).await?;
    let ended = async {
        docker.start(&id).await?;
        docker.wait(&id, PROOF).await
    }
    .await;
    if let Err(e) = docker.remove(&id).await {
        tracing::warn!(error = %e, container = %id, "sandbox container not removed (cleaned at restart)");
    }
    ended
}

/// The identifiers of the containers that have a process of gVisor or a shim on the server.
const LOOK_AT_PROCESSES: &str = r#"for f in /proc/[0-9]*/cmdline; do tr '\0' ' ' <"$f" 2>/dev/null; echo; done | grep -aE '^[^ ]*(runsc|containerd-shim)' | grep -aoE '[0-9a-f]{64}' | sort -u"#;

/// Counts what refused containers left running on the server: the engine forgot them, so only the
/// list of its processes shows them. A container of the runtime image reads that list: without
/// network, privileges or files of the server, under a program written here, and only identifiers
/// come out of it. `None` when it could not be read.
pub async fn left_running(docker: &Docker, s: &Settings) -> Option<u64> {
    let docker = docker.unguarded();
    if docker.is_podman().await.ok()? {
        // Its service starts everything under gVisor, which shows a program no process of the server.
        return None;
    }
    let mut spec = s.spec_for(None);
    spec["Entrypoint"] = json!(["/bin/bash", "-c", LOOK_AT_PROCESSES]);
    spec["Cmd"] = Value::Null;
    if let Some(host) = spec["HostConfig"].as_object_mut() {
        // gVisor has processes of its own, and it is what does not start.
        host.remove("Runtime");
        host.insert("PidMode".into(), json!("host"));
    }
    let name = format!("bragnan-sbx-{}", uuid::Uuid::now_v7().simple());
    let id = docker.create(&name, &spec).await.ok()?;
    let read = async {
        let mut stream = docker.attach(&id).await.ok()?;
        docker.start(&id).await.ok()?;
        let mut demux = crate::docker::Demux::default();
        let mut buf = vec![0u8; 16 * 1024];
        loop {
            match tokio::io::AsyncReadExt::read(&mut stream, &mut buf).await {
                Ok(0) | Err(_) => break,
                Ok(n) => demux.feed(&buf[..n], 1 << 20, 4096),
            }
        }
        (docker.wait(&id, Duration::from_secs(10)).await.ok()? <= 1).then_some(demux.stdout)
    };
    let seen = tokio::time::timeout(PROOF, read).await.ok().flatten();
    let _ = docker.remove(&id).await;
    let known = docker.all_containers().await.ok()?;
    let seen = String::from_utf8(seen?).ok()?;
    Some(forgotten(&seen, &id, &known))
}

/// How many of the containers seen among the processes the engine does not know.
fn forgotten(seen: &str, me: &str, known: &[String]) -> u64 {
    seen.lines()
        .map(str::trim)
        .filter(|id| id.len() == 64 && *id != me && !known.iter().any(|k| k == id))
        .count() as u64
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    fn refused(status: u16) -> DockerError {
        DockerError::Refused {
            status,
            message: "cannot run with network enabled in root network namespace".into(),
        }
    }

    #[tokio::test]
    async fn an_engine_that_is_off_is_not_asked_anything() {
        let g = Gate::default();
        assert_eq!(g.starts(), None);
        assert!(g.pass().await.is_ok());
        g.heard(Heard::Failed(&refused(500)));
        assert_eq!(*g.state.borrow(), State::Doubt);
        g.proved(
            Err((Trouble::Refused, "no".into())),
            Some("engine 1".into()),
            Some(3),
        );
        assert!(matches!(g.pass().await, Err(DockerError::Off(why)) if why == "no"));
        assert_eq!(g.off().and_then(|o| o.left_running), Some(3));
        // What was already on its way changes nothing.
        g.heard(Heard::Started);
        g.heard(Heard::Failed(&refused(500)));
        assert_eq!(g.starts(), Some(false));
    }

    #[test]
    fn it_is_tried_again_later_and_later_then_no_more() {
        let g = Gate::default();
        let mut waits = Vec::new();
        for _ in 0..6 {
            g.proved(Err((Trouble::Refused, "no".into())), None, None);
            waits.push(g.off().unwrap().next_try.map(|at| at.saturating_sub(now())));
        }
        assert!(
            waits[0].is_some_and(|w| w.abs_diff(900) < 5) && waits[1].is_some_and(|w| w.abs_diff(7200) < 5)
        );
        assert_eq!(&waits[2..], &[None; 4]);
        // An administrator asks: the count starts over.
        g.again();
        g.proved(Err((Trouble::Refused, "no".into())), None, None);
        assert!(g.off().unwrap().next_try.is_some());
        g.again();
        g.proved(Ok(()), None, None);
        assert_eq!((g.starts(), g.off()), (Some(true), None));
    }

    #[test]
    fn a_program_that_is_wrong_says_nothing_of_the_engine() {
        let g = Gate::default();
        g.heard(Heard::Started);
        for status in [400, 404, 409] {
            g.heard(Heard::Failed(&refused(status)));
        }
        g.heard(Heard::Failed(&DockerError::Unreachable("no socket".into())));
        g.heard(Heard::Failed(&DockerError::Timeout));
        assert_eq!(g.starts(), Some(true));
        g.heard(Heard::Failed(&DockerError::Timeout));
        assert_eq!(*g.state.borrow(), State::Doubt);
    }

    #[test]
    fn what_the_engine_forgot_is_counted() {
        let id = |c: char| c.to_string().repeat(64);
        let seen = format!("{}\n{}\n{}\n{}\nshort\n", id('a'), id('b'), id('c'), id('d'));
        assert_eq!(forgotten(&seen, &id('a'), &[id('b')]), 2);
        assert_eq!(forgotten("", &id('a'), &[]), 0);
    }
}
