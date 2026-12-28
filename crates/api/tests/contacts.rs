// cspell:ignore Morau Nordlys nordlys
//! Address books (ADR-0192) through the API, against stand-in services on this computer: Google and Outlook signed in
//! through the browser (read only), CardDAV with an app password, a vCard file; found by any part of a name, without
//! accents, and by number; only what changed is read again; a service that always fails is left alone in the end; and
//! nobody reaching another person's contacts. Passwords and tokens are never returned.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::Arc;

use axum::{Router, body::Body};
use bragnan_api::{AppState, router};
use bragnan_calendar::contacts::store::GIVES_UP;
use bragnan_calendar::contacts::sync;
use bragnan_calendar::contacts::testing::{self as standin, Standin};
use bragnan_core::config::Config;
use bragnan_db::testing::fresh_db;
use bragnan_identity::bootstrap::{self, BootstrapState};
use bragnan_oauth::testing::{self as auth, FakeAuth};
use bragnan_vault::{Envelope, Keyring};
use http::{HeaderMap, Request, StatusCode, header};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use tower::ServiceExt;

const PASSWORD: &str = "correct horse battery staple";
const JSON: &str = "application/json";

#[derive(Clone)]
struct Who {
    session: String,
    csrf: String,
}

impl Who {
    fn from(h: &HeaderMap) -> Self {
        let cookie = |name: &str| {
            h.get_all(header::SET_COOKIE)
                .iter()
                .find_map(|v| {
                    let pair = v.to_str().ok()?.split(';').next()?;
                    pair.strip_prefix(&format!("{name}=")).map(str::to_owned)
                })
                .unwrap()
        };
        Who {
            session: cookie("bragnan_session"),
            csrf: cookie("bragnan_csrf"),
        }
    }
}

async fn call(app: &Router, req: Request<Body>) -> (StatusCode, HeaderMap, Value) {
    let res = app.clone().oneshot(req).await.expect("response");
    let (status, headers) = (res.status(), res.headers().clone());
    let bytes = res.into_body().collect().await.expect("body").to_bytes();
    (
        status,
        headers,
        serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    )
}

async fn send(
    app: &Router,
    w: &Who,
    method: &str,
    uri: &str,
    kind: &str,
    body: Body,
) -> (StatusCode, HeaderMap, Value) {
    let req = Request::builder()
        .method(method)
        .uri(uri)
        .header(header::CONTENT_TYPE, kind)
        .header(
            header::COOKIE,
            format!("bragnan_session={}; bragnan_csrf={}", w.session, w.csrf),
        )
        .header("x-csrf-token", &w.csrf)
        .body(body)
        .unwrap();
    call(app, req).await
}

struct Instance {
    app: Router,
    db: bragnan_db::Db,
    envelope: Envelope,
    settings: bragnan_calendar::Settings,
    ada: Who,
    bob: Who,
}

impl Instance {
    async fn ada(&self, method: &str, uri: &str, body: Value) -> (StatusCode, Value) {
        self.by(&self.ada, method, uri, body).await
    }

    async fn by(&self, w: &Who, method: &str, uri: &str, body: Value) -> (StatusCode, Value) {
        let body = if body.is_null() {
            Body::empty()
        } else {
            Body::from(body.to_string())
        };
        let uri = format!("/api/v1/contacts{uri}");
        let (s, _, v) = send(&self.app, w, method, &uri, JSON, body).await;
        (s, v)
    }

    async fn file(&self, query: &str, vcf: &str) -> (StatusCode, Value) {
        let uri = format!("/api/v1/contacts/file?{query}");
        let body = Body::from(vcf.to_owned());
        let (s, _, v) = send(&self.app, &self.ada, "POST", &uri, "text/vcard", body).await;
        (s, v)
    }

    /// The names found by Ada.
    async fn names(&self, q: &str) -> Vec<String> {
        let q: String = url::form_urlencoded::byte_serialize(q.as_bytes()).collect();
        let (s, v) = self.ada("GET", &format!("?q={q}"), Value::Null).await;
        assert_eq!(s, StatusCode::OK, "{v}");
        v["contacts"]
            .as_array()
            .unwrap()
            .iter()
            .map(|c| c["name"].as_str().unwrap().to_owned())
            .collect()
    }

