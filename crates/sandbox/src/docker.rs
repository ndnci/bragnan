//! A minimal Docker Engine API client over the Unix socket: only what the runner needs. Used by
//! the controller only; the core and the agent never reach the engine.
//!
//! Podman speaks the same language at its own socket, except in three places where it says yes and does
//! something else (ADR-0261, measured with 5.4): it **ignores the runtime a container asks for**, lists runtimes that
//! are not installed, and leaves the host an address on a network without a gateway. Each is asked in its own way here,
//! and a container that did not get the runtime it was to run under is removed before it starts.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use bytes::Bytes;
use http_body_util::{BodyExt, Full, Limited};
use hyper::{Method, Request, StatusCode, header};
use hyper_util::rt::TokioIo;
use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::UnixStream;

use crate::gate::{Gate, Heard};

/// Largest answer read from the engine (JSON documents, not logs).
const MAX_ANSWER: usize = 4 * 1024 * 1024;
/// Engine calls other than waiting for a container.
const CALL_TIMEOUT: Duration = Duration::from_secs(60);

#[derive(Debug, thiserror::Error)]
pub enum DockerError {
    #[error("the container engine could not be reached: {0}")]
    Unreachable(String),
    #[error("the container engine answered {status}: {message}")]
    Refused { status: u16, message: String },
    #[error("the container engine answered something unexpected")]
    Protocol,
    #[error("the container engine did not answer in time")]
    Timeout,
    /// What was run to make an image ended without it, and why.
    #[error("{0}")]
    NotMade(String),
    /// The sandbox turned itself off ([`crate::gate`]): the engine was not asked.
    #[error("the sandbox is off: {0}")]
    Off(String),
}

#[derive(Debug, Clone)]
pub struct Docker {
    socket: PathBuf,
    /// Whether it starts containers: the engine may answer while gVisor starts nothing.
    pub gate: Arc<Gate>,
    /// Containers pass the gate, and what becomes of them is told to it.
    guarded: bool,
    /// How long an answer is waited for.
    patience: Duration,
    /// Whether it is Podman, asked once.
    podman: Arc<tokio::sync::OnceCell<bool>>,
}

/// The version of Podman's own API that every Podman since 4.0 answers to.
const LIBPOD: &str = "/v4.0.0/libpod";

impl Docker {
    pub fn new(socket: impl Into<PathBuf>) -> Self {
        Docker {
            socket: socket.into(),
            gate: Arc::default(),
            guarded: true,
            patience: CALL_TIMEOUT,
            podman: Arc::default(),
        }
    }

    /// Whether this engine is Podman. One that does not say what it is made of is not.
    pub async fn is_podman(&self) -> Result<bool, DockerError> {
        self.podman
            .get_or_try_init(|| async {
                match self.call(Method::GET, "/version", None).await {
                    Ok(v) => Ok(made_of_podman(&v)),
                    Err(DockerError::Refused { .. }) => Ok(false),
                    Err(e) => Err(e),
                }
            })
            .await
            .copied()
    }

    /// The same engine, given less time to answer, for tests.
    #[must_use]
    pub fn answering_within(mut self, patience: Duration) -> Self {
        self.patience = patience;
        self
    }

    /// The same engine behind another gate, for tests.
    #[must_use]
    pub fn behind(mut self, gate: Gate) -> Self {
        self.gate = Arc::new(gate);
        self
    }

    /// The same engine for the gate itself, which tries it while everybody else waits.
    pub(crate) fn unguarded(&self) -> Self {
        Docker {
            guarded: false,
            ..self.clone()
        }
    }

    /// Lets something that leads to a container through, or says that the sandbox is off.
    async fn pass(&self) -> Result<(), DockerError> {
        if self.guarded {
            self.gate.pass().await
        } else {
            Ok(())
        }
    }

    fn heard(&self, failed: Option<&DockerError>) {
        if self.guarded {
            self.gate.heard(failed.map_or(Heard::Started, Heard::Failed));
        }
    }

    async fn connect(&self) -> Result<UnixStream, DockerError> {
        UnixStream::connect(&self.socket)
            .await
            .map_err(|e| DockerError::Unreachable(e.to_string()))
    }

