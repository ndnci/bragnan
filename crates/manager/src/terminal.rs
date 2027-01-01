//! A terminal of the machine, for an administrator (ADR-0263). Bragnan's own server never has it: it passes on what is
//! typed and what is shown, and [`crate::proof`] decides who opens one.
//!
//! The shell is the one of the person who owns the folder of the install, on the machine itself. It closes by itself: nothing
//! typed for a while, nobody looking any more, or too long in all.

use std::collections::{HashMap, VecDeque};
use std::path::Path;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use axum::body::Bytes;
use futures_util::Stream;
use pty_process::{OwnedWritePty, Size};
use serde::{Deserialize, Serialize};
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
use tokio::sync::{Notify, watch};
use tokio::time::Instant;
use uuid::Uuid;

use crate::install::{self, Install};
use crate::native::as_it_is;
use crate::proof::{Proof, Refused};
use crate::received::{self, Lost, Place, Reach, Received};

/// Nothing typed.
pub const IDLE: Duration = Duration::from_secs(15 * 60);
/// Nobody receives what it shows: the window was closed, or the connection was lost for good.
pub const UNSEEN: Duration = Duration::from_secs(60);
/// Of a terminal, and of a code: whatever Bragnan asks for, one code never gives more than this.
const LONGEST: Duration = Duration::from_secs(8 * 60 * 60);
/// At the same time.
const MOST: usize = 3;
/// What is kept for a window that comes back.
const KEPT: usize = 256 * 1024;
/// A program that does not read what is typed.
const TYPING: Duration = Duration::from_secs(5);
/// What is typed or pasted at once.
pub const MOST_TYPED: usize = 64 * 1024;

const LABEL: &str = "bragnan.manager=terminal";

/// What Bragnan sends to open one.
#[derive(Clone, Serialize, Deserialize)]
pub struct Open {
    /// The session that asks: nobody else sees or uses this terminal.
    pub owner: String,
    /// Who it is, for the log.
    pub who: String,
    /// Empty while the one before is still good.
    pub code: String,
    /// How many seconds a code is good for other terminals of this session: 0 for none.
    #[serde(default)]
    pub keep: u64,
    pub cols: u16,
    pub rows: u16,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Opened {
    pub id: Uuid,
}

/// Whether a terminal can be opened here, and what to do when it cannot.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Can {
    Ready,
    /// It was never allowed on the server itself.
    NotAllowed,
    /// The engine has no hold on the machine, on purpose.
    Rootless,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct About {
    pub can: Can,
    /// Seconds during which every code is refused, after too many wrong ones.
    pub wait: i64,
    /// Seconds during which the session that asks needs no other code.
    #[serde(default)]
    pub trusted: u64,
    /// The folder of the install, for the command that allows it.
    pub folder: String,
}

/// Why one did not open.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Why {
    NotAllowed,
    Rootless,
    /// None was given, and the one before is not good any more.
    CodeNeeded,
    WrongCode,
    Wait,
    TooMany,
    Failed,
}

/// Why it ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum End {
    /// `exit`, or the shell could not start.
    Left,
    /// Closed from Bragnan.
    Closed,
    Idle,
    Unseen,
    TooLong,
    /// The manager is being replaced or stopped.
    Stopped,
}

/// What it showed lately, by its place in all that it showed.
#[derive(Default)]
struct Shown {
    /// The place of the first byte kept.
    from: u64,
    bytes: VecDeque<u8>,
}

impl Shown {
    fn end(&self) -> u64 {
        self.from + self.bytes.len() as u64
    }

    fn push(&mut self, new: &[u8]) {
        self.bytes.extend(new);
        let over = self.bytes.len().saturating_sub(KEPT);
        self.bytes.drain(..over);
        self.from += over as u64;
    }

    /// What follows `after`; all that is kept when it is too old, or of another terminal.
    fn since(&self, after: u64) -> Vec<u8> {
        let skip = if (self.from..=self.end()).contains(&after) {
            usize::try_from(after - self.from).unwrap_or(0)
        } else {
            0
        };
        self.bytes.iter().skip(skip).copied().collect()
    }
}

