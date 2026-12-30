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
use bragnan_sandbox::runner::{Egress, LABEL};
use bragnan_sandbox::testing::controller;
use bragnan_sandbox::{InputFile, Language, Outcome, RunRequest, RunResult};

fn req(language: Language, code: &str) -> RunRequest {
    RunRequest {
        language,
        code: code.into(),
        files: Vec::new(),
        timeout_secs: Some(20),
        network: false,
        allow: None,
        out: None,
    }
}

async fn run(c: &SandboxClient, r: RunRequest) -> RunResult {
    c.run(&r).await.unwrap()
}

#[tokio::test]
async fn untrusted_code_runs_locked_down_and_leaves_nothing_behind() {
    let (c, url, docker) = controller(128, None).await;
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
    // gVisor counts its own threads: it ends with the program instead of refusing it a process.
    if out.outcome != Outcome::Killed {
        let forked: u32 = out.stdout.trim().parse().unwrap_or_else(|_| panic!("{out:?}"));
        assert!(forked < 200, "{forked} processes");
    }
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
    // This controller allows no network: asking for it is refused.
    let mut online = req(Language::Bash, "echo hi");
    online.network = true;
    assert_eq!(c.run(&online).await.unwrap_err().kind, ErrorKind::Validation);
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

    sessions_answer_json_rpc_until_closed(&c).await;
    apps_build_and_test_offline(&c).await;

    // Every container is gone.
    assert!(docker.labeled(LABEL).await.unwrap().is_empty());

    network_goes_only_through_the_proxy().await;
}

/// App builds (ADR-0032), when a build image is given (`BRAGNAN_TEST_SANDBOX_BUILD_IMAGE`):
/// the tests run, the module comes back, failures say where they happened, never a network.
async fn apps_build_and_test_offline(c: &SandboxClient) {
    let app = |code: &str| RunRequest {
        language: Language::App,
        code: code.into(),
        files: Vec::new(),
        timeout_secs: Some(240),
        network: false,
        allow: None,
        out: None,
    };
    if bragnan_sandbox::testing::build_image().is_none() {
        assert_eq!(
            c.run(&app("")).await.unwrap_err().kind,
            ErrorKind::Validation,
            "a controller without a build image refuses builds"
        );
        return;
    }
    assert!(c.health().await.unwrap().builds);
    let habits = include_str!("../../../examples/apps/habits/src/lib.rs");
    let out = run(c, app(habits)).await;
    assert_eq!(
        (out.outcome, out.exit_code),
        (Outcome::Exited, Some(0)),
        "{out:?}"
    );
    assert!(out.stdout.contains("test result: ok. 3 passed"), "{}", out.stdout);
    let wasm = out.files.iter().find(|f| f.name == "app.wasm").unwrap();
    let bytes = STANDARD.decode(wasm.content_base64.as_ref().unwrap()).unwrap();
    assert!(bytes.starts_with(b"\0asm"));

    let failing =
        format!("{habits}\n#[cfg(test)]\nmod more {{ #[test] fn fails() {{ assert_eq!(1, 2); }} }}\n");
    let out = run(c, app(&failing)).await;
    assert_eq!(out.exit_code, Some(3), "{out:?}");
    assert!(out.stdout.contains("fails"), "{}", out.stdout);

    let out = run(c, app("pub fn broken( {")).await;
    assert_eq!(out.exit_code, Some(2), "{out:?}");
    assert!(out.stderr.contains("error"), "{}", out.stderr);

    let mut online = app(habits);
    online.network = true;
    assert_eq!(c.run(&online).await.unwrap_err().kind, ErrorKind::Validation);
}

