#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Widgets that write in a table or draw a number: what they keep of what is asked, and what they refuse.

use bragnan_db::testing::fresh_db;
use bragnan_db::{Db, Scope, Tx, sqlx};
use bragnan_pages::{Here, PageRequest, TileRequest, add, create};
use bragnan_tables::{Actor, FieldRequest, Kind, TableRequest};
use serde_json::{Value, json};
use uuid::Uuid;

async fn person(db: &Db) -> Scope {
    let (tenant, user, space) = (Uuid::now_v7(), Uuid::now_v7(), Uuid::now_v7());
    let pool = db.system();
    for (ask, ids) in [
        ("INSERT INTO tenants (id, name) VALUES ($1, 't')", vec![tenant]),
        (
            "INSERT INTO users (id, tenant_id, email, display_name) VALUES ($1, $2, $1 || '@example.test', 'Ada')",
            vec![user, tenant],
        ),
        (
            "INSERT INTO workspaces (id, tenant_id, kind, name, created_by) VALUES ($1, $2, 'personal', 'P', $3)",
            vec![space, tenant, user],
        ),
        (
            "INSERT INTO memberships (tenant_id, workspace_id, user_id, role) VALUES ($1, $2, $3, 'owner')",
            vec![tenant, space, user],
        ),
    ] {
        let mut asked = sqlx::query(ask);
        for id in ids {
            asked = asked.bind(id);
        }
        asked.execute(pool).await.unwrap();
    }
    Scope {
        tenant_id: tenant,
        user_id: user,
    }
}

/// What a widget keeps, or why it is refused.
async fn kept(tx: &mut Tx, page: Uuid, kind: &str, config: Value) -> Result<Value, String> {
    let req = TileRequest {
        kind: Some(kind.to_owned()),
        config: Some(config),
        ..TileRequest::default()
    };
    let (page, id) = add(tx, page, &req).await.map_err(|e| {
        let said = e.fields.first().map(|f| format!("{}: {}", f.field, f.code));
        said.unwrap_or_else(|| format!("{e:?}"))
    })?;
    Ok(page.tiles.into_iter().find(|t| t.id == id).unwrap().config)
}

