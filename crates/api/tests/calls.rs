//! Phone calls (ADR-0205) from end to end, with a stand-in for Twilio that rings, answers and speaks as it does, and the
//! offline model that talks: the call is placed once, only its own word opens it, what was said comes back and is
//! erased, and what cannot be placed says why.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::HashMap;
use std::net::SocketAddr;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::{
    Form, Json, Router,
    body::Body,
    extract::{Path, State},
    routing::post,
};
use base64::{Engine, engine::general_purpose::STANDARD};
use bragnan_agent::calls::{self, Brief, Twilio};
use bragnan_api::{AppState, router};
use bragnan_core::config::{Config, SmsConfig};
use bragnan_core::redact::Secret;
use bragnan_db::{Db, Scope, sqlx, testing::fresh_db};
use bragnan_identity::bootstrap::{self, BootstrapState};
use bragnan_vault::{Envelope, Keyring};
use futures_util::{SinkExt, StreamExt};
use http::{HeaderMap, Request, StatusCode, header};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use tokio::net::TcpStream;
use tokio_tungstenite::tungstenite::{Message, client::IntoClientRequest};
use tokio_tungstenite::{WebSocketStream, client_async};
use tower::ServiceExt;
use uuid::Uuid;

const JSON: &str = "application/json";

/// What the telephone does with a call.
#[derive(Clone, Copy, PartialEq)]
enum Does {
    Answers,
    Busy,
    Refuses,
}

#[derive(Clone)]
struct Phone {
    does: Does,
    /// Where Bragnan listens.
    bragnan: SocketAddr,
    /// What was asked of it, and how much sound it was sent.
    placed: Arc<Mutex<Vec<HashMap<String, String>>>>,
    heard: Arc<Mutex<usize>>,
}

const SID: &str = "CA0123456789abcdef0123456789abcdef";

/// The word and the path that the answer of a call names.
fn stream_of(twiml: &str) -> (String, String) {
    let between = |from: &str| {
        twiml
            .split(from)
            .nth(1)
            .unwrap()
            .split('"')
            .next()
            .unwrap()
            .to_owned()
    };
    let url = between("url=\"");
    (url[url.find("/api/").unwrap()..].to_owned(), between("value=\""))
}

async fn open(at: SocketAddr, path: &str, word: &str) -> WebSocketStream<TcpStream> {
    let req = format!("ws://{at}{path}").into_client_request().unwrap();
    let (mut socket, _) = client_async(req, TcpStream::connect(at).await.unwrap())
        .await
        .unwrap();
    let connected = json!({ "event": "connected", "protocol": "Call", "version": "1.0.0" });
    let start = json!({ "event": "start", "sequenceNumber": "1", "streamSid": "MZ1",
        "start": { "streamSid": "MZ1", "callSid": SID, "tracks": ["inbound"],
                   "mediaFormat": { "encoding": "audio/x-mulaw", "sampleRate": 8000, "channels": 1 },
                   "customParameters": { "word": word } } });
    for v in [connected, start] {
        socket.send(Message::text(v.to_string())).await.unwrap();
    }
    socket
}

async fn place(
    State(phone): State<Phone>,
    Form(asked): Form<HashMap<String, String>>,
) -> (StatusCode, Json<Value>) {
    phone.placed.lock().unwrap().push(asked.clone());
    if phone.does == Does::Refuses {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "code": 21215, "message": "Geo permission is not enabled for this country." })),
        );
    }
    if phone.does == Does::Answers {
        let (path, word) = stream_of(&asked["Twiml"]);
        tokio::spawn(async move {
            // Somebody else who knows the address and not the word is not heard.
            let mut other = open(phone.bragnan, &path, "another word").await;
            assert!(!matches!(other.next().await, Some(Ok(Message::Text(_)))));
            let mut socket = open(phone.bragnan, &path, &word).await;
            // A little more than two seconds of silence, faster than on the telephone.
            let silence = STANDARD.encode([0xff; 160]);
            let media = json!({ "event": "media", "streamSid": "MZ1",
                "media": { "track": "inbound", "chunk": "1", "timestamp": "5", "payload": silence } });
            for _ in 0..110 {
                if socket.send(Message::text(media.to_string())).await.is_err() {
                    break;
                }
            }
            while let Some(Ok(Message::Text(t))) = socket.next().await {
                let v: Value = serde_json::from_str(t.as_str()).unwrap();
                assert_eq!(v["streamSid"], "MZ1");
                if v["event"] == "media" {
                    *phone.heard.lock().unwrap() += v["media"]["payload"].as_str().unwrap().len();
                }
            }
        });
    }
    (
        StatusCode::CREATED,
        Json(json!({ "sid": SID, "status": "queued" })),
    )
}

