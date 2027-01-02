#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The homes of the person from a conversation (ADR-0310): their devices are read and commanded through the systems that are
//! connected, and a way in is opened only once the person says so, every time and whatever was allowed before.

use std::sync::{Arc, Mutex};

use axum::extract::{Path, State};
use axum::routing::{get, post};
use axum::{Json, Router};
use bragnan_agent::approvals::{self, Remember};
use bragnan_agent::executor::execute;
use bragnan_agent::policy::{self, Origin, Rule};
use bragnan_agent::runs;
use bragnan_agent::tools::Registry;
use bragnan_apis::Setup;
use bragnan_apis::store::{self, New};
use bragnan_core::config::Mode;
use bragnan_db::{Db, Scope, sqlx, testing::fresh_db};
use bragnan_homes as homes;
use bragnan_vault::store::{NewSecret, SecretKind};
use serde_json::{Value, json};
use tokio_util::sync::CancellationToken;
use uuid::Uuid;
use zeroize::Zeroizing;

mod common;
use common::{env, run_job, seed};

/// What the systems of the house were asked to do.
type Asked = Arc<Mutex<Vec<String>>>;

async fn states() -> Json<Value> {
    Json(json!([
        { "entity_id": "light.kitchen", "state": "on", "attributes": {
            "friendly_name": "Worktop", "brightness": 128, "supported_color_modes": ["brightness"] } },
        { "entity_id": "light.hall", "state": "off", "attributes": {
            "friendly_name": "Hallway", "supported_color_modes": ["onoff"] } },
        { "entity_id": "cover.garage", "state": "closed", "attributes": {
            "friendly_name": "Garage", "supported_features": 3, "device_class": "garage" } },
        { "entity_id": "cover.unknown", "state": "closed", "attributes": {
            "friendly_name": "Something", "supported_features": 7 } },
        { "entity_id": "cover.shutter", "state": "closed", "attributes": {
            "friendly_name": "Shutter", "supported_features": 15, "current_position": 0, "device_class": "shutter" } },
        { "entity_id": "lock.front", "state": "locked", "attributes": { "friendly_name": "Front door" } },
        { "entity_id": "sensor.outside", "state": "4.2", "attributes": {
            "friendly_name": "Outside", "unit_of_measurement": "°C", "device_class": "temperature" } },
    ]))
}

async fn service(
    State(asked): State<Asked>,
    Path((domain, service)): Path<(String, String)>,
    Json(body): Json<Value>,
) -> Json<Value> {
    let to = body["entity_id"].as_str().unwrap_or_default().to_owned();
    asked.lock().unwrap().push(format!("{domain}.{service} {to}"));
    Json(json!([]))
}

struct House {
    db: Db,
    ada: Scope,
    registry: Registry,
    asked: Asked,
    home: Uuid,
}

