//! Sessions (C-003): a sandbox container that stays up while a program answers JSON-RPC messages
//! on its standard streams, one per line. That is how MCP servers speak over stdio. The container
//! is hardened like a run (ADR-0025), may get network through the egress proxy like a run
//! (ADR-0026), and is removed when the session is closed, idle for two minutes, or fifteen minutes
//! old.
//!
//! A browser session (ADR-0028) is the same with the browser image and its driver: more memory,
//! processes and shared memory for Chromium, no command from the caller, no variable but the language and
//! the time zone of the person, and five idle minutes in thirty at most, since an agent reads and thinks between two clicks.
//!
//! The controller writes each message to the program and, when an answer is expected, reads lines
//! until the answer with that ID. Notifications from the program are dropped; requests from it
//! are answered (`ping`) or refused (anything else: Bragnan offers servers no capabilities).

use std::collections::{BTreeMap, HashMap};
use std::sync::{Arc, Mutex as StdMutex, PoisonError};
use std::time::{Duration, Instant};

use bragnan_core::browser_engines::{self, Address};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::unix::{OwnedReadHalf, OwnedWriteHalf};
use tokio::sync::{Mutex, OwnedSemaphorePermit, Semaphore, mpsc};
use tokio::task::JoinHandle;

use crate::RunError;
use crate::docker::{Docker, DockerError};
use crate::runner::{self, RunNet, Settings};

/// Arguments of the command, how many and how long each.
pub const MAX_ARGS: usize = 64;
pub const MAX_ARG: usize = 4096;
/// Environment variables given to the program.
pub const MAX_ENV: usize = 64;
pub const MAX_ENV_BYTES: usize = 64 * 1024;
/// Longest message, either way.
pub const MAX_LINE: usize = 4 * 1024 * 1024;
/// A session unused for this long is closed.
pub const IDLE: Duration = Duration::from_secs(120);
/// A session is closed at this age, used or not.
pub const MAX_LIFE: Duration = Duration::from_secs(15 * 60);
/// The same for a browser session.
pub const BROWSER_IDLE: Duration = Duration::from_secs(5 * 60);
pub const BROWSER_MAX_LIFE: Duration = Duration::from_secs(30 * 60);
/// The longest call that is attended, with the time to join it and to take its last words.
pub const CALL_MAX_LIFE: Duration = Duration::from_secs(200 * 60);
/// The same for a workshop (ADR-0090): its home stays, so nothing is lost when it closes.
pub const IDLE_WORKSHOP: Duration = Duration::from_secs(10 * 60);
pub const MAX_LIFE_WORKSHOP: Duration = Duration::from_secs(60 * 60);
/// Whether a browser that can leaves out the marks of a program (ADR-0155).
pub const CAMOUFLAGE: &str = "BROWSER_CAMOUFLAGE";
/// What a browser may be told: the language and the time zone it shows sites (ADR-0151), and that.
pub const BROWSER_ENV: [&str; 3] = ["BROWSER_LOCALE", "BROWSER_TIMEZONE", CAMOUFLAGE];
/// Longest wait for one answer, in seconds.
pub const MAX_WAIT: u32 = 300;
/// Tells the driver to listen to what the browser plays.
const CALL: &str = "BROWSER_CALL";
const DEFAULT_WAIT: u32 = 60;
/// Standard error kept, from the end, to explain a program that stopped.
const STDERR_TAIL: usize = 4096;

/// Start a program for a session.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SessionRequest {
    /// The program and its arguments, run in the runtime image as `nobody`.
    pub command: Vec<String>,
    /// Extra environment variables (credentials the server needs, for example).
    #[serde(default)]
    pub env: BTreeMap<String, String>,
    /// Reach the network through the egress proxy.
    #[serde(default)]
    pub network: bool,
    /// With `network`, the sites the instance allows, as for a run.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub allow: Option<Vec<String>>,
    /// With `network`, the way out everything goes by (ADR-0137). Nothing goes directly in its place.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub out: Option<bragnan_net::way_out::Written>,
    /// Start the browser driver (ADR-0028) instead of a command: `command` stays empty, and `env` holds
    /// nothing but [`BROWSER_ENV`].
    #[serde(default)]
    pub browser: bool,
    /// Which browser (ADR-0153). Nothing: the one whose image the sandbox was given.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub engine: Option<String>,
    /// With the engine `own`, the address of that browser (ADR-0154): all the session can reach.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub own: Option<String>,
    /// The browser joins a call and is listened to (ADR-0222): it lives as long as a call does.
    #[serde(default)]
    pub call: bool,
}

