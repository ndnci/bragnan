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
    out: None,
    kits: Vec::new(),
    software_of: None,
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
        // gVisor looks at who asks before it looks at the disk.
        (err.contains("Read-only file system") || err.contains("Permission denied"))
            && err.contains("OSError"),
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
        out: None,
        kits: Vec::new(),
        software_of: None,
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

/// The free space where the engine keeps its volumes, as a container sees it in one: its own root has no limit
/// under gVisor.
fn free_bytes() -> u64 {
    let image = bragnan_sandbox::testing::image();
    let out = std::process::Command::new("docker")
        .args([
            "run",
            "--rm",
            "--network",
            "none",
            "-v",
            "/volume",
            "--entrypoint",
            "df",
            &image,
            "-Pk",
            "/volume",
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

/// Puts a kit made by hand in the kits' volume: a program, and a variable its activation sets.
fn fake_kit(folder: &str) {
    let script = format!(
        "set -e; d=/opt/kits/{folder}; mkdir -p $d/env/bin $d/env/share; \
         printf '#!/bin/sh\\necho kit says $KIT_DATA_HOME\\n' > $d/env/bin/kit-hello; chmod +x $d/env/bin/kit-hello; \
         printf '{{\"id\":\"t\",\"version\":\"1\",\"activated\":{{\"KIT_DATA_HOME\":\"%s\",\"LD_PRELOAD\":\"%s\",\"OTHER\":\"/etc\"}}}}' \
           $d/env/share $d/env/x.so > $d/kit.json"
    );
    let image = bragnan_sandbox::testing::workshop_image();
    let status = std::process::Command::new("docker")
        .args([
            "run",
            "--rm",
            "--network",
            "none",
            "--user",
            "65534:65534",
            "--memory",
            "128m",
        ])
        .args([
            "-v",
            "bragnan-kits:/opt/kits",
            "--entrypoint",
            "sh",
            &image,
            "-c",
            &script,
        ])
        .status()
        .expect("docker run");
    assert!(status.success());
}

#[tokio::test]
async fn kits_are_read_only_and_series_run_side_by_side() {
    let (c, _docker) = controller_with_workshops(256).await;
    let folder = format!("t{}-1", &Uuid::new_v4().simple().to_string()[..12]);
    // Listing the kits creates their volume.
    c.kits().await.unwrap();
    fake_kit(&folder);
    let state = c.kits().await.unwrap();
    let mine = state.folders.iter().find(|f| f.folder == folder).unwrap();
    assert!(mine.ready && mine.bytes > 0);
    assert!(state.free_bytes > 0);
    assert!(c.kits_space().await.unwrap().free_bytes > 0);

    // A workshop opened with it runs its programs, gets its variables (but none that would change
    // every program, nor any outside its folder), and cannot write there.
    let id = Uuid::new_v4();
    let with = OpenRequest {
        reach: Reach::Nothing,
        allow: None,
        out: None,
        kits: vec![folder.clone()],
        software_of: None,
    };
    let command =
        "kit-hello; echo \"${LD_PRELOAD:-none} ${OTHER:-none}\"; touch /opt/kits/x 2>&1 | grep -c Read-only";
    let out = c
        .workshop_call(id, &with, "run", &json!({ "command": command }))
        .await
        .unwrap();
    assert_eq!(
        out["stdout"],
        format!("kit says /opt/kits/{folder}/env/share\nnone none\n1\n"),
        "{out}"
    );
    // Without it, the workshop is opened again and the program is not there.
    let out = run(&c, id, "command -v kit-hello || echo absent").await;
    assert_eq!(out["stdout"], "absent\n", "{out}");
    // A name that is not a kit's folder is refused.
    let bad = OpenRequest {
        kits: vec!["../etc".into()],
        ..with.clone()
    };
    assert!(
        c.workshop_call(id, &bad, "run", &json!({ "command": "true" }))
            .await
            .is_err()
    );

    // A series: each value quoted in its place, results gathered, a failure kept with its row.
    let series = json!({
        "command": "echo RESULT square=$(( {n} * {n} )); echo {label}; [ {n} != 3 ]",
        "rows": [
            { "n": 1, "label": "one; rm -rf ~" },
            { "n": 2, "label": "$(id)" },
            { "n": 3, "label": "three" }
        ]
    });
    let out = c.workshop_call(id, &OFFLINE, "batch", &series).await.unwrap();
    let runs = out["runs"].as_array().unwrap();
    assert_eq!(runs.len(), 3, "{out}");
    let squares: Vec<&Value> = runs.iter().map(|r| &r["results"]["square"]).collect();
    assert_eq!(squares, [&json!("1"), &json!("4"), &json!("9")]);
    assert!(
        runs[0]["stdout"].as_str().unwrap().contains("one; rm -rf ~"),
        "{out}"
    );
    assert!(runs[1]["stdout"].as_str().unwrap().contains("$(id)"), "{out}");
    let codes: Vec<&Value> = runs.iter().map(|r| &r["exit_code"]).collect();
    assert_eq!(codes, [&json!(0), &json!(0), &json!(1)]);
    let missing = json!({ "command": "echo {n} {m}", "rows": [{ "n": 1 }] });
    assert!(c.workshop_call(id, &OFFLINE, "batch", &missing).await.is_err());

    // Deleted, it is no longer listed.
    c.remove_kit(&folder).await.unwrap();
    let state = c.kits().await.unwrap();
    assert!(!state.folders.iter().any(|f| f.folder == folder));
    c.delete_workshop(id).await.unwrap();
}

#[tokio::test]
async fn a_kit_that_cannot_be_downloaded_leaves_nothing_behind() {
    let (c, _docker) = controller_with_workshops(256).await;
    let id = format!("n{}", &Uuid::new_v4().simple().to_string()[..12]);
    let recipe = bragnan_sandbox::kits::Recipe {
        id: id.clone(),
        version: "1".into(),
        channels: vec!["conda-forge".into()],
        packages: vec!["python=3.13".into()],
    };
    // These tests give the registries no way out: the download fails.
    c.install_kit(&recipe).await.unwrap();
    let folder = format!("{id}-1");
    let mut failed = None;
    for _ in 0..120 {
        let state = c.kits().await.unwrap();
        if state.installing.is_none() {
            assert!(!state.folders.iter().any(|f| f.folder == folder), "{state:?}");
            failed = state.failed.filter(|f| f.folder == folder);
            break;
        }
        tokio::time::sleep(std::time::Duration::from_secs(2)).await;
    }
    let failed = failed.expect("the installation failed and said so");
    assert!(!failed.message.is_empty());
    // Not a package name: refused before anything starts.
    let bad = bragnan_sandbox::kits::Recipe {
        packages: vec!["-c".into()],
        ..recipe
    };
    assert!(c.install_kit(&bad).await.is_err());
}

#[tokio::test]
async fn the_program_of_an_automation_reads_the_workshop_and_keeps_its_own_files() {
    use bragnan_sandbox::{InputFile, Language, Outcome, RunRequest};
    let (c, docker) = controller_with_workshops(256).await;
    let (person, program) = (Uuid::new_v4(), Uuid::new_v4());
    // Software of the person: a tool on the path, a Python environment, a package of Node.js.
    let made = run(
        &c,
        person,
        "mkdir -p bin .npm-global/lib/node_modules/hello && printf '#!/bin/sh\necho tool\n' > bin/tool && chmod +x bin/tool \
         && python3 -m venv --without-pip .python && printf 'NAME=\"module\"\n' > .python/lib/python3.13/site-packages/mine.py \
         && printf 'module.exports=\"package\"' > .npm-global/lib/node_modules/hello/index.js",
    )
    .await;
    assert_eq!(made["exit_code"], 0, "{made}");
    let ask = |language, code: &str, seconds| RunRequest {
        language,
        code: code.into(),
        files: vec![InputFile {
            name: "state.json".into(),
            content_base64: STANDARD.encode("{}"),
        }],
        timeout_secs: Some(seconds),
        network: false,
        allow: None,
        out: None,
    };
    let python = "import json, mine, pathlib, subprocess
print(mine.NAME, subprocess.run(['tool'], capture_output=True, text=True).stdout.strip())
kept = pathlib.Path('kept.txt'); kept.write_text((kept.read_text() if kept.exists() else '') + 'x')
try:
    pathlib.Path('/home/workshop/bin/tool').write_text('changed')
except OSError as e:
    print(e.strerror)
assert json.load(open('in/state.json')) == {}
if len(kept.read_text()) == 1: json.dump({'state': {'n': 1}}, open('out/result.json', 'w'))
print(len(kept.read_text()))
";
    let r = c
        .run_beside_workshop(program, person, vec![], &ask(Language::Python, python, 60), None)
        .await
        .unwrap();
    assert_eq!((r.outcome, r.exit_code), (Outcome::Exited, Some(0)), "{r:?}");
    assert_eq!(r.stdout, "module tool\nRead-only file system\n1\n");
    assert_eq!(r.files.len(), 1);
    // The person's work goes on beside it, in a container of its own.
    let theirs = run(&c, person, "tool").await;
    assert_eq!(theirs["stdout"], "tool\n");
    // Its files stay; what it answered last time is not taken for this time's answer.
    let r = c
        .run_beside_workshop(program, person, vec![], &ask(Language::Python, python, 60), None)
        .await
        .unwrap();
    assert!(r.stdout.ends_with("\n2\n") && r.files.is_empty(), "{r:?}");
    let node = "import hello from 'hello'; console.log(hello); setTimeout(() => {}, 60000)";
    let r = c
        .run_beside_workshop(program, person, vec![], &ask(Language::Node, node, 3), None)
        .await
        .unwrap();
    assert_eq!(
        (r.outcome, r.stdout.as_str()),
        (Outcome::TimedOut, "package\n"),
        "{r:?}"
    );
    // Deleted with its automation; the person's workshop stays.
    c.delete_workshop(program).await.unwrap();
    let volume = |id: Uuid| format!("bragnan-workshop-{}", id.simple());
    assert!(!docker.volume_exists(&volume(program)).await.unwrap());
    assert!(docker.volume_exists(&volume(person)).await.unwrap());
    c.delete_workshop(person).await.unwrap();
}
