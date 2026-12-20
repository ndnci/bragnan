//! Workshops (ADR-0090) against the real container engine: a home that stays between containers,
//! snapshots, the space limit, and nothing left once deleted. Needs Docker; builds the workshop
//! image when it is missing. Nothing is installed from the internet here: the registries are
//! checked by hand in the dev VM.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use bragnan_core::error::ErrorKind;
use bragnan_sandbox::client::SandboxClient;
use bragnan_sandbox::testing::{controller_keeping_free, controller_with_workshops};
use bragnan_sandbox::workshop::{OpenRequest, Reach};
use serde_json::{Value, json};
use uuid::Uuid;

const OFFLINE: OpenRequest = OpenRequest {
    reach: Reach::Nothing,
    allow: None,
};

async fn run(c: &SandboxClient, id: Uuid, command: &str) -> Value {
    c.workshop_call(
        id,
        &OFFLINE,
        "run",
        &json!({ "command": command, "timeout_secs": 60 }),
    )
    .await
    .unwrap()
}

#[tokio::test]
async fn a_workshop_keeps_its_home_and_nothing_else() {
    let (c, docker) = controller_with_workshops(256).await;
    let health = c.health().await.unwrap();
    assert!(health.workshop);
    let id = Uuid::new_v4();
    let volume = format!("bragnan-workshop-{}", id.simple());

    // Asking about a workshop does not create it.
    let usage = c.workshop_usage(id).await.unwrap();
    assert_eq!((usage.used_bytes, usage.limit_bytes), (0, 256 << 20));
    assert!(!docker.volume_exists(&volume).await.unwrap());

    // A program of the home can be executed, unlike in a run; it is nobody, without network, and
    // cannot write elsewhere.
    let out = run(
        &c,
        id,
        "mkdir -p bin && printf '#!/bin/sh\\necho made here\\n' > bin/tool && chmod +x bin/tool && tool && id -u",
    )
    .await;
    assert_eq!(out["stdout"], "made here\n65534\n", "{out}");
    assert_eq!(out["exit_code"], 0);
    let out = run(
        &c,
        id,
        "touch /usr/local/x; python3 -c 'import socket; socket.create_connection((\"1.1.1.1\", 443), 3)'",
    )
    .await;
    assert_ne!(out["exit_code"], 0);
    let err = out["stderr"].as_str().unwrap();
    assert!(
        err.contains("Read-only file system") && err.contains("OSError"),
        "{err}"
    );

    // Files go in and out, and never from outside the home.
    let write = json!({ "path": "data/a.csv", "content_base64": STANDARD.encode("x,y\n1,2\n") });
    c.workshop_call(id, &OFFLINE, "write", &write).await.unwrap();
    let read = c
        .workshop_call(id, &OFFLINE, "read", &json!({ "path": "data/a.csv" }))
        .await
        .unwrap();
    assert_eq!(read["size"], 8);
    for path in ["../../etc/passwd", "/etc/passwd"] {
        let e = c
            .workshop_call(id, &OFFLINE, "read", &json!({ "path": path }))
            .await
            .unwrap_err();
        assert_eq!(e.kind, ErrorKind::Validation, "{path}");
        assert!(e.message.contains("outside the workshop"), "{}", e.message);
    }

    // Opened another way, the container changes and the home stays; a process left running went
    // with the command that started it.
    run(&c, id, "sleep 300 & echo started").await;
    let registries = OpenRequest {
        reach: Reach::Registries,
        allow: None,
    };
    let ps = json!({ "command": "tool; ps -eo comm | grep -c sleep" });
    let out = c.workshop_call(id, &registries, "run", &ps).await.unwrap();
    assert_eq!(out["stdout"], "made here\n0\n", "{out}");

    // The registries are the only way out: anything else is refused by the proxy.
    let out = c
        .workshop_call(
            id,
            &registries,
            "run",
            &json!({ "command": "curl -sS -m 20 https://example.com" }),
        )
        .await
        .unwrap();
    assert_ne!(out["exit_code"], 0, "{out}");

    // What is not the name of a package is refused before anything runs.
    for (source, name) in [
        ("python", "git+https://example.com/x"),
        ("python", "--index-url=https://example.com"),
        ("node", "https://example.com/x.tgz"),
        ("node", "owner/repository"),
        ("system", "-c"),
        ("docker", "x"),
    ] {
        let install = json!({ "source": source, "packages": [name] });
        let e = c
            .workshop_call(id, &registries, "install", &install)
            .await
            .unwrap_err();
        assert_eq!(e.kind, ErrorKind::Validation, "{source} {name}");
    }

    // A snapshot brings the home back, and only the latest three are kept.
    for n in 1..=4 {
        run(&c, id, &format!("echo {n} > version")).await;
        c.snapshot_workshop(id, &format!("s{n}")).await.unwrap();
    }
    run(&c, id, "rm -rf data bin version").await;
    let usage = c.workshop_usage(id).await.unwrap();
    let names: Vec<&str> = usage.snapshots.iter().map(|s| s.name.as_str()).collect();
    assert_eq!(names, ["s4", "s3", "s2"]);
    assert!(usage.snapshots.iter().all(|s| s.bytes > 0));
    c.restore_workshop(id, "s3").await.unwrap();
    let out = run(&c, id, "cat version data/a.csv; tool").await;
    assert_eq!(out["stdout"], "3\nx,y\n1,2\nmade here\n", "{out}");
    assert_eq!(
        c.restore_workshop(id, "../s3").await.unwrap_err().kind,
        ErrorKind::Validation
    );

    // Another person's workshop is another home.
    let other = Uuid::new_v4();
    let out = run(&c, other, "ls -A | wc -l").await;
    assert_eq!(out["stdout"].as_str().unwrap().trim(), "1", "{out}"); // .cache
    c.delete_workshop(other).await.unwrap();

    c.delete_workshop(id).await.unwrap();
    assert!(!docker.volume_exists(&volume).await.unwrap());
    assert!(
        !docker
            .volume_exists(&format!("{volume}-snapshots"))
            .await
            .unwrap()
    );
}