struct Seen {
    viewers: usize,
    /// The last time somebody was there.
    last: Instant,
}

pub struct Terminal {
    owner: String,
    input: tokio::sync::Mutex<OwnedWritePty>,
    shown: Mutex<Shown>,
    /// The place of the last byte shown, then why it ended.
    now: watch::Sender<(u64, Option<End>)>,
    typed: Mutex<Instant>,
    seen: Mutex<Seen>,
    ending: Mutex<Option<End>>,
    end: Notify,
    /// How a file gets there.
    way: Way,
    /// One file at a time.
    receiving: tokio::sync::Mutex<()>,
}

fn held<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

/// A part of what a terminal shows.
#[derive(Debug, PartialEq, Eq)]
pub enum Part {
    /// The place after it, and what it is.
    Text(u64, Vec<u8>),
    End(End),
}

/// Somebody looks, until this is dropped.
pub struct Viewer {
    terminal: Arc<Terminal>,
    now: watch::Receiver<(u64, Option<End>)>,
    after: u64,
    over: bool,
}

impl Drop for Viewer {
    fn drop(&mut self) {
        let mut seen = held(&self.terminal.seen);
        seen.viewers -= 1;
        seen.last = Instant::now();
    }
}

impl Viewer {
    /// What comes next; `None` once its end was said.
    pub async fn read(&mut self) -> Option<Part> {
        if self.over {
            return None;
        }
        loop {
            let (end, ended) = *self.now.borrow_and_update();
            if self.after != end {
                let text = held(&self.terminal.shown).since(self.after);
                self.after = end;
                return Some(Part::Text(end, text));
            }
            if let Some(why) = ended {
                self.over = true;
                return Some(Part::End(why));
            }
            if self.now.changed().await.is_err() {
                return None;
            }
        }
    }
}

impl Terminal {
    pub fn view(self: &Arc<Self>, after: u64) -> Viewer {
        held(&self.seen).viewers += 1;
        Viewer {
            now: self.now.subscribe(),
            // A place of the future is of another terminal.
            after: if after <= self.now.borrow().0 { after } else { 0 },
            terminal: self.clone(),
            over: false,
        }
    }

    pub async fn write(&self, bytes: &[u8]) -> Result<(), String> {
        *held(&self.typed) = Instant::now();
        let typing = async { self.input.lock().await.write_all(bytes).await };
        match tokio::time::timeout(TYPING, typing).await {
            Ok(done) => done.map_err(|e| e.to_string()),
            Err(_) => Err("what runs there does not read what is typed".into()),
        }
    }

    pub async fn resize(&self, cols: u16, rows: u16) -> Result<(), String> {
        let size = size(cols, rows);
        self.input.lock().await.resize(size).map_err(|e| e.to_string())
    }

    pub fn close(&self, why: End) {
        held(&self.ending).get_or_insert(why);
        self.end.notify_one();
    }

    /// Why it should end now, if it should.
    fn over(&self, limits: &Limits, opened: Instant) -> Option<End> {
        if held(&self.typed).elapsed() >= limits.idle {
            return Some(End::Idle);
        }
        let seen = held(&self.seen);
        if seen.viewers == 0 && seen.last.elapsed() >= limits.unseen {
            return Some(End::Unseen);
        }
        (opened.elapsed() >= limits.longest).then_some(End::TooLong)
    }
}

fn size(cols: u16, rows: u16) -> Size {
    Size::new(rows.clamp(2, 500), cols.clamp(10, 1000))
}

/// Where the shell runs.
#[derive(Debug, Clone)]
enum Way {
    Container(String),
    Unit(String),
    /// Beside this program, in the tests.
    #[cfg(test)]
    Here,
}

