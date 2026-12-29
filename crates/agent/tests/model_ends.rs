#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Models that a service is about to stop (ADR-0168), against PostgreSQL and a local server whose list changes.

use std::sync::{Arc, Mutex};

use axum::{Json, Router, routing::get};
use bragnan_agent::model_ends::refresh;
use bragnan_agent::providers::{self, NewProvider};
use bragnan_core::config::Mode;
use bragnan_db::{Db, Scope, sqlx, testing::fresh_db};
use serde_json::{Value, json};
use time::{Duration, OffsetDateTime};
use uuid::Uuid;

mod common;
use common::{env, seed};

type List = Arc<Mutex<Value>>;

/// A service whose list of models is what the test last wrote.
async fn service(list: List) -> String {
    let app = Router::new().route(
        "/v1/models",
        get(move || {
            let now = list.lock().unwrap().clone();
            async move { Json(json!({ "data": now })) }
        }),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    format!("http://{addr}/v1")
}

async fn provider(db: &Db, admin: Scope, base: &str) -> Uuid {
    let mut tx = db.scoped(admin).await.unwrap();
    let new = NewProvider {
        kind: "openai_compatible".into(),
        label: Some("The service".into()),
        base_url: Some(base.into()),
        api_key: None,
        default_model: Some("old".into()),
        shared: true,
        allow_private: true,
        names_app: None,
    };
    let row = providers::create(&mut tx, &env(), admin, Mode::Production, new)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    row.id
}

/// What each person was told, oldest first.
async fn told(db: &Db) -> Vec<(Uuid, String, String, String)> {
    sqlx::query_as(
        "SELECT user_id, title, coalesce(body, ''), subject->>'id' FROM notifications
         WHERE kind = 'models.ending' ORDER BY created_at, user_id",
    )
    .fetch_all(db.system())
    .await
    .unwrap()
}

/// The next day: the lists are due again.
async fn tomorrow(db: &Db) {
    sqlx::query("UPDATE model_providers SET models_fetched_at = now() - interval '1 day'")
        .execute(db.system())
        .await
        .unwrap();
}

fn in_days(days: i64) -> String {
    (OffsetDateTime::now_utc().date() + Duration::days(days)).to_string()
}

#[tokio::test]
async fn whoever_chose_a_model_that_ends_is_told_once_each_time() {
    let db = fresh_db().await;
    let tenant = Uuid::now_v7();
    let owner = seed(&db, tenant, "ada@example.com", true).await;
    let member = seed(&db, tenant, "bob@example.com", false).await;
    let other = seed(&db, tenant, "eve@example.com", false).await;
    let list: List = Arc::new(Mutex::new(json!([{ "id": "old" }, { "id": "new" }])));
    let id = provider(&db, owner, &service(list.clone()).await).await;
    sqlx::query(
        "INSERT INTO model_choices (user_id, tenant_id, provider_id, model) VALUES ($1, $2, $3, 'old')",
    )
    .bind(member.user_id)
    .bind(tenant)
    .bind(id)
    .execute(db.system())
    .await
    .unwrap();

    // Nothing ends.
    refresh(&db, &env(), Mode::Production).await.unwrap();
    assert!(told(&db).await.is_empty());

    // It ends in a month: who looks after the models and who chose it are told, once.
    let day = in_days(30);
    *list.lock().unwrap() = json!([{ "id": "old", "shutdown_date": day, "deprecation_replacement_model": "new" }, { "id": "new" }]);
    for _ in 0..2 {
        tomorrow(&db).await;
        refresh(&db, &env(), Mode::Production).await.unwrap();
    }
    let first = told(&db).await;
    assert_eq!(first.len(), 2, "{first:?}");
    for (user, title, body, screen) in &first {
        assert!(title.contains("old") && title.contains(&day), "{title}");
        assert!(body.contains("The service") && body.contains("new"), "{body}");
        assert_eq!(
            screen,
            if *user == owner.user_id {
                "providers"
            } else {
                "models"
            }
        );
        assert_ne!(*user, other.user_id);
    }

    // A last time the week before.
    *list.lock().unwrap() = json!([{ "id": "old", "shutdown_date": in_days(5) }, { "id": "new" }]);
    tomorrow(&db).await;
    refresh(&db, &env(), Mode::Production).await.unwrap();
    assert_eq!(told(&db).await.len(), 4);

    // Nobody picks it by itself any more.
    let mut tx = db.scoped(owner).await.unwrap();
    let row = providers::get(&mut tx, id).await.unwrap();
    assert_eq!(
        row.listed_for(bragnan_providers::ModelUse::Chat).first().unwrap(),
        "new"
    );
}

#[tokio::test]
async fn a_model_taken_out_of_the_list_is_told_and_an_empty_list_says_nothing() {
    let db = fresh_db().await;
    let owner = seed(&db, Uuid::now_v7(), "ada@example.com", true).await;
    let list: List = Arc::new(Mutex::new(json!([{ "id": "old" }, { "id": "new" }])));
    let id = provider(&db, owner, &service(list.clone()).await).await;
    refresh(&db, &env(), Mode::Production).await.unwrap();

    *list.lock().unwrap() = json!([]);
    tomorrow(&db).await;
    refresh(&db, &env(), Mode::Production).await.unwrap();
    assert!(told(&db).await.is_empty());
    let mut tx = db.scoped(owner).await.unwrap();
    assert_eq!(providers::get(&mut tx, id).await.unwrap().listed().len(), 2);
    drop(tx);

    *list.lock().unwrap() = json!([{ "id": "new" }]);
    for _ in 0..2 {
        tomorrow(&db).await;
        refresh(&db, &env(), Mode::Production).await.unwrap();
    }
    let told = told(&db).await;
    assert_eq!(told.len(), 1, "{told:?}");
    assert!(told[0].1.contains("old") && told[0].2.contains("The service"));
}
