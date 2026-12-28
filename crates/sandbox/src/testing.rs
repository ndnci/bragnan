//! A controller for tests (feature `testing`): served on the loopback against the real container
//! engine, with the runtime image built when it is missing. Needs Docker. Never use it outside
//! tests.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::Arc;

use bragnan_core::redact::Secret;
use zeroize::Zeroizing;

use crate::client::SandboxClient;
use crate::docker::Docker;
use crate::runner::{Browser, Egress, Settings};
use crate::server::{Controller, router};

/// The token of test controllers.
pub const TOKEN: &str = "a-test-token-that-is-long-enough-to-use";

/// The runtime image tests use (`BRAGNAN_TEST_SANDBOX_IMAGE`, else a local build).
pub fn image() -> String {
    std::env::var("BRAGNAN_TEST_SANDBOX_IMAGE").unwrap_or_else(|_| "bragnan-sandbox-runtime:dev".into())
}

/// Builds an image of the repository when the engine does not have it. One at a time: tests that run side by side
/// and need the same one wait for the first, instead of each downloading it.
async fn build_when_missing(docker: &Docker, image: &str, dockerfile: &str) {
    static ONE_AT_A_TIME: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
    let _turn = ONE_AT_A_TIME.lock().await;
    docker
        .ping()
        .await
        .unwrap_or_else(|e| panic!("Docker is needed for the sandbox tests: {e}"));
    if docker.image_exists(image).await.unwrap() {
        return;
    }
    // A registry or a mirror that answers badly once does not fail a test: three tries, then the failure is real.
    for pause in [Some(10), Some(30), None] {
        let status = tokio::process::Command::new("docker")
            .args(["build", "-q", "-f", dockerfile, "-t", image, "."])
            .current_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."))
            .status()
            .await
            .expect("docker build");
        if status.success() {
            return;
        }
        let Some(seconds) = pause else { break };
        eprintln!("building {image} from {dockerfile} failed, tried again in {seconds} s");
        tokio::time::sleep(std::time::Duration::from_secs(seconds)).await;
    }
    panic!("building {image} from {dockerfile} failed three times");
}

/// Checks that the engine answers and builds the runtime image when it is missing.
pub async fn ensure_image(docker: &Docker, image: &str) {
    build_when_missing(docker, image, "deploy/docker/sandbox-runtime.Dockerfile").await;
}

/// The browser image tests use (`BRAGNAN_TEST_SANDBOX_BROWSER_IMAGE`, else a local build).
pub fn browser_image() -> String {
    std::env::var("BRAGNAN_TEST_SANDBOX_BROWSER_IMAGE")
        .unwrap_or_else(|_| "bragnan-sandbox-browser:dev".into())
}

/// Builds the browser image when it is missing (the first build downloads Playwright's image).
pub async fn ensure_browser_image(docker: &Docker, image: &str) {
    build_when_missing(docker, image, "deploy/docker/sandbox-browser.Dockerfile").await;
}

/// The workshop image tests use (`BRAGNAN_TEST_SANDBOX_WORKSHOP_IMAGE`, else a local build).
pub fn workshop_image() -> String {
    std::env::var("BRAGNAN_TEST_SANDBOX_WORKSHOP_IMAGE")
        .unwrap_or_else(|_| "bragnan-sandbox-workshop:dev".into())
}

/// A running controller with workshops whose homes hold `home_mb` (ADR-0090). Builds the image when
/// it is missing. On this engine's default runtime: only `bragnan-sandbox` itself asks for gVisor.
pub async fn controller_with_workshops(home_mb: u64) -> (SandboxClient, Docker) {
    controller_keeping_free(home_mb, 64 << 20).await
}