async fn said(program: &str, args: &[&str]) -> Option<String> {
    let asked = tokio::process::Command::new(program)
        .args(args)
        .stdin(std::process::Stdio::null())
        .kill_on_drop(true)
        .output();
    let done = tokio::time::timeout(Duration::from_secs(10), asked)
        .await
        .ok()?
        .ok()?;
    done.status
        .success()
        .then(|| String::from_utf8_lossy(&done.stdout).trim().to_owned())
}

impl Way {
    /// A command that runs a script on the machine beside the terminal, and gives it what this program is given.
    async fn reach(&self) -> Option<Reach> {
        let (program, args, first) = match self {
            Self::Container(name) => {
                let mut args = words(["exec", "--interactive", name, "nsenter"]);
                args.extend(words(ON_THE_MACHINE));
                (
                    "docker",
                    args,
                    said("docker", &["inspect", "--format", "{{.State.Pid}}", name]).await?,
                )
            }
            Self::Unit(unit) => (
                "systemd-run",
                words(["--pipe", "--quiet", "--collect", "--", "/bin/sh"]),
                said("systemctl", &["show", "--property=MainPID", "--value", unit]).await?,
            ),
            #[cfg(test)]
            Self::Here => ("/bin/sh", Vec::new(), std::process::id().to_string()),
        };
        // Zero is a program that is not there any more.
        let first = first.parse().ok().filter(|p| *p > 0)?;
        Some(Reach {
            program: program.into(),
            args,
            first,
            by_systemd: matches!(self, Self::Unit(_)),
        })
    }
}

/// The command that opens a shell of the machine, and the one that makes sure it is gone.
#[derive(Debug, Clone)]
struct Shell {
    way: Way,
    pub program: String,
    pub args: Vec<String>,
    pub gone: Option<(String, Vec<String>)>,
}

/// As the person who owns the folder of the install: what a terminal of theirs would give. `script` gives a terminal of
/// the machine itself, which `sudo` and others ask for; without it, the one of the container does. Trying it reads nothing: what
/// was typed as soon as the terminal opened would be lost.
const AS_THE_OWNER: &str = r#"
who=$(stat -c %U "$1" 2>/dev/null)
case "$who" in
  "" | UNKNOWN) echo "The owner of $1 has no account on this machine: no terminal can be opened for them."; exit 1 ;;
esac
cd /
export TERMINAL_OF="$who"
if [ "$2" = container ] && script -q -f -e -c true /dev/null </dev/null >/dev/null 2>&1; then
  exec script -q -f -e -c 'exec su -l "$TERMINAL_OF"' /dev/null
fi
exec su -l "$who"
"#;

fn words<const N: usize>(all: [&str; N]) -> Vec<String> {
    all.map(str::to_owned).into()
}

/// What `nsenter` is given to be on the machine, in a shell.
const ON_THE_MACHINE: [&str; 8] = [
    "--target", "1", "--mount", "--uts", "--ipc", "--net", "--", "/bin/sh",
];

/// In a container that enters the machine, since the manager is in one: it leaves with the terminal, and what is shown is not
/// in the logs of the engine.
fn by_container(image: &str, project: &str, name: &str, dir: &str) -> Shell {
    let mut args = words(["run", "--rm", "-it", "--name", name, "--label", LABEL, "--label"]);
    args.push(format!("bragnan.project={project}"));
    args.extend(words([
        "--log-driver",
        "none",
        "--privileged",
        "--pid=host",
        "--userns=host",
        "--cgroupns=host",
        "--network=none",
        "--env",
        "TERM=xterm-256color",
        "--entrypoint",
        "nsenter",
        image,
    ]));
    args.extend(words(ON_THE_MACHINE));
    args.extend(words(["-c", AS_THE_OWNER, "terminal", dir, "container"]));
    Shell {
        way: Way::Container(name.into()),
        program: "docker".into(),
        args,
        gone: Some(("docker".into(), words(["rm", "--force", name]))),
    }
}