    /// One request on a fresh connection; returns the status and the body.
    pub async fn request(
        &self,
        method: Method,
        path: &str,
        body: Option<&Value>,
        timeout: Duration,
    ) -> Result<(StatusCode, Bytes), DockerError> {
        let call = async {
            let stream = self.connect().await?;
            let (mut sender, conn) = hyper::client::conn::http1::handshake(TokioIo::new(stream))
                .await
                .map_err(|e| DockerError::Unreachable(e.to_string()))?;
            tokio::spawn(async move {
                let _ = conn.await;
            });
            let payload = body.map(|b| b.to_string()).unwrap_or_default();
            let req = Request::builder()
                .method(method)
                .uri(path)
                .header(header::HOST, "docker")
                .header(header::CONTENT_TYPE, "application/json")
                .body(Full::new(Bytes::from(payload)))
                .map_err(|_| DockerError::Protocol)?;
            let res = sender
                .send_request(req)
                .await
                .map_err(|e| DockerError::Unreachable(e.to_string()))?;
            let status = res.status();
            let bytes = Limited::new(res.into_body(), MAX_ANSWER)
                .collect()
                .await
                .map_err(|_| DockerError::Protocol)?
                .to_bytes();
            Ok((status, bytes))
        };
        tokio::time::timeout(timeout, call)
            .await
            .map_err(|_| DockerError::Timeout)?
    }

    /// A request whose success is a 2xx answer; returns its JSON (or `null`).
    pub async fn call(&self, method: Method, path: &str, body: Option<&Value>) -> Result<Value, DockerError> {
        self.call_within(method, path, body, self.patience).await
    }

    async fn call_within(
        &self,
        method: Method,
        path: &str,
        body: Option<&Value>,
        timeout: Duration,
    ) -> Result<Value, DockerError> {
        let (status, bytes) = self.request(method, path, body, timeout).await?;
        let json: Value = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
        if !status.is_success() {
            return Err(DockerError::Refused {
                status: status.as_u16(),
                message: json
                    .get("message")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .chars()
                    .take(300)
                    .collect(),
            });
        }
        Ok(json)
    }

    pub async fn ping(&self) -> Result<(), DockerError> {
        let (status, _) = self
            .request(Method::GET, "/_ping", None, Duration::from_secs(5))
            .await?;
        if status.is_success() {
            Ok(())
        } else {
            Err(DockerError::Protocol)
        }
    }

    /// Whether containers can run under this runtime. Podman lists every runtime its configuration names, installed or
    /// not, and gives all its containers the one its service was started with: only that one counts.
    pub async fn has_runtime(&self, name: &str) -> Result<bool, DockerError> {
        let info = self.call(Method::GET, "/info", None).await?;
        if self.is_podman().await? {
            return Ok(info["DefaultRuntime"] == name);
        }
        Ok(info["Runtimes"].get(name).is_some())
    }

    /// What tells this engine from another one: its version, its runtimes, the server's kernel. A new
    /// one is worth trying again when the last started nothing.
    pub async fn fingerprint(&self) -> Result<String, DockerError> {
        let info = self.call(Method::GET, "/info", None).await?;
        Ok([
            "ServerVersion",
            "KernelVersion",
            "DefaultRuntime",
            "Runtimes",
            "ContainerdCommit",
            "RuncCommit",
        ]
        .map(|k| info[k].to_string())
        .join(" "))
    }

    /// The memory and the processors of the server.
    pub async fn machine(&self) -> Result<crate::fit::Machine, DockerError> {
        let info = self.call(Method::GET, "/info", None).await?;
        Ok(crate::fit::Machine {
            memory_mb: info["MemTotal"].as_i64().unwrap_or_default() >> 20,
            cpus: info["NCPU"].as_f64().unwrap_or_default(),
        })
    }

    /// The free space where the engine keeps its images, as far as this process can tell: a
    /// container's own files are on the same disk.
    pub async fn free_bytes(&self) -> Option<u64> {
        let info = self.call(Method::GET, "/info", None).await.ok()?;
        let root = info["DockerRootDir"].as_str().unwrap_or("/");
        let stat = rustix::fs::statvfs(root)
            .or_else(|_| rustix::fs::statvfs("/"))
            .ok()?;
        Some(stat.f_bavail.saturating_mul(stat.f_frsize))
    }