    /// Signs in at a service: the address it was sent to, and where it came back.
    async fn sign_in(&self, fake: &FakeAuth, body: Value) -> (String, String) {
        let (s, v) = self.ada("POST", "/accounts/oauth", body).await;
        assert_eq!(s, StatusCode::CREATED, "{v}");
        let asked = v["url"].as_str().unwrap().to_owned();
        let mut back = url::Url::parse("http://localhost/api/v1/oauth/callback").unwrap();
        back.query_pairs_mut()
            .extend_pairs(fake.consent(&asked).await.iter());
        let uri = format!("{}?{}", back.path(), back.query().unwrap());
        let (s, h, _) = send(&self.app, &self.ada, "GET", &uri, JSON, Body::empty()).await;
        assert_eq!(s, StatusCode::SEE_OTHER);
        (asked, h[header::LOCATION].to_str().unwrap().to_owned())
    }

    /// Everything is due, then the worker comes by.
    async fn worker(&self) -> usize {
        sqlx::query("UPDATE contact_accounts SET next_sync_at = now() WHERE next_sync_at <> 'infinity'")
            .execute(self.db.system())
            .await
            .unwrap();
        sync::due(&self.db, &self.envelope, 10, |_| async {
            Ok(self.settings.clone())
        })
        .await
        .unwrap()
    }
}

async fn instance(books: &Standin, fake: Option<&FakeAuth>, on: bool) -> Instance {
    let db = fresh_db().await;
    let storage = std::env::temp_dir().join(format!("bragnan-contacts-{}", uuid::Uuid::now_v7()));
    let issuer = fake.map(|f| f.issuer.clone());
    let api = books.url.clone();
    let cfg = Config::from_lookup(move |k| {
        let oauth = |path: &str| issuer.as_ref().map(|i| format!("{i}{path}"));
        match k {
            "BRAGNAN_MODE" => Some("test".into()),
            "BRAGNAN_PUBLIC_URL" => Some("http://localhost:3000".into()),
            "DATABASE_URL" => Some("postgres://unused".into()),
            "BRAGNAN_STORAGE_DIR" => Some(storage.to_string_lossy().into_owned()),
            "BRAGNAN_FEATURE_CONTACTS" => Some(if on { "on" } else { "off" }.into()),
            "BRAGNAN_CALENDAR_PRIVATE"
            | "BRAGNAN_CONTACTS_GOOGLE_API_URL"
            | "BRAGNAN_CALENDAR_GRAPH_API_URL" => Some(api.clone()),
            "BRAGNAN_OAUTH_GOOGLE_CLIENT_ID" | "BRAGNAN_OAUTH_MICROSOFT_CLIENT_ID" => {
                oauth("").map(|_| auth::CLIENT_ID.to_owned())
            }
            "BRAGNAN_OAUTH_GOOGLE_CLIENT_SECRET" | "BRAGNAN_OAUTH_MICROSOFT_CLIENT_SECRET" => {
                oauth("").map(|_| auth::CLIENT_SECRET.to_owned())
            }
            "BRAGNAN_OAUTH_GOOGLE_AUTH_URL" | "BRAGNAN_OAUTH_MICROSOFT_AUTH_URL" => oauth("/authorize"),
            "BRAGNAN_OAUTH_GOOGLE_TOKEN_URL" | "BRAGNAN_OAUTH_MICROSOFT_TOKEN_URL" => oauth("/token"),
            "BRAGNAN_OAUTH_GOOGLE_REVOKE_URL" | "BRAGNAN_OAUTH_MICROSOFT_REVOKE_URL" => oauth("/revoke"),
            _ => None,
        }
    })
    .expect("config");
    let settings = bragnan_calendar::Settings::from_config(&cfg);
    let envelope = Envelope::new(Arc::new(Keyring::from_key(1, [7u8; 32])));
    let app = router(AppState::new(cfg, db.clone(), envelope.clone()));
    let BootstrapState::Issued { token, .. } = bootstrap::ensure_token(&db, time::Duration::minutes(5))
        .await
        .unwrap()
    else {
        panic!("token expected");
    };
    let public = |uri: &str, body: Value| {
        Request::post(uri)
            .header(header::CONTENT_TYPE, JSON)
            .body(Body::from(body.to_string()))
            .unwrap()
    };
    let setup = json!({ "token": token.expose(), "email": "ada@example.test", "password": PASSWORD,
                        "display_name": "Ada", "locale": "en", "timezone": "Europe/Paris" });
    let (_, h, _) = call(&app, public("/api/v1/setup/bootstrap", setup)).await;
    let ada = Who::from(&h);
    // Bob shares a workspace with Ada: it gives no access to her contacts.
    let body = |v: Value| Body::from(v.to_string());
    let home = body(json!({ "kind": "family", "name": "Home" }));
    let (_, _, home) = send(&app, &ada, "POST", "/api/v1/workspaces", JSON, home).await;
    let bob = body(json!({ "email": "bob@example.test", "workspace_id": home["id"], "role": "member" }));
    let (_, _, invited) = send(&app, &ada, "POST", "/api/v1/invitations", JSON, bob).await;
    let link = invited["link"].as_str().unwrap();
    let accept = json!({ "token": link.split("token=").nth(1).unwrap(), "display_name": "Bob",
                         "password": "another long passphrase", "locale": "en", "timezone": "UTC" });
    let (_, h, _) = call(&app, public("/api/v1/invitations/accept", accept)).await;
    Instance {
        app,
        db,
        envelope,
        settings,
        ada,
        bob: Who::from(&h),
    }
}