/// The same, on a server that keeps this much of its disk free.
pub async fn controller_keeping_free(home_mb: u64, keep_free_bytes: u64) -> (SandboxClient, Docker) {
    let _ = tracing_subscriber::fmt()
        .with_max_level(tracing::Level::WARN)
        .with_test_writer()
        .try_init();
    let docker = Docker::new("/var/run/docker.sock");
    let image = workshop_image();
    build_when_missing(&docker, &image, "deploy/docker/sandbox-workshop.Dockerfile").await;
    let runtime = docker.has_runtime("runsc").await.unwrap();
    let settings = Settings {
        image: self::image(),
        runtime: runtime.then(|| "runsc".into()),
        memory_bytes: 256 << 20,
        nano_cpus: 1_000_000_000,
        pids: 64,
        work_bytes: 32 << 20,
        egress: None,
        browser: None,
        builds: None,
        workshop: Some(crate::workshop::Workshop {
            on_demand: Arc::new(crate::images::OnDemandImage::with_state(
                image.clone(),
                crate::images::ImageState::Ready,
            )),
            image,
            memory_bytes: 512 << 20,
            nano_cpus: 1_000_000_000,
            home_bytes: home_mb << 20,
            keep_free_bytes,
            registries: Egress {
                rules: Arc::default(),
                container: None,
                subnets: Default::default(),
            },
        }),
    };
    let c = Arc::new(Controller::new(
        docker.clone(),
        settings,
        Zeroizing::new(TOKEN.into()),
        2,
        2,
    ));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move {
        axum::serve(listener, router(c)).await.unwrap();
    });
    (
        SandboxClient::new(&url, Secret::new(TOKEN.into())).unwrap(),
        docker,
    )
}

/// Settings for a controller that starts nothing: its sizes are those of its limits.
pub fn without_an_engine() -> Settings {
    Settings {
        image: "none".into(),
        runtime: None,
        memory_bytes: 0,
        nano_cpus: 0,
        pids: 0,
        work_bytes: 0,
        egress: None,
        browser: None,
        builds: None,
        workshop: None,
    }
}

/// The app build image tests use (`BRAGNAN_TEST_SANDBOX_BUILD_IMAGE`); app builds are offered
/// only when it is set, as building that image takes minutes.
pub fn build_image() -> Option<String> {
    std::env::var("BRAGNAN_TEST_SANDBOX_BUILD_IMAGE")
        .ok()
        .filter(|v| !v.trim().is_empty())
}

fn builds_settings() -> Option<crate::runner::Builds> {
    // Tests build the image themselves (it takes minutes): it is there.
    build_image().map(|image| crate::runner::Builds {
        on_demand: Arc::new(crate::images::OnDemandImage::with_state(
            image.clone(),
            crate::images::ImageState::Ready,
        )),
        image,
        memory_bytes: 2048 << 20,
        nano_cpus: 2_000_000_000,
        work_bytes: 1024 << 20,
    })
}

/// A running controller: its client, its base URL, and the engine.
pub async fn controller(memory_mb: i64, egress: Option<Egress>) -> (SandboxClient, String, Docker) {
    controller_with(memory_mb, egress, false).await
}

/// Gives the runtime image another name, `repo:tag`, as if that image had been pulled.
pub async fn copy_of_runtime(docker: &Docker, repo: &str, tag: &str) {
    let runtime = image();
    ensure_image(docker, &runtime).await;
    docker
        .call(
            hyper::Method::POST,
            &format!("/images/{runtime}/tag?repo={repo}&tag={tag}"),
            None,
        )
        .await
        .unwrap();
}

/// A running controller whose app build image is `build_image`, pulled on demand (ADR-0045) as
/// in production: ready when the engine already has it, absent otherwise.
pub async fn controller_on_demand(build_image: &str) -> (SandboxClient, Docker) {
    let docker = Docker::new("/var/run/docker.sock");
    let image = image();
    ensure_image(&docker, &image).await;
    let on_demand = crate::images::OnDemandImage::new(&docker, build_image.to_owned())
        .await
        .unwrap();
    let settings = Settings {
        image,
        runtime: None,
        memory_bytes: 256 << 20,
        nano_cpus: 1_000_000_000,
        pids: 64,
        work_bytes: 32 << 20,
        egress: None,
        browser: None,
        builds: Some(crate::runner::Builds {
            image: build_image.to_owned(),
            on_demand: Arc::new(on_demand),
            memory_bytes: 768 << 20,
            nano_cpus: 1_000_000_000,
            work_bytes: 512 << 20,
        }),
        workshop: None,
    };
    let c = Arc::new(Controller::new(
        docker.clone(),
        settings,
        Zeroizing::new(TOKEN.into()),
        2,
        2,
    ));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move {
        axum::serve(listener, router(c)).await.unwrap();
    });
    (
        SandboxClient::new(&url, Secret::new(TOKEN.into())).unwrap(),
        docker,
    )
}

