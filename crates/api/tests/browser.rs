//! The live view of a run's browser (BR-002, ADR-0029) through the API, against a real sandbox
//! controller with browser sessions: the owner watches pictures of the page, takes control, clicks
//! on it and gives it back (audited); without control their input is refused, API tokens cannot
//! use it, and the stream ends when the browser is gone.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::Arc;
use std::time::Duration;

use axum::{Router, body::Body};
use bragnan_agent::browser_sessions as sessions;
use bragnan_api::{AppState, router};
use bragnan_core::config::Config;
use bragnan_db::{Scope, sqlx, testing::fresh_db};
use bragnan_identity::bootstrap::{self, BootstrapState};
use bragnan_sandbox::runner::Egress;
use bragnan_sandbox::session::SessionRequest;
use http::{HeaderMap, Request, StatusCode, header};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tower::ServiceExt;
use uuid::Uuid;

const PASSWORD: &str = "correct horse battery staple";

const PAGE: &str = r#"<!doctype html><html><head><title>Bank</title></head><body>
<h1>Sign in to continue</h1>
<button style="position:fixed;left:0;top:400px;width:400px;height:120px" onclick="document.title = 'Signed in'">Sign in</button>
<input type="file" accept="video/*" style="position:fixed;left:0;top:560px;width:400px;height:60px"
 onchange="document.title = this.files[0].name + ' ' + this.files[0].size">
</body></html>"#;

async fn origin() -> u16 {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    tokio::spawn(async move {
        loop {
            let (mut s, _) = listener.accept().await.unwrap();
            tokio::spawn(async move {
                let mut buf = vec![0u8; 8192];
                let _ = s.read(&mut buf).await;
                let response = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{PAGE}",
                    PAGE.len()
                );
                let _ = s.write_all(response.as_bytes()).await;
            });
        }
    });
    port
}

async fn call(app: &Router, req: Request<Body>) -> (StatusCode, Value) {
    let res = app.clone().oneshot(req).await.expect("response");
    let status = res.status();
    let bytes = res.into_body().collect().await.expect("body").to_bytes();
    (status, serde_json::from_slice(&bytes).unwrap_or(Value::Null))
}

fn cookie(headers: &HeaderMap, name: &str) -> Option<String> {
    headers.get_all(header::SET_COOKIE).iter().find_map(|v| {
        let pair = v.to_str().ok()?.split(';').next()?;
        pair.strip_prefix(&format!("{name}="))
            .filter(|v| !v.is_empty())
            .map(str::to_owned)
    })
}

struct Instance {
    app: Router,
    db: bragnan_db::Db,
    session: String,
    csrf: String,
}

impl Instance {
    fn web(&self, method: &str, uri: &str, body: Value) -> Request<Body> {
        Request::builder()
            .method(method)
            .uri(uri)
            .header(header::CONTENT_TYPE, "application/json")
            .header(
                header::COOKIE,
                format!("bragnan_session={}; bragnan_csrf={}", self.session, self.csrf),
            )
            .header("x-csrf-token", &self.csrf)
            .body(if body.is_null() {
                Body::empty()
            } else {
                Body::from(body.to_string())
            })
            .unwrap()
    }
}