#[tokio::test]
async fn a_workshop_over_its_space_is_stopped_and_can_clean_itself_up() {
    let (c, _) = controller_with_workshops(32).await;
    let id = Uuid::new_v4();
    let fill = json!({
        "command": "dd if=/dev/zero of=big bs=1M count=80 status=none; sleep 30", "timeout_secs": 60
    });
    let e = c.workshop_call(id, &OFFLINE, "run", &fill).await.unwrap_err();
    assert!(e.message.contains("more than its space"), "{}", e.message);
    // It opens again, and may delete.
    let out = run(&c, id, "rm big && echo gone").await;
    assert_eq!(out["stdout"], "gone\n", "{out}");
    assert!(c.workshop_usage(id).await.unwrap().used_bytes < 1 << 20);
    c.delete_workshop(id).await.unwrap();
}

#[tokio::test]
async fn a_folder_closed_to_its_owner_hides_nothing() {
    let (c, _) = controller_with_workshops(256).await;
    let id = Uuid::new_v4();
    let hide = "mkdir -p a/b && head -c 20M /dev/urandom > a/b/big && chmod 000 a/b a && echo hidden";
    assert_eq!(run(&c, id, hide).await["stdout"], "hidden\n");
    assert!(c.workshop_usage(id).await.unwrap().used_bytes > 20 << 20);
    c.snapshot_workshop(id, "s1").await.unwrap();
    c.restore_workshop(id, "s1").await.unwrap();
    let out = run(&c, id, "stat -c %s a/b/big").await;
    assert_eq!(out["stdout"], format!("{}\n", 20 << 20), "{out}");
    c.delete_workshop(id).await.unwrap();
}

/// One person filling the disk at once must not close the workshops of everyone else.
#[tokio::test]
async fn a_workshop_that_takes_the_space_of_the_server_gives_it_back() {
    let free = free_bytes();
    let (c, _) = controller_keeping_free(64, free.saturating_sub(2 << 30)).await;
    let id = Uuid::new_v4();
    run(&c, id, "echo mine > kept; head -c 30M /dev/urandom > before").await;
    let fill = json!({ "command": "echo x > small; fallocate -l 4G hole; sleep 30", "timeout_secs": 60 });
    let e = c.workshop_call(id, &OFFLINE, "run", &fill).await.unwrap_err();
    assert_eq!(e.kind, ErrorKind::Validation, "{e}");
    // The next one to open a workshop waits for no administrator; what was there stays.
    let out = run(&c, id, "cat kept small; ls").await;
    assert_eq!(out["stdout"], "mine\nx\nbefore\nkept\nsmall\n", "{out}");
    c.delete_workshop(id).await.unwrap();
}

/// The free space where the engine keeps its volumes, as a container sees it.
fn free_bytes() -> u64 {
    let image = bragnan_sandbox::testing::image();
    let out = std::process::Command::new("docker")
        .args([
            "run",
            "--rm",
            "--network",
            "none",
            "--entrypoint",
            "df",
            &image,
            "-Pk",
            "/",
        ])
        .output()
        .unwrap();
    let text = String::from_utf8(out.stdout).unwrap();
    let free: u64 = text
        .lines()
        .nth(1)
        .unwrap()
        .split_whitespace()
        .nth(3)
        .unwrap()
        .parse()
        .unwrap();
    free * 1024
}
