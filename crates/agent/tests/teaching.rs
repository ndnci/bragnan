#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Teaching a small model one task (ADR-0114, level 2): the examples, what is sent and when, the limits of
//! money, and a training that never starts twice. The services are stand-ins that answer as their
//! documentation says.

mod common;

use std::sync::{Arc, Mutex};

use axum::Router;
use axum::body::Bytes;
use axum::extract::{Request, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use bragnan_agent::memory::Embedders;
use bragnan_agent::teaching::services::Service;
use bragnan_agent::teaching::training::Follower;
use bragnan_agent::teaching::writing::Teacher;
use bragnan_agent::teaching::{self, ExampleChange, New, NewExample, SendTo, Status, Teaching};
use bragnan_core::config::{Mode, TeachingConfig, TogetherConfig, TuningServerConfig};
use bragnan_core::error::{Error, ErrorKind};
use bragnan_core::redact::Secret;
use bragnan_db::testing::fresh_db;
use bragnan_db::{Db, Scope, sqlx};
use serde_json::{Value, json};
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

const BASE: &str = "Qwen/Qwen3.5-9B";

/// What the stand-in was asked, and how it answers.
#[derive(Default)]
struct Desk {
    /// Method and path, the key, and the body.
    asked: Vec<(String, String, String)>,
    price: f64,
    /// The start of a training works and its answer is lost.
    lose_the_start: bool,
    /// Trainings started, by their file.
    started: Vec<String>,
    /// The state every training is in.
    state: &'static str,
    exported: bool,
    addons_off: bool,
}

type Shared = Arc<Mutex<Desk>>;

async fn answer(State(desk): State<Shared>, req: Request) -> Response {
    let line = format!("{} {}", req.method(), req.uri().path());
    let key = req
        .headers()
        .get("authorization")
        .and_then(|v| v.to_str().ok())
        .unwrap_or_default()
        .to_owned();
    let body: Bytes = axum::body::to_bytes(req.into_body(), 1 << 20).await.unwrap();
    let body = String::from_utf8_lossy(&body).into_owned();
    let mut d = desk.lock().unwrap();
    d.asked.push((line.clone(), key, body.clone()));
    let sent: Value = serde_json::from_str(&body).unwrap_or(Value::Null);
    let said = |v: Value| axum::Json(v).into_response();
    match line.as_str() {
        // Together AI.
        "POST /v1/files/upload" => said(json!({ "id": "file-1" })),
        "GET /v1/files/file-1" => said(json!({ "id": "file-1", "processing_status": "COMPLETED" })),
        "POST /v1/fine-tunes/estimate-price" => said(
            json!({ "estimation_available": true, "estimated_total_price": d.price,
                         "allowed_to_proceed": true, "user_limit": 100 }),
        ),
        "POST /v1/fine-tunes" => {
            d.started.push(sent["training_file"].as_str().unwrap().to_owned());
            if d.lose_the_start {
                return (StatusCode::BAD_GATEWAY, "").into_response();
            }
            said(json!({ "id": "ft-1", "status": "pending" }))
        }
        "GET /v1/fine-tunes" => {
            let all: Vec<Value> = d
                .started
                .iter()
                .map(|f| json!({ "id": "ft-1", "training_file": f }))
                .collect();
            said(json!({ "data": all }))
        }
        "GET /v1/fine-tunes/ft-1" => {
            said(json!({ "id": "ft-1", "status": d.state, "model_object_name": "ada/Qwen3.5-9B-replies" }))
        }
        "POST /v1/fine-tunes/ft-1/cancel" => said(json!({ "id": "ft-1", "status": "cancel_requested" })),
        // LocalAI.
        "POST /api/fine-tuning/datasets" if d.addons_off => (
            StatusCode::SERVICE_UNAVAILABLE,
            axum::Json(json!({ "error": "fine-tuning service is not available" })),
        )
            .into_response(),
        "POST /api/fine-tuning/datasets" => said(json!({ "path": "/data/datasets/1/examples.jsonl" })),
        "POST /api/fine-tuning/jobs" => (
            StatusCode::CREATED,
            axum::Json(json!({ "id": "job-1", "status": "queued", "message": "" })),
        )
            .into_response(),
        "GET /api/fine-tuning/jobs/job-1" => {
            let export = if d.exported { "completed" } else { "" };
            said(json!({ "id": "job-1", "status": d.state, "export_status": export,
                         "export_model_name": "replies" }))
        }
        "GET /api/fine-tuning/jobs/job-1/checkpoints" => said(json!({ "checkpoints": [
            { "path": "/out/checkpoint-20", "step": 20 }, { "path": "/out/checkpoint-10", "step": 10 },
        ] })),
        "POST /api/fine-tuning/jobs/job-1/export" => {
            d.exported = true;
            (
                StatusCode::ACCEPTED,
                axum::Json(json!({ "model_name": "replies" })),
            )
                .into_response()
        }
        _ => (
            StatusCode::NOT_FOUND,
            axum::Json(json!({ "error": "no such address" })),
        )
            .into_response(),
    }
}

/// A stand-in of both services, and the instance that uses it.
async fn service(price: f64) -> (Shared, Follower) {
    let desk: Shared = Arc::new(Mutex::new(Desk {
        price,
        state: "running",
        ..Desk::default()
    }));
    let app = Router::new().fallback(answer).with_state(desk.clone());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let config = TeachingConfig {
        together: Some(TogetherConfig {
            url: url.clone(),
            api_key: Secret::new("together-key".into()),
            monthly_usd: 10,
        }),
        localai: Some(TuningServerConfig {
            url,
            api_key: Some(Secret::new("localai-key".into())),
        }),
    };
    (desk, Follower { config })
}

fn asked(desk: &Shared, line: &str) -> Vec<(String, String)> {
    let d = desk.lock().unwrap();
    d.asked
        .iter()
        .filter(|(l, ..)| l == line)
        .map(|(_, key, body)| (key.clone(), body.clone()))
        .collect()
}

fn teacher() -> Teacher {
    Teacher {
        envelope: common::env(),
        mode: Mode::Test,
        embedders: Embedders::new(
            common::env(),
            Mode::Test,
            std::env::temp_dir().join("bragnan-none"),
        ),
        reliability: bragnan_agent::reliability::Reliability::NONE,
    }
}

async fn ada(db: &Db) -> Scope {
    common::seed(db, Uuid::now_v7(), "ada@example.test", false).await
}

fn new(task: &str, examples: i32) -> New {
    New {
        name: "Replies to customers".into(),
        task: task.into(),
        examples: Some(examples),
    }
}

fn pair(i: usize) -> NewExample {
    NewExample {
        question: format!("Where is order {i}?"),
        answer: format!("Order {i} left yesterday."),
    }
}

/// Runs `f` in a transaction of this person.
macro_rules! tx {
    ($db:expr, $me:expr, |$tx:ident| $f:expr) => {{
        let mut $tx = $db.scoped($me).await.unwrap();
        let r = $f.await;
        $tx.commit().await.unwrap();
        r
    }};
}

async fn now(db: &Db, me: Scope, id: Uuid) -> Teaching {
    tx!(db, me, |tx| teaching::get(&mut tx, id)).unwrap()
}

/// One whose ten examples the person wrote.
async fn prepared(db: &Db, me: Scope) -> Uuid {
    let id = teaching::start(db, me, &new("Answer politely.", 10))
        .await
        .unwrap()
        .id;
    tx!(db, me, |tx| teaching::stop(&mut tx, me, id)).unwrap();
    for i in 0..10 {
        tx!(db, me, |tx| teaching::add(&mut tx, me, id, &pair(i))).unwrap();
    }
    id
}

fn to(service: Service, limit_usd: Option<u32>) -> SendTo {
    SendTo {
        service,
        base_model: BASE.into(),
        limit_usd,
    }
}

async fn send(db: &Db, me: Scope, f: &Follower, id: Uuid, to: &SendTo) -> Result<Teaching, Error> {
    let mut tx = db.scoped(me).await.unwrap();
    let r = teaching::send(&mut tx, me, &f.config, id, to).await;
    if r.is_ok() {
        tx.commit().await.unwrap();
    }
    r
}

async fn follow(db: &Db, me: Scope, f: &Follower, id: Uuid, times: usize) -> Teaching {
    for _ in 0..times {
        f.follow(db, me, id).await.unwrap();
    }
    now(db, me, id).await
}

async fn spent(db: &Db, me: Scope) -> i64 {
    tx!(db, me, |tx| async {
        sqlx::query_scalar::<_, i64>("SELECT teachings_spent()")
            .fetch_one(&mut *tx)
            .await
            .unwrap()
    })
}

fn field(e: Error) -> (String, String) {
    assert_eq!(e.kind, ErrorKind::Validation, "{e:?}");
    (e.fields[0].field.to_string(), e.fields[0].code.to_string())
}

#[tokio::test]
async fn the_model_writes_examples_until_it_finds_nothing_new() {
    let db = fresh_db().await;
    let me = ada(&db).await;
    let cancel = CancellationToken::new();
    let all: Vec<Value> = (0..12)
        .map(|i| json!({ "question": pair(i).question, "answer": pair(i).answer }))
        .collect();
    let task = format!(
        "Answer politely. [[tool:save_examples {}]]",
        json!({ "examples": all })
    );
    let t = teaching::start(&db, me, &new(&task, 10)).await.unwrap();
    assert_eq!((t.status, t.examples), (Status::Writing, 0));
    // One at a time.
    let second = teaching::start(&db, me, &new("Something else.", 10)).await;
    assert_eq!(second.unwrap_err().kind, ErrorKind::Conflict);

    teacher().write(&db, me, t.id, &cancel).await.unwrap();
    let t = now(&db, me, t.id).await;
    // No more than what was asked, however many it gives.
    assert_eq!(
        (t.status, t.examples, t.kept, t.error.as_deref()),
        (Status::Review, 10, 10, None)
    );
    assert_eq!(t.teacher.as_deref(), Some("bragnan-offline-echo"));
    let (title, link): (String, Value) = sqlx::query_as("SELECT title, subject->'kind' FROM notifications")
        .fetch_one(db.system())
        .await
        .unwrap();
    assert_eq!(
        (title.as_str(), link),
        ("Examples to read: Replies to customers", json!("teaching"))
    );
    let requests: Vec<(String, bool)> = sqlx::query_as(
        "SELECT r.trigger, c.archived_at IS NOT NULL FROM runs r JOIN conversations c ON c.id = r.conversation_id",
    )
    .fetch_all(db.system())
    .await
    .unwrap();
    assert_eq!(requests, [("teaching".to_owned(), true)]);

    // It only gives the same ones again: that is said, and nothing is lost.
    tx!(db, me, |tx| teaching::write_more(&mut tx, me, t.id, 5)).unwrap();
    teacher().write(&db, me, t.id, &cancel).await.unwrap();
    let t = now(&db, me, t.id).await;
    assert_eq!(
        (t.status, t.examples, t.error.as_deref()),
        (Status::Review, 10, Some("few"))
    );
}

#[tokio::test]
async fn a_model_that_writes_nothing_is_said_and_can_be_asked_again() {
    let db = fresh_db().await;
    let me = ada(&db).await;
    let t = teaching::start(&db, me, &new("Answer politely.", 10))
        .await
        .unwrap();
    teacher()
        .write(&db, me, t.id, &CancellationToken::new())
        .await
        .unwrap();
    let t = now(&db, me, t.id).await;
    assert_eq!((t.status, t.error.as_deref()), (Status::Failed, Some("few")));
    let t = tx!(db, me, |tx| teaching::write_more(&mut tx, me, t.id, 20)).unwrap();
    assert_eq!((t.status, t.wanted, t.error), (Status::Writing, 20, None));
}

#[tokio::test]
async fn the_person_corrects_leaves_out_and_sends_what_is_kept() {
    let db = fresh_db().await;
    let me = ada(&db).await;
    let (desk, f) = service(5.2).await;
    let id = prepared(&db, me).await;
    let list = tx!(db, me, |tx| teaching::examples(&mut tx, id)).unwrap();
    let out = ExampleChange {
        kept: Some(false),
        ..Default::default()
    };
    tx!(db, me, |tx| teaching::change(&mut tx, id, list[0].id, &out)).unwrap();
    let e = send(&db, me, &f, id, &to(Service::Together, Some(6))).await;
    assert_eq!(field(e.unwrap_err()), ("examples".into(), "too_few".into()));
    let e = tx!(db, me, |tx| teaching::add(&mut tx, me, id, &pair(3)));
    assert_eq!(field(e.unwrap_err()), ("question".into(), "taken".into()));
    tx!(db, me, |tx| teaching::add(&mut tx, me, id, &pair(20))).unwrap();
    let better = ExampleChange {
        answer: Some("It left on Monday.".into()),
        ..Default::default()
    };
    tx!(db, me, |tx| teaching::change(&mut tx, id, list[1].id, &better)).unwrap();

    // What a service would refuse, or bill without a limit, is refused here.
    for (wrong, why) in [
        (to(Service::Together, None), ("limit_usd", "required")),
        (to(Service::Together, Some(3)), ("limit_usd", "out_of_range")),
        (
            SendTo {
                base_model: "someone/else".into(),
                ..to(Service::Together, Some(6))
            },
            ("base_model", "invalid"),
        ),
    ] {
        let e = field(send(&db, me, &f, id, &wrong).await.unwrap_err());
        assert_eq!((e.0.as_str(), e.1.as_str()), why);
    }
    assert!(desk.lock().unwrap().asked.is_empty(), "nothing left before");

    // The price is above the limit: it is shown, and nothing starts.
    send(&db, me, &f, id, &to(Service::Together, Some(5)))
        .await
        .unwrap();
    let t = follow(&db, me, &f, id, 2).await;
    assert_eq!(
        (t.status, t.error.as_deref(), t.price_micros),
        (Status::Failed, Some("too_dear"), Some(5_200_000))
    );
    assert!(desk.lock().unwrap().started.is_empty());
    assert_eq!(spent(&db, me).await, 0);

    // With another limit, it goes to the end.
    send(&db, me, &f, id, &to(Service::Together, Some(6)))
        .await
        .unwrap();
    let e = tx!(db, me, |tx| teaching::add(&mut tx, me, id, &pair(30)));
    assert_eq!(e.unwrap_err().kind, ErrorKind::Conflict, "it is on its way");
    let t = follow(&db, me, &f, id, 3).await;
    assert_eq!((t.status, t.model), (Status::Training, None));
    desk.lock().unwrap().state = "completed";
    let t = follow(&db, me, &f, id, 1).await;
    assert_eq!(
        (t.status, t.model.as_deref()),
        (Status::Ready, Some("ada/Qwen3.5-9B-replies"))
    );
    assert_eq!(spent(&db, me).await, 5_200_000);

    let (key, body) = asked(&desk, "POST /v1/files/upload").pop().unwrap();
    assert_eq!(key, "Bearer together-key");
    let lines: Vec<Value> = body
        .lines()
        .filter(|l| l.starts_with('{'))
        .map(|l| serde_json::from_str(l).unwrap())
        .collect();
    assert_eq!(lines.len(), 10, "only what is kept");
    assert_eq!(
        lines[0]["messages"],
        json!([
            { "role": "system", "content": "Answer politely." },
            { "role": "user", "content": "Where is order 1?" },
            { "role": "assistant", "content": "It left on Monday." },
        ])
    );
    let start: Value = serde_json::from_str(&asked(&desk, "POST /v1/fine-tunes")[0].1).unwrap();
    assert_eq!(
        (&start["model"], &start["training_type"]["type"]),
        (&json!(BASE), &json!("Lora"))
    );
    assert!(
        start["suffix"]
            .as_str()
            .unwrap()
            .starts_with("replies-to-customers-")
    );

    // Everyone's trainings together stay under the limit of the instance, even once deleted.
    tx!(db, me, |tx| teaching::delete(&mut tx, id)).unwrap();
    let bob = common::seed(&db, me.tenant_id, "bob@example.test", false).await;
    let id = prepared(&db, bob).await;
    send(&db, bob, &f, id, &to(Service::Together, Some(6)))
        .await
        .unwrap();
    let t = follow(&db, bob, &f, id, 2).await;
    assert_eq!(
        (t.status, t.error.as_deref()),
        (Status::Failed, Some("month_full"))
    );
    assert_eq!(desk.lock().unwrap().started.len(), 1);
}

#[tokio::test]
async fn a_start_whose_answer_is_lost_is_found_again_and_never_paid_twice() {
    let db = fresh_db().await;
    let me = ada(&db).await;
    let (desk, f) = service(1.0).await;
    desk.lock().unwrap().lose_the_start = true;
    let id = prepared(&db, me).await;
    send(&db, me, &f, id, &to(Service::Together, Some(4)))
        .await
        .unwrap();
    let t = follow(&db, me, &f, id, 2).await;
    // The service charges four dollars at least, whatever it announces.
    assert_eq!((t.status, t.price_micros), (Status::Sending, Some(4_000_000)));
    let t = follow(&db, me, &f, id, 3).await;
    assert_eq!(t.status, Status::Training);
    assert_eq!(desk.lock().unwrap().started.len(), 1);
    assert_eq!(spent(&db, me).await, 4_000_000);
}

#[tokio::test]
async fn what_is_stopped_here_is_stopped_at_the_service() {
    let db = fresh_db().await;
    let me = ada(&db).await;
    let (desk, f) = service(4.0).await;
    let id = prepared(&db, me).await;
    // Stopped before anything started: there is nothing to stop there.
    send(&db, me, &f, id, &to(Service::Together, Some(4)))
        .await
        .unwrap();
    follow(&db, me, &f, id, 1).await;
    tx!(db, me, |tx| teaching::stop(&mut tx, me, id)).unwrap();
    let t = follow(&db, me, &f, id, 2).await;
    assert_eq!(t.status, Status::Stopped);
    assert!(desk.lock().unwrap().started.is_empty());

    send(&db, me, &f, id, &to(Service::Together, Some(4)))
        .await
        .unwrap();
    follow(&db, me, &f, id, 2).await;
    tx!(db, me, |tx| teaching::stop(&mut tx, me, id)).unwrap();
    // Until then, it is neither deleted nor sent again.
    let mut tx = db.scoped(me).await.unwrap();
    let e = teaching::delete(&mut tx, id).await.unwrap_err();
    assert_eq!(e.kind, ErrorKind::Conflict);
    drop(tx);
    let again = send(&db, me, &f, id, &to(Service::Together, Some(4))).await;
    assert_eq!(again.unwrap_err().kind, ErrorKind::Conflict);
    follow(&db, me, &f, id, 1).await;
    assert_eq!(asked(&desk, "POST /v1/fine-tunes/ft-1/cancel").len(), 1);
    tx!(db, me, |tx| teaching::delete(&mut tx, id)).unwrap();
}

#[tokio::test]
async fn a_localai_trains_then_makes_the_model_it_serves() {
    let db = fresh_db().await;
    let me = ada(&db).await;
    let (desk, f) = service(0.0).await;
    desk.lock().unwrap().addons_off = true;
    let id = prepared(&db, me).await;
    let there = SendTo {
        base_model: "someone/small-model".into(),
        ..to(Service::Localai, None)
    };
    send(&db, me, &f, id, &there).await.unwrap();
    let t = follow(&db, me, &f, id, 1).await;
    assert_eq!(
        (t.error.as_deref(), t.error_detail.as_deref()),
        (Some("no_addons"), Some("fine-tuning service is not available"))
    );

    desk.lock().unwrap().addons_off = false;
    send(&db, me, &f, id, &there).await.unwrap();
    let t = follow(&db, me, &f, id, 3).await;
    assert_eq!(
        (t.status, t.price_micros, t.limit_micros),
        (Status::Training, None, None)
    );
    desk.lock().unwrap().state = "completed";
    let t = follow(&db, me, &f, id, 1).await;
    assert_eq!((t.status, t.progress), (Status::Training, Some(90)));
    let t = follow(&db, me, &f, id, 1).await;
    assert_eq!((t.status, t.model.as_deref()), (Status::Ready, Some("replies")));

    let (key, body) = asked(&desk, "POST /api/fine-tuning/jobs/job-1/export")
        .pop()
        .unwrap();
    assert_eq!(key, "Bearer localai-key");
    let export: Value = serde_json::from_str(&body).unwrap();
    // The last state of the training, whatever the order it is given in.
    assert_eq!(export["checkpoint_path"], "/out/checkpoint-20");
    let (_, body) = asked(&desk, "POST /api/fine-tuning/datasets").pop().unwrap();
    assert!(
        body.contains(r#""instruction":"Answer politely.""#) || body.contains("Answer politely."),
        "{body}"
    );
    assert_eq!(spent(&db, me).await, 0);
}

#[tokio::test]
async fn nobody_sees_the_examples_of_someone_else() {
    let db = fresh_db().await;
    let me = ada(&db).await;
    let id = prepared(&db, me).await;
    let bob = common::seed(&db, me.tenant_id, "bob@example.test", true).await;
    let mut tx = db.scoped(bob).await.unwrap();
    assert!(teaching::list(&mut tx).await.unwrap().is_empty());
    assert!(teaching::examples(&mut tx, id).await.unwrap().is_empty());
    assert_eq!(
        teaching::get(&mut tx, id).await.unwrap_err().kind,
        ErrorKind::NotFound
    );
}
