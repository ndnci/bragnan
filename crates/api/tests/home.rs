//! The devices of a home on a page (ADR-0306): read through the connection of the person, commanded when they press and only if that
//! connection may change things, and shown to nobody else.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::{Arc, Mutex};

use axum::{
    Json, Router,
    body::Body,
    extract::{Path, State},
    http::HeaderMap,
    routing::{get, post},
};
use bragnan_agent::live::Live;
use bragnan_api::{AppState, router};
use bragnan_core::config::Config;
use bragnan_db::{Db, Scope, sqlx, testing::fresh_db};
use bragnan_identity::bootstrap::{self, BootstrapState};
use http::{Request, StatusCode, header};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use tower::ServiceExt;
use uuid::Uuid;

const KEY: &str = "ha-1234567890abcdef";

/// A Home Assistant with a lamp, a lock and a thermometer, which remembers what it was asked.
#[derive(Default)]
struct Shared {
    lit: bool,
    asked: Vec<(String, Value)>,
}
type Fake = Arc<Mutex<Shared>>;

fn signed(headers: &HeaderMap) -> Result<(), StatusCode> {
    let key = headers.get(header::AUTHORIZATION).and_then(|v| v.to_str().ok());
    (key == Some(&format!("Bearer {KEY}")))
        .then_some(())
        .ok_or(StatusCode::UNAUTHORIZED)
}

async fn states(State(fake): State<Fake>, headers: HeaderMap) -> Result<Json<Value>, StatusCode> {
    signed(&headers)?;
    let lit = fake.lock().unwrap().lit;
    Ok(Json(json!([
        { "entity_id": "light.kitchen", "state": if lit { "on" } else { "off" },
          "attributes": { "friendly_name": "Kitchen", "supported_color_modes": ["brightness"] } },
        { "entity_id": "lock.front", "state": "locked", "attributes": { "friendly_name": "Front door" } },
        { "entity_id": "sensor.outside", "state": "4.2",
          "attributes": { "friendly_name": "Outside", "unit_of_measurement": "°C" } },
        { "entity_id": "update.core", "state": "off", "attributes": { "friendly_name": "Core" } },
    ])))
}

async fn service(
    State(fake): State<Fake>,
    Path((domain, service)): Path<(String, String)>,
    headers: HeaderMap,
    Json(body): Json<Value>,
) -> Result<Json<Value>, (StatusCode, Json<Value>)> {
    signed(&headers).map_err(|s| (s, Json(Value::Null)))?;
    let mut fake = fake.lock().unwrap();
    fake.asked.push((format!("{domain}.{service}"), body));
    if domain == "lock" {
        let said = json!({ "message": "The lock is jammed" });
        return Err((StatusCode::INTERNAL_SERVER_ERROR, Json(said)));
    }
    fake.lit = service == "turn_on";
    Ok(Json(json!([])))
}

struct Instance {
    app: Router,
    state: AppState,
    db: Db,
    cookies: String,
    csrf: String,
    fake: Fake,
    /// The connection to the home.
    home: String,
}