/// Without containers: a unit of its own, outside of what this service may do.
fn by_unit(unit: &str, dir: &str) -> Shell {
    Shell {
        way: Way::Unit(unit.into()),
        program: "systemd-run".into(),
        args: words([
            "--pty",
            "--quiet",
            "--collect",
            "--unit",
            unit,
            "--setenv=TERM=xterm-256color",
            "--",
            "/bin/sh",
            "-c",
            &as_it_is(AS_THE_OWNER),
            "terminal",
            &as_it_is(dir),
            "machine",
        ]),
        gone: Some(("systemctl".into(), words(["stop", unit]))),
    }
}

async fn run(program: &str, args: &[String]) {
    let done = tokio::process::Command::new(program)
        .args(args)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .kill_on_drop(true)
        .status();
    let _ = tokio::time::timeout(Duration::from_secs(30), done).await;
}

#[derive(Debug, Clone, Copy)]
struct Limits {
    idle: Duration,
    unseen: Duration,
    longest: Duration,
    /// How often they are looked at.
    every: Duration,
}

const LIMITS: Limits = Limits {
    idle: IDLE,
    unseen: UNSEEN,
    longest: LONGEST,
    every: Duration::from_secs(5),
};

pub struct Terminals {
    install: Install,
    pub proof: Proof,
    open: Mutex<HashMap<Uuid, Arc<Terminal>>>,
    /// Two are never opened at once, so that there are never more than [`MOST`].
    opening: tokio::sync::Mutex<()>,
    /// The sessions that gave a code: when, and of which key. It is forgotten with this program.
    proved: Mutex<HashMap<String, (Instant, [u8; 32])>>,
    limits: Limits,
}

impl Terminals {
    pub fn new(install: Install) -> Arc<Self> {
        Self::limited(install, LIMITS)
    }

    fn limited(install: Install, limits: Limits) -> Arc<Self> {
        Arc::new(Self {
            proof: Proof::of(&install),
            install,
            open: Mutex::default(),
            opening: tokio::sync::Mutex::new(()),
            proved: Mutex::default(),
            limits,
        })
    }

    /// How long the session `owner` needs no other code, of the `keep` seconds one is good for.
    fn trusted(&self, owner: &str, keep: u64) -> Duration {
        let mut proved = held(&self.proved);
        // The key was forgotten or replaced on the server: so is what it proved.
        let key = self.proof.which();
        proved.retain(|_, (at, of)| Some(*of) == key && at.elapsed() < self.limits.longest);
        let keep = Duration::from_secs(keep).min(self.limits.longest);
        proved
            .get(owner)
            .map_or(Duration::ZERO, |(at, _)| keep.saturating_sub(at.elapsed()))
    }

    /// `owner`: the session that asks. `keep`: how many seconds a code is good for.
    pub async fn about(&self, owner: &str, keep: u64) -> About {
        let can = if install::rootless().await {
            Can::Rootless
        } else if self.proof.allowed() {
            Can::Ready
        } else {
            Can::NotAllowed
        };
        About {
            can,
            wait: self.proof.wait(),
            trusted: self.trusted(owner, keep).as_secs(),
            folder: self.install.dir.display().to_string(),
        }
    }

    /// The terminals that a manager that was killed left behind. Nobody can come back to them.
    pub async fn tidy(&self) {
        let project = self.install.project();
        if install::native() {
            run(
                "systemctl",
                &words(["stop", &format!("{project}-terminal-*.service")]),
            )
            .await;
            return;
        }
        let (kind, ours) = (
            format!("label={LABEL}"),
            format!("label=bragnan.project={project}"),
        );
        let found = install::docker(&["ps", "-aq", "--filter", &kind, "--filter", &ours]).await;
        for id in found.unwrap_or_default().lines() {
            run("docker", &words(["rm", "--force", id])).await;
        }
    }

