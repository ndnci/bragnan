#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::{Mutex as StdMutex, OnceLock};

use serde_json::json;

use super::*;
use crate::manifest::Limits;

type Sent = Vec<(String, Vec<(String, String)>)>;

/// Records what the app asked the host for.
#[derive(Default)]
struct Fake {
    requests: StdMutex<Sent>,
    notes: StdMutex<Vec<String>>,
}

impl Services for Fake {
    fn fetch(&self, req: HttpRequest) -> BoxFuture<'_, Result<HttpResponse, String>> {
        let headers: Vec<(String, String)> = req
            .headers
            .iter()
            .map(|(k, v)| (k.clone(), v.to_string()))
            .collect();
        let auth = headers.first().map(|h| h.1.clone()).unwrap_or_default();
        self.requests.lock().unwrap().push((req.url.to_string(), headers));
        Box::pin(async move {
            Ok(HttpResponse {
                status: 200,
                headers: vec![("x-echo".into(), auth.clone())],
                body: format!("sunny, you sent {auth}").into_bytes(),
            })
        })
    }
    fn secret(&self, name: &str) -> BoxFuture<'_, Option<Zeroizing<String>>> {
        let v = (name == "token").then(|| Zeroizing::new("s3cr3t-value".to_string()));
        Box::pin(async move { v })
    }
    fn notify(&self, title: String, _body: String) -> BoxFuture<'_, Result<(), String>> {
        self.notes.lock().unwrap().push(title);
        Box::pin(async { Ok(()) })
    }
}

fn wat_str(s: &str) -> String {
    s.replace('\\', "\\\\").replace('"', "\\\"")
}

const ALLOC: &str = r#"
  (global $bump (mut i32) (i32.const 8192))
  (func $alloc (export "bragnan_alloc") (param $len i32) (result i32)
    (local $p i32)
    (local.set $p (global.get $bump))
    (global.set $bump (i32.add (global.get $bump) (local.get $len)))
    (local.get $p))
"#;

/// An app whose only tool sends `request` to the broker and returns the reply as its content.
fn broker_app(request: &Value) -> String {
    let req = request.to_string();
    let prefix = r#"{"summary":"done","content":"#;
    format!(
        r#"(module
  (import "bragnan" "host" (func $host (param i32 i32) (result i64)))
  (memory (export "memory") 4)
  (data (i32.const 0) "{req}")
  (data (i32.const 4096) "{prefix_w}")
  {ALLOC}
  (func (export "bragnan_call") (param i32 i32) (result i64)
    (local $r i64) (local $rp i32) (local $rl i32) (local $out i32)
    (local.set $r (call $host (i32.const 0) (i32.const {req_len})))
    (local.set $rp (i32.wrap_i64 (i64.shr_u (local.get $r) (i64.const 32))))
    (local.set $rl (i32.wrap_i64 (local.get $r)))
    (local.set $out (call $alloc (i32.add (local.get $rl) (i32.const {total_extra}))))
    (memory.copy (local.get $out) (i32.const 4096) (i32.const {prefix_len}))
    (memory.copy (i32.add (local.get $out) (i32.const {prefix_len})) (local.get $rp) (local.get $rl))
    (i32.store8 (i32.add (local.get $out) (i32.add (i32.const {prefix_len}) (local.get $rl))) (i32.const 125))
    (i64.or
      (i64.shl (i64.extend_i32_u (local.get $out)) (i64.const 32))
      (i64.extend_i32_u (i32.add (local.get $rl) (i32.const {total_extra}))))))"#,
        req = wat_str(&req),
        prefix_w = wat_str(prefix),
        req_len = req.len(),
        prefix_len = prefix.len(),
        total_extra = prefix.len() + 1,
    )
}

/// An app that returns a fixed reply.
fn fixed_app(reply: &str) -> String {
    format!(
        r#"(module
  (memory (export "memory") 1)
  (data (i32.const 0) "{r}")
  {ALLOC}
  (func (export "bragnan_call") (param i32 i32) (result i64)
    (i64.const {len})))"#,
        r = wat_str(reply),
        len = reply.len()
    )
}

