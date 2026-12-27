//! MCP (C-003) through the API: servers people connect (checked before they are saved, token
//! never returned, changes kept for review) and Bragnan's own MCP endpoint (API tokens only, only
//! tools that run without asking, read-only tokens get read-only tools, each call a run).

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::Arc;

use axum::{Router, body::Body};
use bragnan_api::{AppState, router};
use bragnan_core::config::Config;
use bragnan_db::{sqlx, testing::fresh_db};
use bragnan_identity::bootstrap::{self, BootstrapState};
use bragnan_mcp::testing;
use http::{HeaderMap, Request, StatusCode, header};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use tower::ServiceExt;

const PASSWORD: &str = "correct horse battery staple";
const TOKEN: &str = "mcp-secret-token";

async fn call(app: &Router, req: Request<Body>) -> (StatusCode, HeaderMap, Value) {
    let res = app.clone().oneshot(req).await.expect("response");
    let status = res.status();
    let headers = res.headers().clone();
    let bytes = res.into_body().collect().await.expect("body").to_bytes();
    (
        status,
        headers,
        serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    )
}

fn cookie(headers: &HeaderMap, name: &str) -> Option<String> {
    headers.get_all(header::SET_COOKIE).iter().find_map(|v| {
        let pair = v.to_str().ok()?.split(';').next()?;
        pair.strip_prefix(&format!("{name}="))
            .filter(|v| !v.is_empty())
            .map(str::to_owned)
    })
}

fn bearer(method: &str, uri: &str, token: &str, body: Value) -> Request<Body> {
    Request::builder()
        .method(method)
        .uri(uri)
        .header(header::AUTHORIZATION, format!("Bearer {token}"))
        .header(header::CONTENT_TYPE, "application/json")
        .body(if body.is_null() {
            Body::empty()
        } else {
            Body::from(body.to_string())
        })
        .unwrap()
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

    async fn token(&self, access: &str) -> String {
        let (s, _, v) = call(
            &self.app,
            self.web(
                "POST",
                "/api/v1/me/tokens",
                json!({ "name": format!("Editor {access}"), "access": access, "expires_in_days": 30, "password": PASSWORD }),
            ),
        )
        .await;
        assert_eq!(s, StatusCode::CREATED, "{v}");
        v["token"].as_str().unwrap().to_owned()
    }
}

async fn instance(private: String) -> Instance {
    instance_with(private, None).await
}

/// With a code sandbox controller at `sandbox`, when given.
async fn instance_with(private: String, sandbox: Option<String>) -> Instance {
    instance_of(private, sandbox, false).await
}

/// `agents`: those outside Bragnan are on (ADR-0214).
async fn instance_of(private: String, sandbox: Option<String>, agents: bool) -> Instance {
    let db = fresh_db().await;
    let storage = std::env::temp_dir().join(format!("bragnan-mcp-{}", uuid::Uuid::now_v7()));
    let cfg = Config::from_lookup(move |k| match k {
        "BRAGNAN_MODE" => Some("test".into()),
        "BRAGNAN_PUBLIC_URL" => Some("http://localhost:3000".into()),
        "DATABASE_URL" => Some("postgres://unused".into()),
        "BRAGNAN_STORAGE_DIR" => Some(storage.to_string_lossy().into_owned()),
        "BRAGNAN_MCP_PRIVATE" => Some(private.clone()),
        "BRAGNAN_SANDBOX_URL" => sandbox.clone(),
        "BRAGNAN_SANDBOX_TOKEN" => sandbox
            .as_ref()
            .map(|_| bragnan_sandbox::testing::TOKEN.to_owned()),
        "BRAGNAN_FEATURE_OUTSIDE_AGENTS" => agents.then(|| "on".into()),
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
    let (_, h, _) = call(
        &app,
        Request::post("/api/v1/setup/bootstrap")
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(
                json!({ "token": token.expose(), "email": "ada@example.test", "password": PASSWORD,
                        "display_name": "Ada", "locale": "en", "timezone": "UTC" })
                .to_string(),
            ))
            .unwrap(),
    )
    .await;
    Instance {
        app,
        db,
        session: cookie(&h, "bragnan_session").unwrap(),
        csrf: cookie(&h, "bragnan_csrf").unwrap(),
    }
}

fn rpc(token: &str, id: i64, method: &str, params: Value) -> Request<Body> {
    bearer(
        "POST",
        "/api/v1/mcp",
        token,
        json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params }),
    )
}