    async fn shell(&self, id: Uuid) -> Result<Shell, String> {
        let dir = self.install.dir.to_string_lossy().into_owned();
        let project = self.install.project();
        let name = format!("{project}-terminal-{}", id.simple());
        if install::native() {
            return Ok(by_unit(&name, &dir));
        }
        let me = crate::job::own_container().await?;
        let image = me["Image"].as_str().ok_or("the manager's image is unknown")?;
        Ok(by_container(image, &project, &name, &dir))
    }

    pub async fn open(self: &Arc<Self>, asked: Open) -> Result<Opened, Why> {
        match self.about(&asked.owner, asked.keep).await.can {
            Can::Ready => {}
            Can::NotAllowed => return Err(Why::NotAllowed),
            Can::Rootless => return Err(Why::Rootless),
        }
        let _one = self.opening.lock().await;
        // Before the code, which works once.
        if held(&self.open).len() >= MOST {
            return Err(Why::TooMany);
        }
        if asked.code.is_empty() {
            // Not a wrong one: nothing was tried.
            if self.trusted(&asked.owner, asked.keep).is_zero() {
                return Err(Why::CodeNeeded);
            }
        } else if let Err(e) = self.proof.check(&asked.code).await {
            self.note(&asked.who, "refused");
            return Err(match e {
                Refused::Off => Why::NotAllowed,
                Refused::Wrong => Why::WrongCode,
                Refused::Wait(_) => Why::Wait,
                Refused::Failed => Why::Failed,
            });
        } else if let Some(key) = self.proof.which() {
            held(&self.proved).insert(asked.owner.clone(), (Instant::now(), key));
        }
        let id = Uuid::now_v7();
        let failed = |e: String| {
            tracing::error!(error = %e, "the terminal could not be opened");
            Why::Failed
        };
        let shell = self.shell(id).await.map_err(failed)?;
        self.start(id, asked, shell).map_err(failed)?;
        Ok(Opened { id })
    }

    fn start(self: &Arc<Self>, id: Uuid, asked: Open, shell: Shell) -> Result<(), String> {
        let (pty, pts) = pty_process::open().map_err(|e| e.to_string())?;
        pty.resize(size(asked.cols, asked.rows))
            .map_err(|e| e.to_string())?;
        let mut child = pty_process::Command::new(&shell.program)
            .args(&shell.args)
            .kill_on_drop(true)
            .spawn(pts)
            .map_err(|e| format!("{}: {e}", shell.program))?;
        let (mut output, input) = pty.into_split();
        let opened = Instant::now();
        let terminal = Arc::new(Terminal {
            owner: asked.owner,
            input: tokio::sync::Mutex::new(input),
            shown: Mutex::default(),
            now: watch::Sender::new((0, None)),
            typed: Mutex::new(opened),
            seen: Mutex::new(Seen {
                viewers: 0,
                last: opened,
            }),
            ending: Mutex::new(None),
            end: Notify::new(),
            way: shell.way.clone(),
            receiving: tokio::sync::Mutex::new(()),
        });
        held(&self.open).insert(id, terminal.clone());
        self.note(&asked.who, "opened");
        tracing::warn!(terminal = %id, who = %asked.who, "a terminal of this machine was opened");
        let all = self.clone();
        tokio::spawn(async move {
            let mut chunk = vec![0_u8; 16 * 1024];
            let mut look = tokio::time::interval(all.limits.every);
            let why = loop {
                tokio::select! {
                    read = output.read(&mut chunk) => match read {
                        // Linux says that the other end is closed with an error.
                        Ok(0) | Err(_) => break held(&terminal.ending).unwrap_or(End::Left),
                        Ok(n) => {
                            let end = {
                                let mut shown = held(&terminal.shown);
                                shown.push(&chunk[..n]);
                                shown.end()
                            };
                            terminal.now.send_replace((end, None));
                        }
                    },
                    _ = look.tick() => {
                        // `install.sh terminal off`, typed on the server, is another process.
                        if !all.proof.allowed() {
                            break End::Closed;
                        }
                        if let Some(why) = terminal.over(&all.limits, opened) {
                            break why;
                        }
                    }
                    () = terminal.end.notified() => break held(&terminal.ending).unwrap_or(End::Closed),
                }
            };
            held(&all.open).remove(&id);
            // Somebody who is not there any more: whoever comes next gives a code.
            if why == End::Idle {
                held(&all.proved).remove(&terminal.owner);
            }
            let _ = child.start_kill();
            if let Some((program, args)) = &shell.gone {
                run(program, args).await;
            }
            let _ = child.wait().await;
            all.note(&asked.who, "ended");
            tracing::warn!(terminal = %id, who = %asked.who, ?why, "a terminal of this machine ended");
            terminal.now.send_modify(|now| now.1 = Some(why));
        });
        Ok(())
    }