fn manifest(edit: impl FnOnce(&mut Value)) -> Manifest {
    let mut v = crate::manifest::tests::sample();
    v["permissions"] = json!({
        "network": ["api.example.org"],
        "secrets": [{"name": "token", "label": {"en": "API token"}}]
    });
    v.as_object_mut().unwrap().remove("migrations");
    edit(&mut v);
    Manifest::parse(&serde_json::to_vec(&v).unwrap()).unwrap()
}

async fn run(rt: &Runtime, m: Manifest, wat: &str, fake: Arc<Fake>, data: Option<AppDb>) -> CallOutcome {
    let wasm = wat::parse_str(wat).unwrap();
    // In a real package the checksum covers the manifest too: two manifests, two entries.
    let mut keyed = wasm.clone();
    keyed.extend(serde_json::to_vec(&m).unwrap());
    let checksum = crate::package::sha256_hex(&keyed);
    let app = rt.prepare(&m, &checksum, &wasm).unwrap();
    rt.call(&app, fake, data, "forecast", json!({"place": "Lyon"}))
        .await
}

fn content(o: &CallOutcome) -> Value {
    serde_json::from_str(&o.result.as_ref().expect("the call succeeds").content).unwrap()
}

#[tokio::test]
async fn http_goes_to_declared_hosts_with_secrets_the_app_never_sees() {
    let rt = Runtime::new().unwrap();
    let fake = Arc::new(Fake::default());
    let req = json!({"op": "http", "url": "https://api.example.org/v1?q=lyon",
        "headers": [["authorization", "Bearer {{secret.token}}"]]});
    let out = run(&rt, manifest(|_| {}), &broker_app(&req), fake.clone(), None).await;
    let reply = content(&out);
    assert_eq!(reply["ok"]["status"], 200);
    assert_eq!(reply["ok"]["body"], "sunny, you sent Bearer [secret]");
    assert_eq!(reply["ok"]["headers"][0][1], "Bearer [secret]");
    assert!(!out.result.as_ref().unwrap().content.contains("s3cr3t"));
    let sent = fake.requests.lock().unwrap().clone();
    assert_eq!(sent[0].0, "https://api.example.org/v1?q=lyon");
    assert_eq!(
        sent[0].1[0].1, "Bearer s3cr3t-value",
        "the host filled the secret in"
    );
    assert_eq!(out.http_calls, 1);
}

#[tokio::test]
async fn the_broker_refuses_what_the_manifest_does_not_allow() {
    let rt = Runtime::new().unwrap();
    let cases = [
        (
            json!({"op": "http", "url": "https://evil.example.com/"}),
            "not in the app's network permissions",
        ),
        (json!({"op": "http", "url": "http://api.example.org/"}), "https"),
        (
            json!({"op": "http", "url": "https://api.example.org/", "headers": [["x", "{{secret.other}}"]]}),
            "not declared",
        ),
        (
            json!({"op": "http", "url": "https://api.example.org/", "headers": [["Host", "x"]]}),
            "set by the host",
        ),
        (
            json!({"op": "http", "method": "CONNECT", "url": "https://api.example.org/"}),
            "not allowed",
        ),
        (
            json!({"op": "db.query", "sql": "SELECT 1"}),
            "no storage permission",
        ),
        (
            json!({"op": "notify", "title": "Hi"}),
            "no notifications permission",
        ),
        (json!({"op": "vault.read"}), "unknown operation"),
        (json!({"nothing": true}), "needs an \"op\""),
    ];
    for (req, needle) in cases {
        let fake = Arc::new(Fake::default());
        let out = run(&rt, manifest(|_| {}), &broker_app(&req), fake.clone(), None).await;
        let err = content(&out)["error"].as_str().unwrap_or_default().to_string();
        assert!(err.contains(needle), "{req}: {err}");
        assert!(
            fake.requests.lock().unwrap().is_empty(),
            "{req}: nothing was sent"
        );
    }
}