    pub async fn image_exists(&self, image: &str) -> Result<bool, DockerError> {
        let (status, _) = self
            .request(
                Method::GET,
                &format!("/images/{}/json", image_ref(image)?),
                None,
                CALL_TIMEOUT,
            )
            .await?;
        Ok(status.is_success())
    }

    /// Pulls an image (`name:tag` or `name@digest`), within 15 minutes.
    pub async fn pull(&self, image: &str) -> Result<(), DockerError> {
        self.pull_within(image, Duration::from_secs(900), &|_| {}).await
    }

    /// Pulls an image within `timeout`. The engine reports progress as a stream of JSON lines,
    /// long for a large image, and a failure on the way as a line with an `error`: the stream is
    /// read to its end, only its last lines kept. `told` hears how far it is.
    pub async fn pull_within(
        &self,
        image: &str,
        timeout: Duration,
        told: &(dyn Fn(crate::pull::Pull) + Send + Sync),
    ) -> Result<(), DockerError> {
        let path = format!("/images/create?fromImage={}", encode(image));
        let call = async {
            let stream = self.connect().await?;
            let (mut sender, conn) = hyper::client::conn::http1::handshake(TokioIo::new(stream))
                .await
                .map_err(|e| DockerError::Unreachable(e.to_string()))?;
            tokio::spawn(async move {
                let _ = conn.await;
            });
            let req = Request::builder()
                .method(Method::POST)
                .uri(path)
                .header(header::HOST, "docker")
                .body(Full::new(Bytes::new()))
                .map_err(|_| DockerError::Protocol)?;
            let res = sender
                .send_request(req)
                .await
                .map_err(|e| DockerError::Unreachable(e.to_string()))?;
            let status = res.status();
            let mut body = res.into_body();
            let mut tail: Vec<u8> = Vec::new();
            let mut layers = crate::pull::Layers::default();
            while let Some(frame) = body.frame().await {
                let frame = frame.map_err(|e| DockerError::Unreachable(e.to_string()))?;
                if let Some(data) = frame.data_ref() {
                    if let Some(now) = layers.feed(data) {
                        told(now);
                    }
                    tail.extend_from_slice(data);
                    if tail.len() > PULL_TAIL {
                        tail.drain(..tail.len() - PULL_TAIL);
                    }
                }
            }
            if !status.is_success() {
                let message = serde_json::from_slice::<Value>(&tail)
                    .ok()
                    .and_then(|v| v["message"].as_str().map(str::to_owned))
                    .unwrap_or_default();
                return Err(DockerError::Refused {
                    status: status.as_u16(),
                    message: message.chars().take(300).collect(),
                });
            }
            match pull_error(&tail) {
                Some(message) => Err(DockerError::Refused {
                    status: status.as_u16(),
                    message,
                }),
                None => Ok(()),
            }
        };
        tokio::time::timeout(timeout, call)
            .await
            .map_err(|_| DockerError::Timeout)?
    }

    /// Removes an image; the engine refuses while a container uses it.
    pub async fn remove_image(&self, image: &str) -> Result<(), DockerError> {
        self.call(Method::DELETE, &format!("/images/{}", image_ref(image)?), None)
            .await
            .map(|_| ())
    }

    /// What an image was made of, and when.
    pub async fn inspect_image(&self, image: &str) -> Result<Value, DockerError> {
        self.call(Method::GET, &format!("/images/{}/json", image_ref(image)?), None)
            .await
    }

    /// Keeps what a stopped container holds as the image `image`, with these instructions applied.
    pub async fn commit(&self, container: &str, image: &str, changes: &[String]) -> Result<(), DockerError> {
        let (repo, tag) = match image.rsplit_once(':') {
            Some((repo, tag)) if !tag.contains('/') => (repo, tag),
            _ => (image, "latest"),
        };
        let mut path = format!(
            "/commit?container={}&repo={}&tag={}",
            encode(container),
            encode(repo),
            encode(tag)
        );
        for c in changes {
            path.push_str("&changes=");
            path.push_str(&encode(c));
        }
        self.call_within(Method::POST, &path, Some(&json!({})), Duration::from_secs(600))
            .await
            .map(|_| ())
    }

