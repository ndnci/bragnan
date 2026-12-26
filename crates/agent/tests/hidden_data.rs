// cspell:ignore Lilas
#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Personal data taken out of what a model receives and put back in what it answers (ADR-0197), against PostgreSQL
//! and a stand-in service that keeps what it was sent.

use std::sync::{Arc, Mutex};

use axum::{Router, body::Body, response::Response, routing::post};
use bragnan_agent::executor::execute;
use bragnan_agent::providers::{self, NewProvider, ProviderRow, ProviderUpdate};
use bragnan_agent::runs;
use bragnan_agent::tools::Registry;
use bragnan_core::config::Mode;
use bragnan_db::{Db, Scope, sqlx, testing::fresh_db};
use bragnan_identity::preferences::PreferencesUpdate;
use bragnan_identity::profile::{self, ProfileUpdate};
use bragnan_providers::Mask;
use serde_json::{Value, json};
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

mod common;
use common::{env, run_job, seed};

/// Answers with the address it was given, in two pieces.
async fn service(sent: Arc<Mutex<Vec<String>>>) -> String {
    let app = Router::new().route(
        "/v1/chat/completions",
        post(move |body: String| {
            let sent = sent.clone();
            async move {
                let v: Value = serde_json::from_str(&body).unwrap();
                let said = v["messages"].to_string();
                let last = said
                    .rfind("@masked.invalid")
                    .map(|at| said[at - 9..at].to_owned());
                sent.lock().unwrap().push(body);
                let piece = |text: String| {
                    let chunk = json!({ "choices": [{ "delta": { "content": text } }] });
                    format!("data: {chunk}\n\n")
                };
                let chunks = [
                    piece(format!("Written to {}", last.unwrap_or("nobody".into()))),
                    piece("@masked.invalid.".into()),
                    "data: {\"choices\":[{\"delta\":{},\"finish_reason\":\"stop\"}]}\n\n".into(),
                ];
                Response::builder()
                    .header("content-type", "text/event-stream")
                    .body(Body::from(chunks.concat()))
                    .unwrap()
            }
        }),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    format!("http://{addr}/v1")
}

async fn connect(db: &Db, who: Scope, kind: &str, base_url: Option<String>) -> ProviderRow {
    let mut tx = db.scoped(who).await.unwrap();
    let new = NewProvider {
        kind: kind.into(),
        allow_private: base_url.is_some(),
        shared: true,
        api_key: base_url
            .is_none()
            .then(|| "sk-0123456789abcdef".to_owned().into()),
        base_url,
        default_model: Some("m".into()),
        ..NewProvider::default()
    };
    let row = providers::create(&mut tx, &env(), who, Mode::Production, new)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    row
}

async fn choose(db: &Db, who: Scope, hide: bool, words: &[&str]) {
    let update = ProfileUpdate {
        preferences: Some(PreferencesUpdate {
            hide_personal: Some(hide),
            hidden_words: Some(words.iter().map(|w| (*w).to_owned()).collect()),
            ..PreferencesUpdate::default()
        }),
        ..ProfileUpdate::default()
    };
    profile::update(db, who, update).await.unwrap();
}

async fn set(db: &Db, who: Scope, id: Uuid, on: bool) -> Result<ProviderRow, bragnan_core::Error> {
    let mut tx = db.scoped(who).await.unwrap();
    let up = ProviderUpdate {
        mask_personal: Some(on),
        ..ProviderUpdate::default()
    };
    let row = providers::update(&mut tx, &env(), who, id, up).await?;
    tx.commit().await.unwrap();
    Ok(row)
}

async fn mask(db: &Db, who: Scope, id: Uuid) -> Option<Mask> {
    let mut tx = db.scoped(who).await.unwrap();
    providers::config(&mut tx, &env(), who, id).await.unwrap().1.mask
}

#[tokio::test]
async fn the_service_receives_stand_ins_and_the_person_reads_the_real_values() {
    let db = fresh_db().await;
    let ada = seed(&db, Uuid::now_v7(), "ada@example.test", true).await;
    let sent = Arc::new(Mutex::new(Vec::new()));
    let row = connect(&db, ada, "openai_compatible", Some(service(sent.clone()).await)).await;
    choose(&db, ada, false, &["rue des Lilas"]).await;
    set(&db, ada, row.id, true).await.unwrap();

    let asked = "Tell eve@example.test, +33 6 12 34 56 78, that Ada moved to 3 Rue des Lilas";
    let job = run_job(&db, ada, asked).await;
    let embedders = bragnan_agent::memory::Embedders::new(
        env(),
        Mode::Production,
        std::env::temp_dir().join("bragnan-no-models"),
    );
    execute(
        &db,
        &env(),
        Mode::Production,
        &Registry::builtin(),
        &embedders,
        &job,
        &CancellationToken::new(),
    )
    .await
    .unwrap();

    let sent = sent.lock().unwrap().clone();
    assert!(!sent.is_empty());
    for body in &sent {
        for value in [
            "eve@example.test",
            "ada@example.test",
            "12 34 56",
            "Rue des Lilas",
        ] {
            assert!(!body.contains(value), "{value} left in {body}");
        }
    }
    let mut tx = db.scoped(ada).await.unwrap();
    let run = runs::get(&mut tx, job.run_id).await.unwrap();
    assert_eq!(run.status, "succeeded", "{:?}", run.error_message);
    // What was asked is kept as it was written, and the answer names the person it is about.
    let said: Vec<String> = sqlx::query_scalar(
        "SELECT content::text FROM messages WHERE conversation_id = $1 ORDER BY created_at",
    )
    .bind(run.conversation_id)
    .fetch_all(&mut *tx)
    .await
    .unwrap();
    assert!(said[0].contains("Rue des Lilas"), "{said:?}");
    assert!(said[1].contains("@example.test."), "{said:?}");
    assert!(!said[1].contains("masked"), "{said:?}");
}

#[tokio::test]
async fn it_is_the_choice_of_the_service_or_of_the_person() {
    let db = fresh_db().await;
    let tenant = Uuid::now_v7();
    let ada = seed(&db, tenant, "ada@example.test", true).await;
    let bob = seed(&db, tenant, "bob@example.test", false).await;
    let far = connect(&db, ada, "openai", None).await;
    // On the network of the person who runs the server.
    let near = connect(
        &db,
        ada,
        "openai_compatible",
        Some("http://127.0.0.1:9/v1".into()),
    )
    .await;
    assert!(!far.mask_personal);
    assert_eq!(mask(&db, ada, far.id).await, None);

    // For herself, everywhere but on her own network.
    choose(&db, ada, true, &["Lilas"]).await;
    let hers = mask(&db, ada, far.id).await.unwrap();
    assert_eq!(hers.words, ["Lilas"]);
    assert_eq!(hers.names, ["Ada"]);
    assert_eq!(mask(&db, ada, near.id).await, None);
    assert_eq!(mask(&db, bob, far.id).await, None, "her choice is hers alone");

    // For everyone who uses the service, wherever it is; only who manages it says so.
    assert!(set(&db, bob, far.id, true).await.is_err());
    set(&db, ada, near.id, true).await.unwrap();
    assert!(mask(&db, ada, near.id).await.is_some());
    assert!(mask(&db, bob, near.id).await.unwrap().words.is_empty());

    // Another change leaves it on.
    let mut tx = db.scoped(ada).await.unwrap();
    let up = ProviderUpdate {
        label: Some("At home".into()),
        ..ProviderUpdate::default()
    };
    let row = providers::update(&mut tx, &env(), ada, near.id, up)
        .await
        .unwrap();
    assert!(row.mask_personal);
}
