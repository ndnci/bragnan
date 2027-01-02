//! What is on or off on an instance, in one list (ADR-0157), and the first feature with a switch of its own: the
//! address that speaks like OpenAI's.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use axum::{Router, body::Body};
use bragnan_agent::{executor::execute, memory::Embedders, runs::RunJob, tools::Registry};
use bragnan_api::{AppState, live::Live};
use bragnan_core::config::Mode;
use bragnan_db::testing::fresh_db;
use bragnan_db::{Db, sqlx};
use bragnan_identity::bootstrap::{self, BootstrapState};
use bragnan_settings::Environment;
use bragnan_vault::{Envelope, Keyring};
use http::{Request, StatusCode, header};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use tokio_util::sync::CancellationToken;
use tower::ServiceExt;
use uuid::Uuid;

const PASSWORD: &str = "correct horse battery staple";
const LIST: &str = "/api/v1/admin/features";
const CHAT: &str = "/api/v1/openai/chat/completions";
const MODELS: &str = "/api/v1/openai/models";

fn envelope() -> Envelope {
    Envelope::new(Arc::new(Keyring::from_key(1, [8u8; 32])))
}

async fn server(db: &Db, extra: &[(&str, &str)]) -> Arc<Live> {
    let mut vars: HashMap<String, String> = HashMap::from([
        ("BRAGNAN_MODE".into(), "test".into()),
        ("BRAGNAN_PUBLIC_URL".into(), "http://localhost:3000".into()),
        ("DATABASE_URL".into(), "postgres://unused".into()),
    ]);
    vars.extend(extra.iter().map(|(k, v)| ((*k).into(), (*v).into())));
    let environment = Environment::new(move |k| vars.get(k).cloned());
    let cfg = environment.load(db.system(), &envelope()).await.expect("config");
    Live::new(AppState {
        environment,
        ..AppState::new(cfg, db.clone(), envelope())
    })
}

/// Who asks: the browser of a person, or a program with their token.
enum Who {
    Browser { session: String, csrf: String },
    Program(String),
}

async fn ask(app: &Router, who: &Who, method: &str, uri: &str, body: Value) -> (StatusCode, String) {
    let req = Request::builder()
        .method(method)
        .uri(uri)
        .header(header::CONTENT_TYPE, "application/json");
    let req = match who {
        Who::Browser { session, csrf } => req
            .header(
                header::COOKIE,
                format!("bragnan_session={session}; bragnan_csrf={csrf}"),
            )
            .header("x-csrf-token", csrf),
        Who::Program(token) => req.header(header::AUTHORIZATION, format!("Bearer {token}")),
    };
    let body = if body.is_null() {
        Body::empty()
    } else {
        Body::from(body.to_string())
    };
    let res = app
        .clone()
        .oneshot(req.body(body).unwrap())
        .await
        .expect("response");
    let status = res.status();
    let bytes = res.into_body().collect().await.expect("body").to_bytes();
    (status, String::from_utf8(bytes.to_vec()).unwrap())
}

async fn read(app: &Router, who: &Who, method: &str, uri: &str, body: Value) -> (StatusCode, Value) {
    let (status, text) = ask(app, who, method, uri, body).await;
    (status, serde_json::from_str(&text).unwrap_or_default())
}

async fn turn(app: &Router, who: &Who, id: &str, on: bool) -> (StatusCode, Value) {
    read(app, who, "PUT", &format!("{LIST}/{id}"), json!({ "on": on })).await
}

async fn administrator(app: &Router, db: &Db) -> Who {
    let BootstrapState::Issued { token, .. } = bootstrap::ensure_token(db, time::Duration::minutes(5))
        .await
        .unwrap()
    else {
        panic!("token expected");
    };
    let body = json!({ "token": token.expose(), "email": "ada@example.test", "password": PASSWORD,
                       "display_name": "Ada", "locale": "en", "timezone": "UTC" });
    let req = Request::post("/api/v1/setup/bootstrap")
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(body.to_string()))
        .unwrap();
    let res = app.clone().oneshot(req).await.unwrap();
    let get = |name: &str| {
        res.headers()
            .get_all(header::SET_COOKIE)
            .iter()
            .filter_map(|v| v.to_str().ok()?.split(';').next()?.split_once('='))
            .find(|(n, v)| *n == name && !v.is_empty())
            .map(|(_, v)| v.to_owned())
            .unwrap()
    };
    Who::Browser {
        session: get("bragnan_session"),
        csrf: get("bragnan_csrf"),
    }
}