    /// The images with this label that no longer have the name `kept`: their IDs.
    pub async fn replaced_images(&self, label: &str, kept: &str) -> Result<Vec<String>, DockerError> {
        let filters = encode(&json!({ "label": [label] }).to_string());
        let all = self
            .call(Method::GET, &format!("/images/json?filters={filters}"), None)
            .await?;
        Ok(all
            .as_array()
            .into_iter()
            .flatten()
            .filter(|i| {
                !i["RepoTags"].as_array().is_some_and(|tags| {
                    tags.iter()
                        .filter_map(Value::as_str)
                        .any(|t| short(t) == short(kept))
                })
            })
            .filter_map(|i| i["Id"].as_str().map(str::to_owned))
            .collect())
    }

    /// Creates a container; returns its ID. Refused at once when the sandbox is off.
    pub async fn create(&self, name: &str, spec: &Value) -> Result<String, DockerError> {
        self.pass().await?;
        let v = self
            .call(
                Method::POST,
                &format!("/containers/create?name={}", encode(name)),
                Some(spec),
            )
            .await
            .inspect_err(|e| {
                self.heard(Some(e));
                if matches!(e, DockerError::Timeout) {
                    tokio::spawn(self.clone().remove_late(name.to_owned()));
                }
            })?;
        let id = v["Id"].as_str().map(str::to_owned).ok_or(DockerError::Protocol)?;
        if let Some(asked) = spec["HostConfig"]["Runtime"].as_str()
            && let Err(e) = self.runs_under(&id, asked).await
        {
            let _ = self.remove(&id).await;
            self.heard(Some(&e));
            return Err(e);
        }
        Ok(id)
    }

    /// Podman takes a runtime it was asked for without a word and uses its own. Without this, a program would run on
    /// the host's kernel while everybody is told it runs under gVisor.
    async fn runs_under(&self, id: &str, asked: &str) -> Result<(), DockerError> {
        if !self.is_podman().await? {
            return Ok(());
        }
        let v = self
            .call(
                Method::GET,
                &format!("{LIBPOD}/containers/{}/json", encode(id)),
                None,
            )
            .await?;
        let given = v["OCIRuntime"].as_str().unwrap_or("another runtime");
        if given == asked {
            return Ok(());
        }
        Err(DockerError::Refused {
            status: 500,
            message: format!(
                "Podman gives its containers {given}, not {asked}: this needs its own Podman service"
            ),
        })
    }

    /// An engine too slow to answer may still create the container, whose ID nobody knows: it is
    /// removed by its name, tried three times. The next start of the controller removes the rest.
    async fn remove_late(self, name: String) {
        for wait in [1, 2, 5] {
            tokio::time::sleep(self.patience * wait).await;
            if self.remove(&name).await.is_ok() {
                return;
            }
        }
        tracing::warn!(
            name,
            "a container the engine may have created too late was not found"
        );
    }

    /// Attaches to a created container's standard streams (before it starts, so that nothing is
    /// lost). The returned connection carries the multiplexed output and takes the input.
    pub async fn attach(&self, id: &str) -> Result<UnixStream, DockerError> {
        let mut s = self.connect().await?;
        let req = format!(
            "POST /containers/{}/attach?stream=1&stdin=1&stdout=1&stderr=1 HTTP/1.1\r\n\
             Host: docker\r\nConnection: Upgrade\r\nUpgrade: tcp\r\nContent-Length: 0\r\n\r\n",
            encode(id)
        );
        s.write_all(req.as_bytes())
            .await
            .map_err(|e| DockerError::Unreachable(e.to_string()))?;
        // Read the answer's head byte by byte, so that nothing of the stream after it is taken.
        let mut head = Vec::new();
        while !head.ends_with(b"\r\n\r\n") {
            if head.len() > 8192 {
                return Err(DockerError::Protocol);
            }
            let b = tokio::time::timeout(CALL_TIMEOUT, s.read_u8())
                .await
                .map_err(|_| DockerError::Timeout)?
                .map_err(|_| DockerError::Protocol)?;
            head.push(b);
        }
        let status_line = head.split(|b| *b == b'\r').next().unwrap_or_default();
        let ok = status_line
            .split(|b| *b == b' ')
            .nth(1)
            .is_some_and(|code| code == b"101" || code == b"200");
        if !ok {
            return Err(DockerError::Refused {
                status: 0,
                message: String::from_utf8_lossy(status_line).into_owned(),
            });
        }
        Ok(s)
    }