/// Where a call is, for whoever asks; it is also where one is ended.
async fn status(State(phone): State<Phone>, Path(_): Path<(String, String)>) -> Json<Value> {
    Json(json!({ "sid": SID, "status": if phone.does == Does::Busy { "busy" } else { "in-progress" } }))
}

struct Ada {
    db: Db,
    scope: Scope,
    envelope: Envelope,
    run: Uuid,
    phone: Phone,
    twilio: Twilio,
}

async fn send(app: &Router, req: Request<Body>) -> (StatusCode, HeaderMap, Value) {
    let res = app.clone().oneshot(req).await.unwrap();
    let (status, headers) = (res.status(), res.headers().clone());
    let bytes = res.into_body().collect().await.unwrap().to_bytes();
    (
        status,
        headers,
        serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    )
}

async fn serve(app: Router) -> SocketAddr {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let at = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    at
}

impl Ada {
    async fn new(does: Does) -> Self {
        let db = fresh_db().await;
        let storage = std::env::temp_dir().join(format!("bragnan-calls-{}", Uuid::now_v7()));
        let cfg = Config::from_lookup(move |k| match k {
            "BRAGNAN_MODE" => Some("test".into()),
            "BRAGNAN_PUBLIC_URL" => Some("http://localhost:3000".into()),
            "DATABASE_URL" => Some("postgres://unused".into()),
            "BRAGNAN_STORAGE_DIR" => Some(storage.to_string_lossy().into_owned()),
            "BRAGNAN_FEATURE_PHONE_CALLS" => Some("on".into()),
            _ => None,
        })
        .unwrap();
        let envelope = Envelope::new(Arc::new(Keyring::from_key(1, [7u8; 32])));
        let app = router(AppState::new(cfg, db.clone(), envelope.clone()));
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
        let cookies: Vec<String> = h
            .get_all(header::SET_COOKIE)
            .iter()
            .filter_map(|v| Some(v.to_str().ok()?.split(';').next()?.to_owned()))
            .collect();
        let csrf = cookies
            .iter()
            .find_map(|c| c.strip_prefix("bragnan_csrf="))
            .unwrap()
            .to_owned();
        let ask = async |uri: &str, body: Value| {
            let req = Request::post(uri)
                .header(header::CONTENT_TYPE, JSON)
                .header(header::COOKIE, cookies.join("; "))
                .header("x-csrf-token", &csrf)
                .body(Body::from(body.to_string()))
                .unwrap();
            let (status, _, body) = send(&app, req).await;
            assert!(status.is_success(), "{uri}: {body}");
            body
        };
        ask("/api/v1/providers", json!({ "kind": "fake" })).await;
        ask("/api/v1/runs", json!({ "text": "Book a table" })).await;
        let (tenant_id, user_id, run): (Uuid, Uuid, Uuid) =
            sqlx::query_as("SELECT tenant_id, user_id, id FROM runs LIMIT 1")
                .fetch_one(db.system())
                .await
                .unwrap();
        let phone = Phone {
            does,
            bragnan: serve(app).await,
            placed: Arc::default(),
            heard: Arc::default(),
        };
        let stand_in = Router::new()
            .route("/2010-04-01/Accounts/{account}/Calls.json", post(place))
            .route(
                "/2010-04-01/Accounts/{account}/Calls/{sid}",
                post(status).get(status),
            )
            .with_state(phone.clone());
        let api_url = format!("http://{}", serve(stand_in).await);
        let sms = SmsConfig {
            account_sid: "AC1".into(),
            auth_token: Secret::new("t".to_owned()),
            from: "+15005550006".into(),
            api_url,
        };
        Self {
            db,
            scope: Scope { tenant_id, user_id },
            envelope,
            run,
            phone,
            twilio: Twilio::from_config(Some(&sms), "http://localhost:3000").unwrap(),
        }
    }