#[tokio::test]
async fn storage_notifications_and_logs_when_allowed() {
    let rt = Runtime::new().unwrap();
    let root = std::env::temp_dir().join(format!("bragnan-rt-{}", std::process::id()));
    let db = AppDb::new(&root, "tenant-1", "user-1", "org.example.weather", 2).unwrap();
    db.execute("CREATE TABLE t(x INTEGER)".into(), vec![])
        .await
        .unwrap();
    let m = manifest(|v| {
        v["permissions"]["storage"] = json!({"max_mb": 2});
        v["permissions"]["notifications"] = json!(true);
    });
    let fake = Arc::new(Fake::default());
    let w = broker_app(&json!({"op": "db.execute", "sql": "INSERT INTO t VALUES (?1)", "params": [7]}));
    let out = run(&rt, m.clone(), &w, fake.clone(), Some(db.clone())).await;
    assert_eq!(content(&out)["ok"]["changes"], 1);
    let w = broker_app(&json!({"op": "db.query", "sql": "SELECT x FROM t"}));
    assert_eq!(
        content(&run(&rt, m.clone(), &w, fake.clone(), Some(db)).await)["ok"],
        json!([{"x": 7}])
    );

    let w = broker_app(&json!({"op": "notify", "title": "Rain at 5 pm"}));
    run(&rt, m.clone(), &w, fake.clone(), None).await;
    assert_eq!(fake.notes.lock().unwrap().as_slice(), ["Rain at 5 pm"]);

    let w = broker_app(&json!({"op": "log", "message": "looked up Lyon"}));
    assert_eq!(run(&rt, m, &w, fake, None).await.logs, ["looked up Lyon"]);
    std::fs::remove_dir_all(root).unwrap();
}

