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

/// Builds an image of the repository when the engine does not have it.
async fn build_when_missing(docker: &Docker, image: &str, dockerfile: &str) {
    docker
        .ping()
        .await
        .unwrap_or_else(|e| panic!("Docker is needed for the sandbox tests: {e}"));
    if docker.image_exists(image).await.unwrap() {
        return;
    }
    let status = std::process::Command::new("docker")
        .args(["build", "-q", "-f", dockerfile, "-t", image, "."])
        .current_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."))
        .status()
        .expect("docker build");
    assert!(status.success(), "building {image} from {dockerfile} failed");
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
    // The controller logs why a run failed; print those warnings so a failed test shows its cause.
    let _ = tracing_subscriber::fmt()
        .with_max_level(tracing::Level::WARN)
        .with_test_writer()
        .try_init();
    let docker = Docker::new("/var/run/docker.sock");
    let image = image();
    ensure_image(&docker, &image).await;
    let browser = if browser {
        let image = browser_image();
        ensure_browser_image(&docker, &image).await;
        Some(Browser {
            on_demand: Arc::new(crate::images::OnDemandImage::with_state(
                image.clone(),
                crate::images::ImageState::Ready,
            )),
            image,
            memory_bytes: 1536 << 20,
        })
    } else {
        None
    };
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
            "browser": ready("browser"), "browser_image": image("browser"),
            "builds": ready("build"), "build_image": image("build"),
            "workshop": ready("workshop"), "workshop_image": image("workshop"),
        }))
    };
    let want = move |Path(which): Path<String>, Json(body): Json<Value>| async move {
        let on = body["on"] == json!(true);
        asked.lock().unwrap().insert(which, on);
        Json(json!({ "state": if on { state } else { ImageState::Absent } }))
    };
    let app = Router::new()
        .route("/v1/health", get(health))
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
