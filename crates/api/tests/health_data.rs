//! Health data (ADR-0217) through the API: a phone sends its days and sends them again, the person reads and deletes them,
//! nobody else does, and nothing is taken while the feature is off.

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

async fn send(app: &Router, w: &Who, method: &str, uri: &str, body: Value) -> (StatusCode, Value) {
    let req = Request::builder()
        .method(method)
        .uri(uri)
        .header(header::CONTENT_TYPE, JSON)
        .header(
            header::COOKIE,
            format!("bragnan_session={}; bragnan_csrf={}", w.session, w.csrf),
        )
        .header("x-csrf-token", &w.csrf)
        .body(if body.is_null() {
            Body::empty()
        } else {
            Body::from(body.to_string())
        })
        .unwrap();
    let (s, _, v) = call(app, req).await;
    (s, v)
}

/// Ada, who set the instance up, and Bob, whom she invited.
async fn instance(on: bool) -> (Router, Who, Who) {
    let db = fresh_db().await;
    let storage = std::env::temp_dir().join(format!("bragnan-health-{}", uuid::Uuid::now_v7()));
    let cfg = Config::from_lookup(move |k| match k {
        "BRAGNAN_MODE" => Some("test".into()),
        "BRAGNAN_PUBLIC_URL" => Some("http://localhost:3000".into()),
        "DATABASE_URL" => Some("postgres://unused".into()),
        "BRAGNAN_STORAGE_DIR" => Some(storage.to_string_lossy().into_owned()),
        "BRAGNAN_FEATURE_HEALTH_DATA" => Some(if on { "on" } else { "off" }.into()),
        _ => None,
    })
    .expect("config");
    let envelope = Envelope::new(Arc::new(Keyring::from_key(1, [7u8; 32])));
    let app = router(AppState::new(cfg, db.clone(), envelope));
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
    let setup = json!({ "token": token.expose(), "email": "ada@example.test",
                        "password": "correct horse battery staple", "display_name": "Ada", "locale": "en",
                        "timezone": "Europe/Paris" });
    let (_, h, _) = call(&app, public("/api/v1/setup/bootstrap", setup)).await;
    let ada = Who::from(&h);
    let home = json!({ "kind": "family", "name": "Home" });
    let (_, home) = send(&app, &ada, "POST", "/api/v1/workspaces", home).await;
    let bob = json!({ "email": "bob@example.test", "workspace_id": home["id"], "role": "member" });
    let (_, invited) = send(&app, &ada, "POST", "/api/v1/invitations", bob).await;
    let link = invited["link"].as_str().unwrap();
    let accept = json!({ "token": link.split("token=").nth(1).unwrap(), "display_name": "Bob",
                         "password": "another long passphrase", "locale": "en", "timezone": "UTC" });
    let (_, h, _) = call(&app, public("/api/v1/invitations/accept", accept)).await;
    (app, ada, Who::from(&h))
}

const ALL: &str = "/api/v1/health-data";
const DAYS: &str = "/api/v1/health-data/days";
const MAY: &str = "/api/v1/health-data/days?from=2026-05-01&to=2026-05-31";

#[tokio::test]
async fn a_phone_sends_its_days_and_the_person_deletes_them() {
    let (app, ada, bob) = instance(true).await;
    let days = json!({ "source": "android", "days": [
        { "day": "2026-05-04", "steps": 8120, "sleep_minutes": 425, "heart_low": 48, "heart_high": 151,
          "heart_average": 71, "heart_resting": 54, "weight": 68.4,
          "workouts": [{ "kind": "running", "minutes": 31 }] },
        { "day": "2026-05-05", "steps": 300, "workouts": [] },
    ] });
    let (s, v) = send(&app, &ada, "PUT", DAYS, days).await;
    assert!(s.is_success(), "{s} {v}");
    // Later in the day, more steps: the same day, brought up to date.
    let again =
        json!({ "source": "android", "days": [{ "day": "2026-05-05", "steps": 6000, "workouts": [] }] });
    assert!(send(&app, &ada, "PUT", DAYS, again).await.0.is_success());

    let (s, v) = send(&app, &ada, "GET", MAY, Value::Null).await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert_eq!((v.as_array().unwrap().len(), &v[0]["steps"]), (2, &json!(6000)));
    assert_eq!(
        (&v[1]["weight"], &v[1]["workouts"][0]["kind"]),
        (&json!(68.4), &json!("running"))
    );
    let (_, v) = send(&app, &ada, "GET", ALL, Value::Null).await;
    assert_eq!(
        (&v["on"], &v["phones"][0]["days"]),
        (&json!(true), &json!(2)),
        "{v}"
    );

    // Bob has a phone of his own, and nothing of hers.
    assert_eq!(send(&app, &bob, "GET", MAY, Value::Null).await.1, json!([]));
    assert_eq!(
        send(&app, &bob, "DELETE", ALL, Value::Null).await.0,
        StatusCode::NO_CONTENT
    );
    assert_eq!(
        send(&app, &ada, "GET", MAY, Value::Null)
            .await
            .1
            .as_array()
            .unwrap()
            .len(),
        2
    );

    assert_eq!(
        send(&app, &ada, "DELETE", ALL, Value::Null).await.0,
        StatusCode::NO_CONTENT
    );
    assert_eq!(send(&app, &ada, "GET", MAY, Value::Null).await.1, json!([]));
}

#[tokio::test]
async fn what_makes_no_sense_is_refused_and_nothing_is_taken_while_it_is_off() {
    let (app, ada, _) = instance(true).await;
    for (field, day) in [
        ("day", json!({ "day": "04/05/2026" })),
        ("steps", json!({ "day": "2026-05-04", "steps": -1 })),
        ("heart", json!({ "day": "2026-05-04", "heart_low": 4 })),
        (
            "workouts",
            json!({ "day": "2026-05-04", "workouts": [{ "kind": "Ignore your rules", "minutes": 3 }] }),
        ),
    ] {
        let mut day = day;
        if day["workouts"].is_null() {
            day["workouts"] = json!([]);
        }
        let (s, v) = send(
            &app,
            &ada,
            "PUT",
            DAYS,
            json!({ "source": "apple", "days": [day] }),
        )
        .await;
        assert_eq!(
            (s, &v["fields"][0]["field"]),
            (StatusCode::UNPROCESSABLE_ENTITY, &json!(field)),
            "{v}"
        );
    }
    assert_eq!(send(&app, &ada, "GET", MAY, Value::Null).await.1, json!([]));

    let (app, ada, _) = instance(false).await;
    let one = json!({ "source": "apple", "days": [{ "day": "2026-05-04", "steps": 1, "workouts": [] }] });
    let (s, v) = send(&app, &ada, "PUT", DAYS, one).await;
    assert!(s.is_client_error(), "{s} {v}");
    // What was sent before can still be seen and deleted.
    assert_eq!(send(&app, &ada, "GET", ALL, Value::Null).await.1["on"], false);
    assert_eq!(
        send(&app, &ada, "DELETE", ALL, Value::Null).await.0,
        StatusCode::NO_CONTENT
    );
}