#[tokio::test]
async fn app_errors_and_bad_replies() {
    let rt = Runtime::new().unwrap();
    let fake = Arc::new(Fake::default());
    let out = run(
        &rt,
        manifest(|_| {}),
        &fixed_app(r#"{"error":"unknown place","invalid":true}"#),
        fake.clone(),
        None,
    )
    .await;
    assert_eq!(out.result, Err(CallError::Invalid("unknown place".into())));
    let out = run(
        &rt,
        manifest(|_| {}),
        &fixed_app(r#"{"error":"service down"}"#),
        fake.clone(),
        None,
    )
    .await;
    assert_eq!(out.result, Err(CallError::Failed("service down".into())));
    let out = run(&rt, manifest(|_| {}), &fixed_app("not json"), fake.clone(), None).await;
    assert!(matches!(out.result, Err(CallError::Protocol(_))));
    let out = run(
        &rt,
        manifest(|_| {}),
        &fixed_app(r#"{"content":{"t":21},"summary":"21 °C"}"#),
        fake,
        None,
    )
    .await;
    assert_eq!(
        out.result,
        Ok(ToolResult {
            content: r#"{"t":21}"#.into(),
            summary: "21 °C".into()
        })
    );
}

fn looping_app() -> String {
    format!(
        r#"(module (memory (export "memory") 1) {ALLOC}
  (func (export "bragnan_call") (param i32 i32) (result i64)
    (loop $l (br $l)) (i64.const 0)))"#
    )
}

#[tokio::test]
async fn compute_time_and_memory_are_bounded() {
    let rt = Runtime::new().unwrap();
    let fake = Arc::new(Fake::default());
    let w = looping_app();

    let mut m = manifest(|_| {});
    m.limits = Limits {
        memory_mb: 16,
        timeout_ms: 5_000,
        fuel: 1_000_000,
    };
    let out = run(&rt, m, &w, fake.clone(), None).await;
    assert_eq!(out.result, Err(CallError::OutOfFuel));
    assert!(out.fuel_used >= 1_000_000);

    let mut m = manifest(|_| {});
    m.limits = Limits {
        memory_mb: 16,
        timeout_ms: 200,
        fuel: 50_000_000_000,
    };
    let started = std::time::Instant::now();
    let out = run(&rt, m, &format!("{w} "), fake.clone(), None).await;
    assert_eq!(out.result, Err(CallError::Timeout));
    // The clock includes compiling the module, slow on a busy runner while other tests compile
    // the JavaScript interpreter; the fuel above would last far longer than this bound.
    assert!(started.elapsed() < Duration::from_secs(10));

    let grow = format!(
        r#"(module (memory (export "memory") 1) {ALLOC}
  (func (export "bragnan_call") (param i32 i32) (result i64)
    (drop (memory.grow (i32.const 1000))) (i64.const 0)))"#
    );
    let mut m = manifest(|_| {});
    m.limits = Limits {
        memory_mb: 16,
        timeout_ms: 5_000,
        fuel: 1_000_000_000,
    };
    let out = run(&rt, m, &grow, fake, None).await;
    assert_eq!(out.result, Err(CallError::OutOfMemory));
}

#[tokio::test]
async fn modules_must_use_only_the_host_api() {
    let rt = Runtime::new().unwrap();
    let foreign = format!(
        r#"(module (import "env" "system" (func (param i32)))
  (memory (export "memory") 1) {ALLOC}
  (func (export "bragnan_call") (param i32 i32) (result i64) (i64.const 0)))"#
    );
    assert!(
        rt.compile(&wat::parse_str(&foreign).unwrap())
            .unwrap_err()
            .to_string()
            .contains("env.system")
    );
    let no_call = format!(r#"(module (memory (export "memory") 1) {ALLOC})"#);
    assert!(
        rt.compile(&wat::parse_str(&no_call).unwrap())
            .unwrap_err()
            .to_string()
            .contains("bragnan_call")
    );
    assert!(rt.compile(b"garbage").is_err());
    assert!(
        rt.compile(b"(module)")
            .unwrap_err()
            .to_string()
            .contains("binary")
    );
}

#[tokio::test]
async fn wasi_programs_have_no_files_or_environment() {
    let rt = Runtime::new().unwrap();
    // Writes to stdout through WASI, then tries to open a file: there is no preopened folder.
    let w = format!(
        r#"(module
  (import "wasi_snapshot_preview1" "fd_write" (func $fd_write (param i32 i32 i32 i32) (result i32)))
  (import "wasi_snapshot_preview1" "environ_sizes_get" (func $env (param i32 i32) (result i32)))
  (memory (export "memory") 1)
  (data (i32.const 100) "hello from wasi\n")
  (data (i32.const 200) "{{\"content\":\"x\",\"summary\":\"y\"}}")
  {ALLOC}
  (func (export "bragnan_call") (param i32 i32) (result i64)
    (i32.store (i32.const 0) (i32.const 100))
    (i32.store (i32.const 4) (i32.const 16))
    (drop (call $fd_write (i32.const 1) (i32.const 0) (i32.const 1) (i32.const 8)))
    (drop (call $env (i32.const 300) (i32.const 304)))
    (if (i32.ne (i32.load (i32.const 300)) (i32.const 0)) (then unreachable))
    (i64.or (i64.shl (i64.const 200) (i64.const 32)) (i64.const 29))))"#
    );
    let out = run(&rt, manifest(|_| {}), &w, Arc::new(Fake::default()), None).await;
    assert_eq!(out.result.as_ref().map(|r| r.summary.as_str()), Ok("y"));
    assert_eq!(out.logs, ["stdout: hello from wasi"]);
}

#[tokio::test]
async fn real_requests_go_through_the_egress_guard() {
    let req = |url: &str| HttpRequest {
        method: "GET".into(),
        url: url::Url::parse(url).unwrap(),
        headers: vec![],
        body: vec![],
        timeout: Duration::from_secs(2),
    };
    for url in [
        "https://127.0.0.1/",
        "https://169.254.169.254/latest/meta-data",
        "https://[::1]/",
    ] {
        let err = guarded_fetch(req(url), bragnan_net::Policy::PublicOnly)
            .await
            .unwrap_err();
        assert!(err.contains("not allowed"), "{url}: {err}");
    }
}

/// One runtime for the JavaScript tests: the JavaScript runtime compiles once.
fn js_rt() -> &'static Runtime {
    static RT: OnceLock<Runtime> = OnceLock::new();
    RT.get_or_init(|| Runtime::new().unwrap())
}

fn js_manifest(edit: impl FnOnce(&mut Value)) -> Manifest {
    manifest(|v| {
        v.as_object_mut().unwrap().remove("module");
        v["script"] = json!("app.js");
        edit(v);
    })
}

