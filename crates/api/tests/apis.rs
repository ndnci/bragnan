//! Connected APIs (ADR-0089) through the API: the key is tried before anything is saved, kept in the
//! vault and never returned; another address needs the key again; what the assistant proposes is
//! the person's to approve.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::Arc;

use axum::{Router, body::Body};
use bragnan_api::{AppState, router};
use bragnan_apis::testing::{self, FakeApi};
use bragnan_core::config::Config;
use bragnan_db::{Scope, sqlx, testing::fresh_db};
use bragnan_identity::bootstrap::{self, BootstrapState};
use bragnan_oauth::testing::{self as auth, FakeAuth};
use http::{HeaderMap, Request, StatusCode, header};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use tower::ServiceExt;

const PASSWORD: &str = "correct horse battery staple";
const KEY: &str = "nk-1234567890abcdef";

async fn call(app: &Router, req: Request<Body>) -> (StatusCode, HeaderMap, Value) {
    let res = app.clone().oneshot(req).await.expect("response");
    let status = res.status();
    let headers = res.headers().clone();
    let bytes = res.into_body().collect().await.expect("body").to_bytes();
    (
        status,
        headers,
        serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    )
}

fn cookie(headers: &HeaderMap, name: &str) -> Option<String> {
    headers.get_all(header::SET_COOKIE).iter().find_map(|v| {
        let pair = v.to_str().ok()?.split(';').next()?;
        pair.strip_prefix(&format!("{name}="))
            .filter(|v| !v.is_empty())
            .map(str::to_owned)
    })
}

struct Instance {
    app: Router,
    db: bragnan_db::Db,
    session: String,
    csrf: String,
}

impl Instance {
    fn web(&self, method: &str, uri: &str, body: Value) -> Request<Body> {
        Request::builder()
            .method(method)
            .uri(uri)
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
            .unwrap()
    }
}

