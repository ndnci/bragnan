//! The Python example app (examples/apps/expenses) packages, passes the checks and works in the
//! Python runtime, which only runs while its pinned file is in the apps folder (ADR-0049).
//!
//! The runtime is built by `scripts/python-runtime.sh` (CI runs it before the tests); its file is
//! read from `BRAGNAN_PYTHON_RUNTIME` or `target/python-runtime/bragnan-python-runtime.wasm`.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;

use bragnan_apps::runtime::{BoxFuture, CallError, HttpRequest, HttpResponse, Runtime, Services};
use bragnan_apps::store::AppDb;
use bragnan_apps::{package, python};
use serde_json::{Value, json};
use zeroize::Zeroizing;

struct Nothing;

impl Services for Nothing {
    fn fetch(&self, _req: HttpRequest) -> BoxFuture<'_, Result<HttpResponse, String>> {
        Box::pin(async { Err("no network in this test".to_string()) })
    }
    fn secret(&self, _name: &str) -> BoxFuture<'_, Option<Zeroizing<String>>> {
        Box::pin(async { None })
    }
    fn notify(&self, _title: String, _body: String) -> BoxFuture<'_, Result<(), String>> {
        Box::pin(async { Ok(()) })
    }
}

fn runtime_file() -> Vec<u8> {
    let path = std::env::var_os("BRAGNAN_PYTHON_RUNTIME").map_or_else(
        || {
            PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                .join("../../target/python-runtime/bragnan-python-runtime.wasm")
        },
        PathBuf::from,
    );
    std::fs::read(&path).unwrap_or_else(|e| {
        panic!(
            "{}: {e}. Build the Python runtime first: scripts/python-runtime.sh",
            path.display()
        )
    })
}

/// Compiled ahead (ADR-0049): with Python apps on, the runtime is ready before any call; turned
/// off, it is dropped.
#[test]
fn the_python_runtime_is_compiled_ahead_while_it_is_on() {
    let root = std::env::temp_dir().join(format!("bragnan-py-warm-{}", uuid::Uuid::now_v7()));
    let apps_dir = root.join("apps");
    let rt = Runtime::new().unwrap().with_apps_dir(apps_dir.clone());
    // Off: nothing to compile but the JavaScript runtime.
    rt.warm_now();
    assert!(!rt.python_ready());
    // On: compiled in the warm pass, not by the first call.
    python::keep(&apps_dir, &runtime_file()).unwrap();
    rt.warm_now();
    assert!(rt.python_ready());
    // Off again: the compiled runtime goes with its file.
    python::remove(&apps_dir).unwrap();
    rt.warm_now();
    assert!(!rt.python_ready());
    let _ = std::fs::remove_dir_all(&root);
}

#[tokio::test]
async fn the_expenses_app_runs_from_its_script_while_python_is_on() {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../examples/apps/expenses");
    let (_, pkg) = package::build(&dir, None).unwrap();
    assert!(pkg.manifest.is_python());

    let root = std::env::temp_dir().join(format!("bragnan-py-example-{}", uuid::Uuid::now_v7()));
    let apps_dir = root.join("apps");
    let rt = Runtime::new().unwrap().with_apps_dir(apps_dir.clone());
    // Off: no runtime file, no Python app.
    let e = rt.verify(&pkg).await.err().expect("Python is off");
    assert!(e.to_string().contains("not turned on"), "{e}");

    python::keep(&apps_dir, &runtime_file()).unwrap();
    let started = Instant::now();
    let app = rt.verify(&pkg).await.unwrap();
    println!("compile and check: {:?}", started.elapsed());

    let db = AppDb::new(&root, "tenant-1", "user-1", &pkg.manifest.id, 2).unwrap();
    let migrations = pkg
        .manifest
        .migrations
        .iter()
        .map(|m| {
            (
                m.clone(),
                String::from_utf8(pkg.file(m).unwrap().to_vec()).unwrap(),
            )
        })
        .collect();
    db.migrate(migrations).await.unwrap();

    let services: Arc<dyn Services> = Arc::new(Nothing);
    let call = async |tool: &str, args: Value| {
        let started = Instant::now();
        let out = rt
            .call(&app, services.clone(), Some(db.clone()), tool, args)
            .await;
        println!("{tool}: {:?}, fuel {}", started.elapsed(), out.fuel_used);
        out.result
    };
    let day = json!({"amount": "12.5", "category": "Groceries", "date": "2026-03-04"});
    let added = call("add_expense", day).await.unwrap();
    assert_eq!(added.summary, "Added 12.50 to Groceries");
    call(
        "add_expense",
        json!({"amount": "30", "category": "Transport", "date": "2026-03-09"}),
    )
    .await
    .unwrap();
    call(
        "add_expense",
        json!({"amount": "7.25", "category": "groceries", "date": "2026-03-20"}),
    )
    .await
    .unwrap();
    call(
        "add_expense",
        json!({"amount": "99", "category": "Rent", "date": "2026-04-01"}),
    )
    .await
    .unwrap();

    let listed = call("list_expenses", json!({"month": "2026-03"})).await.unwrap();
    assert_eq!(listed.summary, "3 expense(s) in 2026-03");
    let summary = call("month_summary", json!({"month": "2026-03"})).await.unwrap();
    assert_eq!(summary.summary, "49.75 spent in 2026-03");
    let v: Value = serde_json::from_str(&summary.content).unwrap();
    assert_eq!(
        v["by_category"][0],
        json!({"category": "Transport", "total": "30.00"})
    );
    assert_eq!(
        v["by_category"][1],
        json!({"category": "Groceries", "total": "19.75"})
    );

    // Wrong arguments are the model's to fix; a bug in the app is a failure, with its line.
    let bad = call("add_expense", json!({"amount": "-3", "category": "Food"})).await;
    assert_eq!(
        bad,
        Err(CallError::Invalid("the amount must be more than zero".into()))
    );
    let missing = call("add_expense", json!({"amount": "3"})).await;
    assert!(
        matches!(missing, Err(CallError::Invalid(ref m)) if m.contains("category")),
        "{missing:?}"
    );
    let month = call("list_expenses", json!({"month": "March"})).await;
    assert!(matches!(month, Err(CallError::Invalid(_))), "{month:?}");

    // Off again: the file is gone, and so are Python calls.
    python::remove(&apps_dir).unwrap();
    let off = call("list_expenses", json!({})).await;
    assert!(
        matches!(off, Err(CallError::Failed(ref m)) if m.contains("turned off")),
        "{off:?}"
    );
    let _ = std::fs::remove_dir_all(&root);
}