async fn run_js(m: &Manifest, script: &str, fake: Arc<Fake>, data: Option<AppDb>, tool: &str) -> CallOutcome {
    let mut keyed = script.as_bytes().to_vec();
    keyed.extend(serde_json::to_vec(m).unwrap());
    let checksum = crate::package::sha256_hex(&keyed);
    let app = js_rt().prepare_script(m, &checksum, script.as_bytes()).unwrap();
    js_rt()
        .call(&app, fake, data, tool, json!({"place": "Lyon", "n": 7}))
        .await
}

const WEATHER_JS: &str = r#"
bragnan.tools({
  forecast(args) {
    const r = bragnan.http.get(`https://api.example.org/f?q=${encodeURIComponent(args.place)}`, {
      headers: { authorization: `Bearer ${bragnan.secret("token")}` },
    });
    console.log("looked up", args.place);
    return bragnan.output({ text: r.text(), echo: r.header("X-Echo") }, `Forecast for ${args.place}`);
  },
  elsewhere() {
    return bragnan.output(bragnan.http.get("https://evil.org/").text(), "no");
  },
});
"#;

#[tokio::test]
async fn javascript_apps_reach_the_host_through_the_same_broker() {
    let fake = Arc::new(Fake::default());
    let m = js_manifest(|_| {});
    let out = run_js(&m, WEATHER_JS, fake.clone(), None, "forecast").await;
    assert_eq!(out.result.as_ref().unwrap().summary, "Forecast for Lyon");
    // The secret went out in the header; the app saw it only redacted.
    assert_eq!(
        content(&out),
        json!({"text": "sunny, you sent Bearer [secret]", "echo": "Bearer [secret]"})
    );
    let sent = fake.requests.lock().unwrap().clone();
    assert_eq!(sent[0].0, "https://api.example.org/f?q=Lyon");
    assert_eq!(
        sent[0].1,
        vec![("authorization".to_string(), "Bearer s3cr3t-value".to_string())]
    );
    assert_eq!(out.logs, ["looked up Lyon"]);
    assert_eq!(out.http_calls, 1);
    // Starting the engine fits well within the default budget.
    assert!(
        out.fuel_used < Limits::default().fuel / 10,
        "fuel used: {}",
        out.fuel_used
    );

    let out = run_js(&m, WEATHER_JS, fake.clone(), None, "elsewhere").await;
    match out.result {
        Err(CallError::Failed(e)) => assert!(e.contains("not in the app's network permissions"), "{e}"),
        other => panic!("{other:?}"),
    }
    assert_eq!(fake.requests.lock().unwrap().len(), 1);
}

const STORE_JS: &str = r#"
bragnan.tools({
  async forecast(args) {
    const r = bragnan.db.execute("INSERT INTO t VALUES (?1)", [args.n]);
    const rows = bragnan.db.query("SELECT x FROM t");
    bragnan.notify("Rain at 5 pm");
    await null;
    return bragnan.output({ rows, last: r.lastInsertRowid }, `${rows.length} row(s)`);
  },
  wrong() { throw bragnan.invalid("unknown place"); },
  broken() { throw new Error("service down"); },
  bare() { return 42; },
  forever() { return new Promise(() => {}); },
});
"#;

#[tokio::test]
async fn javascript_tools_store_notify_and_fail_like_other_apps() {
    let root = std::env::temp_dir().join(format!("bragnan-rt-js-{}", std::process::id()));
    let db = AppDb::new(&root, "tenant-1", "user-1", "org.example.weather", 2).unwrap();
    db.execute("CREATE TABLE t(x INTEGER)".into(), vec![])
        .await
        .unwrap();
    let m = js_manifest(|v| {
        v["permissions"]["storage"] = json!({"max_mb": 2});
        v["permissions"]["notifications"] = json!(true);
    });
    let fake = Arc::new(Fake::default());
    let out = run_js(&m, STORE_JS, fake.clone(), Some(db), "forecast").await;
    assert_eq!(content(&out), json!({"rows": [{"x": 7}], "last": 1}));
    assert_eq!(out.result.as_ref().unwrap().summary, "1 row(s)");
    assert_eq!(fake.notes.lock().unwrap().as_slice(), ["Rain at 5 pm"]);
    std::fs::remove_dir_all(root).unwrap();

    let cases = [
        ("wrong", CallError::Invalid("unknown place".into())),
        ("broken", CallError::Failed("service down".into())),
        (
            "bare",
            CallError::Failed("tool bare must return bragnan.output(content, summary)".into()),
        ),
        (
            "forever",
            CallError::Failed("the tool's promise never settled".into()),
        ),
        ("missing", CallError::Invalid("unknown tool missing".into())),
    ];
    for (tool, expected) in cases {
        let out = run_js(&m, STORE_JS, fake.clone(), None, tool).await;
        assert_eq!(out.result, Err(expected), "{tool}");
    }

    let out = run_js(&m, "bragnan.tools({", fake, None, "forecast").await;
    match out.result {
        Err(CallError::Failed(e)) => assert!(e.contains("script failed: SyntaxError"), "{e}"),
        other => panic!("{other:?}"),
    }
}