async fn program(app: &Router, who: &Who) -> Who {
    let asked = json!({ "name": "Editor", "access": "full", "expires_in_days": 7, "password": PASSWORD });
    let (s, made) = read(app, who, "POST", "/api/v1/me/tokens", asked).await;
    assert_eq!(s, StatusCode::CREATED, "{made}");
    Who::Program(made["token"].as_str().unwrap().to_owned())
}

fn one<'a>(all: &'a Value, id: &str) -> &'a Value {
    all.as_array().unwrap().iter().find(|f| f["id"] == id).unwrap()
}

/// Answers the requests as they come, with the model of the tests.
fn worker(db: &Db) -> tokio::task::JoinHandle<()> {
    let db = db.clone();
    tokio::spawn(async move {
        let nowhere = std::env::temp_dir().join("bragnan-no-models");
        let embedders = Embedders::new(envelope(), Mode::Test, nowhere);
        loop {
            let next: Option<(Uuid, Uuid, Uuid)> =
                sqlx::query_as("SELECT id, tenant_id, user_id FROM runs WHERE status = 'queued' LIMIT 1")
                    .fetch_optional(db.system())
                    .await
                    .unwrap();
            let Some((run_id, tenant_id, user_id)) = next else {
                tokio::time::sleep(Duration::from_millis(50)).await;
                continue;
            };
            sqlx::query(
                "UPDATE jobs SET status = 'running', locked_by = 'test',
                        lease_expires_at = now() + interval '5 minutes'
                  WHERE kind = 'agent.run' AND status = 'queued'",
            )
            .execute(db.system())
            .await
            .unwrap();
            let job = RunJob {
                run_id,
                tenant_id,
                user_id,
            };
            let stop = CancellationToken::new();
            execute(
                &db,
                &envelope(),
                Mode::Test,
                &Registry::builtin(),
                &embedders,
                &job,
                &stop,
            )
            .await
            .unwrap();
        }
    })
}

