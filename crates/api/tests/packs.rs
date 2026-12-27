//! Packs (ADR-0211) through the API: one of Bragnan added and taken away, what the person changed since stays; one that
//! came in a file arrives with nothing begun; one made from what the person has; and none where they are turned off.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::Arc;

use axum::{Router, body::Body};
use bragnan_api::{AppState, router};
use bragnan_core::config::Config;
use bragnan_db::testing::fresh_db;
use bragnan_identity::bootstrap::{self, BootstrapState};
use bragnan_vault::{Envelope, Keyring};
use http::{HeaderMap, Request, StatusCode, header};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use tower::ServiceExt;

const JSON: &str = "application/json";
const PACKS: &str = "/api/v1/packs";

struct Ada {
    app: Router,
    session: String,
    csrf: String,
}

async fn send(app: &Router, req: Request<Body>) -> (StatusCode, HeaderMap, Value) {
    let res = app.clone().oneshot(req).await.unwrap();
    let (status, headers) = (res.status(), res.headers().clone());
    let bytes = res.into_body().collect().await.unwrap().to_bytes();
    let body = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
    (status, headers, body)
}

impl Ada {
    async fn new(switch: &'static str) -> Self {
        let db = fresh_db().await;
        let storage = std::env::temp_dir().join(format!("bragnan-packs-{}", uuid::Uuid::now_v7()));
        let cfg = Config::from_lookup(move |k| match k {
            "BRAGNAN_MODE" => Some("test".into()),
            "BRAGNAN_PUBLIC_URL" => Some("http://localhost:3000".into()),
            "DATABASE_URL" => Some("postgres://unused".into()),
            "BRAGNAN_STORAGE_DIR" => Some(storage.to_string_lossy().into_owned()),
            "BRAGNAN_FEATURE_PACKS" => Some(switch.into()),
            _ => None,
        })
        .unwrap();
        let envelope = Envelope::new(Arc::new(Keyring::from_key(1, [7u8; 32])));
        let app = router(AppState::new(cfg, db.clone(), envelope));
        let BootstrapState::Issued { token, .. } = bootstrap::ensure_token(&db, time::Duration::minutes(5))
            .await
            .unwrap()
        else {
            panic!("token expected");
        };
        let setup = json!({ "token": token.expose(), "email": "ada@example.test",
                            "password": "correct horse battery staple", "display_name": "Ada", "locale": "en",
                            "timezone": "Europe/Paris" });
        let req = Request::post("/api/v1/setup/bootstrap")
            .header(header::CONTENT_TYPE, JSON)
            .body(Body::from(setup.to_string()))
            .unwrap();
        let (_, h, _) = send(&app, req).await;
        let cookie = |name: &str| {
            h.get_all(header::SET_COOKIE)
                .iter()
                .find_map(|v| {
                    let pair = v.to_str().ok()?.split(';').next()?;
                    pair.strip_prefix(&format!("{name}=")).map(str::to_owned)
                })
                .unwrap()
        };
        Self {
            session: cookie("bragnan_session"),
            csrf: cookie("bragnan_csrf"),
            app,
        }
    }

    async fn call(&self, method: &str, uri: &str, body: Value) -> (StatusCode, Value) {
        let req = Request::builder()
            .method(method)
            .uri(uri)
            .header(header::CONTENT_TYPE, JSON)
            .header(
                header::COOKIE,
                format!("bragnan_session={}; bragnan_csrf={}", self.session, self.csrf),
            )
            .header("x-csrf-token", &self.csrf)
            .body(Body::from(body.to_string()))
            .unwrap();
        let (status, _, body) = send(&self.app, req).await;
        (status, body)
    }

    async fn get(&self, uri: &str) -> Value {
        let (s, body) = self.call("GET", uri, Value::Null).await;
        assert_eq!(s, StatusCode::OK, "{uri} {body}");
        body
    }

    async fn pack(&self, id: &str) -> Value {
        let all = self.get(PACKS).await;
        let all = all["packs"].as_array().unwrap();
        all.iter().find(|p| p["id"] == id).cloned().unwrap()
    }
}

fn items<'a>(pack: &'a Value, kind: &str) -> Vec<&'a Value> {
    let all = pack["items"].as_array().unwrap();
    all.iter().filter(|i| i["kind"] == kind).collect()
}

/// A list, whether it is the whole answer or one of its fields.
fn list(body: &Value) -> Vec<Value> {
    let found = body
        .as_array()
        .or_else(|| body.as_object()?.values().find_map(Value::as_array));
    found.cloned().unwrap()
}

