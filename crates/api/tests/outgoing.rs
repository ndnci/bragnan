//! The instance's outgoing email (ADR-0061) through the API, against the GreenMail container of
//! the development stack (`make up`): administrators only, the server is checked before anything
//! is saved, the password is sealed and never comes back, a change is used at once by the API and
//! by the worker's delivery, and the environment wins.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::HashMap;
use std::sync::Arc;

use axum::{Router, body::Body};
use bragnan_api::{AppState, router};
use bragnan_core::config::Config;
use bragnan_db::testing::fresh_db;
use bragnan_db::{Db, sqlx};
use bragnan_identity::bootstrap::{self, BootstrapState};
use bragnan_notify::{deliver, outgoing::Outgoing};
use bragnan_vault::{Envelope, Keyring};
use http::{Request, StatusCode, header};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use tower::ServiceExt;
use uuid::Uuid;

const ACCOUNT: &str = "/api/v1/admin/outgoing-email";
const TEST: &str = "/api/v1/admin/outgoing-email/test";

struct Who {
    session: String,
    csrf: String,
}

fn port(var: &str, default: u16) -> u16 {
    std::env::var(var)
        .ok()
        .and_then(|p| p.parse().ok())
        .unwrap_or(default)
}

fn smtp_port() -> u16 {
    port("BRAGNAN_TEST_SMTP_PORT", 53025)
}

fn mail_api(path: &str) -> String {
    format!(
        "http://127.0.0.1:{}/api/{path}",
        port("BRAGNAN_TEST_MAIL_API_PORT", 53080)
    )
}

async fn mailbox(name: &str) -> (String, String) {
    let address = format!("{name}-{}@example.test", Uuid::now_v7().simple());
    let password = format!("pw-{}", Uuid::now_v7().simple());
    let res = reqwest::Client::new()
        .post(mail_api("user"))
        .json(&json!({ "email": address, "login": address, "password": password }))
        .send()
        .await
        .unwrap_or_else(|e| panic!("the test mail server is not running (make up): {e}"));
    assert!(res.status().is_success(), "{}", res.status());
    (address, password)
}

/// The subjects a mailbox received.
async fn received(address: &str) -> Vec<String> {
    let messages: Value = reqwest::get(mail_api(&format!("user/{address}/messages")))
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    messages
        .as_array()
        .unwrap()
        .iter()
        .map(|m| m["subject"].as_str().unwrap().to_owned())
        .collect()
}

async fn call(app: &Router, req: Request<Body>) -> (StatusCode, http::HeaderMap, Value) {
    let res = app.clone().oneshot(req).await.expect("response");
    let (status, headers) = (res.status(), res.headers().clone());
    let bytes = res.into_body().collect().await.expect("body").to_bytes();
    (
        status,
        headers,
        serde_json::from_slice(&bytes).unwrap_or_default(),
    )
}

fn public(uri: &str, body: &Value) -> Request<Body> {
    Request::post(uri)
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(body.to_string()))
        .unwrap()
}

async fn ask(app: &Router, who: &Who, method: &str, uri: &str, body: Value) -> (StatusCode, Value) {
    let req = Request::builder()
        .method(method)
        .uri(uri)
        .header(header::CONTENT_TYPE, "application/json")
        .header(
            header::COOKIE,
            format!("bragnan_session={}; bragnan_csrf={}", who.session, who.csrf),
        )
        .header("x-csrf-token", &who.csrf)
        .body(if body.is_null() {
            Body::empty()
        } else {
            Body::from(body.to_string())
        })
        .unwrap();
    let (status, _, body) = call(app, req).await;
    (status, body)
}

fn signed_in(headers: &http::HeaderMap) -> Who {
    let get = |name: &str| {
        headers
            .get_all(header::SET_COOKIE)
            .iter()
            .filter_map(|v| v.to_str().ok()?.split(';').next()?.split_once('='))
            .find(|(n, v)| *n == name && !v.is_empty())
            .map(|(_, v)| v.to_owned())
            .unwrap()
    };
    Who {
        session: get("bragnan_session"),
        csrf: get("bragnan_csrf"),
    }
}

fn envelope() -> Envelope {
    Envelope::new(Arc::new(Keyring::from_key(1, [8u8; 32])))
}

fn config(extra: &[(&str, &str)]) -> Config {
    let mut vars: HashMap<String, String> = HashMap::from([
        ("BRAGNAN_MODE".into(), "test".into()),
        ("BRAGNAN_PUBLIC_URL".into(), "http://localhost:3000".into()),
        ("DATABASE_URL".into(), "postgres://unused".into()),
    ]);
    vars.extend(extra.iter().map(|(k, v)| ((*k).into(), (*v).into())));
    Config::from_lookup(|k| vars.get(k).cloned()).expect("config")
}

