#![allow(clippy::unwrap_used, clippy::expect_used)]
//! A member's own backups over HTTP (ADR-0136): asked for, seen by their owner alone, made by the worker,
//! gone back to with the password when the sign-in is old, and deleted.

use std::sync::Arc;

use axum::{Router, body::Body};
use bragnan_api::{AppState, router};
use bragnan_backups::{Backups, Maker, Restorer};
use bragnan_core::config::Config;
use bragnan_db::testing::fresh_db;
use bragnan_identity::bootstrap::{self, BootstrapState};
use bragnan_queue::{ClaimedJob, Handler, JobContext, Queue};
use http::{HeaderMap, Request, StatusCode, header};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use tower::ServiceExt;

const PASSWORD: &str = "correct horse battery staple";

async fn call(app: &Router, req: Request<Body>) -> (StatusCode, HeaderMap, String) {
    let res = app.clone().oneshot(req).await.expect("response");
    let status = res.status();
    let headers = res.headers().clone();
    let bytes = res.into_body().collect().await.expect("body").to_bytes();
    (status, headers, String::from_utf8_lossy(&bytes).into_owned())
}

fn cookies(headers: &HeaderMap) -> (String, String) {
    let get = |name: &str| {
        headers
            .get_all(header::SET_COOKIE)
            .iter()
            .find_map(|v| {
                let pair = v.to_str().ok()?.split(';').next()?;
                pair.strip_prefix(&format!("{name}="))
                    .filter(|v| !v.is_empty())
                    .map(str::to_owned)
            })
            .unwrap()
    };
    (get("bragnan_session"), get("bragnan_csrf"))
}

fn req(method: &str, uri: &str, who: &(String, String), body: Value) -> Request<Body> {
    Request::builder()
        .method(method)
        .uri(uri)
        .header(header::CONTENT_TYPE, "application/json")
        .header(
            header::COOKIE,
            format!("bragnan_session={}; bragnan_csrf={}", who.0, who.1),
        )
        .header("x-csrf-token", &who.1)
        .body(if body.is_null() {
            Body::empty()
        } else {
            Body::from(body.to_string())
        })
        .unwrap()
}

fn public(uri: &str, body: Value) -> Request<Body> {
    Request::post(uri)
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(body.to_string()))
        .unwrap()
}

fn get(uri: &str, who: &(String, String)) -> Request<Body> {
    req("GET", uri, who, Value::Null)
}

struct Instance {
    db: bragnan_db::Db,
    /// What the worker makes them with.
    backups: Backups,
    app: Router,
    ada: (String, String),
    bob: (String, String),
}

async fn instance() -> Instance {
    let db = fresh_db().await;
    let storage = std::env::temp_dir().join(format!("bragnan-backups-{}", uuid::Uuid::now_v7()));
    std::fs::create_dir_all(&storage).unwrap();
    let storage_s = storage.to_string_lossy().into_owned();
    let cfg = Config::from_lookup(move |k| match k {
        "BRAGNAN_MODE" => Some("test".into()),
        "BRAGNAN_PUBLIC_URL" => Some("http://localhost:3000".into()),
        "DATABASE_URL" => Some("postgres://unused".into()),
        "BRAGNAN_STORAGE_DIR" => Some(storage_s.clone()),
        _ => None,
    })
    .expect("config");
    let envelope = bragnan_vault::Envelope::new(Arc::new(bragnan_vault::Keyring::from_key(1, [8u8; 32])));
    let state = AppState::new(cfg, db.clone(), envelope.clone());
    let backups = Backups {
        db: db.clone(),
        stores: state.files.clone(),
        env: envelope,
    };
    let app = router(state);
    let BootstrapState::Issued { token, .. } = bootstrap::ensure_token(&db, time::Duration::minutes(5))
        .await
        .unwrap()
    else {
        panic!("token expected");
    };
    let (_, h, _) = call(
        &app,
        public(
            "/api/v1/setup/bootstrap",
            json!({ "token": token.expose(), "email": "ada@example.test", "password": PASSWORD,
                    "display_name": "Ada", "locale": "en", "timezone": "UTC" }),
        ),
    )
    .await;
    let ada = cookies(&h);
    let (_, _, inv) = call(
        &app,
        req(
            "POST",
            "/api/v1/invitations",
            &ada,
            json!({ "email": "bob@example.test" }),
        ),
    )
    .await;
    let inv: Value = serde_json::from_str(&inv).unwrap();
    let token = inv["link"]
        .as_str()
        .unwrap()
        .split("token=")
        .nth(1)
        .unwrap()
        .to_owned();
    let (_, h, _) = call(
        &app,
        public(
            "/api/v1/invitations/accept",
            json!({ "token": token, "display_name": "Bob", "password": "another long passphrase",
                    "locale": "en", "timezone": "UTC" }),
        ),
    )
    .await;
    let bob = cookies(&h);
    Instance {
        db,
        backups,
        app,
        ada,
        bob,
    }
}

