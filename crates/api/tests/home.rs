//! The devices of a home on a page (ADR-0306): read through the connection of the person, commanded when they press and only if that
//! connection may change things, and shown to nobody else. Homes that somebody gathers (ADR-0309): who they let in sees or commands
//! them through their key, and no longer does once that is taken back.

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

/// The rooms, which are asked with a template.
async fn rooms(headers: HeaderMap, Json(body): Json<Value>) -> Result<String, StatusCode> {
    signed(&headers)?;
    assert!(body["template"].as_str().unwrap().contains("areas()"));
    Ok(r#"[["Kitchen", ["light.kitchen"]], ["Garden", ["sensor.outside"]]]"#.into())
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
    /// Where the system of the home answers.
    origin: String,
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
            .route("/api/template", post(rooms))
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
            origin: origin.clone(),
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
        let me = (self.cookies.clone(), self.csrf.clone());
        self.ask_as(&me, method, path, body).await
    }

    async fn ask_as(
        &self,
        (cookies, csrf): &(String, String),
        method: &str,
        path: &str,
        body: Value,
    ) -> (StatusCode, Value) {
        let req = Request::builder()
            .method(method)
            .uri(format!("/api/v1{path}"))
            .header(header::CONTENT_TYPE, "application/json")
            .header(header::COOKIE, cookies)
            .header("x-csrf-token", csrf)
            .body(Body::from(body.to_string()))
            .unwrap();
        let res = self.app.clone().oneshot(req).await.unwrap();
        let status = res.status();
        let bytes = res.into_body().collect().await.unwrap().to_bytes();
        let v: Value = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
        assert!(!v.to_string().contains(KEY), "{method} {path} gave the key back");
        (status, v)
    }

    /// Bob, in a space that Ada shares with him: who he is for the server, his id and that space.
    async fn bob(&self) -> ((String, String), Value, Value) {
        let space = json!({ "kind": "family", "name": "The house" });
        let (_, space) = self.ask("POST", "/workspaces", space).await;
        let bob = json!({ "email": "bob@example.test", "workspace_id": space["id"], "role": "member" });
        let (s, invited) = self.ask("POST", "/invitations", bob).await;
        assert!(s.is_success(), "{invited}");
        let token = invited["link"].as_str().unwrap().split("token=").nth(1).unwrap();
        let body = json!({ "token": token, "password": "another long password", "display_name": "Bob",
                           "locale": "en", "timezone": "UTC" });
        let req = Request::post("/api/v1/invitations/accept")
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(body.to_string()))
            .unwrap();
        let res = self.app.clone().oneshot(req).await.unwrap();
        assert!(res.status().is_success(), "{}", res.status());
        let given: Vec<String> = res
            .headers()
            .get_all(header::SET_COOKIE)
            .iter()
            .filter_map(|v| v.to_str().ok()?.split(';').next().map(str::to_owned))
            .collect();
        let csrf = given
            .iter()
            .find_map(|c| c.strip_prefix("bragnan_csrf="))
            .unwrap();
        let bob = (given.join("; "), csrf.to_owned());
        let (_, me) = self.ask_as(&bob, "GET", "/me", Value::Null).await;
        (bob, me["user"]["id"].clone(), space["id"].clone())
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

fn named(v: &Value) -> Vec<&str> {
    let all = v["devices"].as_array().unwrap();
    all.iter().map(|d| d["name"].as_str().unwrap()).collect()
}

#[tokio::test]
async fn a_home_gathers_systems_and_opens_to_who_is_let_in() {
    let i = Instance::new().await;
    i.change(json!({ "allow_changes": true })).await;
    let (bob, bob_id, space) = i.bob().await;
    let nothing = || Value::Null;
    let (s, home) = i.ask("POST", "/homes", json!({ "name": " The cottage " })).await;
    assert_eq!(
        (s, &home["name"]),
        (StatusCode::CREATED, &json!("The cottage")),
        "{home}"
    );
    assert_eq!((&home["role"], &home["shared"]), (&json!("own"), &json!(false)));
    let at = format!("/homes/{}", home["id"].as_str().unwrap());

    // Only a system of a home, and one of one's own.
    let hub = json!({ "connection_id": i.home });
    let (s, v) = i
        .ask(
            "POST",
            &format!("{at}/hubs"),
            json!({ "connection_id": Uuid::now_v7() }),
        )
        .await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY, "{v}");
    let (s, v) = i.ask("POST", &format!("{at}/hubs"), hub.clone()).await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert_eq!(
        (&v["hubs"][0]["number"], &v["hubs"][0]["commands"]),
        (&json!(1), &json!(true))
    );
    // Twice is once.
    let (_, v) = i.ask("POST", &format!("{at}/hubs"), hub).await;
    assert_eq!(v["hubs"].as_array().unwrap().len(), 1);

    let (s, v) = i.ask("GET", &format!("{at}/devices"), nothing()).await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert_eq!(named(&v), ["Front door", "Kitchen", "Outside"]);
    assert_eq!(
        (&v["devices"][1]["id"], &v["devices"][1]["room"]),
        (&json!("1/light.kitchen"), &json!("Kitchen"))
    );
    assert_eq!(v["hubs"][0]["problem"], Value::Null);

    // A device gets another name and another room there, and one is hidden.
    for said in [
        json!({ "device": "1/light.kitchen", "name": "Worktop", "room": "Downstairs" }),
        json!({ "device": "1/lock.front", "hidden": true }),
    ] {
        let (s, v) = i.ask("PUT", &format!("{at}/devices"), said).await;
        assert_eq!(s, StatusCode::NO_CONTENT, "{v}");
    }
    let (_, v) = i.ask("GET", &format!("{at}/devices"), nothing()).await;
    assert_eq!(named(&v), ["Outside", "Worktop"]);
    assert_eq!(
        (&v["devices"][1]["own_name"], &v["devices"][1]["own_room"]),
        (&json!("Kitchen"), &json!("Kitchen"))
    );
    let (_, v) = i.ask("GET", &format!("{at}/devices?all=true"), nothing()).await;
    assert_eq!(named(&v), ["Front door", "Outside", "Worktop"]);

    // Nobody else knows that it is there.
    let commands = format!("{at}/command");
    let devices = format!("{at}/devices");
    let on = json!({ "device": "1/light.kitchen", "action": "on" });
    assert_eq!(i.ask_as(&bob, "GET", "/homes", nothing()).await.1, json!([]));
    for (method, path, body) in [
        ("GET", &devices, nothing()),
        ("POST", &commands, on.clone()),
        ("PATCH", &at, json!({ "name": "Mine" })),
        ("DELETE", &at, nothing()),
    ] {
        let (s, v) = i.ask_as(&bob, method, path, body).await;
        assert_eq!(s, StatusCode::NOT_FOUND, "{method} {path} {v}");
    }

    // Bob may look: he sees the devices, and nothing can be pressed.
    let shares = format!("{at}/shares");
    let (s, v) = i
        .ask("PUT", &shares, json!({ "user_id": bob_id, "role": "see" }))
        .await;
    assert_eq!(
        (s, &v["shares"][0]["name"]),
        (StatusCode::OK, &json!("Bob")),
        "{v}"
    );
    let share = v["shares"][0]["id"].as_str().unwrap().to_owned();
    let (_, his) = i.ask_as(&bob, "GET", "/homes", nothing()).await;
    assert_eq!(
        (&his[0]["role"], &his[0]["owner"]),
        (&json!("see"), &json!("Ada"))
    );
    let (_, v) = i.ask_as(&bob, "GET", &devices, nothing()).await;
    assert_eq!(named(&v), ["Outside", "Worktop"]);
    assert!(
        v["devices"]
            .as_array()
            .unwrap()
            .iter()
            .all(|d| d["can"] == json!([])),
        "{v}"
    );
    assert_eq!(
        i.ask_as(&bob, "POST", &commands, on.clone()).await.0,
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        i.ask_as(&bob, "GET", &shares, nothing()).await.0,
        StatusCode::FORBIDDEN
    );
    assert!(i.asked().is_empty());
    let told: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM notifications WHERE kind = 'home.shared' AND title = 'The cottage'",
    )
    .fetch_one(i.db.system())
    .await
    .unwrap();
    assert_eq!(told, 1);

    // He may command: it goes through the key of Ada, whom he never learns it from, and the journal says it was him.
    let (s, _) = i
        .ask("PUT", &shares, json!({ "user_id": bob_id, "role": "command" }))
        .await;
    assert_eq!(s, StatusCode::OK);
    let (s, v) = i.ask_as(&bob, "POST", &commands, on.clone()).await;
    assert_eq!((s, &v["problem"]), (StatusCode::OK, &Value::Null), "{v}");
    assert_eq!(i.asked().len(), 1);
    let who: Option<Uuid> =
        sqlx::query_scalar("SELECT actor_id FROM audit_log WHERE action = 'home.commanded'")
            .fetch_one(i.db.system())
            .await
            .unwrap();
    assert_eq!(json!(who), bob_id);
    // Neither her connection, nor the home itself.
    assert_eq!(
        i.ask_as(&bob, "GET", &format!("/home/{}", i.home), nothing())
            .await
            .1["problem"],
        "no_connection"
    );
    let theirs = json!({ "device": "1/light.kitchen", "name": "Mine" });
    assert_eq!(
        i.ask_as(&bob, "PUT", &devices, theirs).await.0,
        StatusCode::FORBIDDEN
    );

    // What the person who connected it forbids is done for nobody.
    let deny = |decision: &str| json!({ "decision": decision });
    i.ask("PUT", "/tools/api_write/policy", deny("deny")).await;
    assert_eq!(
        i.ask_as(&bob, "POST", &commands, on.clone()).await.1["problem"],
        "not_allowed"
    );
    i.ask("PUT", "/tools/api_write/policy", deny("ask")).await;

    // Taken back, at once; and open again to the whole space, which he cannot leave by himself.
    let (s, _) = i.ask("DELETE", &format!("{shares}/{share}"), nothing()).await;
    assert_eq!(s, StatusCode::NO_CONTENT);
    assert_eq!(
        i.ask_as(&bob, "POST", &commands, on.clone()).await.0,
        StatusCode::NOT_FOUND
    );
    let (s, v) = i
        .ask(
            "PUT",
            &shares,
            json!({ "workspace_id": space, "role": "command" }),
        )
        .await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert_eq!(i.ask_as(&bob, "POST", &commands, on).await.0, StatusCode::OK);
    assert_eq!(
        i.ask_as(&bob, "DELETE", &format!("{at}/mine"), nothing()).await.0,
        StatusCode::CONFLICT
    );

    // Without its system it has nothing, and what was said of its devices is gone; deleted, it leaves the connection there.
    let (s, _) = i.ask("DELETE", &format!("{at}/hubs/1"), nothing()).await;
    assert_eq!(s, StatusCode::NO_CONTENT);
    let (_, v) = i.ask("GET", &devices, nothing()).await;
    assert_eq!(v, json!({ "devices": [], "hubs": [] }));
    assert_eq!(i.ask("DELETE", &at, nothing()).await.0, StatusCode::NO_CONTENT);
    assert_eq!(i.ask_as(&bob, "GET", "/homes", nothing()).await.1, json!([]));
    assert!(i.read("").await["devices"].is_array());
}