fn garden() -> Value {
    json!({
        "bragnan_pack": 1, "id": "garden", "name": "Garden", "about": "What the garden needs", "author": "Zoé",
        "skills": [{ "skill": "---\nname: seeds\ndescription: What to sow, month by month\n---\n\nLook at the month.\n",
                     "files": { "references/months.md": "May: beans." } }],
        "automations": [{ "name": "Watering", "trigger": "schedule", "schedule_kind": "cron", "schedule": "0 8 * * *",
                          "action": "agent_run", "action_config": { "prompt": "Does the garden need water today?" } }],
        "connections": [{ "name": "Seeds shop", "mcp": "https://seeds.example/mcp" }],
        "instructions": ["Give quantities of seeds in grams."]
    })
}

#[tokio::test]
async fn one_of_bragnan_is_added_and_taken_away() {
    let ada = Ada::new("on").await;
    let all = ada.get(PACKS).await;
    assert_eq!(
        (&all["on"], all["packs"].as_array().unwrap().len()),
        (&json!(true), 6)
    );
    let work = ada.pack("freelancer").await;
    assert!(work["added_id"].is_null());
    // Its skills came with Bragnan, a connection is never ticked, the rest is.
    assert!(items(&work, "skill").iter().all(|i| i["state"] == "there"));
    assert!(items(&work, "connection").iter().all(|i| i["usual"] == false));
    assert!(items(&work, "automation").iter().all(|i| i["usual"] == true));

    let keys: Vec<&Value> = work["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|i| &i["key"])
        .collect();
    let (s, added) = ada
        .call(
            "POST",
            PACKS,
            json!({ "pack": "freelancer", "items": keys, "start": true }),
        )
        .await;
    assert_eq!(s, StatusCode::CREATED, "{added}");
    let id = added["added_id"].as_str().unwrap().to_owned();
    for kind in ["automation", "connection", "instruction"] {
        assert!(items(&added, kind).iter().all(|i| i["brought"] == true), "{kind}");
    }
    assert!(items(&added, "skill").iter().all(|i| i["brought"] == false));
    let automations = list(&ada.get("/api/v1/automations").await);
    assert_eq!(automations.len(), 2);
    assert!(
        automations.iter().all(|a| a["status"] == "active"),
        "{automations:?}"
    );
    // The service waits for the person's key.
    let apis = list(&ada.get("/api/v1/apis").await);
    assert!(
        apis.iter()
            .any(|a| a["name"] == "Clockify" && a["setup"].is_null()),
        "{apis:?}"
    );

    // Again: there is nothing left to add, and nothing comes twice.
    let (s, _) = ada.call("POST", PACKS, json!({ "pack": "freelancer" })).await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);
    let (s, _) = ada
        .call(
            "POST",
            PACKS,
            json!({ "pack": "freelancer", "items": ["automations/none"] }),
        )
        .await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);

    // One automation becomes hers; the other is only paused, which changes nothing of it.
    let of = |a: &Value| format!("/api/v1/automations/{}", a["id"].as_str().unwrap());
    let (hers, paused) = (&automations[0], &automations[1]);
    let changed = json!({ "name": "My own", "trigger": hers["trigger"], "schedule_kind": hers["schedule_kind"],
                          "schedule": hers["schedule"], "action": hers["action"],
                          "action_config": { "prompt": "Only the large invoices." } });
    let (s, body) = ada.call("PUT", &of(hers), changed).await;
    assert_eq!(s, StatusCode::OK, "{body}");
    let (s, body) = ada
        .call(
            "PUT",
            &format!("{}/paused", of(paused)),
            json!({ "paused": true }),
        )
        .await;
    assert_eq!(s, StatusCode::OK, "{body}");

    let one = format!("{PACKS}/{id}");
    let (s, gone) = ada.call("DELETE", &one, Value::Null).await;
    assert_eq!((s, &gone["kept"]), (StatusCode::OK, &json!(["My own"])), "{gone}");
    // The other automation, the service and both instructions.
    assert_eq!(gone["removed"], 4);
    assert_eq!(list(&ada.get("/api/v1/automations").await).len(), 1);
    let left = ada.pack("freelancer").await;
    assert!(left["added_id"].is_null());
    assert!(items(&left, "skill").iter().all(|i| i["state"] == "there"));
    assert!(items(&left, "instruction").iter().all(|i| i["state"] == "new"));
    let (s, _) = ada.call("DELETE", &one, Value::Null).await;
    assert_eq!(s, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn a_file_is_shown_whole_and_nothing_of_it_begins() {
    let ada = Ada::new("on").await;
    let (s, seen) = ada.call("POST", &format!("{PACKS}/read"), garden()).await;
    assert_eq!(s, StatusCode::OK, "{seen}");
    assert_eq!((&seen["source"], &seen["id"]), (&json!("file"), &Value::Null));
    let skill = items(&seen, "skill")[0];
    assert_eq!(skill["text"].as_str().unwrap().trim(), "Look at the month.");
    assert_eq!(skill["files"], json!(["references/months.md"]));
    assert_eq!(items(&seen, "connection")[0]["state"], "by_hand");
    assert_eq!(items(&seen, "instruction")[0]["usual"], false);
    assert_eq!(ada.get(PACKS).await["packs"].as_array().unwrap().len(), 6);

    // Even when the request asks to begin at once.
    let (s, added) = ada
        .call("POST", PACKS, json!({ "file": garden(), "start": true }))
        .await;
    assert_eq!(s, StatusCode::CREATED, "{added}");
    let automations = list(&ada.get("/api/v1/automations").await);
    assert_eq!(automations[0]["status"], "paused", "{automations:?}");
    let skills = list(&ada.get("/api/v1/skills").await);
    let seeds = skills.iter().find(|s| s["name"] == "seeds").unwrap();
    assert_eq!(seeds["status"], "review");
    let id = added["id"].as_str().unwrap();
    assert_eq!(id, added["added_id"].as_str().unwrap());
    let kept = ada.pack(id).await;
    assert_eq!(items(&kept, "instruction")[0]["state"], "new");

    let (s, gone) = ada.call("DELETE", &format!("{PACKS}/{id}"), Value::Null).await;
    assert_eq!((s, &gone), (StatusCode::OK, &json!({ "removed": 2, "kept": [] })));

    let mut bad = garden();
    bad["automations"][0]["trigger"] = json!("webhook");
    let (s, body) = ada.call("POST", &format!("{PACKS}/read"), bad).await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);
    assert!(body.to_string().contains("not_shareable"), "{body}");
}