/// The person presses the page's file field; what it asks, as the live view hears it.
async fn press_file_field(i: &Instance, base: &str) -> Value {
    let press = json!({ "kind": "click", "x": 60, "y": 590 });
    let (s, v) = call(&i.app, i.web("POST", &format!("{base}/input"), press)).await;
    assert_eq!(s, StatusCode::OK, "{v}");
    let frames = i.web("GET", &format!("{base}/frames"), Value::Null);
    let (_, seen) = read_stream(&i.app, frames, r#""accept""#).await;
    let data = seen
        .split("event: files\n")
        .nth(1)
        .and_then(|e| e.split("data: ").nth(1)?.lines().next())
        .unwrap_or_else(|| panic!("the page asks for a file: {seen:.300}"));
    serde_json::from_str(data).unwrap()
}

async fn instance(sandbox: String) -> Instance {
    let db = fresh_db().await;
    let storage = std::env::temp_dir().join(format!("bragnan-live-{}", Uuid::now_v7()));
    let cfg = Config::from_lookup(move |k| match k {
        "BRAGNAN_MODE" => Some("test".into()),
        "BRAGNAN_PUBLIC_URL" => Some("http://localhost:3000".into()),
        "DATABASE_URL" => Some("postgres://unused".into()),
        "BRAGNAN_STORAGE_DIR" => Some(storage.to_string_lossy().into_owned()),
        "BRAGNAN_SANDBOX_URL" => Some(sandbox.clone()),
        "BRAGNAN_SANDBOX_TOKEN" => Some(bragnan_sandbox::testing::TOKEN.to_owned()),
        "BRAGNAN_SANDBOX_INTERNET" | "BRAGNAN_SANDBOX_BROWSER" => Some("true".into()),
        _ => None,
    })
    .expect("config");
    let envelope = bragnan_vault::Envelope::new(Arc::new(bragnan_vault::Keyring::from_key(1, [8u8; 32])));
    let app = router(AppState::new(cfg, db.clone(), envelope));
    let BootstrapState::Issued { token, .. } = bootstrap::ensure_token(&db, time::Duration::minutes(5))
        .await
        .unwrap()
    else {
        panic!("token expected");
    };
    let res = app
        .clone()
        .oneshot(
            Request::post("/api/v1/setup/bootstrap")
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({ "token": token.expose(), "email": "ada@example.test", "password": PASSWORD,
                            "display_name": "Ada", "locale": "en", "timezone": "UTC" })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    let h = res.headers().clone();
    Instance {
        app,
        db,
        session: cookie(&h, "bragnan_session").unwrap(),
        csrf: cookie(&h, "bragnan_csrf").unwrap(),
    }
}

/// Reads the event stream until `until` shows in it (or a few seconds pass).
async fn read_stream(app: &Router, req: Request<Body>, until: &str) -> (StatusCode, String) {
    let res = app.clone().oneshot(req).await.unwrap();
    let status = res.status();
    let mut body = res.into_body();
    let mut seen = String::new();
    let _ = tokio::time::timeout(Duration::from_secs(20), async {
        while let Some(Ok(frame)) = body.frame().await {
            if let Some(data) = frame.data_ref() {
                seen.push_str(&String::from_utf8_lossy(data));
                if seen.contains(until) {
                    break;
                }
            }
        }
    })
    .await;
    (status, seen)
}

#[tokio::test]
async fn the_owner_watches_and_takes_over_the_runs_browser() {
    let port = origin().await;
    let rules = bragnan_net::proxy::Rules::parse("", &format!("localhost:{port}")).unwrap();
    let (client, url, _docker) = bragnan_sandbox::testing::controller_with(
        128,
        Some(Egress {
            rules: Arc::new(rules),
            container: None,
            subnets: Default::default(),
        }),
        true,
    )
    .await;
    let i = instance(url).await;
    let (s, v) = call(
        &i.app,
        i.web("POST", "/api/v1/runs", json!({ "text": "Pay my bill" })),
    )
    .await;
    assert_eq!(s, StatusCode::CREATED, "{v}");
    let run: Uuid = v["run"]["id"].as_str().unwrap().parse().unwrap();
    let base = format!("/api/v1/runs/{run}/browser");

    // No browser yet.
    let (s, v) = call(&i.app, i.web("GET", &base, Value::Null)).await;
    assert_eq!((s, v["open"].as_bool()), (StatusCode::OK, Some(false)));
    let (s, _) = call(&i.app, i.web("GET", &format!("{base}/frames"), Value::Null)).await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    let (s, _) = call(
        &i.app,
        i.web(
            "GET",
            &format!("/api/v1/runs/{}/browser", Uuid::now_v7()),
            Value::Null,
        ),
    )
    .await;
    assert_eq!(s, StatusCode::NOT_FOUND);

    // The run's browser, as the tools start it.
    let (tenant_id, user_id): (Uuid, Uuid) =
        sqlx::query_as("SELECT tenant_id, user_id FROM runs WHERE id = $1")
            .bind(run)
            .fetch_one(i.db.system())
            .await
            .unwrap();
    let scope = Scope { tenant_id, user_id };
    let client = client.with_internet(true).with_browser(true);
    let session = client
        .open_session(&SessionRequest {
            command: Vec::new(),
            env: Default::default(),
            network: true,
            allow: None,
            out: None,
            browser: true,
            engine: None,
            own: None,
            call: false,
        })
        .await
        .unwrap();
    sessions::command(
        &session,
        "open",
        json!({ "url": format!("http://localhost:{port}/") }),
        Duration::from_secs(30),
    )
    .await
    .unwrap();
    let mut tx = i.db.scoped(scope).await.unwrap();
    sessions::insert(&mut tx, scope, run, session.id(), None, false)
        .await
        .unwrap();
    tx.commit().await.unwrap();

    let (s, v) = call(&i.app, i.web("GET", &base, Value::Null)).await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(
        (v["open"].as_bool(), v["control"].as_str()),
        (Some(true), Some("agent"))
    );

    // Left alone for longer than the sandbox keeps one, it is closed there: nothing to watch.
    let used = async |ago: &str| {
        sqlx::query("UPDATE browser_sessions SET used_at = now() - $2::interval WHERE run_id = $1")
            .bind(run)
            .bind(ago)
            .execute(i.db.system())
            .await
            .unwrap();
        call(&i.app, i.web("GET", &base, Value::Null)).await.1
    };
    let v = used("1 hour").await;
    assert_eq!(
        (v["open"].as_bool(), v["pictures"].as_i64()),
        (Some(false), Some(0))
    );
    assert_eq!(used("0 seconds").await["open"].as_bool(), Some(true));

    // Pictures of the page, with its title.
    let (s, seen) = read_stream(
        &i.app,
        i.web("GET", &format!("{base}/frames"), Value::Null),
        "event: frame",
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    assert!(
        seen.contains("event: control") && seen.contains("event: frame"),
        "{seen:.300}"
    );
    assert!(seen.contains(r#""title":"Bank""#) && seen.contains(r#""type":"image/jpeg""#));

    // Input needs control first.
    let click = json!({ "kind": "click", "x": 200, "y": 450 });
    let (s, _) = call(&i.app, i.web("POST", &format!("{base}/input"), click.clone())).await;
    assert_eq!(s, StatusCode::CONFLICT);
    let (s, v) = call(
        &i.app,
        i.web("POST", &format!("{base}/control"), json!({ "take": true })),
    )
    .await;
    assert_eq!((s, v["control"].as_str()), (StatusCode::OK, Some("person")));
    assert!(v["control_until"].is_string());
    let (s, v) = call(&i.app, i.web("POST", &format!("{base}/input"), click)).await;
    assert_eq!(
        (s, v["title"].as_str()),
        (StatusCode::OK, Some("Signed in")),
        "{v}"
    );
    let (s, _) = call(
        &i.app,
        i.web(
            "POST",
            &format!("{base}/input"),
            json!({ "kind": "key", "key": "<script>" }),
        ),
    )
    .await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);

    // The page asks for a file (ADR-0242): the person gives one of this device, larger than a message to the driver.
    let asks = press_file_field(&i, &base).await;
    assert_eq!(
        (
            asks["host"].as_str(),
            asks["multiple"].as_bool(),
            asks["accept"].as_str()
        ),
        (Some("localhost"), Some(false), Some("video/*")),
        "{asks}"
    );
    let film = vec![7u8; 5 * 1024 * 1024 + 3];
    let raw = |size: usize, bytes: Vec<u8>| {
        let mut req = i.web(
            "POST",
            &format!("{base}/files?name=Holiday.mp4&size={size}"),
            Value::Null,
        );
        *req.body_mut() = Body::from(bytes);
        req
    };
    // One that does not arrive whole is not given.
    let (s, v) = call(&i.app, raw(film.len() + 1, film.clone())).await;
    assert_eq!(
        (s, v["fields"][0]["code"].as_str()),
        (StatusCode::CONFLICT, Some("browser_file")),
        "{v}"
    );
    let (s, v) = call(&i.app, raw(film.len(), film.clone())).await;
    assert_eq!(s, StatusCode::CREATED, "{v}");
    let give = json!({ "id": asks["id"], "refs": [v["ref"]] });
    let (s, v) = call(&i.app, i.web("POST", &format!("{base}/files/give"), give.clone())).await;
    assert_eq!(
        (s, v["title"].as_str()),
        (
            StatusCode::OK,
            Some(format!("Holiday.mp4 {}", film.len()).as_str())
        ),
        "{v}"
    );
    // The page was answered: it asks again when its field is pressed again.
    let (s, v) = call(&i.app, i.web("POST", &format!("{base}/files/give"), give)).await;
    assert_eq!(
        (s, v["fields"][0]["code"].as_str()),
        (StatusCode::CONFLICT, Some("browser_over")),
        "{v}"
    );

    // And one of their Files.
    let mut upload = i.web("POST", "/api/v1/files/upload?name=plan.pdf", Value::Null);
    *upload.body_mut() = Body::from("a plan");
    let (s, v) = call(&i.app, upload).await;
    assert_eq!(s, StatusCode::CREATED, "{v}");
    let asks = press_file_field(&i, &base).await;
    let stored = json!({ "file_id": v["id"] });
    let (s, v) = call(&i.app, i.web("POST", &format!("{base}/files/stored"), stored)).await;
    assert_eq!(s, StatusCode::CREATED, "{v}");
    let give = json!({ "id": asks["id"], "refs": [v["ref"]] });
    let (s, v) = call(&i.app, i.web("POST", &format!("{base}/files/give"), give)).await;
    assert_eq!(
        (s, v["title"].as_str()),
        (StatusCode::OK, Some("plan.pdf 6")),
        "{v}"
    );
    let unknown = json!({ "file_id": Uuid::now_v7() });
    let (s, _) = call(&i.app, i.web("POST", &format!("{base}/files/stored"), unknown)).await;
    assert_eq!(s, StatusCode::NOT_FOUND);

    let (s, v) = call(
        &i.app,
        i.web("POST", &format!("{base}/control"), json!({ "take": false })),
    )
    .await;
    assert_eq!((s, v["control"].as_str()), (StatusCode::OK, Some("agent")));
    // Nothing is given to a page that the assistant drives.
    let (s, v) = call(&i.app, raw(film.len(), film)).await;
    assert_eq!(
        (s, v["fields"][0]["code"].as_str()),
        (StatusCode::CONFLICT, Some("browser_not_driven")),
        "{v}"
    );
    let actions: Vec<String> =
        sqlx::query_scalar("SELECT action FROM audit_log WHERE action LIKE 'browser.%' ORDER BY id")
            .fetch_all(i.db.system())
            .await
            .unwrap();
    assert_eq!(
        actions,
        [
            "browser.control.taken",
            "browser.files.given",
            "browser.files.given",
            "browser.control.returned"
        ]
    );

    // API tokens cannot watch or drive it.
    let (s, v) = call(
        &i.app,
        i.web(
            "POST",
            "/api/v1/me/tokens",
            json!({ "name": "Script", "access": "full", "expires_in_days": 30, "password": PASSWORD }),
        ),
    )
    .await;
    assert_eq!(s, StatusCode::CREATED, "{v}");
    let token = v["token"].as_str().unwrap();
    let (s, _) = call(
        &i.app,
        Request::get(&base)
            .header(header::AUTHORIZATION, format!("Bearer {token}"))
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(s, StatusCode::FORBIDDEN);

    // Once the browser is gone, the stream ends and the run has no browser any more.
    session.close().await;
    let (s, seen) = read_stream(
        &i.app,
        i.web("GET", &format!("{base}/frames"), Value::Null),
        "event: end",
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    assert!(seen.contains("event: end"), "{seen:.300}");
    let (_, v) = call(&i.app, i.web("GET", &base, Value::Null)).await;
    assert_eq!(v["open"].as_bool(), Some(false));
}

#[tokio::test]
async fn recordings_are_off_until_chosen_and_can_be_deleted() {
    // No controller is reached here: only the settings.
    let i = instance("http://127.0.0.1:9".into()).await;
    let (s, v) = call(&i.app, i.web("GET", "/api/v1/browser/settings", Value::Null)).await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(
        (
            v["available"].as_bool(),
            v["recording"].as_str(),
            v["retention_days"].as_i64(),
            v["kept"].as_i64()
        ),
        (Some(true), Some("off"), Some(30), Some(0))
    );
    let (s, v) = call(
        &i.app,
        i.web(
            "PUT",
            "/api/v1/browser/settings",
            json!({ "recording": "captures", "retention_days": 7 }),
        ),
    )
    .await;
    assert_eq!(
        (s, v["recording"].as_str(), v["retention_days"].as_i64()),
        (StatusCode::OK, Some("captures"), Some(7))
    );
    for bad in [
        json!({ "recording": "captures", "retention_days": 0 }),
        json!({ "recording": "video", "retention_days": 7 }),
    ] {
        let (s, _) = call(&i.app, i.web("PUT", "/api/v1/browser/settings", bad)).await;
        assert!(
            s == StatusCode::UNPROCESSABLE_ENTITY || s == StatusCode::BAD_REQUEST,
            "{s}"
        );
    }
    let (s, v) = call(&i.app, i.web("DELETE", "/api/v1/browser/recordings", Value::Null)).await;
    assert_eq!((s, v["deleted"].as_u64()), (StatusCode::OK, Some(0)));
    let actions: Vec<String> =
        sqlx::query_scalar("SELECT action FROM audit_log WHERE action LIKE 'browser.%' ORDER BY id")
            .fetch_all(i.db.system())
            .await
            .unwrap();
    assert_eq!(
        actions,
        ["browser.recording.updated", "browser.recordings.deleted"]
    );
}

#[tokio::test]
async fn sites_remember_until_the_person_says_no() {
    let i = instance("http://127.0.0.1:9".into()).await;
    let path = "/api/v1/browser/sites";
    let (s, v) = call(&i.app, i.web("GET", path, Value::Null)).await;
    assert_eq!((s, v), (StatusCode::OK, json!({ "keep": true, "sites": [] })));
    sqlx::query(
        "INSERT INTO browser_sites (id, tenant_id, user_id, site, key_version, wrapped_dek, ciphertext)
         SELECT gen_random_uuid(), tenant_id, user_id, s, 1, 'sealed', 'sealed'
           FROM memberships, unnest(ARRAY['example.com', 'example.org', 'example.net']) s LIMIT 3",
    )
    .execute(i.db.system())
    .await
    .unwrap();
    let (_, v) = call(&i.app, i.web("GET", path, Value::Null)).await;
    let sites = v["sites"].as_array().unwrap();
    assert_eq!(sites.len(), 3);
    assert!(!v.to_string().contains("sealed"), "{v}");
    let one = format!("{path}/{}", sites[0]["id"].as_str().unwrap());
    let (s, _) = call(&i.app, i.web("DELETE", &one, Value::Null)).await;
    assert_eq!(s, StatusCode::NO_CONTENT);
    let (s, _) = call(&i.app, i.web("DELETE", &one, Value::Null)).await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    let (s, v) = call(&i.app, i.web("DELETE", path, Value::Null)).await;
    assert_eq!((s, v["forgotten"].as_u64()), (StatusCode::OK, Some(2)));
    let (s, v) = call(&i.app, i.web("PUT", path, json!({ "keep": false }))).await;
    assert_eq!((s, v), (StatusCode::OK, json!({ "keep": false, "sites": [] })));
}