    pub async fn start(&self, id: &str) -> Result<(), DockerError> {
        let started = self
            .call(Method::POST, &format!("/containers/{}/start", encode(id)), None)
            .await
            .map(|_| ());
        self.heard(started.as_ref().err());
        started
    }

    /// Waits for the container to stop; returns its exit status.
    pub async fn wait(&self, id: &str, timeout: Duration) -> Result<i64, DockerError> {
        let v = self
            .call_within(
                Method::POST,
                &format!("/containers/{}/wait", encode(id)),
                None,
                timeout,
            )
            .await?;
        v["StatusCode"].as_i64().ok_or(DockerError::Protocol)
    }

    pub async fn kill(&self, id: &str) -> Result<(), DockerError> {
        self.call(Method::POST, &format!("/containers/{}/kill", encode(id)), None)
            .await
            .map(|_| ())
    }

    /// Removes a container, running or not, with its anonymous volumes.
    pub async fn remove(&self, id: &str) -> Result<(), DockerError> {
        self.call(
            Method::DELETE,
            &format!("/containers/{}?force=1&v=1", encode(id)),
            None,
        )
        .await
        .map(|_| ())
    }

    /// IDs of all the containers of this engine, running or not.
    pub async fn all_containers(&self) -> Result<Vec<String>, DockerError> {
        let v = self.call(Method::GET, "/containers/json?all=1", None).await?;
        let ids = v.as_array().ok_or(DockerError::Protocol)?;
        Ok(ids
            .iter()
            .filter_map(|c| c["Id"].as_str().map(str::to_owned))
            .collect())
    }

    /// IDs of the containers (running or not) carrying a label.
    pub async fn labeled(&self, label: &str) -> Result<Vec<String>, DockerError> {
        let filters = serde_json::json!({ "label": [label] }).to_string();
        let v = self
            .call(
                Method::GET,
                &format!("/containers/json?all=1&filters={}", encode(&filters)),
                None,
            )
            .await?;
        Ok(v.as_array()
            .map(|a| {
                a.iter()
                    .filter_map(|c| c["Id"].as_str().map(str::to_owned))
                    .collect()
            })
            .unwrap_or_default())
    }

    /// Creates a named volume, or keeps the one there is.
    pub async fn create_volume(&self, name: &str, labels: &Value) -> Result<(), DockerError> {
        let body = serde_json::json!({ "Name": name, "Driver": "local", "Labels": labels });
        self.call(Method::POST, "/volumes/create", Some(&body))
            .await
            .map(|_| ())
    }

    pub async fn volume_exists(&self, name: &str) -> Result<bool, DockerError> {
        match self
            .call(Method::GET, &format!("/volumes/{}", encode(name)), None)
            .await
        {
            Ok(_) => Ok(true),
            Err(DockerError::Refused { status: 404, .. }) => Ok(false),
            Err(e) => Err(e),
        }
    }

    /// Removes a volume; one that is not there is fine.
    pub async fn remove_volume(&self, name: &str) -> Result<(), DockerError> {
        match self
            .call(Method::DELETE, &format!("/volumes/{}", encode(name)), None)
            .await
        {
            Ok(_) | Err(DockerError::Refused { status: 404, .. }) => Ok(()),
            Err(e) => Err(e),
        }
    }

    /// Inspects a container (`/containers/{id}/json`).
    /// The last lines a container wrote, on either stream.
    pub async fn said(&self, id: &str, lines: u32) -> Result<String, DockerError> {
        let path = format!("/containers/{}/logs?stdout=1&stderr=1&tail={lines}", encode(id));
        let (status, bytes) = self.request(Method::GET, &path, None, self.patience).await?;
        if !status.is_success() {
            return Err(DockerError::Protocol);
        }
        let mut both = Demux::default();
        both.feed(&bytes, 16 * 1024, 16 * 1024);
        Ok([both.stdout, both.stderr]
            .map(|s| String::from_utf8_lossy(&s).into_owned())
            .join("\n"))
    }

    pub async fn inspect(&self, id: &str) -> Result<Value, DockerError> {
        self.call(Method::GET, &format!("/containers/{}/json", encode(id)), None)
            .await
    }