/// An instance whose administrator allowed `private`.
async fn instance(private: String) -> Instance {
    let db = fresh_db().await;
    let storage = std::env::temp_dir().join(format!("bragnan-apis-{}", uuid::Uuid::now_v7()));
    let cfg = Config::from_lookup(move |k| match k {
        "BRAGNAN_MODE" => Some("test".into()),
        "BRAGNAN_PUBLIC_URL" => Some("http://localhost:3000".into()),
        "DATABASE_URL" => Some("postgres://unused".into()),
        "BRAGNAN_STORAGE_DIR" => Some(storage.to_string_lossy().into_owned()),
        "BRAGNAN_API_PRIVATE" => Some(private.clone()),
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
    let (_, h, _) = call(
        &app,
        Request::post("/api/v1/setup/bootstrap")
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(
                json!({ "token": token.expose(), "email": "ada@example.test", "password": PASSWORD,
                        "display_name": "Ada", "locale": "en", "timezone": "UTC" })
                .to_string(),
            ))
            .unwrap(),
    )
    .await;
    Instance {
        app,
        db,
        session: cookie(&h, "bragnan_session").unwrap(),
        csrf: cookie(&h, "bragnan_csrf").unwrap(),
    }
}

impl Instance {
    /// The status and the answer, which never holds a key.
    async fn ask(&self, method: &str, uri: &str, body: Value) -> (StatusCode, Value) {
        let (status, _, v) = call(&self.app, self.web(method, uri, body)).await;
        assert!(!v.to_string().contains(KEY), "{method} {uri} gave the key back");
        (status, v)
    }

    /// Signs in at the service from the connection `id`, as a browser does; returns where it ends.
    async fn sign_in(&self, id: &str, at: &FakeAuth) -> String {
        let (s, v) = self
            .ask("POST", &format!("/api/v1/apis/{id}/sign-in"), Value::Null)
            .await;
        assert_eq!(s, StatusCode::CREATED, "{v}");
        self.come_back(&at.consent(v["url"].as_str().unwrap()).await)
            .await
    }

    async fn come_back(&self, query: &std::collections::HashMap<String, String>) -> String {
        let mut url = url::Url::parse("http://localhost/api/v1/oauth/callback").unwrap();
        url.query_pairs_mut().extend_pairs(query.iter());
        let uri = format!("{}?{}", url.path(), url.query().unwrap());
        let (s, h, _) = call(&self.app, self.web("GET", &uri, Value::Null)).await;
        assert_eq!(s, StatusCode::SEE_OTHER);
        h[header::LOCATION].to_str().unwrap().to_owned()
    }

    async fn scope(&self) -> Scope {
        let (tenant_id, user_id) = sqlx::query_as("SELECT tenant_id, id FROM users")
            .fetch_one(self.db.system())
            .await
            .unwrap();
        Scope { tenant_id, user_id }
    }

    async fn count(&self, table: &str) -> i64 {
        sqlx::query_scalar(sqlx::AssertSqlSafe(format!("SELECT count(*) FROM {table}")))
            .fetch_one(self.db.system())
            .await
            .unwrap()
    }
}

/// The notes, for an API that wants the person's account at `auth`.
fn notes_of_account(api: &FakeApi, auth: &FakeAuth, scopes: &[&str]) -> Value {
    json!({ "base_url": format!("{}/v1", api.origin), "test_path": "/notes",
            "auth": { "as": "account", "authorize_url": format!("{}/authorize", auth.issuer),
                      "token_url": format!("{}/token", auth.issuer), "scopes": scopes } })
}

fn notes(api: &FakeApi) -> Value {
    json!({ "base_url": format!("{}/v1", api.origin), "auth": { "as": "bearer" },
            "openapi_url": format!("{}/openapi.json", api.origin) })
}

fn refused(v: &Value) -> (&str, &str) {
    let f = &v["fields"][0];
    (
        f["field"].as_str().unwrap_or_default(),
        f["code"].as_str().unwrap_or_default(),
    )
}

#[tokio::test]
async fn a_key_is_tried_then_kept_in_the_vault_and_never_returned() {
    let api = testing::start(KEY).await;
    let i = instance(api.origin.clone()).await;
    let add = |key: &str| json!({ "name": "My notes", "setup": notes(&api), "key": { "secret": key } });

    // Refused by the API: nothing is saved, neither the connection nor the key.
    let (s, v) = i.ask("POST", "/api/v1/apis", add("wrong")).await;
    assert_eq!(
        (s, refused(&v).1),
        (StatusCode::UNPROCESSABLE_ENTITY, "unauthorized"),
        "{v}"
    );
    assert_eq!(
        (i.count("api_connections").await, i.count("secrets").await),
        (0, 0)
    );

    let (s, v) = i.ask("POST", "/api/v1/apis", add(KEY)).await;
    assert_eq!(s, StatusCode::CREATED, "{v}");
    assert_eq!(
        (v["operations"].as_i64(), v["allow_changes"].as_bool()),
        (Some(3), Some(false)),
        "{v}"
    );
    let id = v["id"].as_str().unwrap().to_owned();
    let secret = v["key"]["id"].as_str().unwrap().to_owned();
    let (_, item) = i
        .ask("GET", &format!("/api/v1/vault/items/{secret}"), Value::Null)
        .await;
    assert_eq!(item["item"]["name"], "My notes", "{item}");
    let stored: Vec<String> = sqlx::query_scalar(
        "SELECT to_jsonb(c)::text FROM api_connections c UNION ALL SELECT to_jsonb(s)::text FROM secrets s
         UNION ALL SELECT to_jsonb(a)::text FROM audit_log a",
    )
    .fetch_all(i.db.system())
    .await
    .unwrap();
    assert!(stored.len() > 2 && stored.iter().all(|row| !row.contains(KEY)));

    // What it can do, by words.
    let uri = format!("/api/v1/apis/{id}/operations");
    let (_, v) = i.ask("GET", &format!("{uri}?q=delete"), Value::Null).await;
    assert_eq!(
        (v["total"].as_i64(), v["operations"][0]["name"].as_str()),
        (Some(1), Some("deleteNote")),
        "{v}"
    );
    let (_, v) = i
        .ask("GET", &format!("{uri}?q=delete&method=get"), Value::Null)
        .await;
    assert_eq!(v["total"].as_i64(), Some(0), "{v}");
    let (_, v) = i.ask("GET", &format!("{uri}?method=GET"), Value::Null).await;
    let read = v["operations"].as_array().unwrap();
    assert!(
        !read.is_empty() && read.iter().all(|o| o["method"] == "GET"),
        "{v}"
    );

    // Another key is tried before it replaces this one.
    let uri = format!("/api/v1/apis/{id}");
    let (s, _) = i
        .ask("PATCH", &uri, json!({ "key": { "secret": "wrong" } }))
        .await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);
    let (s, v) = i
        .ask("PATCH", &uri, json!({ "allow_changes": true, "name": "Notes" }))
        .await;
    assert_eq!(
        (s, v["allow_changes"].as_bool(), v["key"]["id"].as_str()),
        (StatusCode::OK, Some(true), Some(&*secret)),
        "{v}"
    );

    // A key refused later is shown on the connection, which keeps what it knew.
    api.change_key("another");
    let (s, v) = i.ask("POST", &format!("{uri}/check"), Value::Null).await;
    assert_eq!((s, v["operations"].as_i64()), (StatusCode::OK, Some(3)), "{v}");

    // Removed, its key stays in the vault.
    let (s, _) = i.ask("DELETE", &uri, Value::Null).await;
    assert_eq!((s, i.count("secrets").await), (StatusCode::NO_CONTENT, 1));
    let (s, _) = i.ask("GET", &format!("{uri}/operations"), Value::Null).await;
    assert_eq!(s, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn a_key_never_follows_a_connection_to_another_address() {
    let api = testing::start(KEY).await;
    let other = testing::start(KEY).await;
    let i = instance(format!("{},{}", api.origin, other.origin)).await;
    let new = json!({ "setup": notes(&api), "key": { "secret": KEY } });
    let (s, v) = i.ask("POST", "/api/v1/apis", new).await;
    assert_eq!(
        (s, v["name"].as_str()),
        (StatusCode::CREATED, Some("Fake notes")),
        "the title of its document: {v}"
    );
    let uri = format!("/api/v1/apis/{}", v["id"].as_str().unwrap());
    let secret = v["key"]["id"].clone();

    let before = other.calls().len();
    let moved = json!({ "setup": notes(&other) });
    let (s, v) = i.ask("PATCH", &uri, moved.clone()).await;
    assert_eq!(
        (s, refused(&v)),
        (StatusCode::UNPROCESSABLE_ENTITY, ("secret_id", "required")),
        "{v}"
    );
    assert_eq!(other.calls().len(), before);
    // Chosen again, it is the person's decision.
    let mut again = moved;
    again["secret_id"] = secret;
    let (s, v) = i.ask("PATCH", &uri, again).await;
    assert_eq!(s, StatusCode::OK, "{v}");
}

#[tokio::test]
async fn addresses_documents_and_keys_are_checked() {
    let api = testing::start(KEY).await;
    let i = instance(String::new()).await;
    let key = json!({ "secret": KEY });
    // Not allowed by the administrator: nothing is contacted.
    let (s, v) = i
        .ask(
            "POST",
            "/api/v1/apis",
            json!({ "setup": notes(&api), "key": key }),
        )
        .await;
    assert_eq!(
        (s, refused(&v).0),
        (StatusCode::UNPROCESSABLE_ENTITY, "base_url"),
        "{v}"
    );
    let custom = |more: Value| {
        let mut setup = json!({ "base_url": "https://api.example.invalid", "auth": { "as": "bearer" } });
        for (k, v) in more.as_object().unwrap() {
            setup[k] = v.clone();
        }
        json!({ "name": "X", "setup": setup, "key": key })
    };
    let key_like = format!("sk_live_{}", "a1b2c3d4".repeat(5));
    for (body, field, code) in [
        (
            custom(json!({ "document": "not a document" })),
            "document",
            "not_openapi",
        ),
        (
            custom(json!({ "headers": { "X-Api-Key": key_like } })),
            "headers",
            "contains_secret",
        ),
        (
            json!({ "setup": { "service": "no-such" }, "key": key }),
            "service",
            "unknown",
        ),
        (
            json!({ "name": "X", "setup": { "base_url": "https://api.example.invalid", "auth": { "as": "bearer" } } }),
            "secret_id",
            "required",
        ),
        (
            json!({ "name": "X", "setup": { "base_url": "https://api.example.invalid", "auth": { "as": "basic" } }, "key": key }),
            "key.username",
            "required",
        ),
    ] {
        let (s, v) = i.ask("POST", "/api/v1/apis", body).await;
        assert_eq!(
            (s, refused(&v)),
            (StatusCode::UNPROCESSABLE_ENTITY, (field, code)),
            "{v}"
        );
    }
    // A pasted document needs no network: the API is saved though nothing answers there yet, and says so.
    let document = testing::document().to_string();
    let (s, v) = i
        .ask("POST", "/api/v1/apis", custom(json!({ "document": document })))
        .await;
    assert_eq!(
        (s, v["operations"].as_i64(), v["status"].as_str()),
        (StatusCode::CREATED, Some(3), Some("unreachable")),
        "{v}"
    );
    // Another header: what its document said is still known.
    let uri = format!("/api/v1/apis/{}", v["id"].as_str().unwrap());
    let edit = json!({ "setup": custom(json!({ "headers": { "X-Version": "2" } }))["setup"] });
    let (s, v) = i.ask("PATCH", &uri, edit).await;
    assert_eq!(
        (
            s,
            v["operations"].as_i64(),
            v["setup"]["headers"]["X-Version"].as_str()
        ),
        (StatusCode::OK, Some(3), Some("2")),
        "{v}"
    );
    // The ready-made services are listed.
    let (_, v) = i.ask("GET", "/api/v1/apis/services", Value::Null).await;
    assert!(v.as_array().unwrap().len() >= 50);
}

#[tokio::test]
async fn what_the_assistant_proposes_is_the_persons_to_decide() {
    use bragnan_apis::{Auth, Custom, Kind, Setup, store};
    let api = testing::start(KEY).await;
    let i = instance(api.origin.clone()).await;
    let scope = i.scope().await;
    let proposal = |path: &str| store::Proposal {
        setup: Setup::Custom(Custom {
            kind: Kind::Rest,
            base_url: format!("{}{path}", api.origin),
            auth: Auth::Bearer,
            headers: Default::default(),
            secret_headers: Default::default(),
            openapi_url: Some(format!("{}/openapi.json", api.origin)),
            docs_url: None,
            test_path: None,
        }),
        reason: "To read your notes.".into(),
        allow_changes: true,
        operations: vec![],
    };
    let propose = async |name: &str| {
        let mut tx = i.db.scoped(scope).await.unwrap();
        let c = store::propose(&mut tx, scope, name, &proposal("/v1"))
            .await
            .unwrap();
        tx.commit().await.unwrap();
        c.id
    };
    let id = propose("Notes").await;
    let uri = format!("/api/v1/apis/{id}");
    let (_, v) = i.ask("GET", "/api/v1/apis", Value::Null).await;
    assert_eq!(v[0]["proposal"]["reason"], "To read your notes.", "{v}");

    // Not usable, checked or changed before it is approved; a key is needed, and tried.
    let (s, _) = i.ask("POST", &format!("{uri}/check"), Value::Null).await;
    assert_eq!(s, StatusCode::CONFLICT);
    let approve = format!("{uri}/approve");
    let (s, v) = i.ask("POST", &approve, json!({})).await;
    assert_eq!(
        (s, refused(&v).0),
        (StatusCode::UNPROCESSABLE_ENTITY, "secret_id"),
        "{v}"
    );
    // Reading only, although the assistant asked for more.
    let (s, v) = i.ask("POST", &approve, json!({ "key": { "secret": KEY } })).await;
    assert_eq!(
        (s, v["allow_changes"].as_bool()),
        (StatusCode::OK, Some(false)),
        "{v}"
    );
    assert!(v["proposal"].is_null() && v["operations"] == 3, "{v}");
    let (s, _) = i.ask("POST", &approve, json!({})).await;
    assert_eq!(s, StatusCode::CONFLICT);

    // A change that stays on the same host keeps the key; declined, the connection is as it was.
    let mut tx = i.db.scoped(scope).await.unwrap();
    store::propose_change(&mut tx, scope, id, &proposal(""))
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let (s, _) = i.ask("POST", &format!("{uri}/decline"), Value::Null).await;
    assert_eq!(s, StatusCode::NO_CONTENT);
    let (_, v) = i.ask("GET", "/api/v1/apis", Value::Null).await;
    assert!(v[0]["proposal"].is_null() && v[0]["key"].is_object(), "{v}");

    // Declined before it was ever approved, it is gone.
    let id = propose("Other").await;
    let (s, _) = i
        .ask("POST", &format!("/api/v1/apis/{id}/decline"), Value::Null)
        .await;
    assert_eq!((s, i.count("api_connections").await), (StatusCode::NO_CONTENT, 1));
}

/// A bot's key: `Authorization: Bot <key>`, at an address that says nothing by itself.
fn bot(api: &FakeApi, prefix: &str, test_path: Option<&str>) -> Value {
    json!({ "base_url": format!("{}/bot", api.origin), "test_path": test_path,
            "auth": { "as": "header", "name": "Authorization", "prefix": prefix } })
}

#[tokio::test]
async fn a_key_is_sent_with_the_word_before_it_and_really_tried() {
    let api = testing::start(KEY).await;
    let i = instance(api.origin.clone()).await;
    // Copied with a new line, and the word without its space: both are what people type.
    let key = json!({ "secret": format!(" {KEY}\n") });
    let add = |setup: Value| json!({ "name": "Bot", "setup": setup, "key": key });

    let (s, v) = i
        .ask("POST", "/api/v1/apis", add(bot(&api, "", Some("/me"))))
        .await;
    assert_eq!(
        (s, refused(&v)),
        (StatusCode::UNPROCESSABLE_ENTITY, ("key.secret", "unauthorized")),
        "{v}"
    );
    let (s, v) = i
        .ask("POST", "/api/v1/apis", add(bot(&api, "Bot", Some("/nothing"))))
        .await;
    assert_eq!(
        (s, refused(&v)),
        (StatusCode::UNPROCESSABLE_ENTITY, ("test_path", "not_found")),
        "{v}"
    );
    let (_, v) = i
        .ask("POST", "/api/v1/apis", add(bot(&api, "Bot", Some("me"))))
        .await;
    assert_eq!(refused(&v), ("test_path", "invalid"), "{v}");
    let (s, v) = i
        .ask("POST", "/api/v1/apis", add(bot(&api, "Bot", Some("/me"))))
        .await;
    assert_eq!(
        (s, v["status"].as_str()),
        (StatusCode::CREATED, Some("ok")),
        "{v}"
    );

    // Without an address to try, it answers and nothing more is known, until it is used.
    let (s, v) = i.ask("POST", "/api/v1/apis", add(bot(&api, "Bot", None))).await;
    assert_eq!(
        (s, v["status"].as_str()),
        (StatusCode::CREATED, Some("answers")),
        "{v}"
    );
    assert_eq!(i.count("secrets").await, 1, "the same key is the same item");
    let uri = format!("/api/v1/apis/{}", v["id"].as_str().unwrap());
    let before = api.calls().len();
    let (_, v) = i.ask("POST", &format!("{uri}/check"), Value::Null).await;
    assert_eq!(v["status"], "answers", "{v}");
    assert_eq!(api.calls().len(), before + 1, "a check is a request");
    let id = v["id"].as_str().unwrap().parse().unwrap();
    let scope = i.scope().await;
    bragnan_apis::store::record_use(&i.db, scope, id, 404, None)
        .await
        .unwrap();
    let (_, all) = i.ask("GET", "/api/v1/apis", Value::Null).await;
    let status = |all: &Value| {
        let one = all.as_array().unwrap().iter().find(|c| c["id"] == v["id"]);
        one.unwrap()["status"].as_str().unwrap().to_owned()
    };
    assert_eq!(status(&all), "answers");
    bragnan_apis::store::record_use(&i.db, scope, id, 200, None)
        .await
        .unwrap();
    let (_, all) = i.ask("GET", "/api/v1/apis", Value::Null).await;
    assert_eq!(status(&all), "ok");
}

#[tokio::test]
async fn a_new_key_takes_the_place_of_the_old_one_in_the_vault() {
    let api = testing::start(KEY).await;
    let i = instance(api.origin.clone()).await;
    let add = |name: &str| json!({ "name": name, "setup": notes(&api), "key": { "secret": KEY } });
    let (_, first) = i.ask("POST", "/api/v1/apis", add("First")).await;
    let secret = first["key"]["id"].clone();
    let uri = format!("/api/v1/apis/{}", first["id"].as_str().unwrap());

    // An empty one is refused rather than passed over in silence.
    let (s, v) = i.ask("PATCH", &uri, json!({ "key": { "secret": " " } })).await;
    assert_eq!(
        (s, refused(&v)),
        (StatusCode::UNPROCESSABLE_ENTITY, ("key.secret", "required")),
        "{v}"
    );

    api.change_key("another-key");
    let (s, v) = i
        .ask("PATCH", &uri, json!({ "key": { "secret": "another-key" } }))
        .await;
    assert_eq!((s, &v["key"]["id"]), (StatusCode::OK, &secret), "{v}");
    assert_eq!(i.count("secrets").await, 1);

    // What uses the item, on the item.
    let item = format!("/api/v1/vault/items/{}", secret.as_str().unwrap());
    let (_, v) = i.ask("GET", &item, Value::Null).await;
    assert_eq!(
        (v["used_by"][0]["kind"].as_str(), v["used_by"][0]["name"].as_str()),
        (Some("api"), Some("First")),
        "{v}"
    );

    // Shared by two connections, it is not changed under the other one's feet.
    let again = json!({ "name": "Second", "setup": notes(&api), "secret_id": secret });
    let (s, v) = i.ask("POST", "/api/v1/apis", again).await;
    assert_eq!(s, StatusCode::CREATED, "{v}");
    api.change_key("a-third-key");
    let (s, v) = i
        .ask("PATCH", &uri, json!({ "key": { "secret": "a-third-key" } }))
        .await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert_ne!(v["key"]["id"], secret);
    assert_eq!(i.count("secrets").await, 2);
}

#[tokio::test]
async fn a_refusal_is_not_taken_back_by_an_answer_that_proves_nothing() {
    let api = testing::start(KEY).await;
    let i = instance(api.origin.clone()).await;
    let setup = json!({ "base_url": format!("{}/silent", api.origin), "auth": { "as": "bearer" } });
    let new = json!({ "name": "Silent", "setup": setup, "key": { "secret": KEY } });
    let (_, v) = i.ask("POST", "/api/v1/apis", new).await;
    assert_eq!(v["status"], "answers", "{v}");
    let uri = format!("/api/v1/apis/{}", v["id"].as_str().unwrap());
    let id = v["id"].as_str().unwrap().parse().unwrap();
    let scope = i.scope().await;
    let used = async |status: u16, read: Option<&str>| {
        bragnan_apis::store::record_use(&i.db, scope, id, status, read)
            .await
            .unwrap();
    };
    let check = async || {
        let (_, v) = i.ask("POST", &format!("{uri}/check"), Value::Null).await;
        v["status"].as_str().unwrap().to_owned()
    };

    // Refused while it changed something: nothing can be read again, and its address says nothing.
    used(401, None).await;
    assert_eq!(check().await, "unauthorized");
    // Refused while it read: the same place tells.
    api.change_key("another-key");
    used(401, Some("/notes?limit=3")).await;
    assert_eq!(check().await, "unauthorized");
    api.change_key(KEY);
    assert_eq!(check().await, "ok");
    assert_eq!(api.calls(), ["GET /silent/notes"]);

    // A key refused there does not keep the person from saving: they see it at once.
    let wrong = json!({ "key": { "secret": "nk-wrong" } });
    let (s, v) = i.ask("PATCH", &uri, wrong).await;
    assert_eq!(
        (s, v["status"].as_str()),
        (StatusCode::OK, Some("unauthorized")),
        "{v}"
    );
    // At another address, nothing of it counts.
    let moved = json!({ "setup": { "base_url": format!("{}/silent/", api.origin.replace("127.0.0.1", "localhost")),
                                   "auth": { "as": "none" } } });
    let (_, v) = i.ask("PATCH", &uri, moved).await;
    assert_ne!(v["status"], "unauthorized", "{v}");
}

#[tokio::test]
async fn a_known_service_gets_its_key_the_way_it_wants_it() {
    let api = testing::start(KEY).await;
    let i = instance(api.origin.clone()).await;
    let bearer = json!({ "base_url": format!("{}/bot", api.origin), "auth": { "as": "bearer" } });
    let new = json!({ "name": "Bot", "setup": bearer, "key": { "secret": KEY } });
    // Nobody knows this address yet: the key looks wrong.
    let (s, _) = i.ask("POST", "/api/v1/apis", new.clone()).await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);
    let mut as_bot = new.clone();
    as_bot["setup"]["auth"] = json!({ "as": "header", "name": "Authorization", "prefix": "Bot" });
    let (_, v) = i.ask("POST", "/api/v1/apis", as_bot).await;
    let uri = format!("/api/v1/apis/{}", v["id"].as_str().unwrap());
    // A connection that somebody described wrongly, before Bragnan knew the service.
    sqlx::query("UPDATE api_connections SET setup = jsonb_set(setup, '{auth}', '{\"as\": \"bearer\"}')")
        .execute(i.db.system())
        .await
        .unwrap();
    api.becomes_known();

    let (_, v) = i.ask("POST", &format!("{uri}/check"), Value::Null).await;
    assert_eq!(v["status"], "ok", "{v}");
    assert_eq!(v["setup"]["auth"]["prefix"], "Bot ", "kept as it works: {v}");
    // A new one is right from the start, and a wrong key stays a wrong key.
    let (s, v) = i.ask("POST", "/api/v1/apis", new.clone()).await;
    assert_eq!(
        (s, &v["setup"]["auth"]["prefix"]),
        (StatusCode::CREATED, &json!("Bot ")),
        "{v}"
    );
    let mut wrong = new;
    wrong["key"]["secret"] = json!("nk-wrong");
    let (_, v) = i.ask("POST", "/api/v1/apis", wrong).await;
    assert_eq!(refused(&v), ("key.secret", "unauthorized"), "{v}");
}

#[tokio::test]
async fn a_header_takes_its_value_from_the_vault() {
    let api = testing::start(KEY).await;
    let i = instance(api.origin.clone()).await;
    let item = |name: &str, key: &str| json!({ "kind": "api_key", "name": name, "fields": { "key": key } });
    let (s, app) = i
        .ask("POST", "/api/v1/vault/items", item("App", testing::APP_KEY))
        .await;
    assert_eq!(s, StatusCode::CREATED, "{app}");
    let (_, other) = i
        .ask("POST", "/api/v1/vault/items", item("Other", "nk-other-key"))
        .await;
    let setup = |item: &Value, before: &str| {
        json!({ "base_url": format!("{}/two", api.origin), "auth": { "as": "bearer" }, "test_path": "/echo",
                "headers": { "X-Version": "2" },
                "secret_headers": { "X-App-Key": { "item": item["id"], "before": before } } })
    };
    let add = |setup: Value| json!({ "name": "Two keys", "setup": setup, "key": { "secret": KEY } });
    for wrong in [setup(&other, "App "), setup(&app, "")] {
        let (s, v) = i.ask("POST", "/api/v1/apis", add(wrong)).await;
        assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY, "{v}");
    }
    let nobody = json!({ "id": uuid::Uuid::now_v7() });
    let (_, v) = i.ask("POST", "/api/v1/apis", add(setup(&nobody, "App "))).await;
    assert_eq!(refused(&v), ("headers", "no_key"), "{v}");

    let (s, v) = i.ask("POST", "/api/v1/apis", add(setup(&app, "App "))).await;
    assert_eq!(
        (s, v["status"].as_str()),
        (StatusCode::CREATED, Some("ok")),
        "{v}"
    );
    assert_eq!(v["setup"]["secret_headers"]["X-App-Key"]["item"], app["id"]);
    assert!(!v.to_string().contains(testing::APP_KEY), "{v}");
    let kept: String = sqlx::query_scalar("SELECT setup::text FROM api_connections")
        .fetch_one(i.db.system())
        .await
        .unwrap();
    assert!(!kept.contains(testing::APP_KEY), "{kept}");

    // The same key can be one of the fields a person added to an item.
    let body = json!({ "kind": "api_key", "name": "Both", "fields": { "key": "nk-other-key" },
                       "extra": [{ "label": "App key", "value": testing::APP_KEY }] });
    let (s, both) = i.ask("POST", "/api/v1/vault/items", body).await;
    assert_eq!(s, StatusCode::CREATED, "{both}");
    let named = |field: &Value| {
        let mut setup = setup(&both, "App ");
        setup["secret_headers"]["X-App-Key"]["field"] = field.clone();
        json!({ "name": "One item", "setup": setup, "key": { "secret": KEY } })
    };
    let (s, v2) = i
        .ask("POST", "/api/v1/apis", named(&both["extra"][0]["id"]))
        .await;
    assert_eq!(
        (s, v2["status"].as_str()),
        (StatusCode::CREATED, Some("ok")),
        "{v2}"
    );
    let (_, v2) = i.ask("POST", "/api/v1/apis", named(&json!("gone"))).await;
    assert_eq!(refused(&v2), ("headers", "no_key"), "{v2}");

    // The item says what would stop without it, and the connection says when it is gone.
    let mut tx = i.db.scoped(i.scope().await).await.unwrap();
    let id = app["id"].as_str().unwrap().parse().unwrap();
    let uses = bragnan_vault::items::used_by(&mut tx, id).await.unwrap();
    drop(tx);
    assert_eq!(
        uses.iter().map(|u| u.name.as_str()).collect::<Vec<_>>(),
        ["Two keys"]
    );
    sqlx::query("DELETE FROM secrets WHERE id = $1")
        .bind(id)
        .execute(i.db.system())
        .await
        .unwrap();
    let uri = format!("/api/v1/apis/{}/check", v["id"].as_str().unwrap());
    let (_, v) = i.ask("POST", &uri, Value::Null).await;
    assert_eq!(v["status"], "no_key", "{v}");
}