fn server(db: &Db, cfg: Config) -> Router {
    router(AppState::new(cfg, db.clone(), envelope()))
}

async fn administrator(app: &Router, db: &Db, email: &str) -> Who {
    let BootstrapState::Issued { token, .. } = bootstrap::ensure_token(db, time::Duration::minutes(5))
        .await
        .unwrap()
    else {
        panic!("token expected");
    };
    let body = json!({ "token": token.expose(), "email": email, "password": "correct horse battery staple",
                       "display_name": "Ada", "locale": "en", "timezone": "UTC" });
    let (_, headers, _) = call(app, public("/api/v1/setup/bootstrap", &body)).await;
    signed_in(&headers)
}

async fn member(app: &Router, admin: &Who) -> Who {
    let (s, invitation) = ask(
        app,
        admin,
        "POST",
        "/api/v1/invitations",
        json!({ "email": "bob@example.test" }),
    )
    .await;
    assert!(s.is_success(), "{invitation}");
    let token = invitation["link"]
        .as_str()
        .unwrap()
        .split("token=")
        .nth(1)
        .unwrap();
    let body = json!({ "token": token, "display_name": "Bob", "password": "another long passphrase",
                       "locale": "en", "timezone": "UTC" });
    let (_, headers, _) = call(app, public("/api/v1/invitations/accept", &body)).await;
    signed_in(&headers)
}

fn account(user: &str, password: &str) -> Value {
    json!({ "host": "127.0.0.1", "port": smtp_port(), "security": "none", "username": user,
            "password": password, "from_address": user, "from_name": "Bragnan" })
}

fn first_field(body: &Value) -> (&str, &str) {
    let f = &body["fields"][0];
    (
        f["field"].as_str().unwrap_or_default(),
        f["code"].as_str().unwrap_or_default(),
    )
}

