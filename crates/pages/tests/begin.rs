#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Every page to begin with, on a real database: what it holds is what its widgets accept, two of the same never share their data,
//! and nothing that the instance or the person lacks is put on it.

use bragnan_db::testing::fresh_db;
use bragnan_db::{Db, Scope, sqlx};
use bragnan_pages::{Here, Page, PageRequest, create, starts, values};
use serde_json::{Value, json};
use uuid::Uuid;

const EVERYTHING: Here<'static> = Here {
    has: &|_| true,
    may_connect: true,
};

async fn person(db: &Db, locale: &str) -> Scope {
    let (tenant, user, space) = (Uuid::now_v7(), Uuid::now_v7(), Uuid::now_v7());
    let pool = db.system();
    sqlx::query("INSERT INTO tenants (id, name) VALUES ($1, 't')")
        .bind(tenant)
        .execute(pool)
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO users (id, tenant_id, email, display_name, locale) VALUES ($1, $2, $3, 'Ada', $4)",
    )
    .bind(user)
    .bind(tenant)
    .bind(format!("{user}@example.test"))
    .bind(locale)
    .execute(pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO workspaces (id, tenant_id, kind, name, created_by) VALUES ($1, $2, 'personal', 'P', $3)",
    )
    .bind(space)
    .bind(tenant)
    .bind(user)
    .execute(pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO memberships (tenant_id, workspace_id, user_id, role) VALUES ($1, $2, $3, 'owner')",
    )
    .bind(tenant)
    .bind(space)
    .bind(user)
    .execute(pool)
    .await
    .unwrap();
    Scope {
        tenant_id: tenant,
        user_id: user,
    }
}

async fn begun(db: &Db, scope: Scope, start: &str, here: &Here<'_>) -> Result<Page, String> {
    let mut tx = db.scoped(scope).await.unwrap();
    let req = PageRequest {
        name: Some(start.to_owned()),
        start: Some(start.to_owned()),
        ..PageRequest::default()
    };
    let made = create(&mut tx, &req, here).await.map_err(|e| format!("{e:?}"))?;
    tx.commit().await.unwrap();
    Ok(made)
}

async fn data(db: &Db, scope: Scope) -> Vec<values::Value> {
    let mut tx = db.scoped(scope).await.unwrap();
    values::list(&mut tx).await.unwrap()
}

fn config<'a>(page: &'a Page, kind: &str) -> &'a Value {
    &page.tiles.iter().find(|t| t.kind == kind).unwrap().config
}

#[tokio::test]
async fn every_start_makes_its_page_in_every_language() {
    let db = fresh_db().await;
    for locale in bragnan_core::locale::codes() {
        let ada = person(&db, locale).await;
        for start in starts() {
            let page = begun(&db, ada, &start.id, &EVERYTHING).await;
            let page = page.unwrap_or_else(|e| panic!("{locale} {}: {e}", start.id));
            assert_eq!(page.tiles.len(), start.tiles.len(), "{locale} {}", start.id);
            for t in &page.tiles {
                let whole = format!("{:?} {}", t.title, t.config);
                assert!(
                    !whole.contains("\"@") && !whole.contains('~'),
                    "{locale} {}: {whole}",
                    start.id
                );
            }
        }
        // What is worked out is worth something; what an API says waits to be read, and the city to be chosen.
        for v in data(&db, ada).await {
            let api = matches!(v.source, Some(values::Source::Api { .. }));
            assert_eq!(v.value.is_none(), api || v.everywhere, "{locale}: {v:?}");
        }
    }
}

#[tokio::test]
async fn two_of_the_same_never_share_their_data() {
    let db = fresh_db().await;
    let ada = person(&db, "en").await;
    let first = begun(&db, ada, "event", &EVERYTHING).await.unwrap();
    let second = begun(&db, ada, "event", &EVERYTHING).await.unwrap();
    assert_eq!(config(&first, "buttons")["buttons"][0]["value"], "guests");
    assert_eq!(config(&second, "buttons")["buttons"][0]["value"], "guests_2");
    let note = config(&second, "note")["text"].as_str().unwrap();
    assert!(note.contains("{{guests_2}}"), "{note}");

    // The city of the person is one for all their pages.
    for _ in 0..2 {
        begun(&db, ada, "day", &EVERYTHING).await.unwrap();
    }
    let all = data(&db, ada).await;
    assert_eq!(all.iter().filter(|v| v.label == "My city").count(), 1);

    // So is the connection to an API, which only reads.
    for _ in 0..2 {
        begun(&db, ada, "open_source", &EVERYTHING).await.unwrap();
    }
    let apis: Vec<(Uuid, bool)> = sqlx::query_as("SELECT id, allow_changes FROM api_connections")
        .fetch_all(db.system())
        .await
        .unwrap();
    assert!(matches!(apis[..], [(_, false)]), "{apis:?}");
}

#[tokio::test]
async fn a_budget_adds_up_the_lines_of_its_table() {
    let db = fresh_db().await;
    let ada = person(&db, "fr").await;
    let page = begun(&db, ada, "budget", &EVERYTHING).await.unwrap();
    let worth: Vec<Option<f64>> = data(&db, ada)
        .await
        .into_iter()
        .map(|v| {
            v.value
                .and_then(|v| v.as_f64())
                .map(|n| (n * 100.0).round() / 100.0)
        })
        .collect();
    assert_eq!(worth, [Some(1500.0), Some(1008.8), Some(491.2)]);
    assert_eq!(config(&page, "chart")["chart"], json!("donut"));
}

#[tokio::test]
async fn what_is_lacking_is_left_out() {
    let db = fresh_db().await;
    let ada = person(&db, "en").await;
    let bare = Here {
        has: &|_| false,
        may_connect: true,
    };
    let day = begun(&db, ada, "day", &bare).await.unwrap();
    assert!(
        day.tiles
            .iter()
            .all(|t| t.kind != "weather" && t.kind != "values")
    );
    assert!(begun(&db, ada, "budget", &bare).await.is_err());
    // The assistant never connects an API by itself.
    assert!(begun(&db, ada, "open_source", &Here::assistant()).await.is_err());
    let apis: i64 = sqlx::query_scalar("SELECT count(*) FROM api_connections")
        .fetch_one(db.system())
        .await
        .unwrap();
    assert_eq!(apis, 0);
}