fn person(id: &str, name: &str, email: &str, phone: &str) -> Value {
    json!({ "resourceName": format!("people/{id}"), "etag": id,
            "names": [{ "displayName": name, "metadata": { "primary": true } }],
            "emailAddresses": [{ "value": email, "type": "home" }],
            "phoneNumbers": [{ "value": phone, "type": "mobile" }] })
}

fn card(name: &str, email: &str) -> String {
    format!(
        "BEGIN:VCARD\r\nVERSION:3.0\r\nFN:{name}\r\nEMAIL;TYPE=WORK:{email}\r\nUID:{email}\r\nEND:VCARD\r\n"
    )
}

#[tokio::test]
async fn google_and_outlook_are_read_after_a_sign_in_that_only_reads() {
    let fake = auth::start(auth::Options::default()).await;
    let checker = fake.clone();
    let books = standin::start(Arc::new(move |t: &str| checker.accepts(t))).await;
    books.set_google(vec![
        person("1", "Zoé Moreau", "zoe@example.test", "+33 6 12 34 56 78"),
        person("2", "Marc Olivier", "marc@example.test", "01 23 45 67 89"),
        person("3", "Harbour Office", "office@example.test", "0800 111 222"),
    ]);
    books.set_graph(vec![
        json!({ "id": "g1", "displayName": "Lina Berg", "companyName": "Nordlys",
                "emailAddresses": [{ "address": "lina@example.test" }], "mobilePhone": "+47 900 00 001" }),
    ]);
    let i = instance(&books, Some(&fake), true).await;

    let (asked, back) = i.sign_in(&fake, json!({ "provider": "google" })).await;
    assert!(asked.contains("contacts.readonly"), "{asked}");
    assert!(
        !asked.contains("calendar.events") && !asked.contains("mail.google.com"),
        "{asked}"
    );
    assert_eq!(back, "http://localhost:3000/account/contacts#oauth=connected");
    let (_, back) = i.sign_in(&fake, json!({ "provider": "microsoft" })).await;
    assert!(back.ends_with("#oauth=connected"), "{back}");

    let (_, v) = i.ada("GET", "/accounts", Value::Null).await;
    assert_eq!(
        (v["on"].as_bool(), v["google"].as_bool()),
        (Some(true), Some(true))
    );
    let accounts = v["accounts"].as_array().unwrap().clone();
    assert_eq!(accounts.len(), 2, "{v}");
    assert_eq!(accounts[0]["contacts"], 3, "every page is read: {v}");
    assert_eq!(accounts[0]["oauth_account"], "ada@example.org");

    assert_eq!(i.names("zoe").await, ["Zoé Moreau"], "without its accent");
    assert_eq!(i.names("MOREAU zo").await, ["Zoé Moreau"], "in any order");
    assert_eq!(i.names("Zoe Morau").await, ["Zoé Moreau"], "nearly right");
    assert_eq!(i.names("nordlys").await, ["Lina Berg"]);
    assert_eq!(i.names("marc@example").await, ["Marc Olivier"]);
    assert_eq!(
        i.names("06 12 34 56 78").await,
        ["Zoé Moreau"],
        "written otherwise"
    );
    assert_eq!(i.names("").await.len(), 4);
    assert!(i.names("nobody%").await.is_empty());

    // Bob sees nothing of it.
    let (_, v) = i.by(&i.bob, "GET", "?q=zoe", Value::Null).await;
    assert_eq!(v["contacts"], json!([]));
    let id = accounts[0]["id"].as_str().unwrap();
    for (method, uri) in [
        ("DELETE", format!("/accounts/{id}")),
        ("POST", format!("/accounts/{id}/sync")),
    ] {
        let (s, _) = i.by(&i.bob, method, &uri, Value::Null).await;
        assert_eq!(s, StatusCode::NOT_FOUND, "{method}");
    }

    // The access is taken back at the service: said, and not tried again.
    fake.revoke_everything();
    assert_eq!(i.worker().await, 2);
    let (_, v) = i.ada("GET", "/accounts", Value::Null).await;
    assert_eq!(v["accounts"][0]["status"], "needs_sign_in", "{v}");
    assert_eq!(v["accounts"][0]["given_up"], true);
    assert_eq!(i.worker().await, 0, "nothing is tried without the person");
    assert_eq!(i.names("zoe").await, ["Zoé Moreau"], "what was read stays");
    let again = json!({ "provider": "google", "account_id": id });
    let (_, back) = i.sign_in(&fake, again).await;
    assert!(back.ends_with("#oauth=connected"), "{back}");
    let (_, v) = i.ada("GET", "/accounts", Value::Null).await;
    assert_eq!(v["accounts"].as_array().unwrap().len(), 2);
    assert_eq!(v["accounts"][0]["status"], "ok");

    let (s, _) = i.ada("DELETE", &format!("/accounts/{id}"), Value::Null).await;
    assert_eq!(s, StatusCode::NO_CONTENT);
    assert!(i.names("zoe").await.is_empty());
}

