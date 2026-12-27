//! Traces for a tracking tool (ADR-0207) against a local receiver: what ended goes there once, without a word of
//! anyone, and a tool that always fails is asked a few times, then no more.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::{Arc, Mutex};

use axum::{
    Json, Router,
    extract::State,
    http::{HeaderMap, StatusCode},
    routing::post,
};
use bragnan_core::config::{TracesConfig, TracesService};
use bragnan_core::redact::Secret;
use bragnan_db::{Db, sqlx, testing::fresh_db, tries};
use bragnan_worker::traces::{prepare, turn};
use serde_json::{Value, json};
use uuid::Uuid;

#[derive(Clone)]
struct Receiver {
    got: Arc<Mutex<Vec<(HeaderMap, Value)>>>,
    answers: Arc<Mutex<StatusCode>>,
}

impl Receiver {
    fn messages(&self) -> usize {
        self.got.lock().unwrap().len()
    }

    fn answer(&self, status: StatusCode) {
        *self.answers.lock().unwrap() = status;
    }

    /// Everything received, one span after the other.
    fn spans(&self) -> Vec<Value> {
        self.got
            .lock()
            .unwrap()
            .iter()
            .flat_map(|(_, m)| {
                m["resourceSpans"][0]["scopeSpans"][0]["spans"]
                    .as_array()
                    .unwrap()
                    .clone()
            })
            .collect()
    }
}

async fn receiver() -> (Receiver, String) {
    let r = Receiver {
        got: Arc::default(),
        answers: Arc::new(Mutex::new(StatusCode::OK)),
    };
    let app = Router::new()
        .route(
            "/v1/traces",
            post(
                |State(r): State<Receiver>, headers: HeaderMap, Json(body): Json<Value>| async move {
                    r.got.lock().unwrap().push((headers, body));
                    (
                        *r.answers.lock().unwrap(),
                        Json(json!({ "partialSuccess": { "rejectedSpans": "1" } })),
                    )
                },
            ),
        )
        .with_state(r.clone());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    (r, format!("http://{addr}/v1/traces"))
}

fn cfg(service: TracesService, endpoint: &str, key: &str) -> TracesConfig {
    TracesConfig {
        service,
        endpoint: endpoint.to_owned(),
        headers: vec![("authorization".into(), Secret::new(key.to_owned()))],
    }
}

/// What a span says under a name.
fn said(span: &Value, key: &str) -> Value {
    span["attributes"]
        .as_array()
        .unwrap()
        .iter()
        .find(|a| a["key"] == key)
        .and_then(|a| a["value"].as_object().unwrap().values().next().cloned())
        .unwrap_or(Value::Null)
}

struct Who {
    tenant: Uuid,
    user: Uuid,
    home: Uuid,
    agent: Uuid,
}

async fn ada(db: &Db) -> Who {
    let who = Who {
        tenant: Uuid::now_v7(),
        user: Uuid::now_v7(),
        home: Uuid::now_v7(),
        agent: Uuid::now_v7(),
    };
    let mut tx = db.system().begin().await.unwrap();
    for sql in [
        "INSERT INTO tenants (id, name) SELECT $1, 't' WHERE $2 <> $3 AND $3 <> $4",
        "INSERT INTO users (id, tenant_id, email, display_name, role_id)
         SELECT $2, $1, 'ada@example.test', 'Ada', provided_role($1, 'member') WHERE $3 <> $4",
        "INSERT INTO workspaces (id, tenant_id, kind, name, created_by) SELECT $3, $1, 'personal', 'P', $2 WHERE $2 <> $4",
        "INSERT INTO agents (id, tenant_id, workspace_id, owner_user_id) VALUES ($4, $1, $3, $2)",
    ] {
        sqlx::query(sql)
            .bind(who.tenant)
            .bind(who.user)
            .bind(who.home)
            .bind(who.agent)
            .execute(&mut *tx)
            .await
            .unwrap();
    }
    tx.commit().await.unwrap();
    who
}