#[tokio::test]
async fn a_python_script_that_does_not_match_its_manifest_is_refused() {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../examples/apps/expenses");
    let (_, mut pkg) = package::build(&dir, None).unwrap();
    let script = String::from_utf8(pkg.file("app.py").unwrap().to_vec()).unwrap();
    let renamed = script.replace("def month_summary(", "def summary_of_month(");
    pkg.files.insert("app.py".into(), renamed.into_bytes());
    let rt = Runtime::new().unwrap();
    rt.set_python(&runtime_file()).unwrap();
    let e = rt.verify(&pkg).await.err().expect("the check fails");
    let e = e.to_string();
    assert!(e.contains("month_summary") && e.contains("@bragnan.tool"), "{e}");

    let broken = script.replace("import datetime", "import datetime\nraise ValueError('nope')");
    pkg.files.insert("app.py".into(), broken.into_bytes());
    pkg.checksum = "other".into();
    let e = rt.verify(&pkg).await.err().expect("the script fails").to_string();
    assert!(
        e.contains("ValueError: nope") && e.contains("app.py, line 5"),
        "{e}"
    );
}

/// Much of the standard library works; the host's files and environment stay out of reach.
#[tokio::test]
async fn the_standard_library_works_without_reaching_the_host() {
    let dir = std::env::temp_dir().join(format!("bragnan-py-stdlib-{}", uuid::Uuid::now_v7()));
    std::fs::create_dir_all(&dir).unwrap();
    let manifest = json!({
        "schema": 1, "id": "org.example.stdlib", "version": "1.0.0", "api": "^1",
        "name": {"en": "Standard library"}, "description": {"en": "Checks the standard library."},
        "author": {"name": "Tests"}, "license": "Apache-2.0",
        "limits": {"memory_mb": 128, "timeout_ms": 10000, "fuel": 20_000_000_000_u64},
        "script": "app.py",
        "tools": [{"name": "probe", "title": {"en": "Probe"}, "description": "Imports modules.", "effect": "read",
                   "parameters": {"type": "object", "properties": {}, "additionalProperties": false}}]
    });
    std::fs::write(dir.join("manifest.json"), manifest.to_string()).unwrap();
    std::fs::write(
        dir.join("app.py"),
        r#"import base64, collections, csv, dataclasses, datetime, decimal, enum, fractions
import functools, hashlib, html, io, itertools, json, math, os, random, re, statistics
import string, textwrap, typing, urllib.parse, uuid
import bragnan

@bragnan.tool
def probe():
    try:
        files = os.listdir("/")
    except OSError:
        files = None
    return bragnan.output({
        "files": files,
        "environment": dict(os.environ),
        "date": datetime.datetime.strptime("2026-03-04", "%Y-%m-%d").date().isoformat(),
        "mean": statistics.mean([1, 2, 3, 6]),
        "sha": hashlib.sha256(b"bragnan").hexdigest()[:8],
        "query": urllib.parse.urlencode({"q": "a b"}),
        "random": 0 <= random.random() < 1,
        "uuid": len(str(uuid.uuid4())),
    }, "probed")
"#,
    )
    .unwrap();
    let (_, pkg) = package::build(&dir, None).unwrap();
    let rt = Runtime::new().unwrap();
    rt.set_python(&runtime_file()).unwrap();
    let app = rt.verify(&pkg).await.unwrap();
    let out = rt.call(&app, Arc::new(Nothing), None, "probe", json!({})).await;
    let v: Value = serde_json::from_str(&out.result.unwrap().content).unwrap();
    assert_eq!(v["files"], Value::Null, "{v}");
    assert_eq!(v["environment"], json!({}));
    assert_eq!(v["date"], "2026-03-04");
    assert_eq!(v["mean"], 3);
    assert_eq!(v["sha"], "98871389");
    assert_eq!(v["query"], "q=a+b");
    assert_eq!(v["random"], true);
    assert_eq!(v["uuid"], 36);
    let _ = std::fs::remove_dir_all(&dir);
}
