//! Teaching a small model one task (ADR-0114, level 2) through the API: the examples, what may be sent and
//! where, and who sees it. The writing and the training are covered by crates/agent/tests/teaching.rs.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::Arc;

use axum::{Router, body::Body};
use bragnan_api::{AppState, router};
use bragnan_core::config::Config;
use bragnan_db::{Db, Scope, sqlx, testing::fresh_db};
use bragnan_identity::bootstrap::{self, BootstrapState};
use http::{Request, StatusCode, header};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use tower::ServiceExt;
use uuid::Uuid;

struct Instance {
    app: Router,
    db: Db,
    session: String,
    csrf: String,
    scope: Scope,
}

impl Instance {
    async fn ask(&self, method: &str, uri: &str, body: Value) -> (StatusCode, Value) {
        let req = Request::builder()
            .method(method)
            .uri(format!("/api/v1{uri}"))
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
            .unwrap();
        let res = self.app.clone().oneshot(req).await.unwrap();
        let status = res.status();
        let bytes = res.into_body().collect().await.unwrap().to_bytes();
        (status, serde_json::from_slice(&bytes).unwrap_or(Value::Null))
    }
}

/// An instance with these training services, and its administrator signed in.
async fn instance(together: bool, localai: bool) -> Instance {
    let db = fresh_db().await;
    let storage = std::env::temp_dir().join(format!("bragnan-teaching-{}", Uuid::now_v7()));
    let cfg = Config::from_lookup(move |k| match k {
        "BRAGNAN_MODE" => Some("test".into()),
        "BRAGNAN_PUBLIC_URL" => Some("http://localhost:3000".into()),
        "DATABASE_URL" => Some("postgres://unused".into()),
        "BRAGNAN_STORAGE_DIR" => Some(storage.to_string_lossy().into_owned()),
        "BRAGNAN_TOGETHER_API_KEY" if together => Some("a-key-for-tests".into()),
        "BRAGNAN_TOGETHER_MONTHLY_USD" if together => Some("20".into()),
        "BRAGNAN_TUNING_LOCALAI_URL" if localai => Some("http://localhost:9".into()),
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
                    json!({ "token": token.expose(), "email": "ada@example.test",
                            "password": "correct horse battery staple",
                            "display_name": "Ada", "locale": "en", "timezone": "UTC" })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    let cookie = |name: &str| {
        res.headers()
            .get_all(header::SET_COOKIE)
            .iter()
            .filter_map(|v| v.to_str().ok()?.split(';').next()?.split_once('='))
            .find(|(n, v)| *n == name && !v.is_empty())
            .map(|(_, v)| v.to_owned())
            .unwrap()
    };
    let (session, csrf) = (cookie("bragnan_session"), cookie("bragnan_csrf"));
    let (tenant_id, user_id) = sqlx::query_as("SELECT tenant_id, id FROM users")
        .fetch_one(db.system())
        .await
        .unwrap();
    Instance {
        app,
        db,
        session,
        csrf,
        scope: Scope { tenant_id, user_id },
    }
}

#[tokio::test]
async fn examples_are_corrected_then_sent_where_the_person_says() {
    let i = instance(true, true).await;
    let (s, v) = i.ask("GET", "/teachings", Value::Null).await;
    assert_eq!((s, &v["teachings"]), (StatusCode::OK, &json!([])));
    assert_eq!(v["services"][0]["id"], "localai");
    assert_eq!(v["services"][0]["any_base"], true);
    assert_eq!(v["services"][0]["left_micros"], Value::Null);
    assert_eq!(v["services"][1]["id"], "together");
    assert_eq!(v["services"][1]["left_micros"], 20_000_000);
    assert!(!v.to_string().contains("a-key-for-tests"));
    let base = v["services"][1]["bases"][0]["id"].clone();

    // What is refused, then one, then no second one beside it.
    let new = |name: &str, examples: i32| json!({ "name": name, "task": "Answer customers.", "examples": examples });
    for wrong in [new(" ", 20), new("Answers", 9), new("Answers", 501)] {
        assert_eq!(
            i.ask("POST", "/teachings", wrong).await.0,
            StatusCode::UNPROCESSABLE_ENTITY
        );
    }
    let (s, t) = i.ask("POST", "/teachings", new("Answers", 20)).await;
    assert_eq!(
        (s, &t["status"]),
        (StatusCode::ACCEPTED, &json!("writing")),
        "{t}"
    );
    assert_eq!(
        i.ask("POST", "/teachings", new("Two", 20)).await.0,
        StatusCode::CONFLICT
    );
    let one = format!("/teachings/{}", t["id"].as_str().unwrap());
    let examples = format!("{one}/examples");

    // While it is written, nothing changes under it; stopped, the person goes on.
    let pair = |n: usize| json!({ "question": format!("Where is order {n}?"), "answer": "On its way." });
    assert_eq!(i.ask("POST", &examples, pair(0)).await.0, StatusCode::CONFLICT);
    assert_eq!(i.ask("DELETE", &one, Value::Null).await.0, StatusCode::CONFLICT);
    let (_, v) = i.ask("POST", &format!("{one}/stop"), Value::Null).await;
    assert_eq!(v["status"], "review");
    for n in 0..10 {
        let (s, e) = i.ask("POST", &examples, pair(n)).await;
        assert_eq!((s, &e["source"]), (StatusCode::CREATED, &json!("person")), "{e}");
    }
    let (s, v) = i.ask("POST", &examples, pair(3)).await;
    assert_eq!(
        (s, &v["fields"][0]["code"]),
        (StatusCode::UNPROCESSABLE_ENTITY, &json!("taken")),
        "{v}"
    );

    // One left out: nine are not enough to send.
    let (_, v) = i.ask("GET", &one, Value::Null).await;
    let first = format!("{examples}/{}", v["list"][0]["id"].as_str().unwrap());
    let (s, e) = i.ask("PATCH", &first, json!({ "kept": false })).await;
    assert_eq!((s, &e["kept"]), (StatusCode::OK, &json!(false)));
    let send = async |body: Value| i.ask("POST", &format!("{one}/send"), body).await;
    let to = |limit: Value| json!({ "service": "together", "base_model": base, "limit_usd": limit });
    let (s, v) = send(to(json!(10))).await;
    assert_eq!(
        (s, &v["fields"][0]["code"]),
        (StatusCode::UNPROCESSABLE_ENTITY, &json!("too_few")),
        "{v}"
    );
    let (_, e) = i
        .ask(
            "PATCH",
            &first,
            json!({ "kept": true, "answer": "It left today." }),
        )
        .await;
    assert_eq!(
        (&e["kept"], &e["answer"]),
        (&json!(true), &json!("It left today."))
    );

    // A limit is needed where it is billed, and only the models offered there.
    for limit in [Value::Null, json!(3)] {
        let (s, v) = send(to(limit)).await;
        assert_eq!(
            (s, &v["fields"][0]["field"]),
            (StatusCode::UNPROCESSABLE_ENTITY, &json!("limit_usd")),
            "{v}"
        );
    }
    let other = json!({ "service": "together", "base_model": "someone/else", "limit_usd": 10 });
    assert_eq!(send(other).await.0, StatusCode::UNPROCESSABLE_ENTITY);
    let (s, v) = send(to(json!(10))).await;
    assert_eq!(
        (s, &v["status"], &v["limit_micros"]),
        (StatusCode::ACCEPTED, &json!("sending"), &json!(10_000_000)),
        "{v}"
    );
    assert_eq!(
        i.ask("PATCH", &first, json!({ "kept": false })).await.0,
        StatusCode::CONFLICT
    );

    // Stopped before it started, renamed, deleted with its examples; somebody else's is not found.
    let (_, v) = i.ask("POST", &format!("{one}/stop"), Value::Null).await;
    assert_eq!(v["status"], "stopped");
    let (_, v) = i.ask("PATCH", &one, json!({ "name": " Shop  answers " })).await;
    assert_eq!(v["name"], "Shop answers");
    let nobody = format!("/teachings/{}", Uuid::now_v7());
    assert_eq!(i.ask("GET", &nobody, Value::Null).await.0, StatusCode::NOT_FOUND);
    assert_eq!(i.ask("DELETE", &one, Value::Null).await.0, StatusCode::NO_CONTENT);
    let left: i64 = sqlx::query_scalar("SELECT count(*) FROM teaching_examples WHERE user_id = $1")
        .bind(i.scope.user_id)
        .fetch_one(i.db.system())
        .await
        .unwrap();
    assert_eq!(left, 0);
}

#[tokio::test]
async fn without_a_service_the_examples_can_still_be_written() {
    let i = instance(false, false).await;
    let (_, v) = i.ask("GET", "/teachings", Value::Null).await;
    assert_eq!(v["services"], json!([]));
    let new = json!({ "name": "Answers", "task": "Answer customers." });
    let (s, t) = i.ask("POST", "/teachings", new).await;
    assert_eq!(s, StatusCode::ACCEPTED, "{t}");
    let one = format!("/teachings/{}", t["id"].as_str().unwrap());
    i.ask("POST", &format!("{one}/stop"), Value::Null).await;
    let to = json!({ "service": "localai", "base_model": "Qwen/Qwen3-0.6B" });
    let (s, v) = i.ask("POST", &format!("{one}/send"), to).await;
    assert_eq!(
        (s, &v["fields"][0]["code"]),
        (StatusCode::UNPROCESSABLE_ENTITY, &json!("not_set_up")),
        "{v}"
    );
}