/// A request that ended this many seconds ago; `helps`: the request and the step it was started by.
async fn request(db: &Db, who: &Who, ended: f64, private: bool, helps: Option<(Uuid, Uuid)>) -> Uuid {
    let (talk, run) = (Uuid::now_v7(), Uuid::now_v7());
    sqlx::query(
        "INSERT INTO conversations (id, tenant_id, workspace_id, user_id, agent_id, title, private)
         VALUES ($1, $2, $3, $4, $5, 'My secret plan', CASE WHEN $6 THEN 'blank' END)",
    )
    .bind(talk)
    .bind(who.tenant)
    .bind(who.home)
    .bind(who.user)
    .bind(who.agent)
    .bind(private)
    .execute(db.system())
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO runs (id, tenant_id, workspace_id, user_id, agent_id, conversation_id, trigger, status,
                           error_code, error_message, created_at, started_at, finished_at, parent_run_id, parent_step_id, depth)
         VALUES ($1, $2, $3, $4, $5, $6, 'user', 'failed', 'model_unavailable', 'My secret plan broke',
                 now() - make_interval(secs => $7 + 60), now() - make_interval(secs => $7 + 60),
                 now() - make_interval(secs => $7), $8, $9, CASE WHEN $8 IS NULL THEN 0 ELSE 1 END)",
    )
    .bind(run)
    .bind(who.tenant)
    .bind(who.home)
    .bind(who.user)
    .bind(who.agent)
    .bind(talk)
    .bind(ended)
    .bind(helps.map(|h| h.0))
    .bind(helps.map(|h| h.1))
    .execute(db.system())
    .await
    .unwrap();
    run
}

async fn step(db: &Db, who: &Who, run: Uuid, kind: &str, tool: Option<&str>, model: Option<&str>) -> Uuid {
    let id = Uuid::now_v7();
    sqlx::query(
        "INSERT INTO run_steps (id, tenant_id, run_id, kind, title, public_summary, tool, model, status, started_at, finished_at)
         SELECT $1, $2, r.id, $4, 'Reading my secret plan', 'My secret plan', $5, $6, 'succeeded',
                r.started_at + interval '1 second', r.finished_at FROM runs r WHERE r.id = $3",
    )
    .bind(id)
    .bind(who.tenant)
    .bind(run)
    .bind(kind)
    .bind(tool)
    .bind(model)
    .execute(db.system())
    .await
    .unwrap();
    id
}

/// What a model step used.
async fn used(db: &Db, who: &Who, run: Uuid, step: Uuid, cost: Option<i64>) {
    sqlx::query(
        "INSERT INTO usage_records (id, tenant_id, workspace_id, user_id, agent_id, run_id, step_id, model, tokens_in,
                                    tokens_out, cached_tokens, reasoning_tokens, cost_micros, currency, created_at)
         SELECT $1, $2, $3, $4, $5, r.id, $7, 'small-1', 1200, 300, 1000, 40, $8, 'USD', r.finished_at
           FROM runs r WHERE r.id = $6",
    )
    .bind(Uuid::now_v7())
    .bind(who.tenant)
    .bind(who.home)
    .bind(who.user)
    .bind(who.agent)
    .bind(run)
    .bind(step)
    .bind(cost)
    .execute(db.system())
    .await
    .unwrap();
}

/// As if it had been turned on two hours ago.
async fn on_since_a_while(db: &Db, cfg: &TracesConfig) {
    prepare(db, Some(cfg)).await.unwrap();
    sqlx::query("UPDATE trace_cursor SET finished_at = now() - interval '2 hours'")
        .execute(db.system())
        .await
        .unwrap();
}