#[tokio::test]
async fn one_is_made_from_what_the_person_has() {
    let ada = Ada::new("on").await;
    let (s, _) = ada.call("POST", PACKS, json!({ "file": garden() })).await;
    assert_eq!(s, StatusCode::CREATED);
    let watering = list(&ada.get("/api/v1/automations").await)[0]["id"].clone();
    let secret = json!({ "name": "Call", "trigger": "manual", "action": "agent_run",
                         "action_config": { "prompt": "The password: hunter2-hunter2" } });
    let (s, body) = ada.call("POST", "/api/v1/automations", secret).await;
    assert!(s.is_success(), "{body}");

    let parts = list(&ada.get(&format!("{PACKS}/parts")).await);
    let named = |name: &str| parts.iter().find(|p| p["name"] == name).unwrap();
    assert_eq!(named("Call")["refused"], "secret");
    assert_eq!(named("code-review")["shipped"], "code-review");
    // One that waits for a review is not known to be good yet.
    assert!(!parts.iter().any(|p| p["name"] == "seeds"));

    let make = format!("{PACKS}/make");
    let with = |items: Value| json!({ "name": "My garden", "about": "For Zoé", "items": items });
    let (s, file) = ada
        .call(
            "POST",
            &make,
            with(json!([
                format!("automation:{}", watering.as_str().unwrap()),
                named("code-review")["key"]
            ])),
        )
        .await;
    assert_eq!(s, StatusCode::OK, "{file}");
    assert_eq!(
        (&file["id"], &file["bragnan_pack"]),
        (&json!("my-garden"), &json!(1))
    );
    assert_eq!(file["skills"], json!([{ "shipped": "code-review" }]));
    // What was made can be read.
    let (s, seen) = ada.call("POST", &format!("{PACKS}/read"), file).await;
    assert_eq!(
        (s, items(&seen, "automation").len()),
        (StatusCode::OK, 1),
        "{seen}"
    );

    let (s, body) = ada.call("POST", &make, with(json!([named("Call")["key"]]))).await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);
    assert!(body.to_string().contains("contains_secret"), "{body}");
    let (s, _) = ada.call("POST", &make, with(json!([]))).await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);
}

#[tokio::test]
async fn turned_off_none_is_added_nor_made() {
    let ada = Ada::new("off").await;
    let all = ada.get(PACKS).await;
    assert_eq!(all, json!({ "packs": [], "on": false }));
    let (s, _) = ada.call("POST", PACKS, json!({ "pack": "everyday" })).await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    let (s, _) = ada
        .call(
            "POST",
            &format!("{PACKS}/make"),
            json!({ "name": "Mine", "items": [] }),
        )
        .await;
    assert_eq!(s, StatusCode::FORBIDDEN);
}