#[tokio::test]
async fn an_administrator_sets_the_outgoing_email_and_everything_uses_it_at_once() {
    let db = fresh_db().await;
    let allowed = format!("127.0.0.1:{}", smtp_port());
    let cfg = config(&[("BRAGNAN_MAIL_PRIVATE_HOSTS", &allowed)]);
    let app = server(&db, cfg.clone());
    let (ada_address, _) = mailbox("ada").await;
    let (sender, password) = mailbox("sender").await;
    let ada = administrator(&app, &db, &ada_address).await;
    let bob = member(&app, &ada).await;

    let (s, view) = ask(&app, &ada, "GET", ACCOUNT, Value::Null).await;
    assert_eq!(s, StatusCode::OK, "{view}");
    assert_eq!(view, json!({ "account": null, "test_address": ada_address }));
    let (s, body) = ask(&app, &ada, "POST", TEST, Value::Null).await;
    assert_eq!(
        (s, first_field(&body)),
        (StatusCode::UNPROCESSABLE_ENTITY, ("server", "required"))
    );

    // Members neither see, change, test nor remove it.
    for (method, uri, body) in [
        ("GET", ACCOUNT, Value::Null),
        ("PUT", ACCOUNT, account(&sender, &password)),
        ("DELETE", ACCOUNT, Value::Null),
        ("POST", TEST, Value::Null),
    ] {
        let (s, _) = ask(&app, &bob, method, uri, body).await;
        assert_eq!(s, StatusCode::FORBIDDEN, "{method} {uri}");
    }

    // A refused sign-in is named and nothing is saved.
    let (s, body) = ask(&app, &ada, "PUT", ACCOUNT, account(&sender, "not-the-password")).await;
    assert_eq!(
        (s, first_field(&body)),
        (StatusCode::UNPROCESSABLE_ENTITY, ("server", "auth_failed"))
    );
    let (_, view) = ask(&app, &ada, "GET", ACCOUNT, Value::Null).await;
    assert_eq!(view["account"], Value::Null);
    let mut nobody = account(&sender, &password);
    nobody["from_address"] = json!("not an address");
    let (_, body) = ask(&app, &ada, "PUT", ACCOUNT, nobody).await;
    assert_eq!(first_field(&body), ("from_address", "invalid"));

    let (s, view) = ask(&app, &ada, "PUT", ACCOUNT, account(&sender, &password)).await;
    assert_eq!(s, StatusCode::OK, "{view}");
    assert_eq!(view["account"]["source"], "app");
    assert_eq!(view["account"]["username"], sender.as_str());
    assert!(
        !view.to_string().contains(&password),
        "the password never comes back"
    );

    // Sealed in the database, and out of reach of the application role.
    let row: String = sqlx::query_scalar("SELECT to_jsonb(m)::text FROM instance_mail m")
        .fetch_one(db.system())
        .await
        .unwrap();
    assert!(!row.contains(&password) && row.contains("ciphertext"));
    let (tenant_id, user_id): (Uuid, Uuid) =
        sqlx::query_as("SELECT tenant_id, id FROM users WHERE email = $1")
            .bind(&ada_address)
            .fetch_one(db.system())
            .await
            .unwrap();
    let mut tx = db.scoped(bragnan_db::Scope { tenant_id, user_id }).await.unwrap();
    let read = sqlx::query("SELECT ciphertext FROM instance_mail")
        .fetch_all(&mut *tx)
        .await;
    assert!(read.is_err(), "the application role cannot read the table");
    drop(tx);

    // The same server process sees it: the test arrives, and email can be turned on.
    let (s, sent) = ask(&app, &ada, "POST", TEST, Value::Null).await;
    assert_eq!((s, &sent["sent"]), (StatusCode::OK, &json!(true)), "{sent}");
    assert_eq!(received(&ada_address).await, vec!["Bragnan can send email"]);
    let (_, view) = ask(&app, &ada, "GET", "/api/v1/notifications/settings", Value::Null).await;
    assert_eq!(view["available"]["email"], true);
    assert_eq!(view["reach"]["email"], "off");
    let mut settings = view["settings"].clone();
    settings["email_enabled"] = json!(true);
    ask(&app, &ada, "PUT", "/api/v1/notifications/settings", settings).await;

    // The worker delivers from it, without having been told.
    let worker = deliver::Channels::new(None, envelope(), cfg.public_url.clone(), cfg.push_contact.clone())
        .with_outgoing(Outgoing::from_config(&cfg).unwrap());
    let (s, sent) = ask(&app, &ada, "POST", "/api/v1/notifications/test", Value::Null).await;
    assert_eq!(s, StatusCode::CREATED, "{sent}");
    deliver::run(db.system(), &worker).await.unwrap();
    let uri = format!(
        "/api/v1/notifications/{}/deliveries",
        sent["id"].as_str().unwrap()
    );
    let (_, deliveries) = ask(&app, &ada, "GET", &uri, Value::Null).await;
    assert_eq!(deliveries[0]["channel"], "email");
    assert_eq!(deliveries[0]["status"], "sent", "{deliveries}");
    assert_eq!(received(&ada_address).await.len(), 2);

    // The password is kept for the same server and user name, and for nothing else.
    let mut renamed = account(&sender, "");
    renamed["password"] = Value::Null;
    renamed["from_name"] = json!("Home");
    let (s, view) = ask(&app, &ada, "PUT", ACCOUNT, renamed.clone()).await;
    assert_eq!(
        (s, &view["account"]["from_name"]),
        (StatusCode::OK, &json!("Home")),
        "{view}"
    );
    renamed["host"] = json!("localhost");
    let (_, body) = ask(&app, &ada, "PUT", ACCOUNT, renamed).await;
    assert_eq!(first_field(&body), ("password", "required"));

    // The environment wins over it, and cannot be changed here.
    let from_env = server(
        &db,
        config(&[
            ("BRAGNAN_SMTP_HOST", "127.0.0.1"),
            ("BRAGNAN_SMTP_PORT", &smtp_port().to_string()),
            ("BRAGNAN_SMTP_SECURITY", "none"),
            ("BRAGNAN_SMTP_FROM", "Operator <operator@example.test>"),
        ]),
    );
    let (_, view) = ask(&from_env, &ada, "GET", ACCOUNT, Value::Null).await;
    assert_eq!(view["account"]["source"], "environment");
    assert_eq!(view["account"]["from_address"], "operator@example.test");
    for (method, body) in [("PUT", account(&sender, &password)), ("DELETE", Value::Null)] {
        let (s, body) = ask(&from_env, &ada, method, ACCOUNT, body).await;
        assert_eq!(
            (s, first_field(&body)),
            (StatusCode::UNPROCESSABLE_ENTITY, ("server", "managed"))
        );
    }

    let (s, view) = ask(&app, &ada, "DELETE", ACCOUNT, Value::Null).await;
    assert_eq!((s, &view["account"]), (StatusCode::OK, &Value::Null));
    let (_, view) = ask(&app, &ada, "GET", "/api/v1/notifications/settings", Value::Null).await;
    assert_eq!(view["reach"]["email"], "not_configured");
}

/// The same egress rules as people's email accounts: a server of the local network is refused
/// unless whoever runs Bragnan listed it.
#[tokio::test]
async fn private_servers_need_the_operators_permission() {
    let db = fresh_db().await;
    let app = server(&db, config(&[]));
    let ada = administrator(&app, &db, "ada@example.test").await;
    let mut a = account("ada@example.test", "whatever");
    let (_, body) = ask(&app, &ada, "PUT", ACCOUNT, a.clone()).await;
    assert_eq!(first_field(&body), ("server", "tls_required"));
    a["security"] = json!("starttls");
    let (s, body) = ask(&app, &ada, "PUT", ACCOUNT, a).await;
    assert_eq!(
        (s, first_field(&body)),
        (StatusCode::UNPROCESSABLE_ENTITY, ("server", "not_allowed"))
    );
}