#[tokio::test]
async fn who_manages_a_home_connects_systems_and_takes_them_with_them() {
    let i = Instance::new().await;
    let (bob, bob_id, _) = i.bob().await;
    let nothing = || Value::Null;
    let (_, home) = i.ask("POST", "/homes", json!({ "name": "The flat" })).await;
    let at = format!("/homes/{}", home["id"].as_str().unwrap());
    i.ask(
        "PUT",
        &format!("{at}/shares"),
        json!({ "user_id": bob_id, "role": "manage" }),
    )
    .await;

    // The connection of Ada is not his to add.
    let hub = |id: &str| json!({ "connection_id": id });
    let (s, _) = i.ask_as(&bob, "POST", &format!("{at}/hubs"), hub(&i.home)).await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);
    let new = json!({ "name": "Upstairs", "setup": { "service": "homeassistant", "address": i.origin }, "key": { "secret": KEY } });
    let (s, his) = i.ask_as(&bob, "POST", "/apis", new).await;
    assert_eq!(s, StatusCode::CREATED, "{his}");
    let (s, v) = i
        .ask_as(
            &bob,
            "POST",
            &format!("{at}/hubs"),
            hub(his["id"].as_str().unwrap()),
        )
        .await;
    assert_eq!(s, StatusCode::OK, "{v}");
    i.ask("POST", &format!("{at}/hubs"), hub(&i.home)).await;
    let (_, v) = i.ask("GET", &format!("{at}/devices"), nothing()).await;
    assert_eq!(v["devices"].as_array().unwrap().len(), 6, "{v}");
    // He lets nobody manage it, and does not delete it.
    assert_eq!(
        i.ask_as(&bob, "DELETE", &at, nothing()).await.0,
        StatusCode::FORBIDDEN
    );

    // He only looks from now on: his system left with the right.
    i.ask(
        "PUT",
        &format!("{at}/shares"),
        json!({ "user_id": bob_id, "role": "see" }),
    )
    .await;
    let (_, v) = i.ask("GET", "/homes", nothing()).await;
    let hubs = v[0]["hubs"].as_array().unwrap();
    assert_eq!((hubs.len(), &hubs[0]["connected_by"]), (1, &json!("Ada")), "{v}");
}
