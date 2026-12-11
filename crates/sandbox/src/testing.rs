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

/// Checks that the engine answers and builds the runtime image when it is missing.
pub async fn ensure_image(docker: &Docker, image: &str) {
    docker
        .ping()
        .await
        .unwrap_or_else(|e| panic!("Docker is needed for the sandbox tests: {e}"));
    if docker.image_exists(image).await.unwrap() {
        return;
    }
    let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");
    let status = std::process::Command::new("docker")
        .args([
            "build",
            "-q",
            "-f",
            "deploy/docker/sandbox-runtime.Dockerfile",
            "-t",
            image,
            ".",
        ])
        .current_dir(root)
        .status()
        .expect("docker build");
    assert!(status.success(), "building the sandbox runtime image failed");
}

/// The browser image tests use (`BRAGNAN_TEST_SANDBOX_BROWSER_IMAGE`, else a local build).
pub fn browser_image() -> String {
    std::env::var("BRAGNAN_TEST_SANDBOX_BROWSER_IMAGE")
        .unwrap_or_else(|_| "bragnan-sandbox-browser:dev".into())
}

/// Builds the browser image when it is missing (the first build downloads Playwright's image).
pub async fn ensure_browser_image(docker: &Docker, image: &str) {
    if docker.image_exists(image).await.unwrap() {
        return;
    }
    let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");
    let status = std::process::Command::new("docker")
        .args([
            "build",
            "-q",
            "-f",
            "deploy/docker/sandbox-browser.Dockerfile",
            "-t",
            image,
            ".",
        ])
        .current_dir(root)
        .status()
        .expect("docker build");
    assert!(status.success(), "building the sandbox browser image failed");
}

/// The app build image tests use (`BRAGNAN_TEST_SANDBOX_BUILD_IMAGE`); app builds are offered
/// only when it is set, as building that image takes minutes.
pub fn build_image() -> Option<String> {
    std::env::var("BRAGNAN_TEST_SANDBOX_BUILD_IMAGE")
        .ok()
        .filter(|v| !v.trim().is_empty())
}

fn builds_settings() -> Option<crate::runner::Builds> {
    build_image().map(|image| crate::runner::Builds {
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
    };
    let c = Arc::new(Controller::new(
        docker.clone(),
        settings,
        Zeroizing::new(TOKEN.into()),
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
