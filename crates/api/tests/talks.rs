// cspell:ignore Gljd
//! Talking in real time (ADR-0203) over its real connection, with the offline model that talks: what may begin a talk,
//! what a talk gives Bragnan to do, what it counts, and what ends it.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::Arc;
use std::time::Duration;

use axum::{Router, body::Body};
use bragnan_api::{AppState, router};
use bragnan_core::config::Config;
use bragnan_db::{Db, sqlx, testing::fresh_db};
use bragnan_identity::bootstrap::{self, BootstrapState};
use bragnan_vault::{Envelope, Keyring};
use futures_util::{SinkExt, StreamExt};
use http::{HeaderMap, Request, StatusCode, header};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use tokio::net::TcpStream;
use tokio_tungstenite::tungstenite::{self, Message, client::IntoClientRequest};
use tokio_tungstenite::{WebSocketStream, client_async};
use tower::ServiceExt;
use uuid::Uuid;

const JSON: &str = "application/json";
const TALK: &str = "/api/v1/voice/talk";
const TALKS: &str = "/api/v1/voice/talks";

type Socket = WebSocketStream<TcpStream>;

struct Ada {
    app: Router,
    db: Db,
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
        let storage = std::env::temp_dir().join(format!("bragnan-talks-{}", Uuid::now_v7()));
        let cfg = Config::from_lookup(move |k| match k {
            "BRAGNAN_MODE" => Some("test".into()),
            "BRAGNAN_PUBLIC_URL" => Some("http://localhost:3000".into()),
            "DATABASE_URL" => Some("postgres://unused".into()),
            "BRAGNAN_STORAGE_DIR" => Some(storage.to_string_lossy().into_owned()),
            "BRAGNAN_FEATURE_LIVE_TALK" => Some(switch.split(' ').next().unwrap_or_default().into()),
            "BRAGNAN_FEATURE_TALK_SIGHT" => Some(if switch.ends_with("sight") { "on" } else { "off" }.into()),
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
            db,
        }
    }

    fn cookies(&self) -> String {
        format!("bragnan_session={}; bragnan_csrf={}", self.session, self.csrf)
    }

    async fn call(&self, method: &str, uri: &str, body: Value) -> (StatusCode, Value) {
        let req = Request::builder()
            .method(method)
            .uri(uri)
            .header(header::CONTENT_TYPE, JSON)
            .header(header::COOKIE, self.cookies())
            .header("x-csrf-token", &self.csrf)
            .body(Body::from(body.to_string()))
            .unwrap();
        let (status, _, body) = send(&self.app, req).await;
        (status, body)
    }

    /// The offline model that talks, as a provider: its id.
    async fn add_model(&self) -> Value {
        let (s, p) = self
            .call("POST", "/api/v1/providers", json!({ "kind": "fake" }))
            .await;
        assert_eq!(s, StatusCode::CREATED, "{p}");
        p["id"].clone()
    }

    /// A server that connections can be opened to: its address.
    async fn listen(&self) -> std::net::SocketAddr {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let at = listener.local_addr().unwrap();
        let app = self.app.clone();
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        at
    }

    async fn ticket(&self) -> String {
        let (s, t) = self.call("POST", TALKS, Value::Null).await;
        assert_eq!((s, &t["rate"]), (StatusCode::CREATED, &json!(24_000)), "{t}");
        t["ticket"].as_str().unwrap().to_owned()
    }

    async fn open(&self, at: std::net::SocketAddr, ticket: &str) -> Result<Socket, tungstenite::Error> {
        let mut req = format!("ws://{at}{TALKS}/{ticket}")
            .into_client_request()
            .unwrap();
        req.headers_mut()
            .insert(header::COOKIE, self.cookies().parse().unwrap());
        let stream = TcpStream::connect(at).await.unwrap();
        client_async(req, stream).await.map(|(socket, _)| socket)
    }
}

/// The next thing told of this kind, and how many bytes of sound came before it.
async fn told(socket: &mut Socket, kind: &str) -> (Value, usize) {
    let mut sound = 0;
    let wait = async {
        loop {
            match socket.next().await.expect("the talk goes on").unwrap() {
                Message::Binary(b) => sound += b.len(),
                Message::Text(t) => {
                    let v: Value = serde_json::from_str(t.as_str()).unwrap();
                    if v["type"] == kind {
                        return v;
                    }
                }
                _ => {}
            }
        }
    };
    let v = tokio::time::timeout(Duration::from_secs(20), wait)
        .await
        .unwrap_or_else(|_| panic!("nothing told of `{kind}`"));
    (v, sound)
}

async fn say(socket: &mut Socket, what: Vec<u8>) {
    socket.send(Message::binary(what)).await.unwrap();
}