    /// Creates an internal bridge network (no route out of the host), labelled like the runs.
    /// Without a gateway, the host itself has no address on it either.
    pub async fn create_network(
        &self,
        name: &str,
        labels: &Value,
        gateway: bool,
    ) -> Result<String, DockerError> {
        self.pass().await?;
        if !gateway && self.is_podman().await? {
            // Podman does not know the option below, and gives the host an address on the network, where programs would
            // reach its services. Only a network of its own kind, without names, has none.
            let body = serde_json::json!({
                "name": name,
                "driver": "bridge",
                "internal": true,
                "ipv6_enabled": false,
                "dns_enabled": false,
                "labels": labels,
            });
            let v = self
                .call(Method::POST, &format!("{LIBPOD}/networks/create"), Some(&body))
                .await?;
            return v["id"].as_str().map(str::to_owned).ok_or(DockerError::Protocol);
        }
        let mut body = serde_json::json!({
            "Name": name,
            "Driver": "bridge",
            "Internal": true,
            "EnableIPv6": false,
            "Labels": labels,
        });
        if !gateway {
            body["Options"] = serde_json::json!({ "com.docker.network.bridge.inhibit_ipv4": "true" });
        }
        let v = self.call(Method::POST, "/networks/create", Some(&body)).await?;
        v["Id"].as_str().map(str::to_owned).ok_or(DockerError::Protocol)
    }

    pub async fn inspect_network(&self, id: &str) -> Result<Value, DockerError> {
        self.call(Method::GET, &format!("/networks/{}", encode(id)), None)
            .await
    }

    pub async fn connect_network(&self, network: &str, container: &str) -> Result<(), DockerError> {
        let body = serde_json::json!({ "Container": container });
        self.call(
            Method::POST,
            &format!("/networks/{}/connect", encode(network)),
            Some(&body),
        )
        .await
        .map(|_| ())
    }

    pub async fn disconnect_network(&self, network: &str, container: &str) -> Result<(), DockerError> {
        let body = serde_json::json!({ "Container": container, "Force": true });
        self.call(
            Method::POST,
            &format!("/networks/{}/disconnect", encode(network)),
            Some(&body),
        )
        .await
        .map(|_| ())
    }

    pub async fn remove_network(&self, id: &str) -> Result<(), DockerError> {
        self.call(Method::DELETE, &format!("/networks/{}", encode(id)), None)
            .await
            .map(|_| ())
    }

    /// IDs of the networks carrying a label.
    pub async fn labeled_networks(&self, label: &str) -> Result<Vec<String>, DockerError> {
        let filters = serde_json::json!({ "label": [label] }).to_string();
        let v = self
            .call(
                Method::GET,
                &format!("/networks?filters={}", encode(&filters)),
                None,
            )
            .await?;
        Ok(v.as_array()
            .map(|a| {
                a.iter()
                    .filter_map(|n| n["Id"].as_str().map(str::to_owned))
                    .collect()
            })
            .unwrap_or_default())
    }
}

fn made_of_podman(version: &Value) -> bool {
    version["Components"]
        .as_array()
        .into_iter()
        .flatten()
        .any(|c| c["Name"].as_str().is_some_and(|n| n.contains("Podman")))
}

/// An image's name without the registry an engine writes before one that was given none.
fn short(image: &str) -> &str {
    ["docker.io/library/", "docker.io/", "localhost/"]
        .iter()
        .find_map(|p| image.strip_prefix(p))
        .unwrap_or(image)
}

/// How much of a pull's progress stream is kept: its last lines, where a failure shows.
const PULL_TAIL: usize = 16 * 1024;

/// The error a pull's progress stream ends with, if any.
fn pull_error(tail: &[u8]) -> Option<String> {
    String::from_utf8_lossy(tail)
        .lines()
        .rev()
        .filter_map(|l| serde_json::from_str::<Value>(l.trim()).ok())
        .find_map(|v| v["error"].as_str().map(|e| e.chars().take(300).collect()))
}

/// Whether an image reference is plain: `registry/name:tag` or `name@sha256:…`.
pub fn valid_image(image: &str) -> bool {
    !image.is_empty()
        && image.len() <= 255
        && !image.starts_with(['-', '/', '.'])
        && image
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-' | b'/' | b':' | b'@'))
}