impl House {
    async fn new() -> Self {
        let asked = Asked::default();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let origin = format!("http://{}", listener.local_addr().unwrap());
        let house = Router::new()
            .route("/api/states", get(states))
            .route("/api/services/{domain}/{service}", post(service))
            .route(
                "/api/template",
                post(|| async { r#"[["Kitchen", ["light.kitchen"]], ["Garage", ["cover.garage"]]]"# }),
            )
            .with_state(asked.clone());
        tokio::spawn(async move { axum::serve(listener, house).await });

        let db = fresh_db().await;
        let ada = seed(&db, Uuid::now_v7(), "ada@example.test", false).await;
        let ws = sqlx::query_scalar("SELECT id FROM workspaces WHERE created_by = $1")
            .bind(ada.user_id)
            .fetch_one(db.system())
            .await
            .unwrap();
        let mut tx = db.scoped(ada).await.unwrap();
        let key = NewSecret {
            workspace_id: ws,
            kind: SecretKind::ApiKey,
            name: "House".into(),
            metadata: json!({}),
            tags: vec![],
            fields: Zeroizing::new(json!({ "key": "ha-1234567890abcdef" }).to_string()),
            expires_at: None,
            rotate_after: None,
        };
        let key = bragnan_vault::store::create(&mut tx, &env(), ada, key)
            .await
            .unwrap();
        let setup: Setup = Setup::Service {
            service: "homeassistant".into(),
            address: Some(origin.clone()),
        };
        let system = New {
            name: "House",
            setup: &setup,
            secret_id: Some(key.id),
            allow_changes: true,
        };
        let system = store::create(&mut tx, ada, system).await.unwrap();
        let home = homes::create(&mut tx, "The cottage").await.unwrap();
        homes::add_hub(&mut tx, home, system.id).await.unwrap();
        tx.commit().await.unwrap();
        Self {
            registry: Registry::builtin().with_apis(vec![origin].into()),
            db,
            ada,
            asked,
            home,
        }
    }

    /// A request whose model calls these tools; what it asked the person, each answered with yes.
    async fn request(&self, calls: &[(&str, Value)], remember: Remember) -> Vec<String> {
        let calls: Vec<String> = calls
            .iter()
            .map(|(tool, args)| format!("[[tool:{tool} {args}]]"))
            .collect();
        let job = run_job(&self.db, self.ada, &format!("Please {}", calls.join(" "))).await;
        let cancel = CancellationToken::new();
        let embedders = bragnan_agent::memory::Embedders::new(
            env(),
            Mode::Test,
            std::env::temp_dir().join("bragnan-no-models"),
        );
        let mut asked = Vec::new();
        for _ in 0..12 {
            execute(
                &self.db,
                &env(),
                Mode::Test,
                &self.registry,
                &embedders,
                &job,
                &cancel,
            )
            .await
            .unwrap();
            let mut tx = self.db.scoped(self.ada).await.unwrap();
            let status = runs::get(&mut tx, job.run_id).await.unwrap().status;
            let waiting = approvals::list_pending(&mut tx).await.unwrap();
            drop(tx);
            if status == "succeeded" {
                return asked;
            }
            let a = waiting
                .first()
                .unwrap_or_else(|| panic!("the request is {status}"));
            asked.push(a.summary.clone());
            let def = self.registry.get(&a.tool).map(|t| t.def());
            let yes = async |remember| approvals::decide(&self.db, self.ada, a.id, true, remember, def).await;
            // What opens a way in is never allowed for longer than once.
            if yes(remember).await.is_err() {
                assert!(
                    a.arguments.to_string().contains("unlock")
                        || a.arguments.to_string().contains("entrance")
                );
                yes(Remember::Once).await.unwrap();
            }
        }
        panic!("the request never ends");
    }

    async fn allows(&self, tool: &str) {
        let mut tx = self.db.scoped(self.ada).await.unwrap();
        let def = self.registry.get(tool).unwrap().def();
        policy::set(&mut tx, self.ada, def, Rule::Allow, Origin::User, None)
            .await
            .unwrap();
        tx.commit().await.unwrap();
    }

    fn done(&self) -> Vec<String> {
        std::mem::take(&mut *self.asked.lock().unwrap())
    }

    /// What the last calls of this tool brought back to the model.
    async fn told(&self, tool: &str) -> String {
        sqlx::query_scalar(
            "SELECT to_jsonb(s)::text FROM run_steps s WHERE tool = $1 ORDER BY created_at DESC LIMIT 1",
        )
        .bind(tool)
        .fetch_one(self.db.system())
        .await
        .unwrap()
    }
}

fn command(devices: &[&str], action: &str) -> (&'static str, Value) {
    ("home_command", json!({ "devices": devices, "action": action }))
}

const LOOK: &str = "home_devices";

#[tokio::test]
async fn the_home_is_read_and_commanded_once_the_person_agrees() {
    let house = House::new().await;
    assert!(
        house
            .request(&[(LOOK, json!({}))], Remember::Once)
            .await
            .is_empty()
    );
    let told = house.told(LOOK).await;
    for words in [
        "Worktop [1/light.kitchen]: on, 50 %; can: on, off, level",
        "Garage [1/cover.garage]: closed (garage); can: open_entrance, close",
        "Outside [1/sensor.outside]: 4.2 °C",
    ] {
        assert!(told.contains(words), "{words} in {told}");
    }

    // Two lamps, one by its id and one by its name: one question, which names both.
    let asked = house
        .request(&[command(&["1/light.kitchen", "hallway"], "off")], Remember::Once)
        .await;
    assert_eq!(asked.len(), 1, "{asked:?}");
    assert!(
        asked[0].contains("Worktop") && asked[0].contains("Hallway") && asked[0].contains("The cottage"),
        "{asked:?}"
    );
    assert_eq!(
        house.done(),
        ["light.turn_off light.kitchen", "light.turn_off light.hall"]
    );
    let (who, run): (String, Value) = sqlx::query_as(
        "SELECT actor_type, metadata->'run_id' FROM audit_log WHERE action = 'home.commanded' LIMIT 1",
    )
    .fetch_one(house.db.system())
    .await
    .unwrap();
    assert!(who == "agent" && run.is_string(), "{who} {run}");
}

#[tokio::test]
async fn what_is_allowed_stays_so_after_the_home_was_read_and_never_opens_a_way_in() {
    let house = House::new().await;
    house.allows("home_command").await;
    // Having read the home itself is no reason to ask.
    let asked = house
        .request(
            &[(LOOK, json!({})), command(&["Shutter"], "open")],
            Remember::Once,
        )
        .await;
    assert!(asked.is_empty(), "{asked:?}");
    assert_eq!(house.done(), ["cover.open_cover cover.shutter"]);

    // Closing a way in needs nobody, once allowed.
    let asked = house
        .request(&[command(&["Garage"], "close")], Remember::Once)
        .await;
    assert!(asked.is_empty(), "{asked:?}");
    assert_eq!(house.done(), ["cover.close_cover cover.garage"]);

    // A lock and a garage ask each time, even in a request where everything of the same kind was allowed.
    let asked = house
        .request(
            &[
                command(&["Front door"], "unlock"),
                command(&["Garage"], "open_entrance"),
                command(&["Front door"], "unlock"),
            ],
            Remember::Request,
        )
        .await;
    assert_eq!(asked.len(), 3, "{asked:?}");
    assert_eq!(
        house.done(),
        [
            "lock.unlock lock.front",
            "cover.open_cover cover.garage",
            "lock.unlock lock.front"
        ]
    );
}

#[tokio::test]
async fn a_way_in_is_not_opened_by_another_word_nor_by_another_tool() {
    let house = House::new().await;
    house.allows("home_command").await;
    house.allows("api_write").await;
    // `open` refuses them, and what does not say what it is, before anybody is asked.
    for (device, action) in [
        ("Garage", "open"),
        ("Something", "open"),
        ("Shutter", "open_entrance"),
    ] {
        let asked = house.request(&[command(&[device], action)], Remember::Once).await;
        assert!(asked.is_empty() && house.done().is_empty(), "{device}: {asked:?}");
    }
    let level = json!({ "devices": ["Something"], "action": "level", "value": 100 });
    assert!(
        house
            .request(&[("home_command", level)], Remember::Once)
            .await
            .is_empty()
    );
    assert!(house.done().is_empty());
    assert!(house.told("home_command").await.contains("open_entrance"));

    // The same system by its address: a lamp is as it was allowed, a lock asks.
    let by_hand = |path: &str, entity: &str| {
        let body = json!({ "entity_id": entity });
        (
            "api_write",
            json!({ "api": "house", "method": "POST", "path": path, "body": body }),
        )
    };
    let lamp = by_hand("/services/light/turn_on", "light.hall");
    assert!(house.request(&[lamp], Remember::Once).await.is_empty());
    assert_eq!(house.done(), ["light.turn_on light.hall"]);
    for path in ["/services/lock/unlock", "/services/%6Cock/unlock"] {
        let asked = house
            .request(&[by_hand(path, "lock.front")], Remember::Once)
            .await;
        assert_eq!(asked.len(), 1, "{path}");
        house.done();
    }
}

#[tokio::test]
async fn only_what_is_open_to_the_person_is_read_and_commanded() {
    let house = House::new().await;
    // Hidden there: the assistant does not find it.
    let mut tx = house.db.scoped(house.ada).await.unwrap();
    let hidden = homes::Arranged {
        device: "1/light.hall".into(),
        hidden: true,
        ..homes::Arranged::default()
    };
    homes::arrange(&mut tx, house.home, &hidden).await.unwrap();
    tx.commit().await.unwrap();
    house.request(&[(LOOK, json!({}))], Remember::Once).await;
    assert!(!house.told(LOOK).await.contains("Hallway"));
    let asked = house
        .request(&[command(&["1/light.hall"], "on")], Remember::Once)
        .await;
    assert!(asked.is_empty() && house.done().is_empty(), "{asked:?}");

    // Somebody else of the instance has no home at all.
    let bob = seed(&house.db, house.ada.tenant_id, "bob@example.test", false).await;
    let theirs = House { ada: bob, ..house };
    theirs.request(&[(LOOK, json!({}))], Remember::Once).await;
    let told = theirs.told(LOOK).await;
    assert!(
        told.contains("no home here yet") && !told.contains("cottage"),
        "{told}"
    );
}