fn token_of(new: &Value) -> String {
    let link = new["link"].as_str().unwrap();
    link.split("token=").nth(1).unwrap().to_owned()
}

#[tokio::test]
async fn an_invitation_leaves_by_email_and_a_new_link_replaces_the_one_before() {
    const INVITE: &str = "/api/v1/invitations";
    const PREVIEW: &str = "/api/v1/invitations/preview";
    let db = fresh_db().await;
    let allowed = format!("127.0.0.1:{}", smtp_port());
    let app = server(&db, config(&[("BRAGNAN_MAIL_PRIVATE_HOSTS", &allowed)]));
    let (ada_address, _) = mailbox("ada").await;
    let (sender, password) = mailbox("sender").await;
    let (carol_address, _) = mailbox("carol").await;
    let ada = administrator(&app, &db, &ada_address).await;
    let bob = member(&app, &ada).await;
    let preview = async |token: &str| call(&app, public(PREVIEW, &json!({ "token": token }))).await.0;

    // Without an outgoing email, the invitation is made all the same and says why nothing left.
    let to_carol = json!({ "email": carol_address, "send_email": true });
    let (s, first) = ask(&app, &ada, "POST", INVITE, to_carol).await;
    assert_eq!(s, StatusCode::CREATED, "{first}");
    assert_eq!(first["email"], json!({ "sent": false, "reason": "unavailable" }));
    assert_eq!(first["invitation"]["emailed_at"], Value::Null);
    assert_eq!(preview(&token_of(&first)).await, StatusCode::OK);

    let (s, view) = ask(&app, &ada, "PUT", ACCOUNT, account(&sender, &password)).await;
    assert_eq!(s, StatusCode::OK, "{view}");

    // Sent again: another link, in her mailbox; the first one opens nothing any more.
    let renew = format!("{INVITE}/{}/link", first["invitation"]["id"].as_str().unwrap());
    let (s, second) = ask(&app, &ada, "POST", &renew, json!({ "send_email": true })).await;
    assert_eq!(s, StatusCode::OK, "{second}");
    assert_eq!(second["email"], json!({ "sent": true, "reason": null }));
    assert!(second["invitation"]["emailed_at"].is_string(), "{second}");
    assert_eq!(second["invitation"]["id"], first["invitation"]["id"]);
    assert_eq!(received(&carol_address).await, vec!["Ada invites you to Bragnan"]);
    assert_eq!(preview(&token_of(&first)).await, StatusCode::NOT_FOUND);
    assert_eq!(preview(&token_of(&second)).await, StatusCode::OK);

    // Without asking for an email, none leaves, and the list no longer says that one did.
    let (_, third) = ask(&app, &ada, "POST", &renew, json!({})).await;
    assert_eq!(third["email"], Value::Null);
    let (_, sent) = ask(&app, &ada, "GET", INVITE, Value::Null).await;
    assert_eq!(sent[0]["emailed_at"], Value::Null, "{sent}");
    assert_eq!(received(&carol_address).await.len(), 1);

    // Nobody else makes a link that opens an account: not a member, and not the person invited to a
    // space, who sees the invitation in their own list.
    let (s, _) = ask(&app, &bob, "POST", &renew, json!({})).await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    let space = json!({ "name": "Home", "kind": "family" });
    let (s, space) = ask(&app, &ada, "POST", "/api/v1/workspaces", space).await;
    assert!(s.is_success(), "{space}");
    let to_bob = json!({ "email": "bob@example.test", "workspace_id": space["id"] });
    let (s, for_bob) = ask(&app, &ada, "POST", INVITE, to_bob).await;
    assert_eq!(s, StatusCode::CREATED, "{for_bob}");
    let (_, mine) = ask(&app, &bob, "GET", "/api/v1/me/invitations", Value::Null).await;
    assert_eq!(mine[0]["id"], for_bob["invitation"]["id"]);
    let his = format!("{INVITE}/{}/link", for_bob["invitation"]["id"].as_str().unwrap());
    let (s, _) = ask(&app, &bob, "POST", &his, json!({})).await;
    assert_eq!(s, StatusCode::NOT_FOUND);

    // A revoked invitation has no new link.
    let revoked = format!("{INVITE}/{}", first["invitation"]["id"].as_str().unwrap());
    ask(&app, &ada, "DELETE", &revoked, Value::Null).await;
    let (s, _) = ask(&app, &ada, "POST", &renew, json!({})).await;
    assert_eq!(s, StatusCode::NOT_FOUND);
}