#[tokio::test]
async fn a_server_is_read_again_for_what_changed_and_left_alone_when_it_always_fails() {
    let books = standin::start(Arc::new(|_: &str| false)).await;
    books.put_card("a.vcf", &card("Anna Costa", "anna@example.test"));
    books.put_card("b.vcf", &card("Bruno Costa", "bruno@example.test"));
    let i = instance(&books, None, true).await;
    let new = |password: &str| {
        json!({ "label": "Home server", "url": books.url, "username": standin::USER,
                "password": password })
    };

    let (s, v) = i.ada("POST", "/accounts", new("wrong")).await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);
    assert!(v.to_string().contains("auth_failed"), "{v}");
    let (s, v) = i.ada("POST", "/accounts", new(standin::PASSWORD)).await;
    assert_eq!(s, StatusCode::CREATED, "{v}");
    assert_eq!(
        (v["status"].as_str(), v["contacts"].as_i64()),
        (Some("ok"), Some(2))
    );
    assert!(!v.to_string().contains(standin::PASSWORD));
    let id = v["id"].as_str().unwrap().to_owned();

    // Nothing changed: no card is fetched.
    books.take_log();
    assert_eq!(i.worker().await, 1);
    let log = books.take_log();
    assert!(
        !log.is_empty() && !log.iter().any(|l| l.starts_with("REPORT")),
        "{log:?}"
    );
    books.put_card("b.vcf", &card("Bruno Costa Lima", "bruno@example.test"));
    books.remove_card("a.vcf");
    i.worker().await;
    assert_eq!(i.names("").await, ["Bruno Costa Lima"]);

    // It always fails: tried a limited number of times, then no more until the person asks.
    books.set_down(true);
    let mut tries = 0;
    while i.worker().await > 0 {
        tries += 1;
        assert!(tries <= GIVES_UP, "it never ends");
    }
    assert_eq!(tries, GIVES_UP);
    books.take_log();
    i.worker().await;
    assert!(books.take_log().is_empty());
    let (_, v) = i.ada("GET", "/accounts", Value::Null).await;
    let a = &v["accounts"][0];
    assert_eq!(
        (a["status"].as_str(), a["given_up"].as_bool()),
        (Some("unreachable"), Some(true))
    );
    assert_eq!(i.names("bruno").await.len(), 1, "what was read stays");
    books.set_down(false);
    let (s, v) = i.ada("POST", &format!("/accounts/{id}/sync"), Value::Null).await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(
        (v["status"].as_str(), v["given_up"].as_bool()),
        (Some("ok"), Some(false))
    );

    let (s, v) = i
        .ada("PATCH", &format!("/accounts/{id}"), json!({ "label": "Family" }))
        .await;
    assert_eq!((s, v["label"].as_str()), (StatusCode::OK, Some("Family")));
}