/// One message to the program.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MessageRequest {
    /// A JSON-RPC message (an object).
    pub message: Value,
    /// The ID of the request whose answer to wait for; absent for a notification.
    #[serde(default)]
    pub expect: Option<u64>,
    /// Longest wait for the answer, in seconds (60 by default, at most 300).
    #[serde(default)]
    pub timeout_secs: Option<u32>,
}

/// What came back.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct MessageReply {
    /// The answer, when one was expected and came.
    pub reply: Option<Value>,
    /// The program stopped (the session is over).
    pub ended: bool,
    /// The end of the program's standard error, when it stopped.
    pub stderr: String,
}

/// Why a session could not be used.
#[derive(Debug, thiserror::Error)]
pub enum SessionError {
    #[error(transparent)]
    Run(#[from] RunError),
    #[error("No such session.")]
    NotFound,
    #[error("The program did not answer in time.")]
    Timeout,
}

/// Names a program may not be given: what the sandbox sets itself, and what changes how the
/// loader or the interpreters start.
fn reserved(name: &str) -> bool {
    let upper = name.to_ascii_uppercase();
    matches!(
        upper.as_str(),
        "PATH" | "HOME" | "LANG" | "NODE_OPTIONS" | "NODE_USE_ENV_PROXY" | "PYTHONPATH" | "PYTHONSTARTUP"
    ) || upper.contains("PROXY")
        || upper.starts_with("LD_")
        || upper.starts_with("NPM_CONFIG_")
        || upper.starts_with("BRAGNAN")
}

/// Checks a request; returns the environment as pairs.
pub fn validate(req: &SessionRequest) -> Result<Vec<(String, String)>, RunError> {
    let invalid = |m: &str| RunError::Invalid(m.into());
    if req.browser {
        if req.call && req.engine.as_deref() == Some(browser_engines::OWN) {
            return Err(invalid("Somebody's own browser joins no call."));
        }
        let plain = |v: &String| {
            (1..=64).contains(&v.len())
                && v.bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"_-+/".contains(&b))
        };
        let known = |(k, v): (&String, &String)| BROWSER_ENV.contains(&k.as_str()) && plain(v);
        return if req.command.is_empty() && req.env.iter().all(known) {
            let call = req.call.then(|| (CALL.to_owned(), "1".to_owned()));
            Ok(req.env.clone().into_iter().chain(call).collect())
        } else {
            Err(invalid(
                "A browser session takes no command, and only a language, a time zone and whether it hides that it is driven.",
            ))
        };
    }
    if req.call {
        return Err(invalid("Only a browser joins a call."));
    }
    if req.command.is_empty() || req.command[0].trim().is_empty() {
        return Err(invalid("The command is empty."));
    }
    if req.command.len() > MAX_ARGS || req.command.iter().any(|a| a.len() > MAX_ARG || a.contains('\0')) {
        return Err(invalid("The command is too long."));
    }
    if req.env.len() > MAX_ENV {
        return Err(invalid("Too many environment variables."));
    }
    let mut total = 0;
    let mut env = Vec::with_capacity(req.env.len());
    for (k, v) in &req.env {
        let name_ok = !k.is_empty()
            && k.len() <= 128
            && k.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
            && !k.as_bytes()[0].is_ascii_digit();
        if !name_ok || reserved(k) {
            return Err(RunError::Invalid(format!(
                "The environment variable {k:.40} is not allowed."
            )));
        }
        if v.contains('\0') {
            return Err(invalid("An environment value contains a NUL byte."));
        }
        total += k.len() + v.len();
        env.push((k.clone(), v.clone()));
    }
    if total > MAX_ENV_BYTES {
        return Err(invalid("The environment is too large."));
    }
    Ok(env)
}