#[tokio::test]
async fn what_a_request_did_is_sent_once_and_without_a_word_of_anyone() {
    let db = fresh_db().await;
    let (r, url) = receiver().await;
    let cfg = cfg(TracesService::Otlp, &url, "k-1");
    let who = ada(&db).await;
    on_since_a_while(&db, &cfg).await;

    let run = request(&db, &who, 100.0, false, None).await;
    let model = step(&db, &who, run, "model", None, Some("small-1")).await;
    used(&db, &who, run, model, Some(2_500)).await;
    // Two calls for one step, as when a service was tried twice.
    used(&db, &who, run, model, Some(500)).await;
    let tool = step(&db, &who, run, "tool", Some("web_read"), None).await;
    let odd = step(&db, &who, run, "tool", Some("my secret plan"), None).await;
    let helper = request(&db, &who, 90.0, false, Some((run, tool))).await;
    // Still in the minute when a neighbour may be on its way.
    let fresh = request(&db, &who, 1.0, false, None).await;

    assert!(!turn(&db, &cfg).await.unwrap());
    assert!(!turn(&db, &cfg).await.unwrap());
    assert_eq!(r.messages(), 1);
    let (headers, message) = r.got.lock().unwrap()[0].clone();
    assert_eq!(headers["authorization"], "k-1");
    let all = message.to_string();
    assert!(!all.to_lowercase().contains("secret plan"), "{all}");
    assert!(
        !all.contains("Ada") && !all.contains("ada@") && !all.contains("langfuse"),
        "{all}"
    );
    assert!(!all.contains(&fresh.simple().to_string()));

    let spans = r.spans();
    assert_eq!(spans.len(), 5);
    let of = |id: Uuid| {
        let end = id.simple().to_string()[16..].to_owned();
        spans
            .iter()
            .find(|s| s["spanId"] == end.as_str())
            .unwrap()
            .clone()
    };
    // One trace for a request and those that helped it.
    assert!(
        spans
            .iter()
            .all(|s| s["traceId"] == run.simple().to_string().as_str())
    );
    let root = of(run);
    assert_eq!(root["name"], "invoke_agent bragnan");
    assert!(root.get("parentSpanId").is_none());
    assert_eq!(root["status"]["code"], 2);
    assert_eq!(said(&root, "error.type"), "model_unavailable");
    assert_eq!(said(&root, "user.id"), who.user.to_string());

    let chat = of(model);
    assert_eq!(
        (chat["name"].as_str(), chat["kind"].as_u64()),
        (Some("chat small-1"), Some(3))
    );
    assert_eq!(chat["parentSpanId"], root["spanId"]);
    assert_eq!(said(&chat, "gen_ai.usage.input_tokens"), "2400");
    assert_eq!(said(&chat, "gen_ai.usage.cache_read.input_tokens"), "2000");
    assert_eq!(said(&chat, "gen_ai.usage.cost"), 0.003);
    let nanos = |k: &str| chat[k].as_str().unwrap().parse::<i128>().unwrap();
    assert_eq!(
        nanos("endTimeUnixNano") - nanos("startTimeUnixNano"),
        59_000_000_000
    );

    assert_eq!(of(tool)["name"], "execute_tool web_read");
    assert_eq!(of(odd)["name"], "execute_tool _OTHER");
    assert_eq!(of(helper)["parentSpanId"], of(tool)["spanId"]);
}