/// A run with network: its own internal network, the proxy as the only way out, the rules
/// applied and every destination reported; nothing left behind.
async fn network_goes_only_through_the_proxy() {
    // A service on this host's loopback, listed as a private destination.
    let origin = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = origin.local_addr().unwrap().port();
    tokio::spawn(async move {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        loop {
            let (mut s, _) = origin.accept().await.unwrap();
            let mut buf = [0u8; 4096];
            let _ = s.read(&mut buf).await;
            let _ = s
                .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 5\r\nConnection: close\r\n\r\nhello")
                .await;
        }
    });
    let rules = bragnan_net::proxy::Rules::parse("pypi.org", &format!("localhost:{port}")).unwrap();
    let (c, _, docker) = controller(
        128,
        Some(Egress {
            rules: Arc::new(rules),
            container: None,
            subnets: Default::default(),
        }),
    )
    .await;
    assert!(c.health().await.unwrap().network);

    let mut r = req(
        Language::Python,
        &format!(
            "import socket, urllib.request\n\
             def tries(f):\n    try:\n        return f()\n    except Exception:\n        return 'no'\n\
             print(tries(lambda: urllib.request.urlopen('http://localhost:{port}/x', timeout=10).read().decode()))\n\
             print(tries(lambda: urllib.request.urlopen('https://example.com/', timeout=10).status))\n\
             print(tries(lambda: socket.create_connection(('1.1.1.1', 443), timeout=3) and 'yes'))\n\
             print(tries(lambda: socket.getaddrinfo('example.com', 443) and 'yes'))\n"
        ),
    );
    r.network = true;
    let out = run(&c, r).await;
    assert_eq!(out.stdout, "hello\nno\nno\nno\n", "{out:?}");
    let seen: Vec<_> = out
        .network
        .iter()
        .map(|d| (d.host.as_str(), d.port, d.refused.as_deref()))
        .collect();
    assert_eq!(
        seen,
        vec![
            ("localhost", port, None),
            ("example.com", 443, Some("not_allowed"))
        ],
        "{out:?}"
    );
    assert!(out.network[0].received >= 5);

    assert!(docker.labeled(LABEL).await.unwrap().is_empty());
    assert!(docker.labeled_networks(LABEL).await.unwrap().is_empty());
}

/// A JSON-RPC program on its standard streams, like an MCP server over stdio. `tools/call` first
/// asks the client something, to check that such requests are answered.
const ECHO_SERVER: &str = r#"
const rl = require('readline').createInterface({ input: process.stdin });
const send = (m) => process.stdout.write(JSON.stringify(m) + '\n');
let pending = null;
console.error('echo server ready');
rl.on('line', (line) => {
  const m = JSON.parse(line);
  if (m.method === 'initialize') {
    send({ jsonrpc: '2.0', method: 'notifications/message', params: { level: 'info', data: 'hello' } });
    send({ jsonrpc: '2.0', id: m.id, result: { protocolVersion: '2025-06-18', capabilities: { tools: {} }, serverInfo: { name: 'echo', version: '1' } } });
  } else if (m.method === 'tools/call') {
    pending = m;
    send({ jsonrpc: '2.0', id: 'ask-1', method: 'roots/list' });
  } else if (m.id === 'ask-1') {
    const text = pending.params.arguments.text + ' ' + (m.error ? 'refused' : 'answered') + ' ' + process.env.GREETING;
    send({ jsonrpc: '2.0', id: pending.id, result: { content: [{ type: 'text', text }] } });
  } else if (m.method === 'quit') {
    process.exit(0);
  }
});
"#;

async fn sessions_answer_json_rpc_until_closed(c: &SandboxClient) {
    use bragnan_sandbox::session::SessionRequest;
    use serde_json::json;
    use std::time::Duration;

    let wait = Duration::from_secs(20);
    let mut req = SessionRequest {
        command: vec!["node".into(), "-e".into(), ECHO_SERVER.into()],
        env: [("GREETING".to_owned(), "from env".to_owned())].into(),
        network: false,
        allow: None,
        out: None,
        browser: false,
        engine: None,
        own: None,
        call: false,
    };
    let s = c.open_session(&req).await.unwrap();
    let init = s
        .exchange(
            &json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {} }),
            Some(1),
            wait,
        )
        .await
        .unwrap();
    assert_eq!(init.reply.unwrap()["result"]["serverInfo"]["name"], "echo");
    let note = s
        .exchange(
            &json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }),
            None,
            wait,
        )
        .await
        .unwrap();
    assert_eq!(note.reply, None);
    let call = s
        .exchange(
            &json!({ "jsonrpc": "2.0", "id": 2, "method": "tools/call", "params": { "name": "echo", "arguments": { "text": "hi" } } }),
            Some(2),
            wait,
        )
        .await
        .unwrap();
    assert_eq!(
        call.reply.unwrap()["result"]["content"][0]["text"],
        "hi refused from env"
    );
    // The program stops: the session says so, with its standard error.
    let quit = s
        .exchange(
            &json!({ "jsonrpc": "2.0", "id": 3, "method": "quit" }),
            Some(3),
            wait,
        )
        .await
        .unwrap();
    assert!(
        quit.ended && quit.stderr.contains("echo server ready"),
        "{quit:?}"
    );
    s.close().await;

    // A reserved variable is refused; a session that is closed is gone.
    req.env.insert("LD_PRELOAD".into(), "/tmp/x.so".into());
    assert_eq!(
        c.open_session(&req).await.err().unwrap().kind,
        ErrorKind::Validation
    );
    req.env.remove("LD_PRELOAD");
    let s = c.open_session(&req).await.unwrap();
    s.close().await;
}