/// What the service gives in exchange of a sign-in opens the API.
async fn service(o: auth::Options) -> FakeAuth {
    auth::start(auth::Options {
        fixed_access_token: Some(KEY.into()),
        ..o
    })
    .await
}

const CONNECTED: &str = "http://localhost:3000/account/apis#oauth=connected";

#[tokio::test]
async fn an_api_that_wants_an_account_is_signed_in_to_on_the_page_of_the_service() {
    let api = testing::start(KEY).await;
    let at = service(auth::Options::default()).await;
    let i = instance(format!("{},{}", api.origin, at.issuer)).await;
    let app = json!({ "username": auth::CLIENT_ID, "secret": auth::CLIENT_SECRET });
    let setup = notes_of_account(&api, &at, &["notes.read", "offline.access"]);
    let add = |key: Value| json!({ "name": "My notes", "setup": setup, "key": key });

    // The address to register at the service is said before anything is saved.
    let (_, v) = i.ask("GET", "/api/v1/oauth/providers", Value::Null).await;
    assert_eq!(v["callback_url"], "http://localhost:3000/api/v1/oauth/callback");

    // An app has two parts.
    let (_, v) = i
        .ask("POST", "/api/v1/apis", add(json!({ "secret": "alone" })))
        .await;
    assert_eq!(refused(&v), ("key.username", "required"), "{v}");

    // Saved with its app; nothing is called before the person has signed in.
    let (s, v) = i.ask("POST", "/api/v1/apis", add(app.clone())).await;
    assert_eq!(s, StatusCode::CREATED, "{v}");
    assert_eq!(v["status"], "sign_in", "{v}");
    assert!(api.calls().is_empty() && at.log().is_empty());
    let id = v["id"].as_str().unwrap().to_owned();
    let uri = format!("/api/v1/apis/{id}");
    let (_, v) = i.ask("POST", &format!("{uri}/check"), Value::Null).await;
    assert_eq!(v["status"], "sign_in", "{v}");

    // The service's page is asked for what was described, and for the callback of this instance.
    let (_, v) = i.ask("POST", &format!("{uri}/sign-in"), Value::Null).await;
    let page = url::Url::parse(v["url"].as_str().unwrap()).unwrap();
    let asked: std::collections::HashMap<_, _> = page.query_pairs().into_owned().collect();
    assert_eq!(asked["scope"], "notes.read offline.access");
    assert_eq!(asked["client_id"], auth::CLIENT_ID);
    assert_eq!(
        asked["redirect_uri"],
        "http://localhost:3000/api/v1/oauth/callback"
    );
    assert!(!page.as_str().contains(auth::CLIENT_SECRET));
    assert_eq!(i.come_back(&at.consent(page.as_str()).await).await, CONNECTED);
    let (_, v) = i.ask("GET", "/api/v1/apis", Value::Null).await;
    assert_eq!(v[0]["status"], "ok", "{v}");
    assert_eq!(api.calls(), ["GET /v1/notes"]);
    let (_, v) = i.ask("GET", "/api/v1/oauth/connections", Value::Null).await;
    assert_eq!(
        (v[0]["provider"].as_str(), v[0]["used_by"].as_str()),
        (Some("api"), Some("My notes")),
        "{v}"
    );

    // Another name changes nothing of the sign-in; the same app for other rights is a new one.
    let (_, v) = i
        .ask(
            "PATCH",
            &uri,
            json!({ "name": "Notes", "setup": notes_of_account(&api, &at, &["notes.read", "offline.access"]) }),
        )
        .await;
    assert_eq!(v["status"], "ok", "{v}");
    let (_, v) = i
        .ask(
            "PATCH",
            &uri,
            json!({ "setup": notes_of_account(&api, &at, &["notes.write"]) }),
        )
        .await;
    assert_eq!(v["status"], "sign_in", "{v}");
    assert_eq!(i.count("oauth_connections").await, 0);
    assert_eq!(i.sign_in(&id, &at).await, CONNECTED);

    // The service forgot it: the person is told to sign in again, and does.
    at.revoke_everything();
    sqlx::query("UPDATE oauth_connections SET access_expires_at = now()")
        .execute(i.db.system())
        .await
        .unwrap();
    let (_, v) = i.ask("POST", &format!("{uri}/check"), Value::Null).await;
    assert_eq!(v["status"], "sign_in", "{v}");
    assert_eq!(i.sign_in(&id, &at).await, CONNECTED);
    assert_eq!(i.count("oauth_connections").await, 1);

    // Removed with its sign-in.
    let (s, _) = i.ask("DELETE", &uri, Value::Null).await;
    assert_eq!(s, StatusCode::NO_CONTENT);
    assert_eq!(i.count("oauth_connections").await, 0);
}