/// The same, with browser sessions when `browser` is true.
pub async fn controller_with(
    memory_mb: i64,
    egress: Option<Egress>,
    browser: bool,
) -> (SandboxClient, String, Docker) {
    let image = browser_image();
    if browser {
        ensure_browser_image(&Docker::new("/var/run/docker.sock"), &image).await;
    }
    controller_with_image(memory_mb, egress, browser.then_some(image)).await
}

/// The browser that only reads (`BRAGNAN_TEST_SANDBOX_BROWSER_TEXT_IMAGE`, else a local build), made when missing.
pub async fn browser_text_image() -> String {
    let image = std::env::var("BRAGNAN_TEST_SANDBOX_BROWSER_TEXT_IMAGE")
        .unwrap_or_else(|_| "bragnan-sandbox-browser-text:dev".into());
    let docker = Docker::new("/var/run/docker.sock");
    build_when_missing(&docker, &image, "deploy/docker/sandbox-browser-text.Dockerfile").await;
    image
}

/// The complete browser's image, made when it is missing: no test counts on another one for it.
pub async fn browser_full_image() -> String {
    let image = browser_image();
    ensure_browser_image(&Docker::new("/var/run/docker.sock"), &image).await;
    image
}

/// The same, with the browser of this image, which is there.
pub async fn controller_with_image(
    memory_mb: i64,
    egress: Option<Egress>,
    browser: Option<String>,
) -> (SandboxClient, String, Docker) {
    let browser = browser.map(|image| (image, Vec::new()));
    controller_with_browsers(memory_mb, egress, browser).await
}

/// The same with Bragnan's other browsers beside it: their ID and their image, all there.
pub async fn controller_with_browsers(
    memory_mb: i64,
    egress: Option<Egress>,
    browser: Option<(String, Vec<(&str, String)>)>,
) -> (SandboxClient, String, Docker) {
    // The controller logs why a run failed; print those warnings so a failed test shows its cause.
    let _ = tracing_subscriber::fmt()
        .with_max_level(tracing::Level::WARN)
        .with_test_writer()
        .try_init();
    let docker = Docker::new("/var/run/docker.sock");
    let image = image();
    ensure_image(&docker, &image).await;
    let there = |image| {
        Arc::new(crate::images::OnDemandImage::with_state(
            image,
            crate::images::ImageState::Ready,
        ))
    };
    let browser = browser.map(|(image, others)| Browser {
        on_demand: there(image),
        others: others
            .into_iter()
            .map(|(id, i)| (id.to_owned(), there(i)))
            .collect(),
        recommended: crate::runner::GIVEN.to_owned(),
        memory_bytes: 1536 << 20,
    });
    let gvisor = docker.has_runtime("runsc").await.unwrap();
    let settings = Settings {
        image,
        runtime: gvisor.then(|| "runsc".into()),
        memory_bytes: memory_mb << 20,
        nano_cpus: 1_000_000_000,
        pids: 64,
        work_bytes: 32 << 20,
        egress,
        browser,
        builds: builds_settings(),
        workshop: None,
    };
    let c = Arc::new(Controller::new(
        docker.clone(),
        settings,
        Zeroizing::new(TOKEN.into()),
        2,
        2,
    ));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move {
        axum::serve(listener, router(c)).await.unwrap();
    });
    let client = SandboxClient::new(&url, Secret::new(TOKEN.into())).unwrap();
    (client, url, docker)
}

/// A controller without a container engine, for tests about features (ADR-0091): it has the images
/// of the browser, of app builds and of workshops, `state` says where one stands once wanted, and it
/// notes what is wanted. It runs nothing.
pub struct StandIn {
    pub client: SandboxClient,
    pub url: String,
    wanted: Arc<std::sync::Mutex<std::collections::BTreeMap<String, bool>>>,
}