impl Instance {
    async fn new() -> Self {
        let fake = Fake::default();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let origin = format!("http://{}", listener.local_addr().unwrap());
        let house = Router::new()
            .route(
                "/api/",
                get(|headers: HeaderMap| async move {
                    signed(&headers).map(|()| Json(json!({ "message": "API running." })))
                }),
            )
            .route("/api/states", get(states))
            .route("/api/services/{domain}/{service}", post(service))
            .with_state(fake.clone());
        tokio::spawn(async move { axum::serve(listener, house).await });

        let db = fresh_db().await;
        let storage = std::env::temp_dir().join(format!("bragnan-home-{}", Uuid::now_v7()));
        let private = origin.clone();
        let cfg = Config::from_lookup(move |k| match k {
            "BRAGNAN_MODE" => Some("test".into()),
            "BRAGNAN_PUBLIC_URL" => Some("http://localhost:3000".into()),
            "DATABASE_URL" => Some("postgres://unused".into()),
            "BRAGNAN_STORAGE_DIR" => Some(storage.to_string_lossy().into_owned()),
            "BRAGNAN_API_PRIVATE" => Some(private.clone()),
            _ => None,
        })
        .expect("config");
        let keyring = bragnan_vault::Keyring::from_key(1, [8u8; 32]);
        let state = AppState::new(cfg, db.clone(), bragnan_vault::Envelope::new(Arc::new(keyring)));
        let app = router(state.clone());
        let BootstrapState::Issued { token, .. } = bootstrap::ensure_token(&db, time::Duration::minutes(5))
            .await
            .unwrap()
        else {
            panic!("token expected");
        };
        let first = json!({ "token": token.expose(), "email": "ada@example.test",
                            "password": "correct horse battery staple",
                            "display_name": "Ada", "locale": "en", "timezone": "UTC" });
        let req = Request::post("/api/v1/setup/bootstrap")
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(first.to_string()))
            .unwrap();
        let res = app.clone().oneshot(req).await.unwrap();
        let given: Vec<String> = res
            .headers()
            .get_all(header::SET_COOKIE)
            .iter()
            .filter_map(|v| v.to_str().ok()?.split(';').next().map(str::to_owned))
            .collect();
        let csrf = given.iter().find_map(|c| c.strip_prefix("bragnan_csrf="));
        let mut i = Self {
            app,
            state,
            db,
            csrf: csrf.unwrap().to_owned(),
            cookies: given.join("; "),
            fake,
            home: String::new(),
        };
        let new = json!({ "name": "Home", "setup": { "service": "homeassistant", "address": origin },
                          "key": { "secret": KEY } });
        let (s, v) = i.ask("POST", "/apis", new).await;
        assert_eq!(s, StatusCode::CREATED, "{v}");
        assert_eq!(v["status"], "ok", "{v}");
        i.home = v["id"].as_str().unwrap().to_owned();
        i
    }

    async fn ask(&self, method: &str, path: &str, body: Value) -> (StatusCode, Value) {
        let req = Request::builder()
            .method(method)
            .uri(format!("/api/v1{path}"))
            .header(header::CONTENT_TYPE, "application/json")
            .header(header::COOKIE, &self.cookies)
            .header("x-csrf-token", &self.csrf)
            .body(Body::from(body.to_string()))
            .unwrap();
        let res = self.app.clone().oneshot(req).await.unwrap();
        let status = res.status();
        let bytes = res.into_body().collect().await.unwrap().to_bytes();
        let v: Value = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
        assert!(!v.to_string().contains(KEY), "{method} {path} gave the key back");
        (status, v)
    }

    async fn read(&self, devices: &str) -> Value {
        let path = format!("/home/{}{devices}", self.home);
        let (s, v) = self.ask("GET", &path, Value::Null).await;
        assert_eq!(s, StatusCode::OK, "{v}");
        v
    }

    async fn press(&self, body: Value) -> (StatusCode, Value) {
        self.ask("POST", &format!("/home/{}/command", self.home), body)
            .await
    }

    async fn change(&self, body: Value) {
        let (s, v) = self.ask("PATCH", &format!("/apis/{}", self.home), body).await;
        assert_eq!(s, StatusCode::OK, "{v}");
    }

    fn asked(&self) -> Vec<(String, Value)> {
        self.fake.lock().unwrap().asked.clone()
    }
}