#[tokio::test]
async fn private_conversations_and_what_was_before_stay_here() {
    let db = fresh_db().await;
    let (r, url) = receiver().await;
    let cfg = cfg(TracesService::Langfuse, &url, "Bearer k");
    let who = ada(&db).await;
    let before = request(&db, &who, 60.0, false, None).await;
    prepare(&db, Some(&cfg)).await.unwrap();
    assert!(!turn(&db, &cfg).await.unwrap());
    assert_eq!(r.messages(), 0);

    on_since_a_while(&db, &cfg).await;
    let private = request(&db, &who, 50.0, true, None).await;
    let asked = step(&db, &who, private, "delegate", Some("delegate"), None).await;
    // What helps a private request is private too.
    request(&db, &who, 40.0, false, Some((private, asked))).await;
    turn(&db, &cfg).await.unwrap();
    let spans = r.spans();
    assert_eq!(spans.len(), 1);
    assert_eq!(spans[0]["traceId"], before.simple().to_string().as_str());
    assert_eq!(said(&spans[0], "langfuse.trace.name"), "bragnan user");
    assert_eq!(said(&spans[0], "langfuse.observation.level"), "ERROR");
    turn(&db, &cfg).await.unwrap();
    assert_eq!(r.messages(), 1);

    // Turned off, then on again: from then on.
    prepare(&db, None).await.unwrap();
    request(&db, &who, 20.0, false, None).await;
    prepare(&db, Some(&cfg)).await.unwrap();
    turn(&db, &cfg).await.unwrap();
    assert_eq!(r.messages(), 1);
}

#[tokio::test]
async fn many_requests_go_in_several_messages() {
    let db = fresh_db().await;
    let (r, url) = receiver().await;
    let cfg = cfg(TracesService::Otlp, &url, "k");
    let who = ada(&db).await;
    on_since_a_while(&db, &cfg).await;
    for n in 0..70 {
        request(&db, &who, 1000.0 - f64::from(n), false, None).await;
    }
    assert!(turn(&db, &cfg).await.unwrap());
    assert!(!turn(&db, &cfg).await.unwrap());
    let mut ids: Vec<String> = r.spans().iter().map(|s| s["spanId"].to_string()).collect();
    assert_eq!((r.messages(), ids.len()), (2, 70));
    ids.sort();
    ids.dedup();
    assert_eq!(ids.len(), 70);
}

#[tokio::test]
async fn a_tool_that_always_fails_is_given_up_and_nothing_is_lost_when_it_is_back() {
    let db = fresh_db().await;
    let (r, url) = receiver().await;
    let first = cfg(TracesService::Otlp, &url, "k-1");
    let who = ada(&db).await;
    on_since_a_while(&db, &first).await;
    request(&db, &who, 60.0, false, None).await;
    r.answer(StatusCode::SERVICE_UNAVAILABLE);
    for _ in 0..40 {
        turn(&db, &first).await.unwrap();
        // As if the wait were over; what was given up has none.
        sqlx::query("UPDATE tries SET next_at = now() WHERE next_at IS NOT NULL")
            .execute(db.system())
            .await
            .unwrap();
    }
    assert_eq!(r.messages(), 9);
    let stopped = tries::stopped(db.system()).await.unwrap();
    assert_eq!((stopped.len(), stopped[0].kind.as_str()), (1, "traces"));
    assert!(stopped[0].error.contains("503"), "{}", stopped[0].error);
    // A process that starts again changes nothing.
    prepare(&db, Some(&first)).await.unwrap();
    turn(&db, &first).await.unwrap();
    assert_eq!(r.messages(), 9);

    // Another key: tried again at once, and refused for good.
    let second = cfg(TracesService::Otlp, &url, "k-2");
    prepare(&db, Some(&second)).await.unwrap();
    assert!(tries::stopped(db.system()).await.unwrap().is_empty());
    r.answer(StatusCode::UNAUTHORIZED);
    for _ in 0..5 {
        turn(&db, &second).await.unwrap();
    }
    assert_eq!(r.messages(), 10);
    let why = &tries::stopped(db.system()).await.unwrap()[0].error;
    assert!(why.contains("401") && !why.contains("k-2"), "{why}");

    // The right one: what waited is sent.
    let third = cfg(TracesService::Otlp, &url, "k-3");
    prepare(&db, Some(&third)).await.unwrap();
    r.answer(StatusCode::OK);
    turn(&db, &third).await.unwrap();
    turn(&db, &third).await.unwrap();
    assert_eq!(r.messages(), 11);
    assert!(tries::stopped(db.system()).await.unwrap().is_empty());
}