impl StandIn {
    /// The images wanted now.
    pub fn wanted(&self) -> Vec<String> {
        let all = self.wanted.lock().unwrap();
        all.iter()
            .filter(|(_, on)| **on)
            .map(|(i, _)| i.clone())
            .collect()
    }
}

pub async fn stand_in(state: crate::images::ImageState) -> StandIn {
    use axum::extract::Path;
    use axum::routing::{get, put};
    use axum::{Json, Router};
    use serde_json::{Value, json};

    use crate::images::ImageState;

    let wanted: Arc<std::sync::Mutex<std::collections::BTreeMap<String, bool>>> = Arc::default();
    let (seen, asked) = (wanted.clone(), wanted.clone());
    let health = move || async move {
        let all = seen.lock().unwrap();
        let image = |which: &str| {
            let on = all.get(which).copied().unwrap_or_default();
            json!({ "state": if on { state } else { ImageState::Absent } })
        };
        let ready = |which: &str| image(which)["state"] == json!(ImageState::Ready);
        Json(json!({
            "engine": true, "isolation": "gvisor", "free_slots": 2, "network": true, "sites": ["*"],
            "ways_out": true, "browser": ready("browser"), "browser_image": image("browser"),
            "builds": ready("build"), "build_image": image("build"),
            "workshop": ready("workshop"), "workshop_image": image("workshop"),
            "browsers": bragnan_core::browser_engines::all()
                .iter()
                .map(|e| {
                    let which = format!("browser-{}", e.id);
                    (e.id.clone(), image(if e.id == "full" { "browser" } else { &which }))
                })
                .collect::<serde_json::Map<_, _>>(),
            "recommended_browser": "full",
        }))
    };
    let want = move |Path(which): Path<String>, Json(body): Json<Value>| async move {
        let on = body["on"] == json!(true);
        // The one recommended here.
        let which = match which.as_str() {
            "browser-auto" | "browser-full" => "browser".to_owned(),
            _ => which,
        };
        asked.lock().unwrap().insert(which, on);
        Json(json!({ "state": if on { state } else { ImageState::Absent } }))
    };
    let app = Router::new()
        .route("/healthz", get(health))
        // It runs nothing: its programs answer where they are.
        .route(
            "/v1/runs",
            axum::routing::post(|| async {
                Json(json!({
                    "outcome": "exited", "exit_code": 0, "stdout": "here", "stderr": "", "stdout_truncated": false,
                    "stderr_truncated": false, "files": [], "duration_ms": 1, "isolation": "gvisor",
                }))
            }),
        )
        .route("/v1/images/{which}", put(want));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });
    StandIn {
        client: SandboxClient::new(&url, Secret::new(TOKEN.into())).unwrap(),
        url,
        wanted,
    }
}

/// A container engine that exists only in this process (no Docker): it keeps what is asked of it, and
/// starts containers of gVisor or refuses to, as the one of the incident of ADR-0127 did. A refused
/// start leaves a process that the engine does not know, which only a look at the server's processes
/// shows.
#[derive(Clone)]
pub struct FakeEngine {
    pub socket: std::path::PathBuf,
    seen: Arc<std::sync::Mutex<Seen>>,
}

#[derive(Default)]
struct Seen {
    /// Every start answers this error.
    refuses: Option<String>,
    /// A program that no container has.
    unknown_command: Option<String>,
    version: u32,
    /// How long it takes to say that it created a container.
    slow: std::time::Duration,
    containers: std::collections::BTreeMap<String, (serde_json::Value, Option<tokio::net::UnixStream>)>,
    created: usize,
    started: usize,
    left: Vec<String>,
}

/// What the engine of the incident answered.
pub const REFUSAL: &str = "OCI runtime start failed: starting container: setting up network: creating \
                           interfaces from net namespace \"/proc/4242/ns/net\": cannot run with network \
                           enabled in root network namespace";

/// A program of [`FakeEngine`] that runs until its container is removed, and says nothing.
pub const NEVER_ANSWERS: &str = "never-answers";