/// The address of somebody's own browser, when that is what is asked for (ADR-0154).
fn own_browser(settings: &Settings, req: &SessionRequest) -> Result<Option<Address>, RunError> {
    // Beside an image of the server's own choice, there is no other browser.
    let chosen = settings.browser.as_ref().is_some_and(|b| !b.others.is_empty());
    if !(req.browser && chosen && req.engine.as_deref() == Some(browser_engines::OWN)) {
        return Ok(None);
    }
    let none = || RunError::Invalid("This instance's own browser has no address.".into());
    let address = req.own.as_deref().and_then(Address::parse).ok_or_else(none)?;
    if !req.network {
        return Err(RunError::Invalid(
            "This browser is reached through the network.".into(),
        ));
    }
    Ok(Some(address))
}

/// What its driver can reach: that browser, wherever it is, and nothing else.
fn only(a: &Address) -> Result<bragnan_net::proxy::Rules, RunError> {
    bragnan_net::proxy::Rules::parse("", &format!("{}:{}", a.host, a.port))
        .map_err(|_| RunError::Invalid("The address of this browser cannot be used.".into()))
}

/// What its driver is told besides: where it is, and the sites its pages may come from (every list has to
/// allow one). Services of the server's private network are no sites of a browser that is elsewhere.
fn own_env(a: &Address, sandbox: &[String], instance: Option<&[String]>) -> Vec<(String, String)> {
    let sites = |list: &[String]| {
        list.iter()
            .map(|s| s.trim())
            .filter(|s| !s.contains(':'))
            .collect::<Vec<_>>()
            .join(",")
    };
    let mut lists = vec![sites(sandbox)];
    lists.extend(instance.map(sites));
    [
        ("BROWSER_ENGINE", browser_engines::OWN.to_owned()),
        ("BROWSER_ADDRESS", a.written.clone()),
        ("BROWSER_SITES", lists.join("|")),
    ]
    .map(|(k, v)| (k.to_owned(), v))
    .into()
}

/// A session in progress.
struct Live {
    container: String,
    net: Option<RunNet>,
    writer: OwnedWriteHalf,
    lines: mpsc::Receiver<Vec<u8>>,
    stderr: Arc<StdMutex<Vec<u8>>>,
    reader: JoinHandle<()>,
    _permit: OwnedSemaphorePermit,
}

struct Entry {
    live: Mutex<Option<Live>>,
    /// The task that reads the program's output: it ends with the program.
    output: tokio::task::AbortHandle,
    started: Instant,
    last_used: StdMutex<Instant>,
    idle: Duration,
    max_life: Duration,
}

impl Entry {
    fn touch(&self) {
        *self.last_used.lock().unwrap_or_else(PoisonError::into_inner) = Instant::now();
    }

    fn expired(&self, now: Instant) -> bool {
        let last = *self.last_used.lock().unwrap_or_else(PoisonError::into_inner);
        now.duration_since(last) > self.idle || now.duration_since(self.started) > self.max_life
    }

    /// Time left before the session reaches its age limit.
    fn life_left(&self) -> Duration {
        self.max_life.saturating_sub(self.started.elapsed())
    }
}

/// A container to start as a session.
pub(crate) struct Launch {
    pub id: String,
    pub name: String,
    pub spec: Value,
    pub net: Option<RunNet>,
    pub permit: OwnedSemaphorePermit,
    pub idle: Duration,
    pub max_life: Duration,
}

/// The sessions of one controller.
#[derive(Default)]
pub struct Sessions {
    map: StdMutex<HashMap<String, Arc<Entry>>>,
}

impl Sessions {
    fn get(&self, id: &str) -> Option<Arc<Entry>> {
        self.map
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(id)
            .cloned()
    }

    fn take(&self, id: &str) -> Option<Arc<Entry>> {
        self.map.lock().unwrap_or_else(PoisonError::into_inner).remove(id)
    }

    pub fn count(&self) -> usize {
        self.map.lock().unwrap_or_else(PoisonError::into_inner).len()
    }