#[tokio::test]
async fn a_file_is_read_once_and_a_new_one_takes_its_place() {
    let books = standin::start(Arc::new(|_: &str| false)).await;
    let i = instance(&books, None, true).await;
    let (s, v) = i.file("label=Phone", "not a card").await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);
    assert!(v.to_string().contains("not_contacts"), "{v}");
    let two = card("Zoé Moreau", "zoe@example.test") + &card("Marc Olivier", "marc@example.test");
    let (s, v) = i.file("label=Phone", &two).await;
    assert_eq!(s, StatusCode::CREATED, "{v}");
    assert_eq!(
        (v["kind"].as_str(), v["contacts"].as_i64()),
        (Some("file"), Some(2))
    );
    assert_eq!(
        (v["label"].as_str(), v["given_up"].as_bool()),
        (Some("Phone"), Some(false))
    );
    assert_eq!(i.worker().await, 0, "a file is not looked at again");
    let id = v["id"].as_str().unwrap();
    let one = card("Zoé Moreau", "zoe@example.test");
    let (s, v) = i.file(&format!("account_id={id}"), &one).await;
    assert_eq!((s, v["contacts"].as_i64()), (StatusCode::CREATED, Some(1)), "{v}");
    assert_eq!(i.names("").await, ["Zoé Moreau"]);

    let captain = card("Nora Hale", "nora@example.test").replace("UID", "TITLE:Captain\r\nUID");
    let (s, v) = i.file(&format!("account_id={id}"), &(one + &captain)).await;
    assert_eq!((s, v["contacts"].as_i64()), (StatusCode::CREATED, Some(2)), "{v}");
    assert_eq!(i.names("captain").await, ["Nora Hale"], "by what somebody does");
    for word in ["work", "label", "value"] {
        assert!(i.names(word).await.is_empty(), "{word} is no word of theirs");
    }
}

#[tokio::test]
async fn nothing_is_connected_nor_read_while_it_is_off() {
    let books = standin::start(Arc::new(|_: &str| false)).await;
    let i = instance(&books, None, false).await;
    let (_, v) = i.ada("GET", "/accounts", Value::Null).await;
    assert_eq!(v["on"], false);
    let new = json!({ "url": books.url, "username": standin::USER, "password": standin::PASSWORD });
    assert_eq!(i.ada("POST", "/accounts", new).await.0, StatusCode::FORBIDDEN);
    let one = card("Anna Costa", "anna@example.test");
    assert_eq!(i.file("label=x", &one).await.0, StatusCode::FORBIDDEN);
    assert!(books.take_log().is_empty());
}