#[tokio::test]
async fn one_list_says_what_is_on_and_moves_the_switch_of_each() {
    let db = fresh_db().await;
    let live = server(&db, &[]).await;
    let app = live.service();
    let ada = administrator(&app, &db).await;

    let (s, all) = read(&app, &ada, "GET", LIST, Value::Null).await;
    assert_eq!(s, StatusCode::OK, "{all}");
    assert_eq!(one(&all, "wake_phrase")["on"], true, "it already had its switch");
    let api = one(&all, "openai_api");
    assert_eq!((&api["on"], &api["sensitive"]), (&json!(false), &json!(true)));
    assert_eq!(one(&all, "browser")["fixed"], "no_sandbox");
    assert_eq!(one(&all, "web_search")["fixed"], "elsewhere");

    // The switch is the one of the setting: its own screen sees the change.
    let (s, all) = turn(&app, &ada, "wake_phrase", false).await;
    assert_eq!(
        (s, &one(&all, "wake_phrase")["on"]),
        (StatusCode::OK, &json!(false))
    );
    let (_, settings) = read(&app, &ada, "GET", "/api/v1/admin/settings", Value::Null).await;
    let wake = settings["groups"]
        .as_array()
        .unwrap()
        .iter()
        .flat_map(|g| g["settings"].as_array().unwrap())
        .find(|s| s["id"] == "wake_phrase")
        .unwrap();
    assert_eq!(wake["fields"][0]["value"], "off", "{wake}");

    // What has no switch, or lacks what it needs, is not moved from here.
    for id in ["web_search", "browser"] {
        assert_eq!(turn(&app, &ada, id, true).await.0, StatusCode::CONFLICT, "{id}");
    }
    let (s, _) = turn(&app, &ada, "teleport", true).await;
    assert_eq!(s, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn the_environment_of_the_server_decides_first() {
    let db = fresh_db().await;
    let live = server(&db, &[("BRAGNAN_FEATURE_OPENAI_API", "on")]).await;
    let app = live.service();
    let ada = administrator(&app, &db).await;
    let (_, all) = read(&app, &ada, "GET", LIST, Value::Null).await;
    let api = one(&all, "openai_api");
    assert_eq!((&api["on"], &api["fixed"]), (&json!(true), &json!("server")));
    let (s, _) = turn(&app, &ada, "openai_api", false).await;
    assert_eq!(s, StatusCode::CONFLICT);
}

#[tokio::test]
async fn a_program_made_for_a_model_talks_to_the_assistant() {
    let db = fresh_db().await;
    let live = server(&db, &[]).await;
    let app = live.service();
    let ada = administrator(&app, &db).await;
    let editor = program(&app, &ada).await;

    // Off until an administrator turns it on, said the way these programs read errors.
    let (s, off) = read(&app, &editor, "GET", MODELS, Value::Null).await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    assert_eq!(off["error"]["code"], "feature_off");
    let (s, all) = turn(&app, &ada, "openai_api", true).await;
    assert_eq!(
        (s, &one(&all, "openai_api")["on"]),
        (StatusCode::OK, &json!(true))
    );
    let (s, models) = read(&app, &editor, "GET", MODELS, Value::Null).await;
    assert_eq!((s, &models["data"][0]["id"]), (StatusCode::OK, &json!("bragnan")));

    // Nobody without a token, and nothing Bragnan would only pretend to do.
    let stranger = Who::Program("bgk_nothing".into());
    let (s, refused) = read(&app, &stranger, "GET", MODELS, Value::Null).await;
    assert_eq!(s, StatusCode::UNAUTHORIZED);
    assert!(refused["error"]["message"].is_string(), "{refused}");
    let user = |text: &str| json!({ "role": "user", "content": text });
    let hi = user("Hi");
    let picture = json!([{ "type": "image_url", "image_url": { "url": "data:," } }]);
    let drawn = json!({ "role": "user", "content": picture });
    let function = json!({ "type": "function" });
    let wrong = [
        (
            json!({ "model": "another", "messages": [hi] }),
            StatusCode::NOT_FOUND,
        ),
        (
            json!({ "model": "bragnan", "messages": [] }),
            StatusCode::BAD_REQUEST,
        ),
        (
            json!({ "model": "bragnan", "messages": [hi], "tools": [function] }),
            StatusCode::BAD_REQUEST,
        ),
        (
            json!({ "model": "bragnan", "messages": [drawn] }),
            StatusCode::BAD_REQUEST,
        ),
    ];
    for (body, status) in wrong {
        let (s, said) = read(&app, &editor, "POST", CHAT, body).await;
        assert_eq!(s, status, "{said}");
    }

    let working = worker(&db);
    let system = json!({ "role": "system", "content": "You are in an editor." });
    let hello = user("Say hello to the editor");
    let first = json!({ "model": "bragnan", "messages": [system, hello] });
    let (s, said) = read(&app, &editor, "POST", CHAT, first).await;
    assert_eq!(s, StatusCode::OK, "{said}");
    let choice = &said["choices"][0];
    assert_eq!(choice["finish_reason"], "stop");
    let answer = choice["message"]["content"].as_str().unwrap();
    assert!(!answer.is_empty());

    // The program sends everything again: it goes on in the same conversation, and the pieces make the answer.
    let answered = json!({ "role": "assistant", "content": answer });
    let more = json!({ "model": "bragnan", "stream": true, "stream_options": { "include_usage": true },
                       "messages": [system, hello, answered, user("And once more")] });
    let (s, stream) = ask(&app, &editor, "POST", CHAT, more).await;
    assert_eq!(s, StatusCode::OK, "{stream}");
    let events: Vec<&str> = stream.lines().filter_map(|l| l.strip_prefix("data: ")).collect();
    assert_eq!(events.last(), Some(&"[DONE]"), "{stream}");
    let pieces: Vec<Value> = events[..events.len() - 1]
        .iter()
        .map(|e| serde_json::from_str(e).unwrap())
        .collect();
    let written: String = pieces
        .iter()
        .filter_map(|p| p["choices"][0]["delta"]["content"].as_str())
        .collect();
    assert!(!written.trim().is_empty(), "{stream}");
    let last = pieces.last().unwrap();
    assert!(last["usage"]["total_tokens"].is_number(), "{stream}");
    working.abort();

    let asked: Vec<(Uuid, String)> = sqlx::query_as(
        "SELECT conversation_id, content FROM messages WHERE role = 'user' ORDER BY created_at",
    )
    .fetch_all(db.system())
    .await
    .unwrap();
    assert_eq!(asked.len(), 2, "{asked:?}");
    assert_eq!(asked[0].0, asked[1].0, "the same conversation");
    assert!(asked[0].1.contains("You are in an editor."), "told once");
    assert_eq!(asked[1].1, "And once more");
}

#[tokio::test]
async fn an_answer_is_shared_by_link_unless_it_is_off() {
    let db = fresh_db().await;
    let live = server(&db, &[]).await;
    let app = live.service();
    let ada = administrator(&app, &db).await;
    let (_, me) = read(&app, &ada, "GET", "/api/v1/me", Value::Null).await;
    let on = me["features"].as_array().unwrap();
    assert!(on.contains(&json!("answer_links")), "{me}");

    let (s, made) = read(&app, &ada, "POST", "/api/v1/runs", json!({ "text": "Say hello" })).await;
    assert!(s.is_success(), "{made}");
    let run = made["run"]["id"].as_str().unwrap().to_owned();
    let working = worker(&db);
    let links = format!("/api/v1/runs/{run}/links");
    let wanted = json!({ "whole": true, "expires_in_hours": 24 });
    let shared = loop {
        let (s, said) = read(&app, &ada, "POST", &links, wanted.clone()).await;
        if s == StatusCode::CREATED {
            break said;
        }
        assert_eq!(s, StatusCode::CONFLICT, "not answered yet: {said}");
        tokio::time::sleep(Duration::from_millis(100)).await;
    };
    working.abort();
    let url = shared["url"].as_str().unwrap();
    let token = url.strip_prefix("http://localhost:3000/shared#").unwrap();

    // Anyone who has it, without an account.
    let anyone = Who::Program(String::new());
    let open = || {
        read(
            &app,
            &anyone,
            "POST",
            "/api/v1/shared/answer",
            json!({ "token": token }),
        )
    };
    let (s, shown) = open().await;
    assert_eq!(s, StatusCode::OK, "{shown}");
    assert_eq!(shown["exchanges"][0]["question"], "Say hello");
    assert!(shown.get("run_id").is_none(), "nothing leads to the account");
    let (_, mine) = read(
        &app,
        &ada,
        "GET",
        &format!("/api/v1/me/answer-links?run={run}"),
        Value::Null,
    )
    .await;
    assert_eq!(mine[0]["opened"], 1, "{mine}");
    assert!(!mine.to_string().contains(token), "the token is given once");

    // Off, no link opens, and none is made; on again, it still opens.
    turn(&app, &ada, "answer_links", false).await;
    assert_eq!(open().await.0, StatusCode::NOT_FOUND);
    let (s, _) = read(&app, &ada, "POST", &links, wanted).await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    turn(&app, &ada, "answer_links", true).await;
    assert_eq!(open().await.0, StatusCode::OK);
    let one = format!("/api/v1/me/answer-links/{}", mine[0]["id"].as_str().unwrap());
    let (s, _) = read(&app, &ada, "DELETE", &one, Value::Null).await;
    assert_eq!(s, StatusCode::NO_CONTENT);
    assert_eq!(open().await.0, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn a_morning_brief_is_set_up_by_its_person_unless_it_is_off() {
    let db = fresh_db().await;
    let live = server(&db, &[]).await;
    let app = live.service();
    let ada = administrator(&app, &db).await;
    let path = "/api/v1/me/brief";
    let (_, none) = read(&app, &ada, "GET", path, Value::Null).await;
    assert_eq!(none["brief"], Value::Null);
    let wanted = json!({ "time": "07:30", "days": ["MO", "SU"], "reads": ["tasks"], "words": null });
    let (s, made) = read(&app, &ada, "PUT", path, wanted.clone()).await;
    assert_eq!(s, StatusCode::OK, "{made}");
    assert_eq!((&made["on"], &made["days"]), (&json!(true), &json!(["MO", "SU"])));
    let (s, said) = read(
        &app,
        &ada,
        "PUT",
        path,
        json!({ "time": "soon", "days": [], "reads": [] }),
    )
    .await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY, "{said}");

    // Off, it can be read and removed, not set.
    turn(&app, &ada, "morning_brief", false).await;
    let (s, _) = read(&app, &ada, "PUT", path, wanted).await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    let (_, still) = read(&app, &ada, "GET", path, Value::Null).await;
    assert_eq!(still["brief"]["time"], "07:30");
    let (s, _) = read(&app, &ada, "DELETE", path, Value::Null).await;
    assert_eq!(s, StatusCode::NO_CONTENT);
}

#[tokio::test]
async fn a_text_of_a_page_is_kept_up_to_date_under_a_cap_unless_it_is_off() {
    let db = fresh_db().await;
    let live = server(&db, &[]).await;
    let app = live.service();
    let ada = administrator(&app, &db).await;
    let path = "/api/v1/kept-texts";
    let wanted = json!({ "asks": "What is on in town", "hours": 6, "monthly_budget_micros": 1_000_000 });
    let mut free = wanted.clone();
    free["monthly_budget_micros"] = json!(0);
    let (s, said) = read(&app, &ada, "POST", path, free).await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY, "{said}");

    let (s, made) = read(&app, &ada, "POST", path, wanted.clone()).await;
    assert_eq!(s, StatusCode::CREATED, "{made}");
    assert_eq!(
        (
            &made["text"]["own"],
            &made["text"]["hours"],
            &made["text"]["writing"]
        ),
        (&json!(true), &json!(6), &json!(true)),
        "{made}"
    );
    assert!(made["currency"].is_string());
    let id = made["text"]["automation_id"].as_str().unwrap();
    let one = format!("{path}/{id}");
    let mut daily = json!({ "asks": "What is on in town", "time": "07:30", "days": ["MO"],
                            "monthly_budget_micros": 2_000_000 });
    let (s, now) = read(&app, &ada, "PUT", &one, daily.clone()).await;
    assert_eq!(
        (s, &now["text"]["time"]),
        (StatusCode::OK, &json!("07:30")),
        "{now}"
    );
    daily["days"] = json!([]);
    let (s, _) = read(&app, &ada, "PUT", &one, daily).await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);
    // What is asked in it is changed on its page, not where automations are.
    let (_, all) = read(&app, &ada, "GET", "/api/v1/automations", Value::Null).await;
    assert_eq!(all[0]["purpose"], "page", "{all}");

    turn(&app, &ada, "kept_texts", false).await;
    for (method, uri, body) in [("GET", one.as_str(), Value::Null), ("POST", path, wanted)] {
        let (s, _) = read(&app, &ada, method, uri, body).await;
        assert_eq!(s, StatusCode::FORBIDDEN, "{method}");
    }
}

#[tokio::test]
async fn a_task_left_to_the_assistant_waits_for_it_unless_it_is_off() {
    let db = fresh_db().await;
    let live = server(&db, &[]).await;
    let app = live.service();
    let ada = administrator(&app, &db).await;
    let new = |title: &str| json!({ "title": title, "assignee_agent": true });
    let (s, task) = read(&app, &ada, "POST", "/api/v1/tasks", new("Compare the offers")).await;
    assert_eq!(
        (s, &task["work"]),
        (StatusCode::CREATED, &json!("waiting")),
        "{task}"
    );
    let work = format!("/api/v1/tasks/{}/work", task["id"].as_str().unwrap());
    let (_, detail) = read(&app, &ada, "GET", work.trim_end_matches("/work"), Value::Null).await;
    assert_eq!(detail["alone"]["start_on"], "soon");
    let (s, stopped) = read(&app, &ada, "DELETE", &work, Value::Null).await;
    assert_eq!((s, &stopped["work"]), (StatusCode::OK, &json!("stopped")));
    // Without a day, there is none to wait for.
    let (s, _) = read(&app, &ada, "POST", &work, json!({ "start": "due" })).await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);
    let (s, again) = read(&app, &ada, "POST", &work, json!({ "start": "soon" })).await;
    assert_eq!((s, &again["work"]), (StatusCode::OK, &json!("waiting")));

    // The person wants none by themselves: it is a mark.
    let mine = json!({ "preferences": { "tasks_alone": false } });
    read(&app, &ada, "PATCH", "/api/v1/me", mine).await;
    let (_, marked) = read(&app, &ada, "POST", "/api/v1/tasks", new("Sort the photos")).await;
    assert_eq!(
        (&marked["assignee_agent"], &marked["work"]),
        (&json!(true), &Value::Null)
    );

    turn(&app, &ada, "tasks_alone", false).await;
    let (s, _) = read(&app, &ada, "POST", &work, json!({ "start": "soon" })).await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    // What was left can still be taken back.
    let (s, _) = read(&app, &ada, "DELETE", &work, Value::Null).await;
    assert_eq!(s, StatusCode::OK);
}