/// An image reference as the engine expects it in a path.
fn image_ref(image: &str) -> Result<&str, DockerError> {
    if valid_image(image) {
        Ok(image)
    } else {
        Err(DockerError::Protocol)
    }
}

/// Percent-encodes a path segment or query value.
fn encode(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

/// Splits the multiplexed stream of a container without a terminal: 8-byte headers (stream, 0, 0,
/// 0, big-endian length) then the payload. Feeds stdout and stderr, each up to its cap; returns
/// whether either was cut.
#[derive(Debug, Default)]
pub struct Demux {
    pending: Vec<u8>,
    pub stdout: Vec<u8>,
    pub stderr: Vec<u8>,
    pub overflow: bool,
}

impl Demux {
    pub fn feed(&mut self, chunk: &[u8], stdout_cap: usize, stderr_cap: usize) {
        self.pending.extend_from_slice(chunk);
        loop {
            if self.pending.len() < 8 {
                return;
            }
            let len = u32::from_be_bytes([self.pending[4], self.pending[5], self.pending[6], self.pending[7]])
                as usize;
            if self.pending.len() < 8 + len {
                return;
            }
            let kind = self.pending[0];
            let payload: Vec<u8> = self.pending.drain(..8 + len).skip(8).collect();
            let (buf, cap) = match kind {
                1 => (&mut self.stdout, stdout_cap),
                2 => (&mut self.stderr, stderr_cap),
                _ => continue,
            };
            let room = cap.saturating_sub(buf.len());
            if payload.len() > room {
                self.overflow = true;
            }
            buf.extend_from_slice(&payload[..payload.len().min(room)]);
        }
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    fn frame(kind: u8, data: &[u8]) -> Vec<u8> {
        let mut f = vec![kind, 0, 0, 0];
        f.extend_from_slice(&(data.len() as u32).to_be_bytes());
        f.extend_from_slice(data);
        f
    }

    #[test]
    fn frames_are_split_across_chunks_and_capped() {
        let mut all = frame(1, b"hello ");
        all.extend(frame(2, b"warn"));
        all.extend(frame(1, b"world"));
        let mut d = Demux::default();
        for chunk in all.chunks(3) {
            d.feed(chunk, 8, 100);
        }
        assert_eq!(d.stdout, b"hello wo");
        assert_eq!(d.stderr, b"warn");
        assert!(d.overflow);
    }

    #[test]
    fn a_pull_fails_when_its_stream_ends_with_an_error() {
        let ok = b"{\"status\":\"Pulling fs layer\"}\r\n{\"status\":\"Status: Downloaded newer image\"}\r\n";
        assert_eq!(pull_error(ok), None);
        let failed = b"{\"status\":\"Downloading\"}\n{\"errorDetail\":{\"message\":\"no space left\"},\"error\":\"no space left\"}\n";
        assert_eq!(pull_error(failed).as_deref(), Some("no space left"));
        // A tail cut in the middle of a line still finds the last complete one.
        assert_eq!(pull_error(&failed[5..]).as_deref(), Some("no space left"));
    }

    #[test]
    fn podman_is_known_by_what_it_is_made_of() {
        let podman =
            json!({ "Version": "5.4.2", "Components": [{ "Name": "Podman Engine" }, { "Name": "Conmon" }] });
        let docker =
            json!({ "Version": "29.1", "Components": [{ "Name": "Engine" }, { "Name": "containerd" }] });
        assert!(made_of_podman(&podman));
        assert!(!made_of_podman(&docker) && !made_of_podman(&Value::Null));
    }

    #[test]
    fn an_image_keeps_its_name_whatever_the_engine_writes_before_it() {
        assert_eq!(short("docker.io/library/bragnan-x:dev"), "bragnan-x:dev");
        assert_eq!(short("localhost/bragnan-x:dev"), "bragnan-x:dev");
        assert_eq!(short("ghcr.io/example/x:1"), "ghcr.io/example/x:1");
    }

    #[test]
    fn names_are_encoded() {
        assert_eq!(encode("bragnan/runtime:1.0"), "bragnan%2Fruntime%3A1.0");
        assert_eq!(encode("{\"a\":1}"), "%7B%22a%22%3A1%7D");
        assert!(valid_image("ghcr.io/example/runtime:1.2@sha256:abc"));
        assert!(!valid_image("x y") && !valid_image("../x") && !valid_image("-x"));
    }
}