#[tokio::test]
async fn javascript_apps_have_the_same_limits() {
    let fake = Arc::new(Fake::default());
    let script = r#"bragnan.tools({
      forecast() { for (;;) {} },
      // Doubles what it holds each turn: past the memory limit long before the time limit.
      hungry() { const a = []; let s = "x"; for (;;) { s = s + s; a.push(s); } },
      globals() {
        return bragnan.output([typeof require, typeof process, typeof fetch, typeof Deno].join(), "ok");
      },
    });"#;
    let mut m = js_manifest(|_| {});
    m.limits = Limits {
        memory_mb: 32,
        timeout_ms: 5_000,
        fuel: 200_000_000,
    };
    let out = run_js(&m, script, fake.clone(), None, "forecast").await;
    assert_eq!(out.result, Err(CallError::OutOfFuel));
    m.limits.fuel = 50_000_000_000;
    // A slow machine (a debug build in CI) must still reach the memory limit first.
    m.limits.timeout_ms = 60_000;
    let out = run_js(&m, script, fake.clone(), None, "hungry").await;
    assert_eq!(out.result, Err(CallError::OutOfMemory));
    // No module loader, no process, no network of its own: only the broker.
    let out = run_js(&m, script, fake, None, "globals").await;
    assert_eq!(
        out.result.unwrap().content,
        "undefined,undefined,undefined,undefined"
    );
}

fn js_package(script: &str, tools: &[&str]) -> Package {
    let m = js_manifest(|v| {
        let tool = v["tools"][0].clone();
        v["tools"] = tools
            .iter()
            .map(|t| {
                let mut t2 = tool.clone();
                t2["name"] = json!(t);
                t2
            })
            .collect();
    });
    Package {
        checksum: crate::package::sha256_hex(format!("{script}{tools:?}").as_bytes()),
        manifest: m,
        signer: None,
        files: [("app.js".to_string(), script.as_bytes().to_vec())].into(),
    }
}

#[tokio::test]
async fn a_script_must_register_the_tools_its_manifest_declares() {
    let two = "bragnan.tools({ forecast() {}, history() {} });";
    assert!(
        js_rt()
            .verify(&js_package(two, &["forecast", "history"]))
            .await
            .is_ok()
    );
    let err = js_rt()
        .verify(&js_package(two, &["forecast"]))
        .await
        .err()
        .unwrap()
        .to_string();
    assert!(err.contains("registers history"), "{err}");
    let err = js_rt()
        .verify(&js_package(
            "bragnan.tools({ forecast() {} });",
            &["forecast", "history"],
        ))
        .await
        .err()
        .unwrap()
        .to_string();
    assert!(err.contains("does not register the tool history"), "{err}");
    // Top-level code gets no services while it is checked.
    let eager = r#"bragnan.http.get("https://api.example.org/"); bragnan.tools({ forecast() {} });"#;
    let err = js_rt()
        .verify(&js_package(eager, &["forecast"]))
        .await
        .err()
        .unwrap()
        .to_string();
    assert!(err.contains("no requests while the app is checked"), "{err}");
    let err = js_rt()
        .verify(&js_package("bragnan.tools(", &["forecast"]))
        .await
        .err()
        .unwrap()
        .to_string();
    assert!(err.contains("does not run"), "{err}");
}
