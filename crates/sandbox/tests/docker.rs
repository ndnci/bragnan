//! The sandbox against the real container engine: the controller is served on the loopback and
//! called with the worker's client. Needs Docker; builds the runtime image when it is missing.
//! One scenario, run in order, so that the check for leftover containers is meaningful.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::Arc;
use std::time::Instant;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use bragnan_core::error::ErrorKind;
use bragnan_core::redact::Secret;
use bragnan_sandbox::client::SandboxClient;
use bragnan_sandbox::docker::Docker;
use bragnan_sandbox::runner::{LABEL, Settings};
use bragnan_sandbox::server::{Controller, router};
use bragnan_sandbox::{InputFile, Language, Outcome, RunRequest, RunResult};
use tokio::sync::Semaphore;
use zeroize::Zeroizing;

const TOKEN: &str = "a-test-token-that-is-long-enough-to-use";

fn image() -> String {
    std::env::var("BRAGNAN_TEST_SANDBOX_IMAGE").unwrap_or_else(|_| "bragnan-sandbox-runtime:dev".into())
}

async fn ensure_image(docker: &Docker, image: &str) {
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

async fn controller(memory_mb: i64) -> (SandboxClient, String, Docker) {
    let docker = Docker::new("/var/run/docker.sock");
    let image = image();
    ensure_image(&docker, &image).await;
    let gvisor = docker.has_runtime("runsc").await.unwrap();
    let c = Arc::new(Controller {
        docker: docker.clone(),
        settings: Settings {
            image,
            runtime: gvisor.then(|| "runsc".into()),
            memory_bytes: memory_mb << 20,
            nano_cpus: 1_000_000_000,
            pids: 64,
            work_bytes: 32 << 20,
        },
        token: Zeroizing::new(TOKEN.into()),
        slots: Semaphore::new(2),
    });
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move {
        axum::serve(listener, router(c)).await.unwrap();
    });
    let client = SandboxClient::new(&url, Secret::new(TOKEN.into())).unwrap();
    (client, url, docker)
}

fn req(language: Language, code: &str) -> RunRequest {
    RunRequest {
        language,
        code: code.into(),
        files: Vec::new(),
        timeout_secs: Some(20),
    }
}

async fn run(c: &SandboxClient, r: RunRequest) -> RunResult {
    c.run(&r).await.unwrap()
}

#[tokio::test]
async fn untrusted_code_runs_locked_down_and_leaves_nothing_behind() {
    let (c, url, docker) = controller(128).await;
    let health = c.health().await.unwrap();
    assert!(health.engine);

    // Python with an input file and an output file, as nobody.
    let mut r = req(
        Language::Python,
        "import os\nrows = open('in/data.csv').read().splitlines()\n\
         print(len(rows), os.getuid())\nopen('out/total.txt', 'w').write(str(len(rows)))\n",
    );
    r.files.push(InputFile {
        name: "data.csv".into(),
        content_base64: STANDARD.encode("a\nb\nc\n"),
    });
    let out = run(&c, r).await;
    assert_eq!(
        (out.outcome, out.exit_code),
        (Outcome::Exited, Some(0)),
        "{out:?}"
    );
    assert_eq!(out.stdout, "3 65534\n");
    assert_eq!(out.files.len(), 1);
    assert_eq!(out.files[0].name, "total.txt");
    assert_eq!(
        STANDARD
            .decode(out.files[0].content_base64.as_ref().unwrap())
            .unwrap(),
        b"3"
    );
    assert!(["gvisor", "container"].contains(&out.isolation.as_str()));

    // Node and Bash; an error exit and standard error are reported.
    let out = run(
        &c,
        req(
            Language::Node,
            "console.log(6 * 7); console.error('careful'); process.exit(3)",
        ),
    )
    .await;
    assert_eq!(
        (out.stdout.as_str(), out.stderr.as_str(), out.exit_code),
        ("42\n", "careful\n", Some(3))
    );
    let out = run(&c, req(Language::Bash, "echo \"$((2 + 2))\"")).await;
    assert_eq!(out.stdout, "4\n");

    // No network, no writes outside /work and /tmp, no privileges.
    let out = run(
        &c,
        req(
            Language::Python,
            "import socket, os\n\
             def tries(f):\n    try:\n        f(); return 'yes'\n    except Exception:\n        return 'no'\n\
             def net():\n    s = socket.create_connection(('1.1.1.1', 53), timeout=3)\n\
             def write():\n    open('/etc/x', 'w').write('x')\n\
             def root():\n    os.setuid(0)\n\
             print(tries(net), tries(write), tries(root))\n",
        ),
    )
    .await;
    assert_eq!(out.stdout, "no no no\n", "{out:?}");

    // The time limit stops a program that never ends.
    let started = Instant::now();
    let mut r = req(Language::Python, "while True:\n    pass\n");
    r.timeout_secs = Some(2);
    let out = run(&c, r).await;
    assert_eq!(out.outcome, Outcome::TimedOut, "{out:?}");
    assert!(started.elapsed().as_secs() < 20);

    // Too much memory: killed. Too many processes: refused, and the sandbox still works after.
    let out = run(
        &c,
        req(
            Language::Python,
            "x = bytearray(1024 * 1024 * 1024)\nprint('allocated')",
        ),
    )
    .await;
    assert_ne!(out.stdout, "allocated\n");
    assert!(
        matches!(out.outcome, Outcome::Killed) || out.exit_code != Some(0),
        "{out:?}"
    );
    let out = run(
        &c,
        req(
            Language::Python,
            "import os, time\nn = 0\nfor i in range(200):\n    try:\n        pid = os.fork()\n    \
             except OSError:\n        break\n    if pid == 0:\n        time.sleep(2)\n        os._exit(0)\n    \
             n += 1\nprint(n)\n",
        ),
    )
    .await;
    let forked: u32 = out.stdout.trim().parse().unwrap_or_else(|_| panic!("{out:?}"));
    assert!(forked < 200, "{forked} processes");
    let out = run(&c, req(Language::Bash, "echo still fine")).await;
    assert_eq!(out.stdout, "still fine\n");

    // Output is cut, not refused.
    let out = run(&c, req(Language::Python, "print('x' * 200000)")).await;
    assert!(out.stdout_truncated);
    assert_eq!(out.stdout.len(), bragnan_sandbox::MAX_STREAM);

    // Wrong input is refused before anything runs; a wrong token never runs anything.
    let mut bad = req(Language::Python, "print(1)");
    bad.files.push(InputFile {
        name: "../escape".into(),
        content_base64: String::new(),
    });
    assert_eq!(c.run(&bad).await.unwrap_err().kind, ErrorKind::Validation);
    let intruder =
        SandboxClient::new(&url, Secret::new("not-the-token-but-just-as-long-xxxxxxx".into())).unwrap();
    assert_eq!(
        intruder
            .run(&req(Language::Bash, "echo hi"))
            .await
            .unwrap_err()
            .kind,
        ErrorKind::Unavailable
    );

    // Every container is gone.
    assert!(docker.labeled(LABEL).await.unwrap().is_empty());
}