#[tokio::test]
async fn a_form_asks_for_columns_that_can_be_filled_in() {
    let db = fresh_db().await;
    let ada = person(&db).await;
    let mut tx = db.scoped(ada).await.unwrap();
    let page = create(
        &mut tx,
        &PageRequest {
            name: Some("House".into()),
            ..PageRequest::default()
        },
        &Here::assistant(),
    )
    .await
    .unwrap()
    .id;
    let column = |name: &str, kind: Kind| FieldRequest {
        name: Some(name.into()),
        kind: Some(kind),
        ..FieldRequest::default()
    };
    let table = bragnan_tables::create(
        &mut tx,
        Actor::user(ada.user_id),
        TableRequest {
            name: Some("Expenses".into()),
            fields: vec![column("What", Kind::Text), column("Amount", Kind::Number)],
            ..TableRequest::default()
        },
    )
    .await
    .unwrap();
    let id = table.table.id;
    let key = |name: &str| table.fields.iter().find(|f| f.name == name).unwrap().key.clone();

    // A column by its name, as the assistant says it, is kept by its key, once.
    let form =
        json!({ "table_id": id, "fields": ["Amount", "what", "Amount"], "button": " Add it ", "other": 1 });
    assert_eq!(
        kept(&mut tx, page, "form", form).await.unwrap(),
        json!({ "table_id": id, "fields": [key("Amount"), key("What")], "button": "Add it" })
    );
    // Without any, all of them: nothing is kept of it.
    assert_eq!(
        kept(&mut tx, page, "form", json!({ "table_id": id }))
            .await
            .unwrap(),
        json!({ "table_id": id })
    );
    for (wrong, said) in [
        (json!({}), "table_id: required"),
        (json!({ "table_id": Uuid::now_v7() }), "table_id: invalid"),
        (json!({ "table_id": id, "fields": ["Gone"] }), "fields: invalid"),
        (
            json!({ "table_id": id, "button": "a".repeat(61) }),
            "button: too_long",
        ),
    ] {
        assert_eq!(kept(&mut tx, page, "form", wrong).await.unwrap_err(), said);
    }

    // A gauge is of a number that is shown, and knows what it should reach.
    let gauges = |gauges: Value| json!({ "values": ["spent", "budget"], "gauges": gauges });
    let drawn = json!([{ "value": "spent", "most_value": "budget" }, { "value": "budget", "least": 10.0, "most": 20.0 }]);
    assert_eq!(
        kept(&mut tx, page, "values", gauges(drawn.clone()))
            .await
            .unwrap(),
        gauges(drawn)
    );
    // One of data that is no longer shown goes with it.
    assert_eq!(
        kept(
            &mut tx,
            page,
            "values",
            gauges(json!([{ "value": "gone", "most": 3 }]))
        )
        .await
        .unwrap(),
        json!({ "values": ["spent", "budget"] })
    );
    for wrong in [
        json!([{ "value": "spent" }]),
        json!([{ "value": "spent", "most": -1 }]),
        json!([{ "value": "spent", "least": 5, "most": 5 }]),
        json!([{ "value": "spent", "most_value": "spent" }]),
        json!([{ "value": "spent", "most": 5 }, { "value": "spent", "most": 6 }]),
    ] {
        assert_eq!(
            kept(&mut tx, page, "values", gauges(wrong.clone()))
                .await
                .unwrap_err(),
            "gauges: invalid",
            "{wrong}"
        );
    }

    assert_eq!(
        kept(
            &mut tx,
            page,
            "qr",
            json!({ "text": " https://example.test/menu " })
        )
        .await
        .unwrap(),
        json!({ "text": "https://example.test/menu" })
    );
    for (wrong, said) in [
        ("".to_owned(), "text: required"),
        ("a".repeat(1001), "text: too_long"),
    ] {
        assert_eq!(
            kept(&mut tx, page, "qr", json!({ "text": wrong }))
                .await
                .unwrap_err(),
            said
        );
    }
}

#[tokio::test]
async fn news_come_from_addresses_that_a_person_agrees_to() {
    let db = fresh_db().await;
    let ada = person(&db).await;
    let mut tx = db.scoped(ada).await.unwrap();
    let asked = PageRequest {
        name: Some("House".into()),
        ..PageRequest::default()
    };
    let page = create(&mut tx, &asked, &Here::assistant()).await.unwrap().id;
    // As people type them, each once.
    let typed = json!([
        "news.example.org",
        " http://blog.example.org/rss ",
        "feed://blog.example.org/rss",
        ""
    ]);
    let feeds = json!(["https://news.example.org/", "https://blog.example.org/rss"]);
    assert_eq!(
        kept(
            &mut tx,
            page,
            "news",
            json!({ "feeds": typed, "outside": true, "other": 1 })
        )
        .await
        .unwrap(),
        json!({ "feeds": feeds, "outside": true })
    );
    // Nobody agreed to these: the page says it.
    assert_eq!(
        kept(&mut tx, page, "news", json!({ "feeds": feeds, "outside": "yes" }))
            .await
            .unwrap(),
        json!({ "feeds": feeds })
    );
    let many: Vec<String> = (0..13).map(|n| format!("n{n}.example.org")).collect();
    for (wrong, said) in [
        (json!([]), "feeds: required"),
        (json!(many), "feeds: too_many"),
        (json!(["localhost"]), "feeds: invalid"),
        (json!(["the news"]), "feeds: invalid"),
        (json!(["ftp://news.example.org"]), "feeds: invalid"),
        (json!(["https://ada:secret@news.example.org"]), "feeds: invalid"),
        (
            json!([format!("news.example.org/{}", "a".repeat(500))]),
            "feeds: invalid",
        ),
    ] {
        let config = json!({ "feeds": wrong });
        assert_eq!(kept(&mut tx, page, "news", config).await.unwrap_err(), said);
    }
}