impl FakeEngine {
    pub async fn new(refuses: bool) -> Self {
        let socket =
            std::env::temp_dir().join(format!("bragnan-engine-{}.sock", uuid::Uuid::now_v7().simple()));
        let listener = tokio::net::UnixListener::bind(&socket).unwrap();
        let engine = FakeEngine {
            socket,
            seen: Arc::default(),
        };
        engine.refuse(refuses);
        let me = engine.clone();
        tokio::spawn(async move {
            while let Ok((s, _)) = listener.accept().await {
                let me = me.clone();
                tokio::spawn(async move { me.serve(s).await });
            }
        });
        engine
    }

    fn seen(&self) -> std::sync::MutexGuard<'_, Seen> {
        self.seen.lock().unwrap()
    }

    pub fn refuse(&self, refuses: bool) {
        self.seen().refuses = refuses.then(|| REFUSAL.to_owned());
    }

    /// Only containers with this program are refused.
    pub fn refuse_command(&self, command: &str) {
        self.seen().unknown_command = Some(command.to_owned());
    }

    /// It creates containers at once, and says so only after this long.
    pub fn answer_after(&self, slow: std::time::Duration) {
        self.seen().slow = slow;
    }

    /// Another version of the engine.
    pub fn upgrade(&self) {
        self.seen().version += 1;
    }

    /// Containers created, containers of gVisor started or refused, and processes left behind.
    pub fn counts(&self) -> (usize, usize, usize) {
        let s = self.seen();
        (s.created, s.started, s.left.len())
    }

    /// Containers that were not removed.
    pub fn kept(&self) -> usize {
        self.seen().containers.len()
    }

    async fn serve(&self, mut s: tokio::net::UnixStream) {
        use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
        let mut head = Vec::new();
        while !head.ends_with(b"\r\n\r\n") {
            match s.read_u8().await {
                Ok(b) => head.push(b),
                Err(_) => return,
            }
        }
        let head = String::from_utf8(head).unwrap();
        let length = head
            .lines()
            .filter_map(|l| l.split_once(':'))
            .find(|(k, _)| k.eq_ignore_ascii_case("content-length"))
            .map_or(0, |(_, v)| v.trim().parse().unwrap());
        let mut body = vec![0u8; length];
        s.read_exact(&mut body).await.unwrap();
        let mut body: serde_json::Value = serde_json::from_slice(&body).unwrap_or_default();
        let mut line = head.lines().next().unwrap().split(' ');
        let (method, path) = (line.next().unwrap(), line.next().unwrap());
        let (path, query) = path.split_once('?').unwrap_or((path, ""));
        if let Some(name) = query.strip_prefix("name=") {
            body["Name"] = name.into();
        }
        let parts: Vec<&str> = path.split('/').skip(1).collect();
        if let ["containers", id, "attach"] = parts[..] {
            s.write_all(b"HTTP/1.1 101 UPGRADED\r\n\r\n").await.unwrap();
            if let Some(c) = self.seen().containers.get_mut(id) {
                c.1 = Some(s);
            }
            return;
        }
        let (status, answer, output) = self.answer(method, &parts, body);
        if let Some((mut stream, text)) = output {
            let mut frame = vec![1u8, 0, 0, 0];
            frame.extend((text.len() as u32).to_be_bytes());
            frame.extend(text.as_bytes());
            let _ = stream.write_all(&frame).await;
        }
        if parts == ["containers", "create"] {
            let slow = self.seen().slow;
            tokio::time::sleep(slow).await;
        }
        let answer = answer.to_string();
        let _ = s
            .write_all(
                format!(
                    "HTTP/1.1 {status} X\r\nContent-Type: application/json\r\nConnection: close\r\n\
                     Content-Length: {}\r\n\r\n{answer}",
                    answer.len()
                )
                .as_bytes(),
            )
            .await;
    }

    fn answer(
        &self,
        method: &str,
        parts: &[&str],
        body: serde_json::Value,
    ) -> (u16, serde_json::Value, Option<(tokio::net::UnixStream, String)>) {
        use serde_json::json;
        let mut s = self.seen();
        let answer = match (method, parts) {
            ("GET", ["info"]) => json!({
                "ServerVersion": format!("29.{}", s.version), "Runtimes": { "runc": {}, "runsc": {} },
                "MemTotal": 8_i64 << 30, "NCPU": 4, "DockerRootDir": "/",
            }),
            ("POST", ["containers", "create"]) => {
                s.created += 1;
                let id = format!("{:064x}", s.created);
                s.containers.insert(id.clone(), (body, None));
                json!({ "Id": id })
            }
            ("GET", ["containers", "json"]) => {
                json!(
                    s.containers
                        .keys()
                        .map(|id| json!({ "Id": id }))
                        .collect::<Vec<_>>()
                )
            }
            ("POST", ["containers", id, "start"]) => {
                let Some((spec, stream)) = s.containers.get_mut(*id) else {
                    return (404, json!({ "message": "no such container" }), None);
                };
                let stream = stream.take();
                let host = &spec["HostConfig"];
                let gvisor = host["Runtime"] == "runsc";
                let looks = host["PidMode"] == "host";
                let unknown = s
                    .unknown_command
                    .as_ref()
                    .is_some_and(|c| s.containers[*id].0.to_string().contains(c.as_str()));
                if gvisor {
                    s.started += 1;
                    let refusal = s.refuses.clone();
                    if refusal.is_some() || unknown {
                        s.left.push((*id).to_owned());
                        let why = refusal.unwrap_or_else(|| "exec: not found in $PATH".into());
                        return (500, json!({ "message": why }), None);
                    }
                }
                if s.containers[*id].0.to_string().contains(NEVER_ANSWERS) {
                    s.containers.get_mut(*id).unwrap().1 = stream;
                    return (204, json!(null), None);
                }
                let text = if looks { s.left.join("\n") } else { String::new() };
                return (204, json!(null), stream.map(|st| (st, text)));
            }
            ("POST", ["containers", _, "wait"]) => json!({ "StatusCode": 0 }),
            ("DELETE", ["containers", id]) => {
                // By its ID or its name.
                s.containers
                    .retain(|known, (spec, _)| known != id && spec["Name"] != **id);
                json!(null)
            }
            _ => json!({}),
        };
        (200, answer, None)
    }
}

