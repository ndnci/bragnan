//! Skills that come with Bragnan and the catalog of skills (ADR-0088), over HTTP: everyone has the
//! shipped ones and can put them back; a skill of the catalog waits for review, then follows its
//! updates; a person publishes their own only, once confirmed and within the policy of apps.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeMap;
use std::sync::Arc;

use axum::{Router, body::Body};
use bragnan_api::{AppState, router};
use bragnan_apps::fake_registry::FakeRegistry;
use bragnan_core::config::Config;
use bragnan_db::sqlx;
use bragnan_db::testing::fresh_db;
use bragnan_identity::bootstrap::{self, BootstrapState};
use http::{HeaderMap, Request, StatusCode, header};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use tower::ServiceExt;

const PASSWORD: &str = "correct horse battery staple";

type Who = (String, String);

async fn call(app: &Router, req: Request<Body>) -> (StatusCode, Value) {
    let res = app.clone().oneshot(req).await.expect("response");
    let status = res.status();
    let bytes = res.into_body().collect().await.expect("body").to_bytes();
    (status, serde_json::from_slice(&bytes).unwrap_or(Value::Null))
}

fn cookies(headers: &HeaderMap) -> Who {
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

fn req(method: &str, uri: &str, who: &Who, body: Value) -> Request<Body> {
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

fn get(uri: &str, who: &Who) -> Request<Body> {
    req("GET", uri, who, Value::Null)
}

fn public(uri: &str, body: Value) -> Request<Body> {
    Request::post(uri)
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(body.to_string()))
        .unwrap()
}

struct Instance {
    db: bragnan_db::Db,
    app: Router,
    ada: Who,
    bob: Who,
}

async fn instance(fake: &FakeRegistry) -> Instance {
    let db = fresh_db().await;
    let storage = std::env::temp_dir().join(format!("bragnan-store-{}", uuid::Uuid::now_v7()));
    std::fs::create_dir_all(&storage).unwrap();
    let storage_s = storage.to_string_lossy().into_owned();
    let (url, key) = (fake.url.clone(), fake.public_key.clone());
    let cfg = Config::from_lookup(move |k| match k {
        "BRAGNAN_MODE" => Some("test".into()),
        "BRAGNAN_PUBLIC_URL" => Some("http://localhost:3000".into()),
        "DATABASE_URL" => Some("postgres://unused".into()),
        "BRAGNAN_STORAGE_DIR" => Some(storage_s.clone()),
        "BRAGNAN_APP_REGISTRY_URL" => Some(url.clone()),
        "BRAGNAN_APP_REGISTRY_PUBLIC_KEY" => Some(key.clone()),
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
        .oneshot(public(
            "/api/v1/setup/bootstrap",
            json!({ "token": token.expose(), "email": "ada@example.test", "password": PASSWORD,
                    "display_name": "Ada", "locale": "en", "timezone": "UTC" }),
        ))
        .await
        .unwrap();
    let ada = cookies(res.headers());
    let (_, inv) = call(
        &app,
        req(
            "POST",
            "/api/v1/invitations",
            &ada,
            json!({ "email": "bob@example.test" }),
        ),
    )
    .await;
    let token = inv["link"]
        .as_str()
        .unwrap()
        .split("token=")
        .nth(1)
        .unwrap()
        .to_owned();
    let res = app
        .clone()
        .oneshot(public(
            "/api/v1/invitations/accept",
            json!({ "token": token, "display_name": "Bob", "password": "another long passphrase",
                    "locale": "fr", "timezone": "UTC" }),
        ))
        .await
        .unwrap();
    let bob = cookies(res.headers());
    Instance { db, app, ada, bob }
}

fn field_code(v: &Value) -> String {
    v["fields"][0]["code"].as_str().unwrap_or_default().to_owned()
}

/// A signed skill package, as another person would publish it.
fn package(name: &str, version: &str, steps: &str) -> Vec<u8> {
    let manifest = json!({
        "schema": 2, "kind": "skill", "id": format!("org.example.{name}"), "version": version,
        "api": "^1", "bragnan": ">=0.1", "categories": ["home"],
        "name": {"en": "Water the plants"}, "description": {"en": "Reminds you which plant needs water."},
        "author": {"name": "Eve"}, "license": "CC-BY-4.0"
    });
    let files = BTreeMap::from([
        ("manifest.json".to_owned(), manifest.to_string().into_bytes()),
        ("README.md".to_owned(), steps.as_bytes().to_vec()),
        (
            "SKILL.md".to_owned(),
            format!("---\nname: {name}\ndescription: Which plant needs water\ntools: [list_tasks]\n---\n\n{steps}\n")
                .into_bytes(),
        ),
        ("references/plants.md".to_owned(), b"# Plants\n".to_vec()),
        ("scripts/next.sh".to_owned(), b"date\n".to_vec()),
    ]);
    // One publisher: versions of a skill are signed by the same key.
    static KEY: std::sync::LazyLock<String> =
        std::sync::LazyLock::new(|| bragnan_apps::package::generate_key().unwrap().0.to_string());
    bragnan_apps::package::pack(files, Some(&KEY)).unwrap().0
}

async fn skills(i: &Instance, who: &Who) -> Vec<Value> {
    let (s, v) = call(&i.app, get("/api/v1/skills", who)).await;
    assert_eq!(s, StatusCode::OK, "{v}");
    v.as_array().unwrap().clone()
}

async fn named(i: &Instance, who: &Who, name: &str) -> Option<Value> {
    skills(i, who).await.into_iter().find(|s| s["name"] == name)
}

#[tokio::test]
async fn shipped_skills_are_there_changed_removed_and_put_back() {
    let fake = FakeRegistry::start(vec![]).await;
    let i = instance(&fake).await;
    let all = skills(&i, &i.ada).await;
    assert!(all.len() >= 40);
    assert!(all.iter().all(|s| s["source"] == "bragnan"
        && s["status"] == "active"
        && s["shipped"] == json!({"name": s["name"], "edited": false, "update": false, "retired": false})
        && s["unknown_tools"].is_array()));
    let (_, v) = call(&i.app, get("/api/v1/skills/shipped", &i.ada)).await;
    assert_eq!(v, json!([]));

    let s = named(&i, &i.ada, "proofread").await.unwrap();
    let uri = format!("/api/v1/skills/{}", s["id"].as_str().unwrap());
    let body = json!({"name": "proofread", "description": s["description"], "instructions": "1. Mine.", "tools": []});
    let (st, v) = call(&i.app, req("PUT", &uri, &i.ada, body)).await;
    assert_eq!(
        (st, &v["shipped"]["edited"]),
        (StatusCode::OK, &json!(true)),
        "{v}"
    );
    let restore = |name: &str| format!("/api/v1/skills/shipped/{name}/restore");
    let (st, v) = call(&i.app, req("POST", &restore("proofread"), &i.ada, Value::Null)).await;
    assert_eq!(st, StatusCode::OK, "{v}");
    assert_eq!(
        (&v["instructions"], &v["shipped"]["edited"]),
        (&s["instructions"], &json!(false))
    );

    let (st, _) = call(&i.app, req("DELETE", &uri, &i.ada, Value::Null)).await;
    assert!(st.is_success());
    assert!(named(&i, &i.ada, "proofread").await.is_none());
    let (_, v) = call(&i.app, get("/api/v1/skills/shipped", &i.ada)).await;
    assert_eq!(
        (v.as_array().unwrap().len(), &v[0]["name"], &v[0]["category"]),
        (1, &json!("proofread"), &json!("writing"))
    );
    assert!(
        named(&i, &i.bob, "proofread").await.is_some(),
        "only hers is gone"
    );
    let (st, _) = call(&i.app, req("POST", &restore("proofread"), &i.ada, Value::Null)).await;
    assert_eq!(st, StatusCode::OK);
    assert!(named(&i, &i.ada, "proofread").await.is_some());
    let (st, _) = call(&i.app, req("POST", &restore("nothing"), &i.ada, Value::Null)).await;
    assert_eq!(st, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn a_skill_of_the_catalog_waits_for_review_each_time() {
    let fake = FakeRegistry::start(vec![package("plants", "1.0.0", "1. Look at the list.")]).await;
    let i = instance(&fake).await;
    // Bob is a member: skills add no code to the instance, so he needs nobody.
    let (s, v) = call(&i.app, get("/api/v1/skills/catalog", &i.bob)).await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert_eq!(v["catalog"], json!({"configured": true, "error": null}));
    assert_eq!(v["items"][0]["id"], "org.example.plants");
    assert_eq!(v["items"][0]["installed"], Value::Null);
    let (_, none) = call(&i.app, get("/api/v1/skills/catalog?q=rocket", &i.bob)).await;
    assert_eq!(none["items"], json!([]));
    let (_, apps) = call(&i.app, get("/api/v1/apps/store", &i.bob)).await;
    assert!(
        !apps.to_string().contains("org.example.plants"),
        "a skill is not an app"
    );

    let page_uri = "/api/v1/skills/catalog/org.example.plants";
    let (s, v) = call(&i.app, get(page_uri, &i.bob)).await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert_eq!(v["readme"], "1. Look at the list.");
    let install = format!("{page_uri}/install");
    let (s, v) = call(&i.app, req("POST", &install, &i.bob, Value::Null)).await;
    assert_eq!(s, StatusCode::CREATED, "{v}");
    assert_eq!(
        (&v["status"], &v["source"], &v["name"]),
        (&json!("review"), &json!("catalog"), &json!("plants"))
    );
    assert_eq!(v["origin"]["author"], "Eve");
    assert_eq!(
        v["files"].as_array().unwrap().len(),
        2,
        "its reference and its script came with it"
    );
    let uri = format!("/api/v1/skills/{}", v["id"].as_str().unwrap());
    let approve = json!({"status": "active"});
    let (s, _) = call(
        &i.app,
        req("PUT", &format!("{uri}/status"), &i.bob, approve.clone()),
    )
    .await;
    assert!(s.is_success());
    assert!(named(&i, &i.ada, "plants").await.is_none(), "his alone");

    // A newer version is offered, and waits for review again.
    fake.add(package("plants", "1.1.0", "1. Look at the new list."));
    let (_, v) = call(&i.app, get("/api/v1/skills/catalog", &i.bob)).await;
    assert_eq!(
        (&v["items"][0]["installed"], &v["items"][0]["update"]),
        (&json!("1.0.0"), &json!(true))
    );
    let (s, v) = call(&i.app, req("POST", &install, &i.bob, Value::Null)).await;
    assert_eq!(s, StatusCode::CREATED, "{v}");
    assert_eq!(
        (&v["status"], &v["instructions"]),
        (&json!("review"), &json!("1. Look at the new list."))
    );
    assert!(uri.ends_with(v["id"].as_str().unwrap()), "the same skill");

    // Somebody else's work is not published under his name.
    let (s, v) = call(
        &i.app,
        req("POST", &format!("{uri}/publish"), &i.ada, publish_body()),
    )
    .await;
    assert_eq!(s, StatusCode::NOT_FOUND, "{v}");
    let (s, v) = call(
        &i.app,
        req("POST", &format!("{uri}/publish"), &i.bob, publish_body()),
    )
    .await;
    assert_eq!(
        (s, field_code(&v).as_str()),
        (StatusCode::UNPROCESSABLE_ENTITY, "skill_not_yours")
    );

    // A catalog whose signature is wrong installs nothing.
    fake.add(package("other", "1.0.0", "1. Nothing."));
    fake.spoil("org.example.other");
    let (s, v) = call(
        &i.app,
        req(
            "POST",
            "/api/v1/skills/catalog/org.example.other/install",
            &i.bob,
            Value::Null,
        ),
    )
    .await;
    assert_eq!(
        (s, field_code(&v).as_str()),
        (StatusCode::UNPROCESSABLE_ENTITY, "catalog_bad_signature")
    );
    assert!(named(&i, &i.bob, "other").await.is_none());
}

fn publish_body() -> Value {
    json!({"confirm": true, "title": "Friday review", "version": "1.0.0", "categories": ["productivity"],
           "license": "CC-BY-4.0", "author": "Ada", "notes": "Try it on a Friday"})
}

#[tokio::test]
async fn a_person_publishes_their_own_skill_when_confirmed() {
    let fake = FakeRegistry::start(vec![]).await;
    let i = instance(&fake).await;
    let body = |steps: &str| json!({"name": "friday-review", "description": "Closes the week", "instructions": steps, "tools": ["list_tasks"]});
    let (s, v) = call(
        &i.app,
        req("POST", "/api/v1/skills", &i.ada, body("1. List the tasks.")),
    )
    .await;
    assert_eq!(s, StatusCode::CREATED, "{v}");
    let id = v["id"].as_str().unwrap().to_owned();
    let uri = format!("/api/v1/skills/{id}/publish");

    let mut unconfirmed = publish_body();
    unconfirmed["confirm"] = json!(false);
    let (s, v) = call(&i.app, req("POST", &uri, &i.ada, unconfirmed)).await;
    assert_eq!(
        (s, field_code(&v).as_str()),
        (StatusCode::UNPROCESSABLE_ENTITY, "required")
    );
    let mut nowhere = publish_body();
    nowhere["categories"] = json!([]);
    let (s, _) = call(&i.app, req("POST", &uri, &i.ada, nowhere)).await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);
    let mut lawless = publish_body();
    lawless["license"] = json!("whatever");
    let (s, v) = call(&i.app, req("POST", &uri, &i.ada, lawless)).await;
    assert_eq!(
        (s, field_code(&v).as_str()),
        (StatusCode::UNPROCESSABLE_ENTITY, "invalid_license")
    );
    assert!(fake.publications().is_empty());

    let (s, v) = call(&i.app, req("POST", &uri, &i.ada, publish_body())).await;
    assert_eq!((s, &v["status"]), (StatusCode::CREATED, &json!("pending")), "{v}");
    let sent = fake.publications();
    let (remote, p) = sent.iter().next().unwrap();
    assert!(
        p.app_id.starts_with("skill.p") && p.app_id.ends_with(".friday-review"),
        "{}",
        p.app_id
    );
    assert_eq!(p.notes, "Try it on a Friday");

    fake.decide(remote, true, None);
    sqlx::query("UPDATE app_publications SET checked_at = now() - interval '5 minutes'")
        .execute(i.db.system())
        .await
        .unwrap();
    let (s, v) = call(&i.app, get("/api/v1/skills/publications", &i.ada)).await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert_eq!(
        (
            &v["items"][0]["status"],
            &v["may_publish"],
            &v["next_versions"][&id]
        ),
        (&json!("accepted"), &json!(true), &json!("1.1.0"))
    );
    let (_, apps) = call(&i.app, get("/api/v1/apps/publications", &i.ada)).await;
    assert_eq!(apps, json!([]), "a skill is not listed among the apps");

    // The policy of apps decides who publishes; Bob may not until an administrator opens it.
    let (_, v) = call(&i.app, get("/api/v1/skills/publications", &i.bob)).await;
    assert_eq!(
        (&v["items"], &v["may_publish"], &v["catalog"]),
        (&json!([]), &json!(false), &json!(true))
    );
    let (_, v) = call(&i.app, req("POST", "/api/v1/skills", &i.bob, body("1. His own."))).await;
    let his = format!("/api/v1/skills/{}/publish", v["id"].as_str().unwrap());
    let (s, v) = call(&i.app, req("POST", &his, &i.bob, publish_body())).await;
    assert_eq!(
        (s, field_code(&v).as_str()),
        (StatusCode::UNPROCESSABLE_ENTITY, "publishing_admins_only")
    );
}