    /// Starts the program; returns the session's ID.
    pub async fn open(
        &self,
        docker: &Docker,
        settings: &Settings,
        slots: &Arc<Semaphore>,
        req: &SessionRequest,
        wait: Duration,
    ) -> Result<String, RunError> {
        let mut env = validate(req)?;
        let mut browser = String::new();
        if req.browser {
            let Some(image) = settings
                .browser
                .as_ref()
                .and_then(|b| b.of(req.engine.as_deref()))
            else {
                return Err(RunError::Invalid("This sandbox has no such browser.".into()));
            };
            if let Some(why) = image.missing("The browser's image", "the browser") {
                return Err(RunError::Invalid(why));
            }
            browser.clone_from(&image.image);
        }
        let own = own_browser(settings, req)?;
        let permit = tokio::time::timeout(wait, slots.clone().acquire_owned())
            .await
            .map_err(|_| RunError::Busy)?
            .map_err(|_| RunError::Busy)?;
        let id = uuid::Uuid::new_v4().simple().to_string();
        let name = format!("bragnan-sbx-{id}");
        let net = match (req.network, &settings.egress) {
            (false, _) => None,
            (true, None) => return Err(RunError::Invalid("This sandbox has no network access.".into())),
            (true, Some(egress)) => {
                let rules = egress.rules_for(req.allow.as_deref())?;
                let (rules, out) = match &own {
                    None => (rules, req.out.clone()),
                    // Its pages do not come through here: the driver is told what the filter would have allowed.
                    Some(a) => {
                        env.extend(own_env(a, &egress.rules.sites(), req.allow.as_deref()));
                        (Arc::new(only(a)?), None)
                    }
                };
                Some(runner::open_network(docker, egress, rules, out, &name).await?)
            }
        };
        let spec = if req.browser {
            settings.browser_spec(&browser, net.as_ref(), &env)
        } else {
            settings.session_spec(net.as_ref(), &req.command, &env)
        };
        self.launch(
            docker,
            Launch {
                id: id.clone(),
                name,
                spec,
                net,
                permit,
                idle: if req.browser { BROWSER_IDLE } else { IDLE },
                max_life: match (req.browser, req.call) {
                    (true, true) => CALL_MAX_LIFE,
                    (true, false) => BROWSER_MAX_LIFE,
                    _ => MAX_LIFE,
                },
            },
        )
        .await?;
        Ok(id)
    }

    /// Whether a session is still there, with its program running.
    pub(crate) fn alive(&self, id: &str) -> bool {
        self.get(id)
            .is_some_and(|e| !e.output.is_finished() && !e.expired(Instant::now()))
    }

    /// Whether a session has time left for the longest exchange, and will not be closed for being
    /// idle before it starts.
    pub(crate) fn renew(&self, id: &str) -> bool {
        self.alive(id)
            && self.get(id).is_some_and(|e| {
                e.touch();
                e.life_left() > Duration::from_secs(MAX_WAIT.into())
            })
    }

    /// Starts a container and keeps it as a session; returns the container's ID.
    pub(crate) async fn launch(&self, docker: &Docker, l: Launch) -> Result<String, RunError> {
        let Launch {
            id,
            name,
            spec,
            net,
            permit,
            idle,
            max_life,
        } = l;
        let started = start(docker, &name, &spec).await;
        let (container, stream) = match started {
            Ok(s) => s,
            Err((container, e)) => {
                if !matches!(e, DockerError::Off(_)) {
                    tracing::error!(error = %e, "sandbox session not started");
                }
                if let Some(c) = container {
                    let _ = docker.remove(&c).await;
                }
                if let Some(n) = net {
                    runner::close_network(docker, n).await;
                }
                return Err(RunError::NotStarted);
            }
        };
        let (rd, writer) = stream.into_split();
        let (tx, lines) = mpsc::channel(256);
        let stderr = Arc::new(StdMutex::new(Vec::new()));
        let reader = tokio::spawn(read(rd, tx, stderr.clone()));
        let entry = Arc::new(Entry {
            output: reader.abort_handle(),
            live: Mutex::new(Some(Live {
                container: container.clone(),
                net,
                writer,
                lines,
                stderr,
                reader,
                _permit: permit,
            })),
            started: Instant::now(),
            last_used: StdMutex::new(Instant::now()),
            idle,
            max_life,
        });
        self.map
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(id, entry);
        Ok(container)
    }