    /// The terminal, for the session that opened it and for nobody else.
    pub fn get(&self, id: Uuid, owner: &str) -> Option<Arc<Terminal>> {
        let found = held(&self.open).get(&id).cloned()?;
        bragnan_core::token::ct_eq(found.owner.as_bytes(), owner.as_bytes()).then_some(found)
    }

    /// Writes a file on the machine, where the terminal is. `who` sends it, for the log.
    pub async fn receive<E>(
        &self,
        terminal: &Arc<Terminal>,
        who: &str,
        file: (&str, u64, Place),
        body: impl Stream<Item = Result<Bytes, E>>,
    ) -> Result<Received, Lost> {
        let _one = terminal.receiving.lock().await;
        let reach = terminal.way.reach().await.ok_or(Lost::Failed)?;
        let install = self.install.dir.to_string_lossy();
        // A long one is not somebody who left.
        let coming = || *held(&terminal.typed) = Instant::now();
        let mut now = terminal.now.subscribe();
        let ended = async { drop(now.wait_for(|n| n.1.is_some()).await) };
        let got = tokio::select! {
            got = received::receive(&reach, &install, file, body, coming) => got?,
            () = ended => return Err(Lost::Cut),
        };
        self.note(who, "file");
        Ok(got)
    }

    /// Ends them all, for a manager that stops.
    pub async fn stop(&self) {
        let all: Vec<Arc<Terminal>> = held(&self.open).values().cloned().collect();
        for t in &all {
            t.close(End::Stopped);
        }
        for t in all {
            let mut now = t.now.subscribe();
            let ended = now.wait_for(|n| n.1.is_some());
            let _ = tokio::time::timeout(Duration::from_secs(5), ended).await;
        }
    }

    /// A log of its own, on the machine: whoever would hold Bragnan's server cannot change it.
    fn note(&self, who: &str, what: &str) {
        use std::io::Write as _;
        use std::os::unix::fs::OpenOptionsExt as _;
        let at = time::OffsetDateTime::now_utc()
            .format(&time::format_description::well_known::Rfc3339)
            .unwrap_or_default();
        let who: String = who.chars().filter(|c| !c.is_control()).take(200).collect();
        let file = std::fs::OpenOptions::new()
            .append(true)
            .create(true)
            .mode(0o600)
            .open(log_of(&self.install.state_dir()));
        if let Err(e) = file.and_then(|mut f| writeln!(f, "{at} {what} {who}")) {
            tracing::error!(error = %e, "the log of the terminals could not be written");
        }
    }
}