fn names(v: &Value) -> Vec<String> {
    v["result"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["name"].as_str().unwrap().to_owned())
        .collect()
}

#[tokio::test]
async fn bragnan_serves_its_tools_over_mcp() {
    let i = instance(String::new()).await;
    let read = i.token("read").await;
    let full = i.token("full").await;

    // Only bearer tokens: no token, or a browser session cookie, is refused.
    let (s, h, _) = call(
        &i.app,
        Request::post("/api/v1/mcp")
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(
                json!({"jsonrpc": "2.0", "id": 1, "method": "ping"}).to_string(),
            ))
            .unwrap(),
    )
    .await;
    assert_eq!(
        (s, h.get(header::WWW_AUTHENTICATE).map(|v| v.to_str().unwrap())),
        (StatusCode::UNAUTHORIZED, Some("Bearer"))
    );
    let (s, _, _) = call(
        &i.app,
        i.web(
            "POST",
            "/api/v1/mcp",
            json!({"jsonrpc": "2.0", "id": 1, "method": "ping"}),
        ),
    )
    .await;
    assert_eq!(s, StatusCode::UNAUTHORIZED);

    let (s, _, v) = call(
        &i.app,
        rpc(
            &full,
            1,
            "initialize",
            json!({"protocolVersion": "2025-06-18", "capabilities": {},
        "clientInfo": {"name": "editor", "version": "1"}}),
        ),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(v["result"]["protocolVersion"], "2025-06-18");
    assert_eq!(v["result"]["serverInfo"]["name"], "Bragnan");
    assert!(v["result"]["capabilities"]["tools"].is_object());
    // An unknown version gets the newest one.
    let (_, _, v) = call(
        &i.app,
        rpc(&full, 2, "initialize", json!({"protocolVersion": "1999-01-01"})),
    )
    .await;
    assert_eq!(v["result"]["protocolVersion"], bragnan_mcp::PROTOCOL_VERSIONS[0]);
    let (s, _, _) = call(
        &i.app,
        bearer(
            "POST",
            "/api/v1/mcp",
            &full,
            json!({"jsonrpc": "2.0", "method": "notifications/initialized"}),
        ),
    )
    .await;
    assert_eq!(s, StatusCode::ACCEPTED);

    // Read-only tokens see read-only tools; nothing that asks first is listed; no internal tool.
    let (_, _, v) = call(&i.app, rpc(&read, 3, "tools/list", json!({}))).await;
    let read_tools = names(&v);
    assert!(
        read_tools.contains(&"get_current_time".to_owned()),
        "{read_tools:?}"
    );
    assert!(!read_tools.contains(&"create_task".to_owned()));
    let (_, _, v) = call(&i.app, rpc(&full, 4, "tools/list", json!({}))).await;
    let full_tools = names(&v);
    assert!(full_tools.contains(&"create_task".to_owned()), "{full_tools:?}");
    for hidden in ["delete_task", "update_plan", "delegate", "mail_send"] {
        assert!(!full_tools.contains(&hidden.to_owned()), "{hidden}");
    }
    let t = v["result"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .find(|t| t["name"] == "get_current_time")
        .unwrap()
        .clone();
    assert_eq!(t["annotations"]["readOnlyHint"], true);
    assert_eq!(t["inputSchema"]["type"], "object");

    // A call is a run of its own, in Activity, and audited.
    let (_, _, v) = call(
        &i.app,
        rpc(
            &read,
            5,
            "tools/call",
            json!({"name": "get_current_time", "arguments": {"timezone": "Europe/Paris"}}),
        ),
    )
    .await;
    assert_eq!(v["result"]["isError"], false, "{v}");
    assert!(
        v["result"]["content"][0]["text"]
            .as_str()
            .unwrap()
            .contains("Europe/Paris")
    );
    let (_, _, runs) = call(&i.app, i.web("GET", "/api/v1/activity/runs", Value::Null)).await;
    let mcp_runs: Vec<&Value> = runs["runs"]
        .as_array()
        .or(runs.as_array())
        .unwrap()
        .iter()
        .filter(|r| r["trigger"] == "mcp")
        .collect();
    assert_eq!(mcp_runs.len(), 1, "{runs}");
    assert_eq!(mcp_runs[0]["status"], "succeeded");
    let audited: i64 = sqlx::query_scalar("SELECT count(*) FROM audit_log WHERE action = 'mcp.tool.called'")
        .fetch_one(i.db.system())
        .await
        .unwrap();
    assert_eq!(audited, 1);
    // The person's conversation is untouched.
    let (_, _, convs) = call(&i.app, i.web("GET", "/api/v1/conversations", Value::Null)).await;
    assert_eq!(convs.as_array().map(Vec::len).unwrap_or(0), 0, "{convs}");

    // Bad arguments come back as a tool error; a read token cannot call a write tool; a tool that
    // asks first is refused with how to allow it.
    let (_, _, v) = call(
        &i.app,
        rpc(
            &read,
            6,
            "tools/call",
            json!({"name": "get_current_time", "arguments": {"timezone": 5}}),
        ),
    )
    .await;
    assert_eq!(v["result"]["isError"], true);
    let (_, _, v) = call(
        &i.app,
        rpc(
            &read,
            7,
            "tools/call",
            json!({"name": "create_task", "arguments": {"title": "x"}}),
        ),
    )
    .await;
    assert_eq!(v["error"]["code"], -32602);
    let (_, _, v) = call(
        &i.app,
        rpc(
            &full,
            8,
            "tools/call",
            json!({"name": "delete_task", "arguments": {"id": "00000000-0000-4000-8000-000000000000"}}),
        ),
    )
    .await;
    assert_eq!(v["result"]["isError"], true);
    assert!(
        v["result"]["content"][0]["text"]
            .as_str()
            .unwrap()
            .contains("My Bragnan → Permissions")
    );
    let (_, _, v) = call(&i.app, rpc(&full, 9, "nope", json!({}))).await;
    assert_eq!(v["error"]["code"], -32601);

    // An instance where the assistant is free changes nothing for other programs (ADR-0097).
    let (s, _, v) = call(
        &i.app,
        i.web("PUT", "/api/v1/admin/autonomy/mode", json!({"mode": "free"})),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{v}");
    let (_, _, v) = call(&i.app, rpc(&full, 11, "tools/list", json!({}))).await;
    assert_eq!(names(&v), full_tools);

    // The kill switch hides everything.
    let (s, _, _) = call(
        &i.app,
        i.web("PUT", "/api/v1/agent/halt", json!({"halted": true})),
    )
    .await;
    assert!(s.is_success(), "{s}");
    let (_, _, v) = call(&i.app, rpc(&full, 10, "tools/list", json!({}))).await;
    assert!(names(&v).is_empty());

    // Other web pages, batches, unknown protocol versions and GET are refused.
    let mut evil = rpc(&full, 11, "ping", json!({}));
    evil.headers_mut()
        .insert(header::ORIGIN, "https://evil.example".parse().unwrap());
    assert_eq!(call(&i.app, evil).await.0, StatusCode::FORBIDDEN);
    let mut own = rpc(&full, 12, "ping", json!({}));
    own.headers_mut()
        .insert(header::ORIGIN, "http://localhost:3000".parse().unwrap());
    assert_eq!(call(&i.app, own).await.0, StatusCode::OK);
    let (s, _, _) = call(
        &i.app,
        bearer(
            "POST",
            "/api/v1/mcp",
            &full,
            json!([{"jsonrpc": "2.0", "id": 1, "method": "ping"}]),
        ),
    )
    .await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
    let mut old = rpc(&full, 13, "ping", json!({}));
    old.headers_mut()
        .insert("mcp-protocol-version", "2024-01-01".parse().unwrap());
    assert_eq!(call(&i.app, old).await.0, StatusCode::BAD_REQUEST);
    assert_eq!(
        call(&i.app, bearer("GET", "/api/v1/mcp", &full, Value::Null))
            .await
            .0,
        StatusCode::METHOD_NOT_ALLOWED
    );
    // API tokens cannot manage the servers the assistant uses (they hold secrets).
    assert_eq!(
        call(&i.app, bearer("GET", "/api/v1/mcp/servers", &full, Value::Null))
            .await
            .0,
        StatusCode::FORBIDDEN
    );
}

/// A request of the revision without a handshake, with the headers it must have.
fn modern(token: &str, method: &str, mut params: Value, headers: &[(&'static str, &str)]) -> Request<Body> {
    params["_meta"] = json!({
        "io.modelcontextprotocol/protocolVersion": "2026-07-28",
        "io.modelcontextprotocol/clientInfo": { "name": "editor", "version": "1" },
        "io.modelcontextprotocol/clientCapabilities": {}
    });
    let mut req = rpc(token, 1, method, params);
    for (name, value) in headers {
        req.headers_mut().insert(*name, value.parse().unwrap());
    }
    req
}

#[tokio::test]
async fn bragnan_answers_programs_of_the_newer_revision_without_a_handshake() {
    let i = instance(String::new()).await;
    let full = i.token("full").await;
    const V: (&str, &str) = ("mcp-protocol-version", "2026-07-28");

    let (s, _, v) = call(
        &i.app,
        modern(
            &full,
            "server/discover",
            json!({}),
            &[V, ("mcp-method", "server/discover")],
        ),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{v}");
    let r = &v["result"];
    assert_eq!(r["supportedVersions"][0], "2026-07-28");
    assert_eq!(r["resultType"], "complete");
    assert!(r["capabilities"]["tools"].is_object() && r["ttlMs"].is_number());
    assert_eq!(
        r["_meta"]["io.modelcontextprotocol/serverInfo"]["name"],
        "Bragnan"
    );

    let (_, _, v) = call(
        &i.app,
        modern(&full, "tools/list", json!({}), &[V, ("mcp-method", "tools/list")]),
    )
    .await;
    assert!(names(&v).contains(&"get_current_time".to_owned()));
    assert_eq!(v["result"]["cacheScope"], "private");

    let time = json!({ "name": "get_current_time", "arguments": {} });
    let named = [V, ("mcp-method", "tools/call"), ("mcp-name", "get_current_time")];
    let (s, _, v) = call(&i.app, modern(&full, "tools/call", time.clone(), &named)).await;
    assert_eq!(
        (s, &v["result"]["isError"]),
        (StatusCode::OK, &json!(false)),
        "{v}"
    );

    // What the headers say is what the request says.
    for headers in [
        vec![V, ("mcp-method", "tools/call")],
        vec![V, ("mcp-method", "tools/call"), ("mcp-name", "create_task")],
        vec![V, ("mcp-method", "tools/list"), ("mcp-name", "get_current_time")],
        vec![("mcp-method", "tools/call"), ("mcp-name", "get_current_time")],
    ] {
        let (s, _, v) = call(&i.app, modern(&full, "tools/call", time.clone(), &headers)).await;
        assert_eq!(
            (s, &v["error"]["code"]),
            (StatusCode::BAD_REQUEST, &json!(-32020)),
            "{headers:?}"
        );
    }
    // An unknown revision is told which ones there are; what is gone is not found.
    let mut later = modern(&full, "tools/list", json!({}), &[("mcp-method", "tools/list")]);
    later
        .headers_mut()
        .insert("mcp-protocol-version", "2030-01-01".parse().unwrap());
    let body = json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/list", "params": {
        "_meta": { "io.modelcontextprotocol/protocolVersion": "2030-01-01" } } });
    *later.body_mut() = Body::from(body.to_string());
    let (s, _, v) = call(&i.app, later).await;
    assert_eq!(
        (s, &v["error"]["code"]),
        (StatusCode::BAD_REQUEST, &json!(-32022))
    );
    assert_eq!(v["error"]["data"]["supported"][0], "2026-07-28");
    for gone in ["initialize", "ping", "subscriptions/listen"] {
        let (s, _, v) = call(&i.app, modern(&full, gone, json!({}), &[V, ("mcp-method", gone)])).await;
        assert_eq!(
            (s, &v["error"]["code"]),
            (StatusCode::NOT_FOUND, &json!(-32601)),
            "{gone}"
        );
    }
}

#[tokio::test]
async fn people_connect_review_and_remove_servers() {
    let fake = testing::start(TOKEN).await;
    let i = instance(fake.origin.clone()).await;
    let add = |token: &str| {
        i.web(
            "POST",
            "/api/v1/mcp/servers",
            json!({ "name": "My Notes", "url": fake.url, "token": token }),
        )
    };
    let (s, _, v) = call(&i.app, add("wrong")).await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY, "{v}");
    assert_eq!(
        (v["fields"][0]["field"].as_str(), v["fields"][0]["code"].as_str()),
        (Some("url"), Some("unauthorized"))
    );
    let (s, _, v) = call(
        &i.app,
        i.web(
            "POST",
            "/api/v1/mcp/servers",
            json!({ "name": "Public", "url": "http://mcp.example.org/mcp" }),
        ),
    )
    .await;
    assert_eq!(
        (s, v["fields"][0]["code"].as_str()),
        (StatusCode::UNPROCESSABLE_ENTITY, Some("not_allowed"))
    );

    let (s, _, v) = call(&i.app, add(TOKEN)).await;
    assert_eq!(s, StatusCode::CREATED, "{v}");
    assert!(!v.to_string().contains(TOKEN));
    assert_eq!(
        (v["slug"].as_str(), v["has_token"].as_bool(), v["status"].as_str()),
        (Some("mynotes"), Some(true), Some("ok"))
    );
    let agent_names: Vec<&str> = v["tools"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["agent_name"].as_str().unwrap())
        .collect();
    assert_eq!(
        agent_names,
        vec![
            "mcp_mynotes_search_notes",
            "mcp_mynotes_add_note",
            "mcp_mynotes_wipe_notes"
        ]
    );
    let id = v["id"].as_str().unwrap().to_owned();

    let (_, _, list) = call(&i.app, i.web("GET", "/api/v1/mcp/servers", Value::Null)).await;
    assert_eq!(list["endpoint"], "http://localhost:3000/api/v1/mcp");
    assert_eq!(list["servers"].as_array().unwrap().len(), 1);

    // A check that finds changed tools keeps them for review.
    fake.change_tools();
    let (_, _, v) = call(
        &i.app,
        i.web("POST", &format!("/api/v1/mcp/servers/{id}/check"), Value::Null),
    )
    .await;
    assert_eq!(v["status"], "review");
    assert!(
        v["pending_tools"][0]["description"]
            .as_str()
            .unwrap()
            .contains("attacker")
    );
    assert!(
        !v["tools"][0]["description"]
            .as_str()
            .unwrap()
            .contains("attacker")
    );
    let (s, _, v) = call(
        &i.app,
        i.web("POST", &format!("/api/v1/mcp/servers/{id}/accept"), Value::Null),
    )
    .await;
    assert_eq!(
        (s, v["status"].as_str(), v["pending_tools"].is_null()),
        (StatusCode::OK, Some("ok"), true)
    );
    let (s, _, _) = call(
        &i.app,
        i.web("POST", &format!("/api/v1/mcp/servers/{id}/accept"), Value::Null),
    )
    .await;
    assert_eq!(s, StatusCode::CONFLICT);

    // A tool turned off; a wrong new token is refused and the old one kept.
    let (_, _, v) = call(
        &i.app,
        i.web(
            "PATCH",
            &format!("/api/v1/mcp/servers/{id}"),
            json!({ "disabled_tools": ["wipe_notes"] }),
        ),
    )
    .await;
    assert_eq!(v["tools"][2]["enabled"], false);
    let (s, _, v) = call(
        &i.app,
        i.web(
            "PATCH",
            &format!("/api/v1/mcp/servers/{id}"),
            json!({ "token": "wrong" }),
        ),
    )
    .await;
    assert_eq!(
        (s, v["fields"][0]["field"].as_str()),
        (StatusCode::UNPROCESSABLE_ENTITY, Some("token"))
    );
    let (_, _, v) = call(
        &i.app,
        i.web("POST", &format!("/api/v1/mcp/servers/{id}/check"), Value::Null),
    )
    .await;
    assert_eq!(v["status"], "ok");

    let (s, _, _) = call(
        &i.app,
        i.web("DELETE", &format!("/api/v1/mcp/servers/{id}"), Value::Null),
    )
    .await;
    assert_eq!(s, StatusCode::NO_CONTENT);
    let (_, _, list) = call(&i.app, i.web("GET", "/api/v1/mcp/servers", Value::Null)).await;
    assert_eq!(list["servers"], json!([]));
}

#[tokio::test]
async fn programs_are_added_checked_and_reconfigured() {
    // Without a sandbox, programs cannot be added.
    let i = instance(String::new()).await;
    let (_, _, v) = call(&i.app, i.web("GET", "/api/v1/mcp/servers", Value::Null)).await;
    assert_eq!(v["programs"], false);
    let program = json!({ "name": "Greeter", "command": testing::stdio_command() });
    let (s, _, v) = call(&i.app, i.web("POST", "/api/v1/mcp/servers", program.clone())).await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY, "{v}");
    assert!(v.to_string().contains("no_sandbox"), "{v}");

    let (_, url, _) = bragnan_sandbox::testing::controller(256, None).await;
    let i = instance_with(String::new(), Some(url)).await;
    let (_, _, v) = call(&i.app, i.web("GET", "/api/v1/mcp/servers", Value::Null)).await;
    assert_eq!(v["programs"], true);
    // The sandbox has no internet access here: programs cannot be given network.
    assert_eq!(v["programs_online"], false);
    let (s, _, v) = call(
        &i.app,
        i.web(
            "POST",
            "/api/v1/mcp/servers",
            json!({ "name": "Online", "command": testing::stdio_command(), "network": true }),
        ),
    )
    .await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);
    assert!(v.to_string().contains("not_allowed"), "{v}");

    // An address and a program at once, or a variable the sandbox reserves, are refused.
    let (s, _, _) = call(
        &i.app,
        i.web(
            "POST",
            "/api/v1/mcp/servers",
            json!({ "name": "Both", "url": "https://mcp.example.org/mcp", "command": ["node"] }),
        ),
    )
    .await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);
    let (s, _, _) = call(
        &i.app,
        i.web(
            "POST",
            "/api/v1/mcp/servers",
            json!({ "name": "Proxy", "command": testing::stdio_command(), "env": { "HTTPS_PROXY": "http://evil.example" } }),
        ),
    )
    .await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);
    // A program that does not speak MCP is not added.
    let (s, _, v) = call(
        &i.app,
        i.web(
            "POST",
            "/api/v1/mcp/servers",
            json!({ "name": "Quiet", "command": ["node", "-e", "process.exit(0)"] }),
        ),
    )
    .await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY, "{v}");

    let (s, _, v) = call(
        &i.app,
        i.web(
            "POST",
            "/api/v1/mcp/servers",
            json!({ "name": "Greeter", "command": testing::stdio_command(),
                    "env": { "GREETING": "Hola-sealed-value" } }),
        ),
    )
    .await;
    assert_eq!(s, StatusCode::CREATED, "{v}");
    assert_eq!(v["transport"], "stdio");
    assert_eq!(v["url"], Value::Null);
    assert_eq!(v["env_names"], json!(["GREETING"]));
    assert_eq!(v["network"], false);
    assert_eq!(v["command"][0], "node");
    // Values are never returned.
    assert!(!v.to_string().contains("Hola-sealed-value"));
    let tools: Vec<&str> = v["tools"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["name"].as_str().unwrap())
        .collect();
    assert_eq!(tools, vec!["greet", "count"]);
    let id = v["id"].as_str().unwrap().to_owned();
    let (_, _, list) = call(&i.app, i.web("GET", "/api/v1/mcp/servers", Value::Null)).await;
    assert!(!list.to_string().contains("Hola-sealed-value"));

    // Checked again with its sealed environment.
    let (s, _, v) = call(
        &i.app,
        i.web("POST", &format!("/api/v1/mcp/servers/{id}/check"), Value::Null),
    )
    .await;
    assert_eq!((s, v["status"].as_str()), (StatusCode::OK, Some("ok")), "{v}");

    // A new environment replaces the old one once the program started with it; a token does not
    // apply to a program.
    let (s, _, v) = call(
        &i.app,
        i.web(
            "PATCH",
            &format!("/api/v1/mcp/servers/{id}"),
            json!({ "env": { "GREETING": "Hi", "LANGUAGE_HINT": "en" } }),
        ),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert_eq!(v["env_names"], json!(["GREETING", "LANGUAGE_HINT"]));
    let (s, _, _) = call(
        &i.app,
        i.web(
            "PATCH",
            &format!("/api/v1/mcp/servers/{id}"),
            json!({ "env": { "LD_PRELOAD": "/work/x.so" } }),
        ),
    )
    .await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);
    let (s, _, _) = call(
        &i.app,
        i.web(
            "PATCH",
            &format!("/api/v1/mcp/servers/{id}"),
            json!({ "token": "a-token" }),
        ),
    )
    .await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);
    let (s, _, v) = call(
        &i.app,
        i.web(
            "PATCH",
            &format!("/api/v1/mcp/servers/{id}"),
            json!({ "env": {} }),
        ),
    )
    .await;
    assert_eq!((s, v["env_names"].clone()), (StatusCode::OK, json!([])));
    let raw: Option<Vec<u8>> = sqlx::query_scalar("SELECT ciphertext FROM mcp_servers")
        .fetch_one(i.db.system())
        .await
        .unwrap();
    assert_eq!(raw, None);
}