    /// Sends a message and, when asked, waits for the answer.
    pub async fn message(&self, id: &str, req: &MessageRequest) -> Result<MessageReply, SessionError> {
        if !req.message.is_object() {
            return Err(RunError::Invalid("A message is a JSON object.".into()).into());
        }
        let mut line = serde_json::to_vec(&req.message).map_err(|_| RunError::Failed)?;
        if line.len() > MAX_LINE {
            return Err(RunError::Invalid("The message is too large.".into()).into());
        }
        line.push(b'\n');
        let entry = self.get(id).ok_or(SessionError::NotFound)?;
        entry.touch();
        let mut guard = entry.live.lock().await;
        let Some(live) = guard.as_mut() else {
            return Err(SessionError::NotFound);
        };
        if live.writer.write_all(&line).await.is_err() {
            return Ok(ended(live));
        }
        let Some(expect) = req.expect else {
            return Ok(MessageReply::default());
        };
        let wait = Duration::from_secs(req.timeout_secs.unwrap_or(DEFAULT_WAIT).clamp(1, MAX_WAIT).into())
            .min(entry.life_left());
        let answer = tokio::time::timeout(wait, async {
            loop {
                let line = live.lines.recv().await?;
                let Ok(msg) = serde_json::from_slice::<Value>(&line) else {
                    continue;
                };
                let is_answer = msg.get("result").is_some() || msg.get("error").is_some();
                if is_answer && msg["id"].as_u64() == Some(expect) {
                    return Some(msg);
                }
                // A request from the program: answer it so that it does not wait for us.
                if let (Some(method), Some(rid)) = (msg["method"].as_str(), msg.get("id")) {
                    let response = if method == "ping" {
                        json!({ "jsonrpc": "2.0", "id": rid, "result": {} })
                    } else {
                        json!({ "jsonrpc": "2.0", "id": rid, "error": { "code": -32601, "message": "Method not found" } })
                    };
                    let mut out = serde_json::to_vec(&response).unwrap_or_default();
                    out.push(b'\n');
                    let _ = live.writer.write_all(&out).await;
                }
            }
        })
        .await;
        entry.touch();
        match answer {
            Ok(Some(reply)) => Ok(MessageReply {
                reply: Some(reply),
                ..MessageReply::default()
            }),
            Ok(None) => Ok(ended(live)),
            Err(_) => Err(SessionError::Timeout),
        }
    }

    /// Stops the program and removes its container and network.
    pub async fn close(&self, docker: &Docker, id: &str) -> Result<(), SessionError> {
        let entry = self.take(id).ok_or(SessionError::NotFound)?;
        shut(docker, &entry).await;
        Ok(())
    }

    /// Closes every session (when the controller stops), so that no container outlives it.
    pub async fn close_all(&self, docker: &Docker) {
        let all: Vec<Arc<Entry>> = self
            .map
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .drain()
            .map(|(_, e)| e)
            .collect();
        for e in all {
            shut(docker, &e).await;
        }
    }

    /// Closes the sessions that are idle or too old.
    pub async fn reap(&self, docker: &Docker) {
        let now = Instant::now();
        let expired: Vec<Arc<Entry>> = {
            let mut map = self.map.lock().unwrap_or_else(PoisonError::into_inner);
            let ids: Vec<String> = map
                .iter()
                .filter(|(_, e)| e.expired(now))
                .map(|(id, _)| id.clone())
                .collect();
            ids.iter().filter_map(|id| map.remove(id)).collect()
        };
        for e in expired {
            shut(docker, &e).await;
        }
    }
}

fn ended(live: &Live) -> MessageReply {
    let tail = live.stderr.lock().unwrap_or_else(PoisonError::into_inner);
    MessageReply {
        reply: None,
        ended: true,
        stderr: String::from_utf8_lossy(&tail).into_owned(),
    }
}

async fn shut(docker: &Docker, entry: &Entry) {
    let Some(live) = entry.live.lock().await.take() else {
        return;
    };
    live.reader.abort();
    if let Err(e) = docker.remove(&live.container).await {
        tracing::warn!(error = %e, "sandbox session container not removed (cleaned at restart)");
    }
    if let Some(n) = live.net {
        runner::close_network(docker, n).await;
    }
}

type Started = (String, tokio::net::UnixStream);

async fn start(docker: &Docker, name: &str, spec: &Value) -> Result<Started, (Option<String>, DockerError)> {
    let id = docker.create(name, spec).await.map_err(|e| (None, e))?;
    let stream = docker.attach(&id).await.map_err(|e| (Some(id.clone()), e))?;
    docker.start(&id).await.map_err(|e| (Some(id.clone()), e))?;
    Ok((id, stream))
}