/// A controller of an engine that is [`FakeEngine`], which asks for gVisor and has workshops, and tries an
/// engine that is off again at this pace.
pub async fn controller_of(engine: &FakeEngine, pace: crate::gate::Pace) -> SandboxClient {
    let image = "bragnan/fake:1".to_owned();
    let ready = Arc::new(crate::images::OnDemandImage::with_state(
        image.clone(),
        crate::images::ImageState::Ready,
    ));
    let settings = Settings {
        image: image.clone(),
        runtime: Some("runsc".into()),
        memory_bytes: 256 << 20,
        nano_cpus: 1_000_000_000,
        pids: 64,
        work_bytes: 32 << 20,
        egress: None,
        browser: None,
        builds: None,
        workshop: Some(crate::workshop::Workshop {
            image,
            on_demand: ready,
            memory_bytes: 512 << 20,
            nano_cpus: 1_000_000_000,
            home_bytes: 64 << 20,
            keep_free_bytes: 0,
            registries: Egress {
                rules: Arc::default(),
                container: None,
                subnets: Default::default(),
            },
        }),
    };
    let docker = Docker::new(&engine.socket).behind(crate::gate::Gate::paced(pace));
    let c = Arc::new(Controller::new(
        docker,
        settings,
        Zeroizing::new(TOKEN.into()),
        2,
        2,
    ));
    let guarded = c.clone();
    tokio::spawn(async move { crate::gate::guard(&guarded.docker, &guarded.settings()).await });
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move {
        axum::serve(listener, router(c)).await.unwrap();
    });
    SandboxClient::new(&url, Secret::new(TOKEN.into())).unwrap()
}

/// Another machine (ADR-0209) that runs nothing: over TLS with a certificate of its own, to whoever has its token.
/// Its programs answer its name.
pub struct Elsewhere {
    pub machine: bragnan_core::sandbox_machines::Machine,
    /// What it answers to what it is asked to start instead of doing it, when it is not 200.
    refuses: Arc<std::sync::atomic::AtomicU16>,
    asked: Arc<std::sync::Mutex<Vec<String>>>,
    serving: tokio::task::JoinHandle<()>,
}

