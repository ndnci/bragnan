#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The homes of the person from a conversation (ADR-0310): their devices are read and commanded through the systems that are
//! connected, and a way in is opened only once the person says so, every time and whatever was allowed before.

use std::sync::{Arc, Mutex};

use axum::extract::{Path, State};
use axum::http::{HeaderMap, Method, StatusCode};
use axum::routing::{any, get, post};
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

/// The key of every system here.
const KEY: &str = "ha-1234567890abcdef";

/// Serves `system` on this computer, and says where.
async fn serve(system: Router) -> String {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let origin = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, system).await });
    origin
}

impl House {
    async fn new() -> Self {
        let asked = Asked::default();
        let system = Router::new()
            .route("/api/states", get(states))
            .route("/api/services/{domain}/{service}", post(service))
            .route(
                "/api/template",
                post(|| async { r#"[["Kitchen", ["light.kitchen"]], ["Garage", ["cover.garage"]]]"# }),
            )
            .with_state(asked.clone());
        let origin = serve(system).await;
        Self::with("homeassistant", &origin, "", asked).await
    }

    /// A home whose only system is this ready-made one, at `origin` followed by `path`.
    async fn with(service: &str, origin: &str, path: &str, asked: Asked) -> Self {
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
            fields: Zeroizing::new(json!({ "key": KEY }).to_string()),
            expires_at: None,
            rotate_after: None,
        };
        let key = bragnan_vault::store::create(&mut tx, &env(), ada, key)
            .await
            .unwrap();
        let setup: Setup = Setup::Service {
            service: service.into(),
            address: Some(format!("{origin}{path}")),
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
            registry: Registry::builtin().with_apis(vec![origin.to_owned()].into()),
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

fn signed(headers: &HeaderMap) -> bool {
    headers
        .get("authorization")
        .is_some_and(|v| v == &format!("Bearer {KEY}"))
}

/// A hub that opens a lock for any request at the right address, a GET included.
async fn hubitat() -> House {
    async fn devices(headers: HeaderMap) -> Result<Json<Value>, StatusCode> {
        if !signed(&headers) {
            return Err(StatusCode::UNAUTHORIZED);
        }
        let commands = |all: &[&str]| all.iter().map(|c| json!({ "command": c })).collect::<Vec<_>>();
        Ok(Json(json!([
            { "id": "12", "label": "Hall", "room": "Entrance", "capabilities": ["Switch", "SwitchLevel"],
              "attributes": { "switch": "off", "level": "50" }, "commands": commands(&["on", "off", "setLevel"]) },
            { "id": "13", "label": "Front door", "capabilities": ["Lock"],
              "attributes": { "lock": "locked" }, "commands": commands(&["lock", "unlock"]) },
        ])))
    }
    async fn order(
        State(asked): State<Asked>,
        Path((device, order)): Path<(String, String)>,
        method: Method,
        headers: HeaderMap,
    ) -> StatusCode {
        if !signed(&headers) {
            return StatusCode::UNAUTHORIZED;
        }
        asked.lock().unwrap().push(format!("{method} {device} {order}"));
        StatusCode::OK
    }
    let asked = Asked::default();
    let hub = Router::new()
        .route("/apps/api/4/devices/all", get(devices))
        .route("/apps/api/4/devices/{device}/{*order}", any(order))
        .with_state(asked.clone());
    let origin = serve(hub).await;
    House::with("hubitat", &origin, "/apps/api/4", asked).await
}

/// One address, a key in the body, and every answer with a status of 200.
async fn jeedom() -> House {
    async fn rpc(State(asked): State<Asked>, Json(body): Json<Value>) -> Json<Value> {
        let answer =
            |key: &str, value: Value| Json(json!({ "jsonrpc": "2.0", "id": body["id"], key: value }));
        if body["params"]["apikey"] != KEY {
            return answer("error", json!({ "code": -32001, "message": "No access" }));
        }
        let command = |id: u64, eq: u64, generic: &str, kind: &str, value: Value| {
            json!({ "id": id, "eqLogic_id": eq, "generic_type": generic, "name": "x", "type": kind,
                "subType": "other", "unite": "", "configuration": [], "currentValue": value })
        };
        match body["method"].as_str().unwrap_or_default() {
            "eqLogic::all" => answer(
                "result",
                json!([
                    { "id": 1, "name": "Lamp", "object_id": 1, "isEnable": 1 },
                    { "id": 2, "name": "Front door", "object_id": 1, "isEnable": 1 },
                ]),
            ),
            "cmd::all" => answer(
                "result",
                json!([
                    command(1, 1, "LIGHT_STATE", "info", json!(0)),
                    command(2, 1, "LIGHT_ON", "action", Value::Null),
                    command(3, 1, "LIGHT_OFF", "action", Value::Null),
                    command(4, 2, "LOCK_STATE", "info", json!(1)),
                    command(5, 2, "LOCK_OPEN", "action", Value::Null),
                    command(6, 2, "LOCK_CLOSE", "action", Value::Null),
                ]),
            ),
            "jeeObject::all" => answer("result", json!([{ "id": 1, "name": "Living room" }])),
            // The lamp is broken when it is turned off.
            "cmd::execCmd" if body["params"]["id"] == 3 => answer(
                "error",
                json!({ "code": -32500, "message": "The device did not answer" }),
            ),
            method => {
                asked
                    .lock()
                    .unwrap()
                    .push(format!("{method} {}", body["params"]["id"]));
                answer("result", Value::Null)
            }
        }
    }
    let asked = Asked::default();
    let system = Router::new()
        .route("/core/api/jeeApi.php", post(rpc))
        .with_state(asked.clone());
    let origin = serve(system).await;
    House::with("jeedom", &origin, "", asked).await
}

#[tokio::test]
async fn a_system_whose_get_opens_a_door_is_commanded_by_its_devices_only() {
    let house = hubitat().await;
    for tool in ["home_command", "api_write", "api_read"] {
        house.allows(tool).await;
    }
    house.request(&[(LOOK, json!({}))], Remember::Once).await;
    let told = house.told(LOOK).await;
    assert!(
        told.contains("Hall [1/12]: off") && told.contains("Front door [1/13]: locked"),
        "{told}"
    );

    let level = json!({ "devices": ["Hall"], "action": "level", "value": 30 });
    let asked = house
        .request(
            &[command(&["Hall"], "on"), ("home_command", level)],
            Remember::Once,
        )
        .await;
    assert!(asked.is_empty(), "{asked:?}");
    assert_eq!(house.done(), ["POST 12 on", "POST 12 setLevel/30"]);

    let asked = house
        .request(&[command(&["Front door"], "unlock")], Remember::Once)
        .await;
    assert_eq!(asked.len(), 1, "{asked:?}");
    assert_eq!(house.done(), ["POST 13 unlock"]);

    // By its address, as a reading or as a change, nothing is opened, whatever was allowed.
    for path in [
        "/devices/13/unlock",
        "/devices/13/%75nlock",
        "/devices/12/../13/unlock",
    ] {
        let read = json!({ "api": "house", "method": "GET", "path": path });
        let write = json!({ "api": "house", "method": "POST", "path": path });
        house
            .request(&[("api_read", read), ("api_write", write)], Remember::Once)
            .await;
        assert!(house.done().is_empty(), "{path}");
    }
    assert!(house.told("api_write").await.contains("home_command"));
}

#[tokio::test]
async fn a_system_with_one_address_is_read_and_says_when_it_refuses() {
    let house = jeedom().await;
    for tool in ["home_command", "api_write", "api_read"] {
        house.allows(tool).await;
    }
    house.request(&[(LOOK, json!({}))], Remember::Once).await;
    let told = house.told(LOOK).await;
    assert!(
        told.contains("Living room") && told.contains("Lamp [1/1:light]: off") && !told.contains(KEY),
        "{told}"
    );
    assert!(
        house
            .request(&[command(&["Lamp"], "on")], Remember::Once)
            .await
            .is_empty()
    );
    assert_eq!(house.done(), ["cmd::execCmd 2"]);
    // A refusal with a status of 200 is a refusal.
    house.request(&[command(&["Lamp"], "off")], Remember::Once).await;
    let told = house.told("home_command").await;
    assert!(told.contains("The device did not answer"), "{told}");

    let asked = house
        .request(&[command(&["Front door"], "unlock")], Remember::Once)
        .await;
    assert_eq!(asked.len(), 1, "{asked:?}");
    assert_eq!(house.done(), ["cmd::execCmd 5"]);

    // The same address by the general tools: what reads does, what commands does not.
    let by_hand = |method: &str| {
        let body = json!({ "jsonrpc": "2.0", "id": "1", "method": method, "params": { "id": 5 } });
        json!({ "api": "house", "method": "POST", "path": "/jeeApi.php", "body": body })
    };
    house
        .request(&[("api_read", by_hand("eqLogic::all"))], Remember::Once)
        .await;
    assert!(house.told("api_read").await.contains("Front door"));
    for tool in ["api_read", "api_write"] {
        house
            .request(&[(tool, by_hand("cmd::execCmd"))], Remember::Once)
            .await;
        assert!(house.done().is_empty(), "{tool}");
    }
}