impl Instance {
    async fn json(&self, r: Request<Body>) -> (StatusCode, Value) {
        let (status, _, body) = call(&self.app, r).await;
        (status, serde_json::from_str(&body).unwrap_or(Value::Null))
    }

    /// Does what the worker has to do for the backups.
    async fn work(&self) {
        let queue = Queue::new(self.db.clone());
        let jobs = queue
            .claim("test", &["agent".to_owned()], 10, 60_000)
            .await
            .unwrap();
        for job in jobs {
            let ctx = JobContext {
                cancel: Default::default(),
                queue: queue.clone(),
            };
            let id = job.id;
            self.handle(job, ctx).await;
            queue.complete(id, "test").await.unwrap();
        }
    }

    async fn handle(&self, job: ClaimedJob, ctx: JobContext) {
        match job.kind.as_str() {
            bragnan_backups::MAKE_KIND => Maker(self.backups.clone()).handle(job, ctx).await.unwrap(),
            bragnan_backups::RESTORE_KIND => Restorer(self.backups.clone()).handle(job, ctx).await.unwrap(),
            _ => {}
        }
    }

    /// The titles of a person's tasks.
    async fn tasks(&self, who: &(String, String)) -> Vec<String> {
        let (status, v) = self.json(get("/api/v1/tasks", who)).await;
        assert_eq!(status, StatusCode::OK, "{v}");
        let mut titles: Vec<String> = v
            .as_array()
            .unwrap()
            .iter()
            .map(|t| t["title"].as_str().unwrap().to_owned())
            .collect();
        titles.sort();
        titles
    }

    async fn task(&self, who: &(String, String), title: &str) -> String {
        let (status, v) = self
            .json(req("POST", "/api/v1/tasks", who, json!({ "title": title })))
            .await;
        assert!(status.is_success(), "{v}");
        v["id"].as_str().unwrap().to_owned()
    }
}