/// Splits the engine's multiplexed output: standard output into lines for the session, standard
/// error into a short tail. Ends when the program does, or on a line longer than [`MAX_LINE`].
async fn read(mut rd: OwnedReadHalf, tx: mpsc::Sender<Vec<u8>>, stderr: Arc<StdMutex<Vec<u8>>>) {
    let mut pending: Vec<u8> = Vec::new();
    let mut line: Vec<u8> = Vec::new();
    let mut buf = vec![0u8; 64 * 1024];
    loop {
        let n = match rd.read(&mut buf).await {
            Ok(0) | Err(_) => return,
            Ok(n) => n,
        };
        pending.extend_from_slice(&buf[..n]);
        while pending.len() >= 8 {
            let len = u32::from_be_bytes([pending[4], pending[5], pending[6], pending[7]]) as usize;
            if pending.len() < 8 + len {
                break;
            }
            let kind = pending[0];
            let payload: Vec<u8> = pending.drain(..8 + len).skip(8).collect();
            match kind {
                1 => {
                    for b in payload {
                        if b == b'\n' {
                            let mut done = std::mem::take(&mut line);
                            if done.last() == Some(&b'\r') {
                                done.pop();
                            }
                            if !done.is_empty() && tx.send(done).await.is_err() {
                                return;
                            }
                        } else {
                            line.push(b);
                            if line.len() > MAX_LINE {
                                tracing::warn!(
                                    "a sandbox session wrote a line that is too long; it is ended"
                                );
                                return;
                            }
                        }
                    }
                }
                2 => {
                    let mut tail = stderr.lock().unwrap_or_else(PoisonError::into_inner);
                    tail.extend_from_slice(&payload);
                    let extra = tail.len().saturating_sub(STDERR_TAIL);
                    tail.drain(..extra);
                }
                _ => {}
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn req(command: &[&str], env: &[(&str, &str)]) -> SessionRequest {
        SessionRequest {
            command: command.iter().map(|s| (*s).to_owned()).collect(),
            env: env
                .iter()
                .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
                .collect(),
            network: false,
            allow: None,
            out: None,
            browser: false,
            engine: None,
            own: None,
            call: false,
        }
    }

    #[test]
    fn commands_and_environment_are_checked() {
        assert_eq!(
            validate(&req(&["mcp-server", "--stdio"], &[("API_KEY", "x")]))
                .map(|e| e.len())
                .ok(),
            Some(1)
        );
        for bad in [
            req(&[], &[]),
            req(&[" "], &[]),
            req(&["a\0b"], &[]),
            req(&["node"], &[("PATH", "/tmp")]),
            req(&["node"], &[("https_proxy", "http://x")]),
            req(&["node"], &[("LD_PRELOAD", "/tmp/x.so")]),
            req(&["node"], &[("NODE_OPTIONS", "--require x")]),
            req(&["node"], &[("npm_config_registry", "x")]),
            req(&["node"], &[("BRAGNAN_SANDBOX_TOKEN", "x")]),
            req(&["node"], &[("1ABC", "x")]),
            req(&["node"], &[("A-B", "x")]),
        ] {
            assert!(validate(&bad).is_err(), "{bad:?}");
        }
        let browser = |env: &[(&str, &str)]| SessionRequest {
            browser: true,
            ..req(&[], env)
        };
        let told = [
            ("BROWSER_LOCALE", "fr"),
            ("BROWSER_TIMEZONE", "America/Port-au-Prince"),
            (CAMOUFLAGE, "1"),
        ];
        assert_eq!(validate(&browser(&told)).map(|e| e.len()).ok(), Some(3));
        for bad in [
            ("BROWSER_LOCALE", "fr --no-proxy"),
            ("BROWSER_LOCALE", ""),
            ("DISPLAY", "1"),
        ] {
            assert!(validate(&browser(&[bad])).is_err(), "{bad:?}");
        }
        // A call is attended by a browser of here, which is told to listen.
        let call = SessionRequest {
            call: true,
            ..browser(&[])
        };
        assert!(matches!(validate(&call), Ok(env) if env == [(CALL.to_owned(), "1".to_owned())]));
        let elsewhere = SessionRequest {
            engine: Some(browser_engines::OWN.into()),
            ..call
        };
        assert!(validate(&elsewhere).is_err());
        assert!(
            validate(&SessionRequest {
                call: true,
                ..req(&["node"], &[])
            })
            .is_err()
        );
        let long = "x".repeat(MAX_ARG + 1);
        assert!(validate(&req(&["node", &long], &[])).is_err());
    }
}