#[tokio::test]
async fn a_talk_gives_bragnan_what_is_asked_and_says_its_answer() {
    let ada = Ada::new("on").await;
    ada.add_model().await;
    let at = ada.listen().await;
    let ticket = ada.ticket().await;
    let mut talk = ada.open(at, &ticket).await.unwrap();
    assert!(ada.open(at, &ticket).await.is_err(), "a ticket is good once");
    let (ready, _) = told(&mut talk, "ready").await;
    assert_eq!(ready["seconds"], 30 * 60);

    // A second of sound: the model answers by itself, aloud, and it is counted.
    for _ in 0..10 {
        say(&mut talk, vec![0; 4_800]).await;
    }
    assert_eq!(told(&mut talk, "said").await.0["turn"], 1);
    let (cost, sound) = told(&mut talk, "cost").await;
    assert!(sound > 0 && cost["micros"].as_i64().unwrap() > 0, "{cost}");

    // Something to do is an ordinary request of theirs.
    say(&mut talk, b"[[What is on my list?]]".to_vec()).await;
    let (asked, _) = told(&mut talk, "asked").await;
    assert_eq!(asked["request"], "What is on my list?");
    let run: Uuid = asked["run_id"].as_str().unwrap().parse().unwrap();
    let (s, seen) = ada.call("GET", &format!("/api/v1/runs/{run}"), Value::Null).await;
    assert_eq!(s, StatusCode::OK, "{seen}");

    // It waits for the person: the screen is told.
    let status = async |to: &str| {
        sqlx::query("UPDATE runs SET status = $2::run_status WHERE id = $1")
            .bind(run)
            .bind(to)
            .execute(ada.db.system())
            .await
            .unwrap();
    };
    status("waiting_user").await;
    assert_eq!(told(&mut talk, "waits").await.0["waits"], true);
    sqlx::query(
        "INSERT INTO messages (id, tenant_id, conversation_id, user_id, role, content, run_id)
         SELECT gen_random_uuid(), tenant_id, conversation_id, user_id, 'agent', 'Two things.', id FROM runs WHERE id = $1",
    )
    .bind(run)
    .execute(ada.db.system())
    .await
    .unwrap();
    status("succeeded").await;
    assert_eq!(told(&mut talk, "done").await.0["succeeded"], true);
    let (saying, _) = told(&mut talk, "saying").await;
    assert_eq!(saying["text"], "Offline test talk: Two things.");
    told(&mut talk, "cost").await;

    // What it used counts, outside of any request.
    let (calls, micros): (i64, i64) =
        sqlx::query_as("SELECT count(*), sum(cost_micros)::bigint FROM usage_records WHERE run_id IS NULL")
            .fetch_one(ada.db.system())
            .await
            .unwrap();
    assert!(calls == 2 && micros > 0, "{calls} calls, {micros}");

    // Another talk, on whichever device, ends this one.
    let mut other = ada.open(at, &ada.ticket().await).await.unwrap();
    assert_eq!(told(&mut talk, "ended").await.0["why"], "elsewhere");
    told(&mut other, "ready").await;
    other.send(Message::text(r#"{"type":"stop"}"#)).await.unwrap();
    assert_eq!(told(&mut other, "ended").await.0["why"], "you");
}

#[tokio::test]
async fn a_talk_begins_with_a_service_that_can_and_a_page_of_bragnan() {
    let ada = Ada::new("on").await;
    let code = |v: &Value| v["fields"][0]["code"].clone();
    let (s, none) = ada.call("POST", TALKS, Value::Null).await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY, "{none}");
    assert_eq!(code(&none), "no_talk_service");

    let id = ada.add_model().await;
    let (_, talk) = ada.call("GET", TALK, Value::Null).await;
    assert_eq!(talk["services"][0]["provider_id"], id, "{talk}");
    assert_eq!(
        (&talk["offered"], &talk["longest_minutes"]),
        (&json!(true), &json!(30))
    );

    // The model and the voice are of the service.
    let model = &talk["services"][0]["models"][0]["id"];
    let choice = |model: &Value, voice: &str| json!({ "provider_id": id, "model": model, "voice": voice });
    let (s, _) = ada.call("PUT", TALK, choice(model, "nova")).await;
    assert_eq!(s, StatusCode::OK);
    for bad in [
        choice(&json!("another"), "nova"),
        choice(model, "another"),
        json!({ "provider_id": null, "model": model, "voice": null }),
        json!({ "provider_id": Uuid::now_v7(), "model": null, "voice": null }),
    ] {
        let (s, v) = ada.call("PUT", TALK, bad).await;
        assert_eq!(
            (s, code(&v)),
            (StatusCode::UNPROCESSABLE_ENTITY, json!("invalid")),
            "{v}"
        );
    }
    let (_, kept) = ada.call("GET", TALK, Value::Null).await;
    assert_eq!(kept["choice"], choice(model, "nova"));

    // The browser signs a request by itself; only a page of Bragnan has the word that goes with it.
    let foreign = Request::post(TALKS)
        .header(header::COOKIE, ada.cookies())
        .body(Body::empty())
        .unwrap();
    assert_eq!(send(&ada.app, foreign).await.0, StatusCode::FORBIDDEN);
    let at = ada.listen().await;
    assert!(ada.open(at, &Uuid::new_v4().to_string()).await.is_err());
}

#[tokio::test]
async fn nobody_talks_where_an_administrator_did_not_say_yes() {
    let ada = Ada::new("off").await;
    ada.add_model().await;
    let (_, talk) = ada.call("GET", TALK, Value::Null).await;
    assert_eq!(talk["offered"], false);
    let (s, v) = ada.call("POST", TALKS, Value::Null).await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY, "{v}");
    assert_eq!(v["fields"][0]["code"], "feature_off");
}

#[tokio::test]
async fn what_the_person_shows_is_looked_at_where_an_administrator_said_yes() {
    for (switch, says) in [
        ("on", "Offline test talk: I heard you."),
        ("on with sight", "Offline test talk: I see what you show me."),
    ] {
        let ada = Ada::new(switch).await;
        ada.add_model().await;
        let at = ada.listen().await;
        let mut talk = ada.open(at, &ada.ticket().await).await.unwrap();
        told(&mut talk, "ready").await;
        // The first bytes of a JPEG picture, then something that is none.
        for shown in ["/9j/4AAQ", "bm90IGEgcGljdHVyZQ==", "not base64"] {
            let shown = json!({ "type": "shown", "jpeg": shown }).to_string();
            talk.send(Message::text(shown)).await.unwrap();
        }
        say(&mut talk, vec![0; 48_000]).await;
        assert_eq!(told(&mut talk, "saying").await.0["text"], says);
    }
}