#[tokio::test]
async fn a_member_goes_back_to_their_own_backup() {
    let i = instance().await;
    let water = i.task(&i.ada, "Water the plants").await;
    i.task(&i.bob, "Call the bank").await;

    let all = "/api/v1/backups";
    let (status, v) = i.json(get(all, &i.ada)).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!((&v["backups"], &v["restores"]), (&json!([]), &json!([])));
    assert_eq!(v["at_most"], bragnan_backups::ASKED);
    assert_eq!(v["needs_password"], false, "Ada just signed in");

    // Asked once: it is made by the worker, and a second one waits for the first.
    let (status, asked) = i.json(req("POST", all, &i.ada, Value::Null)).await;
    assert_eq!(status, StatusCode::ACCEPTED, "{asked}");
    assert_eq!(
        (&asked["status"], &asked["reason"]),
        (&json!("waiting"), &json!("asked"))
    );
    let one = format!("{all}/{}", asked["id"].as_str().unwrap());
    let back = format!("{one}/restore");
    let (status, v) = i.json(req("POST", all, &i.ada, Value::Null)).await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(v["errors"][0]["code"], "backup_under_way", "{v}");
    let (status, v) = i.json(req("POST", &back, &i.ada, json!({}))).await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(v["errors"][0]["code"], "backup_not_ready", "{v}");
    i.work().await;
    let (_, v) = i.json(get(all, &i.ada)).await;
    assert_eq!(v["backups"][0]["status"], "ready", "{v}");
    assert_eq!(v["backups"][0]["counts"]["tasks"], 1, "{v}");

    // It is Ada's alone.
    let (_, v) = i.json(get(all, &i.bob)).await;
    assert_eq!(v["backups"], json!([]));
    let (status, _) = i.json(req("POST", &back, &i.bob, json!({}))).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (status, _) = i.json(req("DELETE", &one, &i.bob, Value::Null)).await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    // Ada loses something and adds something else.
    let (status, _) = i
        .json(req(
            "DELETE",
            &format!("/api/v1/tasks/{water}"),
            &i.ada,
            Value::Null,
        ))
        .await;
    assert!(status.is_success());
    i.task(&i.ada, "A mistake").await;

    // A sign-in that is not recent: the password is asked, and has to be the right one.
    bragnan_db::sqlx::query("UPDATE sessions SET created_at = now() - interval '1 hour'")
        .execute(i.db.system())
        .await
        .unwrap();
    let (_, v) = i.json(get(all, &i.ada)).await;
    assert_eq!(
        (&v["needs_password"], &v["has_password"]),
        (&json!(true), &json!(true))
    );
    for (body, code) in [
        (json!({}), "required"),
        (json!({ "password": "not this one" }), "incorrect"),
    ] {
        let (status, v) = i.json(req("POST", &back, &i.ada, body)).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(v["errors"][0]["code"], code, "{v}");
    }
    assert_eq!(i.tasks(&i.ada).await, ["A mistake"], "nothing went back");

    let (status, v) = i
        .json(req("POST", &back, &i.ada, json!({ "password": PASSWORD })))
        .await;
    assert_eq!(status, StatusCode::ACCEPTED, "{v}");
    // Neither a second time at once, nor without what it goes back to.
    let (status, v) = i
        .json(req("POST", &back, &i.ada, json!({ "password": PASSWORD })))
        .await;
    assert_eq!(
        (status, &v["errors"][0]["code"]),
        (StatusCode::CONFLICT, &json!("going_back"))
    );
    let (status, v) = i.json(req("DELETE", &one, &i.ada, Value::Null)).await;
    assert_eq!(
        (status, &v["errors"][0]["code"]),
        (StatusCode::CONFLICT, &json!("backup_in_use"))
    );
    i.work().await;
    assert_eq!(i.tasks(&i.ada).await, ["Water the plants"]);
    assert_eq!(i.tasks(&i.bob).await, ["Call the bank"], "Bob's did not move");

    // The present was backed up first: Ada comes back from it.
    let (_, v) = i.json(get(all, &i.ada)).await;
    assert_eq!(v["restores"][0]["status"], "done", "{v}");
    let before = v["restores"][0]["before_id"].as_str().unwrap().to_owned();
    assert!(
        v["backups"]
            .as_array()
            .unwrap()
            .iter()
            .any(|b| b["id"] == before.as_str() && b["reason"] == "before_restore"),
        "{v}"
    );
    let (status, v) = i
        .json(req(
            "POST",
            &format!("{all}/{before}/restore"),
            &i.ada,
            json!({ "password": PASSWORD }),
        ))
        .await;
    assert_eq!(status, StatusCode::ACCEPTED, "{v}");
    i.work().await;
    assert_eq!(i.tasks(&i.ada).await, ["A mistake"]);

    // Deleting a backup changes nothing of what she has.
    let (status, _) = i.json(req("DELETE", &one, &i.ada, Value::Null)).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (status, _) = i.json(req("DELETE", &one, &i.ada, Value::Null)).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert_eq!(i.tasks(&i.ada).await, ["A mistake"]);
}