#[tokio::test]
async fn a_home_is_read_and_commanded_by_the_person_who_connected_it() {
    let i = Instance::new().await;
    // All that can be put on a page, to choose among them.
    let all = i.read("").await;
    let names: Vec<&str> = all["devices"]
        .as_array()
        .unwrap()
        .iter()
        .map(|d| d["name"].as_str().unwrap())
        .collect();
    assert_eq!(names, ["Front door", "Kitchen", "Outside"]);
    assert_eq!(all["commands"], false);

    // A connection that only reads commands nothing, and Home Assistant is not even asked.
    let light = json!({ "device": "light.kitchen", "action": "on" });
    let (s, v) = i.press(light.clone()).await;
    assert_eq!((s, &v["problem"]), (StatusCode::OK, &json!("read_only")), "{v}");
    assert!(i.asked().is_empty());

    i.change(json!({ "allow_changes": true })).await;
    let (_, v) = i.press(light.clone()).await;
    assert_eq!(v["problem"], Value::Null, "{v}");
    assert_eq!(
        i.asked(),
        [("light.turn_on".into(), json!({ "entity_id": "light.kitchen" }))]
    );
    let now = i.read("?devices=sensor.outside,light.kitchen").await;
    assert_eq!(now["commands"], true);
    assert_eq!(now["devices"][0]["unit"], "°C");
    assert_eq!(now["devices"][1]["state"], "on");

    // What it could not do is said in its words.
    let (_, v) = i
        .press(json!({ "device": "lock.front", "action": "unlock" }))
        .await;
    assert_eq!(v["problem"], "refused", "{v}");
    assert_eq!(v["said"], "The lock is jammed");

    // Nothing else of Home Assistant can be asked from here.
    for (wrong, field) in [
        (
            json!({ "device": "homeassistant.restart", "action": "run" }),
            "device",
        ),
        (json!({ "device": "sensor.outside", "action": "on" }), "action"),
        (json!({ "device": "light.kitchen", "action": "level" }), "value"),
    ] {
        let (s, v) = i.press(wrong).await;
        assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY, "{v}");
        assert!(v.to_string().contains(field), "{v}");
    }
    assert_eq!(i.asked().len(), 2);

    // Each press that left is in the journal, without what it carried.
    let kept: Vec<(String, Value)> = sqlx::query_as(
        "SELECT outcome, metadata FROM audit_log WHERE action = 'home.commanded' ORDER BY created_at",
    )
    .fetch_all(i.db.system())
    .await
    .unwrap();
    let outcomes: Vec<&str> = kept.iter().map(|k| k.0.as_str()).collect();
    assert_eq!(outcomes, ["failure", "success", "failure"]);
    assert_eq!(kept[1].1["device"], "light.kitchen");
}

#[tokio::test]
async fn nobody_else_sees_a_home_and_what_is_forbidden_stays_so() {
    let i = Instance::new().await;
    i.change(json!({ "allow_changes": true })).await;
    let home: Uuid = i.home.parse().unwrap();
    let (tenant_id, user_id): (Uuid, Uuid) = sqlx::query_as("SELECT tenant_id, id FROM users")
        .fetch_one(i.db.system())
        .await
        .unwrap();
    let live = |user_id: Uuid| Live {
        db: &i.db,
        scope: Scope { tenant_id, user_id },
        envelope: &i.state.envelope,
        private: &i.state.cfg.api_private,
        tunnels: None,
    };
    let only = ["light.kitchen".to_owned()];
    assert!(
        live(user_id)
            .home(home, Some(&only))
            .await
            .unwrap()
            .devices
            .is_some()
    );

    // Somebody else of the same instance, on a page that was shared with them.
    let eve = Uuid::now_v7();
    sqlx::query(
        "INSERT INTO users (id, tenant_id, email, password_hash, display_name) VALUES ($1, $2, 'eve@example.test', 'x', 'Eve')",
    )
    .bind(eve)
    .bind(tenant_id)
    .execute(i.db.system())
    .await
    .unwrap();
    let theirs = live(eve).home(home, Some(&only)).await.unwrap();
    assert_eq!(
        (theirs.devices, theirs.problem.as_deref()),
        (None, Some("no_connection"))
    );
    let pressed = live(eve)
        .command(home, "light.kitchen", bragnan_agent::home::Action::On, None)
        .await
        .unwrap();
    assert_eq!(pressed.problem.as_deref(), Some("no_connection"));
    assert!(i.asked().is_empty());

    // What the person forbids the assistant to do with APIs is not done from a page either.
    let (s, v) = i
        .ask("PUT", "/tools/api_write/policy", json!({ "decision": "deny" }))
        .await;
    assert_eq!(s, StatusCode::OK, "{v}");
    let (_, v) = i
        .press(json!({ "device": "light.kitchen", "action": "on" }))
        .await;
    assert_eq!(v["problem"], "not_allowed");
    assert!(i.asked().is_empty());

    // Another API is no home.
    sqlx::query(
        "UPDATE api_connections SET setup = jsonb_set(setup, '{service}', '\"github\"') WHERE id = $1",
    )
    .bind(home)
    .execute(i.db.system())
    .await
    .unwrap();
    assert_eq!(i.read("").await["problem"], "not_a_home");
}