    async fn call(&self, key: &str) -> Result<calls::Outcome, bragnan_core::Error> {
        let brief = Brief {
            number: "+33123456789".into(),
            who: "Chez Paul".into(),
            goal: "Book a table for four on Friday at eight".into(),
            may_tell: String::new(),
            language: "fr".into(),
        };
        tokio::time::timeout(
            Duration::from_secs(60),
            calls::call(&self.db, self.scope, &self.twilio, self.run, key, &brief),
        )
        .await
        .expect("the call ends")
    }

    async fn in_the_way(&self) -> Option<String> {
        calls::in_the_way(&self.db, self.scope, &self.envelope)
            .await
            .unwrap()
    }
}

#[tokio::test]
async fn a_call_is_placed_once_held_and_told() {
    let ada = Ada::new(Does::Answers).await;
    assert_eq!(ada.in_the_way().await, None);
    let out = ada.call("a").await.unwrap();
    assert_eq!(out.why, "done", "{out:?}");
    assert_eq!(out.result.as_deref(), Some("Offline test call: it is agreed."));
    let said = out.said.unwrap();
    assert!(
        said.starts_with("Them: Offline test talk, turn 1.\nBragnan: "),
        "{said}"
    );
    assert!(*ada.phone.heard.lock().unwrap() > 0, "it was spoken to");

    let placed = ada.phone.placed.lock().unwrap().clone();
    assert_eq!((placed.len(), placed[0]["To"].as_str()), (1, "+33123456789"));
    assert_eq!(
        (placed[0]["From"].as_str(), placed[0]["TimeLimit"].as_str()),
        ("+15005550006", "600")
    );

    // Its words are the request's now, and what it used is counted.
    let (state, words): (String, bool) = sqlx::query_as(
        "SELECT state, brief IS NOT NULL OR said IS NOT NULL OR result IS NOT NULL FROM phone_calls",
    )
    .fetch_one(ada.db.system())
    .await
    .unwrap();
    assert_eq!((state.as_str(), words), ("over", false));
    let used: i64 = sqlx::query_scalar("SELECT count(*) FROM usage_records WHERE run_id IS NULL")
        .fetch_one(ada.db.system())
        .await
        .unwrap();
    assert!(used > 0);

    // The same call of the tool, after a crash, calls nobody again.
    assert_eq!(ada.call("a").await.unwrap().why, "done");
    assert_eq!(ada.phone.placed.lock().unwrap().len(), 1);
}

#[tokio::test]
async fn a_call_that_nobody_takes_says_why() {
    let ada = Ada::new(Does::Busy).await;
    let out = ada.call("a").await.unwrap();
    assert_eq!((out.why.as_str(), out.said), ("busy", None));

    let ada = Ada::new(Does::Refuses).await;
    let no = ada.call("a").await.unwrap_err();
    assert!(
        no.message.contains("Geo permission is not enabled"),
        "{}",
        no.message
    );
    assert_eq!(ada.in_the_way().await, None, "one that failed is not under way");
}

#[tokio::test]
async fn one_call_at_a_time_and_a_few_a_day() {
    let ada = Ada::new(Does::Answers).await;
    let row = async |state: &str| {
        sqlx::query(
            "INSERT INTO phone_calls (id, tenant_id, user_id, call_key, number, state, word_hash, why, ended_at)
             VALUES ($1, $2, $3, $1::text, '+33123456789', $4, '', CASE WHEN $4 = 'over' THEN 'done' END,
                     CASE WHEN $4 = 'over' THEN now() END)",
        )
        .bind(Uuid::now_v7())
        .bind(ada.scope.tenant_id)
        .bind(ada.scope.user_id)
        .bind(state)
        .execute(ada.db.system())
        .await
        .unwrap();
    };
    row("talking").await;
    assert!(ada.in_the_way().await.unwrap().contains("one at a time"));
    sqlx::query("DELETE FROM phone_calls")
        .execute(ada.db.system())
        .await
        .unwrap();
    for _ in 0..calls::A_DAY {
        row("over").await;
    }
    assert!(ada.in_the_way().await.unwrap().contains("which is the most"));
}