#[tokio::test]
async fn a_sign_in_for_an_app_that_changed_meanwhile_is_not_used() {
    let api = testing::start(KEY).await;
    // This one does not look for the client in the header.
    let at = service(auth::Options {
        client_in_body: true,
        ..auth::Options::default()
    })
    .await;
    let i = instance(format!("{},{}", api.origin, at.issuer)).await;
    let (_, v) = i
        .ask(
            "POST",
            "/api/v1/apis",
            json!({ "name": "Notes", "setup": notes_of_account(&api, &at, &["a"]),
                    "key": { "username": auth::CLIENT_ID, "secret": auth::CLIENT_SECRET } }),
        )
        .await;
    let id = v["id"].as_str().unwrap().to_owned();
    let uri = format!("/api/v1/apis/{id}");
    let (_, started) = i.ask("POST", &format!("{uri}/sign-in"), Value::Null).await;
    let back = at.consent(started["url"].as_str().unwrap()).await;
    let (s, v) = i
        .ask(
            "PATCH",
            &uri,
            json!({ "setup": notes_of_account(&api, &at, &["b"]) }),
        )
        .await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert_eq!(
        i.come_back(&back).await,
        "http://localhost:3000/account/apis#oauth=expired"
    );
    assert_eq!(i.count("oauth_connections").await, 0);
    assert!(api.calls().is_empty());

    assert_eq!(i.sign_in(&id, &at).await, CONNECTED);
    // Renewed the way that worked.
    sqlx::query("UPDATE oauth_connections SET access_expires_at = now()")
        .execute(i.db.system())
        .await
        .unwrap();
    let (_, v) = i.ask("POST", &format!("{uri}/check"), Value::Null).await;
    assert_eq!(v["status"], "ok", "{v}");
    assert!(at.log().contains(&"token:refresh_token".to_owned()));
}