#[tokio::test]
async fn the_devices_of_a_home_are_named_and_its_connection_is_ones_own() {
    let db = fresh_db().await;
    let ada = person(&db).await;
    let mut tx = db.scoped(ada).await.unwrap();
    let asked = PageRequest {
        name: Some("House".into()),
        ..PageRequest::default()
    };
    let page = create(&mut tx, &asked, &Here::assistant()).await.unwrap().id;
    let home = bragnan_apis::store::create(
        &mut tx,
        ada,
        bragnan_apis::store::New {
            name: "Home",
            setup: &bragnan_apis::Setup::Service {
                service: "homeassistant".into(),
                address: Some("http://home.example:8123".into()),
            },
            secret_id: None,
            allow_changes: false,
        },
    )
    .await
    .unwrap()
    .id;
    let config = json!({ "connection_id": home, "devices": [" light.kitchen ", "lock.front", "light.kitchen"], "other": 1 });
    assert_eq!(
        kept(&mut tx, page, "devices", config).await.unwrap(),
        json!({ "connection_id": home, "devices": ["light.kitchen", "lock.front"] })
    );
    let many: Vec<String> = (0..31).map(|n| format!("light.n{n}")).collect();
    for (wrong, said) in [
        (json!({ "devices": ["light.kitchen"] }), "connection_id: required"),
        (
            json!({ "connection_id": uuid::Uuid::now_v7(), "devices": ["light.kitchen"] }),
            "connection_id: invalid",
        ),
        (json!({ "connection_id": home }), "devices: required"),
        (
            json!({ "connection_id": home, "devices": many }),
            "devices: too_many",
        ),
        (
            json!({ "connection_id": home, "devices": ["light"] }),
            "devices: invalid",
        ),
        (
            json!({ "connection_id": home, "devices": ["light.a/../b"] }),
            "devices: invalid",
        ),
    ] {
        assert_eq!(kept(&mut tx, page, "devices", wrong).await.unwrap_err(), said);
    }
}

#[tokio::test]
async fn a_widget_shows_the_devices_of_a_home_that_is_open_to_its_owner() {
    let db = fresh_db().await;
    let (ada, grace) = (person(&db).await, person(&db).await);
    let made = "INSERT INTO homes (tenant_id, user_id, name) VALUES (app_tenant(), app_user(), 'House') RETURNING id";
    let mut tx = db.scoped(grace).await.unwrap();
    let hers: uuid::Uuid = sqlx::query_scalar(made).fetch_one(&mut *tx).await.unwrap();
    tx.commit().await.unwrap();
    let mut tx = db.scoped(ada).await.unwrap();
    let home: uuid::Uuid = sqlx::query_scalar(made).fetch_one(&mut *tx).await.unwrap();
    let asked = PageRequest {
        name: Some("House".into()),
        ..PageRequest::default()
    };
    let page = create(&mut tx, &asked, &Here::assistant()).await.unwrap().id;
    let config = json!({ "home_id": home, "devices": [" 1/light.kitchen ", "2/a:b#c", "1/light.kitchen"], "connection_id": hers });
    assert_eq!(
        kept(&mut tx, page, "devices", config).await.unwrap(),
        json!({ "home_id": home, "devices": ["1/light.kitchen", "2/a:b#c"] })
    );
    for (wrong, said) in [
        (
            json!({ "home_id": hers, "devices": ["1/light.kitchen"] }),
            "home_id: invalid",
        ),
        (json!({ "home_id": home }), "devices: required"),
        // The number of its system is part of its name there.
        (
            json!({ "home_id": home, "devices": ["light.kitchen"] }),
            "devices: invalid",
        ),
        (
            json!({ "home_id": home, "devices": ["0/light.kitchen"] }),
            "devices: invalid",
        ),
        (
            json!({ "home_id": home, "devices": ["1/a,2/b"] }),
            "devices: invalid",
        ),
    ] {
        assert_eq!(kept(&mut tx, page, "devices", wrong).await.unwrap_err(), said);
    }
}