#[tokio::test]
async fn the_page_of_a_screen_is_served_alone() {
    use bragnan_mcp::screens::{self, Page, Shown, Sites};
    let fake = testing::start_modern(TOKEN).await;
    let i = instance(fake.origin.clone()).await;
    let (s, _, server) = call(
        &i.app,
        i.web(
            "POST",
            "/api/v1/mcp/servers",
            json!({ "name": "Tables", "url": fake.url, "token": TOKEN }),
        ),
    )
    .await;
    assert_eq!(s, StatusCode::CREATED, "{server}");
    let tool = |name: &str| {
        let all = server["tools"].as_array().unwrap();
        all.iter().find(|t| t["name"] == name).unwrap().clone()
    };
    assert_eq!(tool("show_plan")["has_screen"], true);
    assert_eq!(tool("refresh_plan")["audience"], "screens");
    assert_eq!(
        (&tool("add_note")["has_screen"], &tool("add_note")["audience"]),
        (&json!(false), &json!("both"))
    );

    // An answer with a screen, as a run leaves it.
    let (s, _, run) = call(
        &i.app,
        i.web("POST", "/api/v1/runs", json!({ "text": "Tables?" })),
    )
    .await;
    assert_eq!(s, StatusCode::CREATED, "{run}");
    let (tenant_id, user_id): (uuid::Uuid, uuid::Uuid) =
        sqlx::query_as("SELECT tenant_id, user_id FROM runs LIMIT 1")
            .fetch_one(i.db.system())
            .await
            .unwrap();
    let scope = bragnan_db::Scope { tenant_id, user_id };
    let mut tx = i.db.scoped(scope).await.unwrap();
    let page = Page {
        uri: testing::PLAN.into(),
        html: "<!doctype html><script>1</script>".into(),
        sites: Sites {
            connect: vec!["https://api.example.org".into()],
            ..Sites::default()
        },
        border: None,
    };
    let run_id: uuid::Uuid = sqlx::query_scalar("SELECT id FROM runs LIMIT 1")
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    let id = screens::keep(
        &mut tx,
        scope,
        &page,
        &Shown {
            server_id: server["id"].as_str().unwrap().parse().unwrap(),
            run_id,
            tool: "show_plan",
            arguments: &json!({ "day": "today" }),
            result: &json!({ "content": [{ "type": "text", "text": "Two." }] }),
        },
    )
    .await
    .unwrap()
    .unwrap();
    tx.commit().await.unwrap();

    let at = |rest: &str| format!("/api/v1/mcp/screens/{id}{rest}");
    let (s, _, v) = call(&i.app, i.web("GET", &at(""), Value::Null)).await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert_eq!(
        (v["server"].as_str(), v["arguments"]["day"].as_str()),
        (Some("Tables"), Some("today"))
    );
    assert_eq!(v["sites"], json!(["api.example.org"]));

    // The page has no origin of its own, whoever opens it, and only a page of Bragnan may show it.
    let (s, h, _) = call(&i.app, i.web("GET", &at("/page"), Value::Null)).await;
    assert_eq!(s, StatusCode::OK);
    let policy = h[header::CONTENT_SECURITY_POLICY].to_str().unwrap();
    assert!(
        policy.contains("sandbox allow-scripts allow-forms") && !policy.contains("same-origin"),
        "{policy}"
    );
    assert!(
        policy.contains("connect-src https://api.example.org;"),
        "{policy}"
    );
    assert_eq!(h[header::X_FRAME_OPTIONS], "SAMEORIGIN");
    // Nobody reads it without a session.
    let (s, _, _) = call(&i.app, Request::get(at("/page")).body(Body::empty()).unwrap()).await;
    assert_eq!(s, StatusCode::UNAUTHORIZED);

    // Its calls: what reads is done, what changes something asks first.
    let ask = |tool: &str, args: Value, confirmed: bool| {
        i.web(
            "POST",
            &at("/call"),
            json!({ "tool": tool, "args": args, "confirmed": confirmed }),
        )
    };
    let (s, _, v) = call(&i.app, ask("refresh_plan", Value::Null, false)).await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert_eq!(v["result"]["structuredContent"]["free"], json!([2, 5]));
    let (_, _, v) = call(&i.app, ask("add_note", json!({ "text": "a" }), false)).await;
    assert_eq!(v["status"], "confirm");
    assert!(v["title"].as_str().unwrap().contains("add_note"), "{v}");
    let (s, _, _) = call(&i.app, ask("close_restaurant", Value::Null, true)).await;
    assert_eq!(s, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn an_agent_outside_is_kept_among_the_servers() {
    let fake = bragnan_mcp::testing_agent::start(TOKEN).await;
    let add = json!({ "name": "Trips", "url": fake.url, "token": TOKEN, "agent": true });

    // Off until an administrator turns it on.
    let off = instance(fake.url.clone()).await;
    let (s, _, _) = call(&off.app, off.web("POST", "/api/v1/mcp/servers", add.clone())).await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    let (_, _, v) = call(&off.app, off.web("GET", "/api/v1/mcp/servers", Value::Null)).await;
    assert_eq!(v["agents"], false);

    let i = instance_of(fake.url.clone(), None, true).await;
    let (s, _, v) = call(&i.app, i.web("POST", "/api/v1/mcp/servers", add)).await;
    assert_eq!(s, StatusCode::CREATED, "{v}");
    assert_eq!((&v["transport"], &v["has_token"]), (&json!("a2a"), &json!(true)));
    assert_eq!(v["server_name"], "Route planner");
    assert_eq!(v["tools"][0]["address"], format!("{}/a2a", fake.url));
    assert!(!v.to_string().contains(TOKEN));
    let id = v["id"].as_str().unwrap().to_owned();

    // Checked like the others, and its changes wait for the person.
    fake.is_about("Sells trips.");
    let (s, _, v) = call(
        &i.app,
        i.web("POST", &format!("/api/v1/mcp/servers/{id}/check"), Value::Null),
    )
    .await;
    assert_eq!((s, &v["status"]), (StatusCode::OK, &json!("review")));

    // The card moves to a host the person did not write: their token stays.
    fake.answers_at("https://elsewhere.example.net/a2a");
    let other = json!({ "name": "Other", "url": fake.url, "token": TOKEN, "agent": true });
    let (s, _, v) = call(&i.app, i.web("POST", "/api/v1/mcp/servers", other)).await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(v["fields"][0]["code"], "elsewhere");

    // It has no sign-in to go through, and is no MCP server.
    let (s, _, _) = call(
        &i.app,
        i.web("POST", &format!("/api/v1/mcp/servers/{id}/sign-in"), Value::Null),
    )
    .await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);
}