impl Elsewhere {
    /// What it was asked for since the last time: `run`, `session`, `message` or an image that is wanted.
    pub fn asked(&self) -> Vec<String> {
        std::mem::take(&mut *self.asked.lock().unwrap())
    }

    /// From now on, what starts something is answered with this status; 200 for a machine that works.
    pub fn refuse(&self, status: u16) {
        self.refuses.store(status, std::sync::atomic::Ordering::SeqCst);
    }

    /// The machine is switched off.
    pub fn stop(&self) {
        self.serving.abort();
    }
}

/// `state`: of its browser, once it is wanted.
pub async fn elsewhere(name: &str, state: crate::images::ImageState) -> Elsewhere {
    use axum::extract::Path;
    use axum::http::StatusCode;
    use axum::response::IntoResponse as _;
    use axum::routing::{get, post, put};
    use axum::{Json, Router};
    use serde_json::{Value, json};
    use std::sync::atomic::{AtomicU16, Ordering};

    let dir = std::env::temp_dir().join(format!("bragnan-machine-{}", uuid::Uuid::new_v4()));
    let identity = crate::machine::Identity::make(&dir, "127.0.0.1").unwrap();
    std::fs::remove_dir_all(dir).unwrap();
    let listener = identity.listen("127.0.0.1:0").await.unwrap();
    let port = axum::serve::Listener::local_addr(&listener).unwrap().port();
    let code = identity.code(name, "127.0.0.1", port).unwrap();
    let machine = bragnan_core::sandbox_machines::Machine::read(code.expose()).unwrap();

    let refuses = Arc::new(AtomicU16::new(200));
    let asked: Arc<std::sync::Mutex<Vec<String>>> = Arc::default();
    let start = |what: &'static str, answer: Value| {
        let (refuses, asked) = (refuses.clone(), asked.clone());
        move || async move {
            asked.lock().unwrap().push(what.to_owned());
            match StatusCode::from_u16(refuses.load(Ordering::SeqCst)).unwrap() {
                StatusCode::OK => Json(answer).into_response(),
                // As the controller says it.
                status => (status, Json(json!({ "error": "refused by the test" }))).into_response(),
            }
        }
    };
    let ran = json!({
        "outcome": "exited", "exit_code": 0, "stdout": name, "stderr": "", "stdout_truncated": false,
        "stderr_truncated": false, "files": [], "duration_ms": 1, "isolation": "gvisor",
    });
    let health = json!({
        "engine": true, "ways_out": true, "isolation": "gvisor", "free_slots": 2, "network": true, "sites": ["*"],
        "browser": true, "browser_image": { "state": state }, "browsers": { "full": { "state": state } },
        "recommended_browser": "full",
    });
    let images = asked.clone();
    let token = format!("Bearer {}", *identity.token);
    let app = Router::new()
        .route("/healthz", get(move || async move { Json(health) }))
        .route("/v1/runs", post(start("run", ran)))
        .route(
            "/v1/sessions",
            post(start(
                "session",
                json!({ "id": "0123456789abcdef0123456789abcdef" }),
            )),
        )
        .route(
            "/v1/sessions/{id}/messages",
            post(start(
                "message",
                json!({ "reply": { "from": name }, "ended": false, "stderr": "" }),
            )),
        )
        .route(
            "/v1/images/{which}",
            put(
                move |Path(which): Path<String>, Json(body): Json<Value>| async move {
                    images.lock().unwrap().push(format!("{which} {}", body["on"]));
                    Json(json!({ "state": state }))
                },
            ),
        )
        .layer(axum::middleware::from_fn(
            move |req: axum::extract::Request, next: axum::middleware::Next| {
                let known = req
                    .headers()
                    .get("authorization")
                    .is_some_and(|h| h == token.as_str());
                async move {
                    if known {
                        next.run(req).await
                    } else {
                        (StatusCode::UNAUTHORIZED, Json(json!({ "error": "unauthorized" }))).into_response()
                    }
                }
            },
        ));
    let serving = tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });
    Elsewhere {
        machine,
        refuses,
        asked,
        serving,
    }
}