fn log_of(state: &Path) -> std::path::PathBuf {
    state.join("terminal.log")
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;

    struct Folder(std::path::PathBuf);
    impl Drop for Folder {
        fn drop(&mut self) {
            std::fs::remove_dir_all(&self.0).ok();
        }
    }

    fn terminals(limits: Limits) -> (Folder, Arc<Terminals>) {
        let dir = std::env::temp_dir().join(format!("bragnan-terminal-{}", Uuid::now_v7()));
        std::fs::create_dir_all(dir.join("manager")).unwrap();
        let t = Terminals::limited(Install { dir: dir.clone() }, limits);
        t.proof.allow("server").unwrap();
        (Folder(dir), t)
    }

    fn sh(script: &str) -> Shell {
        Shell {
            way: Way::Here,
            program: "/bin/sh".into(),
            args: words(["-c", script]),
            gone: None,
        }
    }

    fn asked() -> Open {
        Open {
            owner: "mine".into(),
            who: "ada@example.test".into(),
            code: String::new(),
            keep: 0,
            cols: 80,
            rows: 24,
        }
    }

    async fn all(v: &mut Viewer) -> (String, End) {
        let mut text = Vec::new();
        loop {
            match v.read().await.unwrap() {
                Part::Text(_, t) => text.extend(t),
                Part::End(why) => return (String::from_utf8_lossy(&text).into_owned(), why),
            }
        }
    }

    #[tokio::test]
    async fn what_is_typed_is_read_and_only_its_owner_has_it() {
        let (folder, t) = terminals(LIMITS);
        let id = Uuid::now_v7();
        t.start(
            id,
            asked(),
            sh("stty size; read -r line; echo \"<$line>\"; stty size"),
        )
        .unwrap();
        assert!(t.get(id, "another").is_none());
        let mine = t.get(id, "mine").unwrap();
        let mut v = mine.view(0);
        let Some(Part::Text(at, first)) = v.read().await else {
            panic!("the size is shown first");
        };
        assert_eq!(String::from_utf8_lossy(&first).trim(), "24 80");
        mine.resize(120, 40).await.unwrap();
        mine.write(b"hello\n").await.unwrap();
        // Another window that comes back gets only what follows.
        let mut back = mine.view(at);
        let (text, why) = all(&mut v).await;
        assert!(text.contains("<hello>") && text.contains("40 120"), "{text}");
        assert_eq!(why, End::Left);
        assert_eq!(v.read().await, None);
        assert_eq!(all(&mut back).await.0, text);
        assert!(t.get(id, "mine").is_none(), "it is over");
        let log = std::fs::read_to_string(log_of(&folder.0.join("manager"))).unwrap();
        let said: Vec<&str> = log.lines().map(|l| l.split(' ').nth(1).unwrap()).collect();
        assert_eq!(said, ["opened", "ended"]);
    }

    #[tokio::test]
    async fn it_closes_by_itself() {
        let soon = Duration::from_millis(50);
        let far = Duration::from_secs(60);
        let cases = [
            (soon, far, far, End::Idle),
            (far, soon, far, End::Unseen),
            (far, far, soon, End::TooLong),
        ];
        for (idle, unseen, longest, expected) in cases {
            let (_folder, t) = terminals(Limits {
                idle,
                unseen,
                longest,
                every: Duration::from_millis(10),
            });
            let id = Uuid::now_v7();
            t.start(id, asked(), sh("sleep 60")).unwrap();
            let mine = t.get(id, "mine").unwrap();
            let mut now = mine.now.subscribe();
            let ended = now.wait_for(|n| n.1.is_some());
            let ended = tokio::time::timeout(Duration::from_secs(10), ended).await;
            assert_eq!(ended.unwrap().unwrap().1, Some(expected));
        }
    }

    #[tokio::test]
    async fn a_code_is_good_for_a_while_and_for_its_session_only() {
        let (_folder, t) = terminals(LIMITS);
        assert_eq!(t.trusted("mine", 3600), Duration::ZERO);
        held(&t.proved).insert("mine".into(), (Instant::now(), t.proof.which().unwrap()));
        let left = t.trusted("mine", 3600);
        assert!(left > Duration::from_secs(3590) && left <= Duration::from_secs(3600));
        assert_eq!(t.trusted("mine", 0), Duration::ZERO, "a code for each");
        assert_eq!(t.trusted("another", 3600), Duration::ZERO);
        assert!(t.trusted("mine", u64::MAX) <= LONGEST, "whatever is asked for");
        t.proof.allow("server").unwrap();
        assert_eq!(t.trusted("mine", 3600), Duration::ZERO, "another key");
    }

    #[tokio::test]
    async fn no_code_is_not_a_wrong_code() {
        let (_folder, t) = terminals(LIMITS);
        for _ in 0..10 {
            assert_eq!(t.proof.wait(), 0);
            let why = t
                .open(Open {
                    keep: 3600,
                    ..asked()
                })
                .await
                .unwrap_err();
            // Where the engine runs without root, it says so first.
            assert!(matches!(why, Why::CodeNeeded | Why::Rootless), "{why:?}");
        }
    }

    #[tokio::test]
    async fn left_alone_the_code_is_asked_again() {
        for (idle, unseen, kept) in [(50, 60_000, false), (60_000, 50, true)] {
            let (_folder, t) = terminals(Limits {
                idle: Duration::from_millis(idle),
                unseen: Duration::from_millis(unseen),
                every: Duration::from_millis(10),
                ..LIMITS
            });
            held(&t.proved).insert("mine".into(), (Instant::now(), t.proof.which().unwrap()));
            let id = Uuid::now_v7();
            t.start(id, asked(), sh("sleep 60")).unwrap();
            let mut now = t.get(id, "mine").unwrap().now.subscribe();
            let ended = now.wait_for(|n| n.1.is_some());
            drop(
                tokio::time::timeout(Duration::from_secs(10), ended)
                    .await
                    .unwrap()
                    .unwrap(),
            );
            assert_eq!(!t.trusted("mine", 3600).is_zero(), kept);
        }
    }

    #[tokio::test]
    async fn a_manager_that_stops_ends_them() {
        let (_folder, t) = terminals(LIMITS);
        let id = Uuid::now_v7();
        t.start(id, asked(), sh("sleep 60")).unwrap();
        let mut v = t.get(id, "mine").unwrap().view(0);
        t.stop().await;
        assert_eq!(all(&mut v).await.1, End::Stopped);
    }

    #[tokio::test]
    async fn forbidden_on_the_server_none_stays_open() {
        let (_folder, t) = terminals(Limits {
            every: Duration::from_millis(10),
            ..LIMITS
        });
        let id = Uuid::now_v7();
        t.start(id, asked(), sh("sleep 60")).unwrap();
        let mut v = t.get(id, "mine").unwrap().view(0);
        t.proof.forbid().unwrap();
        let ended = tokio::time::timeout(Duration::from_secs(10), all(&mut v)).await;
        assert_eq!(ended.unwrap().1, End::Closed);
    }

    #[test]
    fn only_the_end_of_what_was_shown_is_kept() {
        let mut shown = Shown::default();
        shown.push(&vec![b'a'; KEPT]);
        shown.push(b"bcd");
        assert_eq!((shown.from, shown.bytes.len()), (3, KEPT));
        assert_eq!(shown.since(shown.end() - 2), b"cd");
        assert!(shown.since(shown.end()).is_empty());
        assert_eq!(shown.since(1).len(), KEPT, "too old: all that is kept");
    }

    #[test]
    fn nothing_typed_reaches_a_command_line() {
        let shell = by_container("sha256:abc", "bragnan", "bragnan-terminal-1", "/opt/my bragnan");
        assert!(shell.args.contains(&"--log-driver".to_owned()));
        assert_eq!(
            shell.args[shell.args.len() - 2..],
            ["/opt/my bragnan", "container"]
        );
        assert_eq!(shell.gone.unwrap().1, ["rm", "--force", "bragnan-terminal-1"]);
        let shell = by_unit("bragnan-terminal-1", "/opt/bragnan");
        assert_eq!(shell.args[shell.args.len() - 2..], ["/opt/bragnan", "machine"]);
        // systemd reads each word for variables of its own: every dollar is doubled for it.
        let shell = by_unit("bragnan-terminal-1", "/opt/$HOME");
        assert_eq!(shell.args[shell.args.len() - 2], "/opt/$$HOME");
        assert!(shell.args.iter().all(|a| !a.replace("$$", "").contains('$')));
    }
}
