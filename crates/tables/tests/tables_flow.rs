#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Tables against a real database: who sees and changes them, values refused and read, a row never added twice, filters
//! and totals, links that follow what is deleted, columns that change, and the history.

use bragnan_core::error::{Error, ErrorKind};
use bragnan_db::testing::fresh_db;
use bragnan_db::{Db, Scope, Tx, sqlx};
use bragnan_tables::pins::{self, PinRequest};
use bragnan_tables::query::{self, Query, SummaryRequest};
use bragnan_tables::rows::{self, Saved, Saving};
use bragnan_tables::views::{self, ViewRequest};
use bragnan_tables::{self as tables, Actor, Detail, FieldRequest, TableRequest, export};
use serde_json::{Value, json};
use uuid::Uuid;

async fn user(db: &Db, tenant: Uuid, name: &str) -> (Scope, Uuid) {
    let (id, ws) = (Uuid::now_v7(), Uuid::now_v7());
    let pool = db.system();
    sqlx::query("INSERT INTO tenants (id, name) VALUES ($1, 't') ON CONFLICT DO NOTHING")
        .bind(tenant)
        .execute(pool)
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO users (id, tenant_id, email, display_name, locale, timezone) VALUES ($1, $2, $3, $4, 'en', 'Europe/Paris')",
    )
    .bind(id)
    .bind(tenant)
    .bind(format!("{name}@example.test"))
    .bind(name)
    .execute(pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO workspaces (id, tenant_id, kind, name, created_by) VALUES ($1, $2, 'personal', 'P', $3)",
    )
    .bind(ws)
    .bind(tenant)
    .bind(id)
    .execute(pool)
    .await
    .unwrap();
    member(db, tenant, ws, id, "owner").await;
    (
        Scope {
            tenant_id: tenant,
            user_id: id,
        },
        ws,
    )
}

async fn member(db: &Db, tenant: Uuid, ws: Uuid, user: Uuid, role: &str) {
    sqlx::query("INSERT INTO memberships (tenant_id, workspace_id, user_id, role) VALUES ($1, $2, $3, $4::member_role)")
        .bind(tenant)
        .bind(ws)
        .bind(user)
        .bind(role)
        .execute(db.system())
        .await
        .unwrap();
}

async fn shared(db: &Db, tenant: Uuid, members: &[(Uuid, &str)]) -> Uuid {
    let ws = Uuid::now_v7();
    sqlx::query("INSERT INTO workspaces (id, tenant_id, kind, name, created_by) VALUES ($1, $2, 'family', 'Team', $3)")
        .bind(ws)
        .bind(tenant)
        .bind(members[0].0)
        .execute(db.system())
        .await
        .unwrap();
    for (id, role) in members {
        member(db, tenant, ws, *id, role).await;
    }
    ws
}

fn of<T: serde::de::DeserializeOwned>(v: Value) -> T {
    serde_json::from_value(v).unwrap()
}

/// Job applications, as somebody would follow them.
async fn applications(tx: &mut Tx, actor: Actor, ws: Option<Uuid>) -> Detail {
    let req: TableRequest = of(json!({
        "workspace_id": ws,
        "name": "Applications",
        "fields": [
            { "name": "Company", "kind": "text", "required": true },
            { "name": "Offer", "kind": "url", "unique": true },
            { "name": "Stage", "kind": "choice", "options": { "choices": [
                { "name": "To send", "color": "grey" }, { "name": "Sent", "color": "blue" }, { "name": "Refused", "color": "red" } ] } },
            { "name": "Yearly", "kind": "formula", "options": { "formula": "monthly * 12" } },
            { "name": "Monthly", "kind": "money", "options": { "currency": "eur" } },
            { "name": "Sent on", "kind": "date" },
            { "name": "Tags", "kind": "tags", "options": { "choices": [{ "name": "Remote" }, { "name": "Rust" }] } }
        ]
    }));
    tables::create(tx, actor, req).await.unwrap()
}

async fn put(tx: &mut Tx, actor: Actor, table: Uuid, req: Value) -> Result<Saved, Error> {
    rows::save(tx, actor, table, of::<Saving>(req)).await
}

async fn found(tx: &mut Tx, table: Uuid, q: Value) -> Vec<String> {
    let page = query::find_rows(tx, table, &of::<Query>(q)).await.unwrap();
    page.rows
        .iter()
        .map(|r| r.cells["company"].as_str().unwrap_or("?").to_owned())
        .collect()
}

fn code(e: &Error) -> (&str, &str) {
    e.fields
        .first()
        .map_or(("", ""), |f| (f.field.as_str(), f.code.as_str()))
}

#[tokio::test]
async fn a_table_from_its_columns_to_its_totals() {
    let db = fresh_db().await;
    let tenant = Uuid::now_v7();
    let (ada, _) = user(&db, tenant, "ada").await;
    let me = Actor::user(ada.user_id);
    let mut tx = db.scoped(ada).await.unwrap();
    let t = applications(&mut tx, me, None).await;
    let id = t.table.id;
    let keys: Vec<&str> = t.fields.iter().map(|f| f.key.as_str()).collect();
    assert_eq!(
        keys,
        [
            "company", "offer", "stage", "yearly", "monthly", "sent_on", "tags"
        ]
    );

    let saved = put(
        &mut tx,
        me,
        id,
        json!({ "rows": [
            { "cells": { "Company": "Acme", "offer": "https://acme.example/jobs/1", "Stage": "sent", "monthly": "3 500,00", "sent_on": "2026-12-01", "tags": "Remote, Rust" } },
            { "cells": { "company": "Bolt", "offer": "bolt.example/42", "stage": "To send", "monthly": 4000, "tags": ["Rust"] } },
            { "cells": { "company": "Cobalt", "stage": "Refused", "sent_on": "2026-11-15" } },
        ] }),
    )
    .await
    .unwrap();
    assert_eq!(saved.created.len(), 3);

    let all = query::find_rows(&mut tx, id, &Query::default()).await.unwrap();
    assert_eq!(all.total, 3);
    assert_eq!(all.rows[0].cells["yearly"], json!(42000.0));
    assert_eq!(all.rows[0].cells["monthly"], json!(3500.0));
    assert_eq!(all.rows[1].cells["offer"], json!("https://bolt.example/42"));
    assert!(all.rows[2].cells.get("yearly").is_none());

    // Conditions, words and orders.
    let is = |f: &str, op: &str, v: Value| json!({ "conditions": [{ "field": f, "op": op, "value": v }] });
    for (q, want) in [
        (is("stage", "is", json!("Sent")), vec!["Acme"]),
        (is("Stage", "is_not", json!(["Sent", "Refused"])), vec!["Bolt"]),
        (is("monthly", "more", json!(3500)), vec!["Bolt"]),
        (is("monthly", "at_least", json!("3500")), vec!["Acme", "Bolt"]),
        (is("monthly", "empty", Value::Null), vec!["Cobalt"]),
        (is("sent_on", "less", json!("2026-12-01")), vec!["Cobalt"]),
        (is("sent_on", "not_empty", Value::Null), vec!["Acme", "Cobalt"]),
        (is("tags", "is", json!("rust")), vec!["Acme", "Bolt"]),
        (is("tags", "is_not", json!("remote")), vec!["Bolt", "Cobalt"]),
        (is("company", "contains", json!("OL")), vec!["Bolt"]),
        (is("company", "contains", json!("%")), vec![]),
        (
            is("company", "does_not_contain", json!("ac")),
            vec!["Bolt", "Cobalt"],
        ),
        (json!({ "search": "sent acme" }), vec!["Acme"]),
        (
            json!({ "sort": [{ "field": "monthly", "descending": true }] }),
            vec!["Bolt", "Acme", "Cobalt"],
        ),
        (
            json!({ "sort": [{ "field": "stage" }] }),
            vec!["Bolt", "Acme", "Cobalt"],
        ),
        (
            json!({ "sort": [{ "field": "company", "descending": true }], "limit": 1, "offset": 1 }),
            vec!["Bolt"],
        ),
    ] {
        assert_eq!(found(&mut tx, id, q.clone()).await, want, "{q}");
    }
    let either = json!({ "any": true, "conditions": [
        { "field": "company", "op": "is", "value": "acme" }, { "field": "stage", "op": "is", "value": "Refused" } ] });
    assert_eq!(found(&mut tx, id, either).await, ["Acme", "Cobalt"]);
    for (q, wrong) in [
        (is("salary", "is", json!(1)), ("salary", "unknown_field")),
        (is("monthly", "is", json!("a lot")), ("monthly", "invalid")),
        (is("stage", "is", json!("Hired")), ("stage", "invalid")),
    ] {
        let e = query::find_rows(&mut tx, id, &of::<Query>(q)).await.unwrap_err();
        assert_eq!(code(&e), wrong);
    }

    // What they add up to.
    let by_stage: SummaryRequest =
        of(json!({ "group_by": "stage", "measures": [{ "field": "monthly", "measure": "sum" }] }));
    let s = query::summary(&mut tx, id, &by_stage).await.unwrap();
    assert_eq!((s.total.count, s.total.measures[0]), (3, Some(7500.0)));
    let counts: Vec<i64> = s.groups.iter().map(|g| g.count).collect();
    assert_eq!(counts, [1, 1, 1]);
    assert_eq!(s.groups[2].measures[0], None);
    let by_tag = query::summary(&mut tx, id, &of(json!({ "group_by": "tags" })))
        .await
        .unwrap();
    assert_eq!(
        by_tag.groups.iter().map(|g| g.count).collect::<Vec<_>>(),
        [1, 2, 1]
    );
    let by_month = query::summary(&mut tx, id, &of(json!({ "group_by": "sent_on" })))
        .await
        .unwrap();
    let months: Vec<Option<&str>> = by_month.groups.iter().map(|g| g.value.as_deref()).collect();
    assert_eq!(months, [Some("2026-11-01"), Some("2026-12-01"), None]);

    // A month of the calendar: its days are asked besides the conditions, even when one of those is enough.
    let december = json!({ "field": "sent_on", "from": "2026-12-01", "to": "2026-12-31" });
    let all = found(&mut tx, id, json!({ "days": december })).await;
    assert_eq!(all, ["Acme"]);
    let either = json!([
        { "field": "company", "op": "is", "value": "Acme" },
        { "field": "company", "op": "is", "value": "Cobalt" },
    ]);
    let one = found(
        &mut tx,
        id,
        json!({ "days": december, "any": true, "conditions": either }),
    )
    .await;
    assert_eq!(one, ["Acme"]);
    let not_a_day: Query =
        of(json!({ "days": { "field": "company", "from": "2026-12-01", "to": "2026-12-31" } }));
    let refused = query::find_rows(&mut tx, id, &not_a_day).await.unwrap_err();
    assert_eq!(code(&refused), ("company", "invalid"));

    let csv = export::csv(&mut tx, id, query::Filter::default(), vec![])
        .await
        .unwrap();
    let csv = String::from_utf8(csv).unwrap();
    assert!(
        csv.starts_with("Company,Offer,Stage,Yearly,Monthly,Sent on,Tags\n"),
        "{csv}"
    );
    assert!(
        csv.contains("Acme,https://acme.example/jobs/1,Sent,42000,3500,2026-12-01,\"Remote, Rust\""),
        "{csv}"
    );
    let hits = query::search(&mut tx, "cobalt", 5).await.unwrap();
    assert_eq!((hits[0].table_id, hits[0].title.as_str()), (id, "Cobalt"));
}

#[tokio::test]
async fn a_row_is_never_added_twice() {
    let db = fresh_db().await;
    let tenant = Uuid::now_v7();
    let (ada, _) = user(&db, tenant, "ada").await;
    let me = Actor::user(ada.user_id);
    let mut tx = db.scoped(ada).await.unwrap();
    let id = applications(&mut tx, me, None).await.table.id;
    let one = json!({ "company": "Acme", "offer": "https://acme.example/1", "stage": "To send" });
    let first = put(
        &mut tx,
        me,
        id,
        json!({ "rows": [{ "cells": one }], "unique_by": "offer" }),
    )
    .await
    .unwrap();
    // Read again the next day by an automation: nothing new, then a change, never a second row.
    let again = put(
        &mut tx,
        me,
        id,
        json!({ "rows": [{ "cells": one }], "unique_by": "offer" }),
    )
    .await
    .unwrap();
    assert_eq!(
        (again.created.len(), again.unchanged.clone()),
        (0, first.created.clone())
    );
    let moved = json!({ "rows": [{ "cells": { "offer": "HTTPS://ACME.example/1 ", "stage": "Sent" } }], "unique_by": "Offer" });
    assert_eq!(put(&mut tx, me, id, moved).await.unwrap().updated, first.created);
    // Without saying it, the column refuses the second one.
    let e = put(&mut tx, me, id, json!({ "rows": [{ "cells": one }] }))
        .await
        .unwrap_err();
    assert_eq!(
        (e.kind, code(&e)),
        (ErrorKind::Conflict, ("offer", "already_there"))
    );

    // The history says who did what.
    let seen = rows::detail(&mut tx, id, first.created[0]).await.unwrap();
    assert_eq!(seen.events.len(), 2);
    assert_eq!(
        (seen.events[0].kind.as_str(), seen.events[0].by_agent),
        ("changed", false)
    );
    assert!(seen.events[0].data.get("stage").is_some());
}

#[tokio::test]
async fn what_is_wrong_is_refused_whole_and_named() {
    let db = fresh_db().await;
    let tenant = Uuid::now_v7();
    let (ada, _) = user(&db, tenant, "ada").await;
    let me = Actor::user(ada.user_id);
    let mut tx = db.scoped(ada).await.unwrap();
    let id = applications(&mut tx, me, None).await.table.id;
    let e = put(
        &mut tx,
        me,
        id,
        json!({ "rows": [
            { "cells": { "company": "Acme" } },
            { "cells": { "company": "Bolt", "stage": "Hired", "monthly": "a lot", "salary": 1, "yearly": 3 } } ] }),
    )
    .await
    .unwrap_err();
    let mut said: Vec<(&str, &str)> = e
        .fields
        .iter()
        .map(|f| (f.field.as_str(), f.code.as_str()))
        .collect();
    said.sort_unstable();
    assert_eq!(
        said,
        [
            ("rows.1.monthly", "invalid"),
            ("rows.1.salary", "unknown_field"),
            ("rows.1.stage", "unknown_choice"),
            ("rows.1.yearly", "computed"),
        ]
    );
    assert_eq!(
        query::find_rows(&mut tx, id, &Query::default())
            .await
            .unwrap()
            .total,
        0
    );
    let e = put(
        &mut tx,
        me,
        id,
        json!({ "rows": [{ "cells": { "stage": "Sent" } }] }),
    )
    .await
    .unwrap_err();
    assert_eq!(code(&e), ("company", "required"));
    // A new choice comes with the row when that is asked.
    put(
        &mut tx,
        me,
        id,
        json!({ "add_choices": true, "rows": [{ "cells": { "company": "Bolt", "stage": "Hired" } }] }),
    )
    .await
    .unwrap();
    let stage = tables::fields(&mut tx, id).await.unwrap().remove(2);
    assert_eq!(stage.options.choices.last().unwrap().name, "Hired");
}

#[tokio::test]
async fn a_column_changes_without_losing_in_silence() {
    let db = fresh_db().await;
    let tenant = Uuid::now_v7();
    let (ada, _) = user(&db, tenant, "ada").await;
    let me = Actor::user(ada.user_id);
    let mut tx = db.scoped(ada).await.unwrap();
    let t = tables::create(&mut tx, me, of(json!({ "name": "Stock", "fields": [
        { "name": "Name", "kind": "text" }, { "name": "Left", "kind": "text" }, { "name": "Where", "kind": "text" }] })))
    .await
    .unwrap();
    let id = t.table.id;
    put(
        &mut tx,
        me,
        id,
        json!({ "rows": [
        { "cells": { "name": "Bolts", "left": "12", "where": "Garage" } },
        { "cells": { "name": "Nuts", "left": "some", "where": "garage" } } ] }),
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();

    let left = t.fields[1].id;
    let number = |accept: bool| of::<FieldRequest>(json!({ "kind": "number", "accept_loss": accept }));
    let mut tx = db.scoped(ada).await.unwrap();
    let e = tables::update_field(&mut tx, id, left, number(false))
        .await
        .unwrap_err();
    assert_eq!(code(&e), ("accept_loss", "would_empty"));
    drop(tx);
    let mut tx = db.scoped(ada).await.unwrap();
    let changed = tables::update_field(&mut tx, id, left, number(true))
        .await
        .unwrap();
    assert_eq!(changed.emptied, 1);
    // What people had written becomes the choices.
    let place = tables::update_field(&mut tx, id, t.fields[2].id, of(json!({ "kind": "choice" })))
        .await
        .unwrap();
    assert_eq!((place.emptied, place.field.options.choices.len()), (0, 1));
    let double = tables::add_field(
        &mut tx,
        id,
        of(json!({ "name": "Double", "kind": "formula", "options": { "formula": "left * 2" } })),
    )
    .await
    .unwrap();
    let all = query::find_rows(&mut tx, id, &Query::default()).await.unwrap();
    assert_eq!(all.rows[0].cells["double"], json!(24.0));
    let e = tables::delete_field(&mut tx, id, left).await.unwrap_err();
    assert_eq!(code(&e), ("fields", "used_by_formula"));
    tables::delete_field(&mut tx, id, double.id).await.unwrap();
    tables::delete_field(&mut tx, id, left).await.unwrap();
    let all = query::find_rows(&mut tx, id, &Query::default()).await.unwrap();
    assert!(all.rows[0].cells.get("left").is_none() && all.rows[0].cells.get("double").is_none());
    // Both are in the garage: that column cannot promise that a value is there once.
    let e = tables::update_field(
        &mut tx,
        id,
        t.fields[0].id,
        of(json!({ "unique": true, "name": "What" })),
    )
    .await;
    assert!(e.is_ok());
    let twice = tables::add_field(&mut tx, id, of(json!({ "name": "Code", "kind": "text" })))
        .await
        .unwrap();
    let ids: Vec<Uuid> = all.rows.iter().map(|r| r.id).collect();
    put(
        &mut tx,
        me,
        id,
        json!({ "rows": [
        { "id": ids[0], "cells": { "code": "A" } }, { "id": ids[1], "cells": { "code": "a" } } ] }),
    )
    .await
    .unwrap();
    let e = tables::update_field(&mut tx, id, twice.id, of(json!({ "unique": true })))
        .await
        .unwrap_err();
    assert_eq!(code(&e), ("unique", "already_twice"));
}

#[tokio::test]
async fn rows_name_one_another_and_what_goes_is_forgotten() {
    let db = fresh_db().await;
    let tenant = Uuid::now_v7();
    let (ada, _) = user(&db, tenant, "ada").await;
    let (_bob, _) = user(&db, tenant, "bob").await;
    let me = Actor::user(ada.user_id);
    let mut tx = db.scoped(ada).await.unwrap();
    let people = tables::create(&mut tx, me, of(json!({ "name": "Companies" })))
        .await
        .unwrap()
        .table
        .id;
    let calls = tables::create(
        &mut tx,
        me,
        of(json!({ "name": "Calls", "fields": [
        { "name": "About", "kind": "text" },
        { "name": "Company", "kind": "row", "options": { "table_id": people } },
        { "name": "Who", "kind": "person" } ] })),
    )
    .await
    .unwrap()
    .table
    .id;
    let company = put(
        &mut tx,
        me,
        people,
        json!({ "rows": [{ "cells": { "name": "Acme" } }, { "cells": { "name": "Bolt" } }] }),
    )
    .await
    .unwrap()
    .created;
    let call = put(
        &mut tx,
        me,
        calls,
        json!({ "rows": [{ "cells": { "about": "Price", "company": company, "who": [ada.user_id] } }] }),
    )
    .await
    .unwrap()
    .created[0];
    let seen = rows::detail(&mut tx, calls, call).await.unwrap();
    assert_eq!(seen.labels[&company[0]], "Acme");
    assert_eq!(seen.labels[&ada.user_id], "ada");
    let named = rows::detail(&mut tx, people, company[0]).await.unwrap().named_by;
    assert_eq!(
        (named[0].table_name.as_str(), named[0].title.as_str()),
        ("Calls", "Price")
    );
    let mine = json!({ "conditions": [{ "field": "who", "op": "is", "value": "me" }] });
    assert_eq!(
        query::find_rows(&mut tx, calls, &of::<Query>(mine))
            .await
            .unwrap()
            .total,
        1
    );
    // Somebody who is not of the workspace, and a row that is not there.
    for (column, id) in [("who", _bob.user_id), ("company", Uuid::now_v7())] {
        let e = put(
            &mut tx,
            me,
            calls,
            json!({ "rows": [{ "cells": { column: [id] } }] }),
        )
        .await
        .unwrap_err();
        assert_eq!(code(&e), (column, "not_there"));
    }

    assert_eq!(rows::delete(&mut tx, people, &company[..1]).await.unwrap(), 1);
    let seen = rows::detail(&mut tx, calls, call).await.unwrap();
    assert_eq!(seen.row.cells["company"], json!([company[1]]));
    tables::delete(&mut tx, people).await.unwrap();
    let seen = rows::detail(&mut tx, calls, call).await.unwrap();
    assert!(seen.row.cells.get("company").is_none());
    let left = tables::fields(&mut tx, calls).await.unwrap();
    assert_eq!(left[1].options.table_id, None);
}

#[tokio::test]
async fn a_table_is_of_its_workspace() {
    let db = fresh_db().await;
    let tenant = Uuid::now_v7();
    let (ada, _) = user(&db, tenant, "ada").await;
    let (bob, _) = user(&db, tenant, "bob").await;
    let (eve, _) = user(&db, tenant, "eve").await;
    let (mallory, _) = user(&db, Uuid::now_v7(), "mallory").await;
    let team = shared(
        &db,
        tenant,
        &[
            (ada.user_id, "owner"),
            (bob.user_id, "member"),
            (eve.user_id, "viewer"),
        ],
    )
    .await;
    let mut tx = db.scoped(ada).await.unwrap();
    let mine = applications(&mut tx, Actor::user(ada.user_id), None)
        .await
        .table
        .id;
    let ours = applications(&mut tx, Actor::user(ada.user_id), Some(team))
        .await
        .table
        .id;
    tx.commit().await.unwrap();

    let row = json!({ "rows": [{ "cells": { "company": "Acme" } }] });
    let mut tx = db.scoped(bob).await.unwrap();
    assert_eq!(tables::list(&mut tx, false).await.unwrap().len(), 1);
    assert_eq!(
        tables::get(&mut tx, mine).await.unwrap_err().kind,
        ErrorKind::NotFound
    );
    // The agent of a member writes for them, and the row says so.
    let saved = put(
        &mut tx,
        Actor {
            user_id: bob.user_id,
            run_id: None,
        },
        ours,
        row.clone(),
    )
    .await
    .unwrap();
    assert_eq!(
        rows::detail(&mut tx, ours, saved.created[0])
            .await
            .unwrap()
            .events[0]
            .actor_name
            .as_deref(),
        Some("bob")
    );
    let view: ViewRequest =
        of(json!({ "name": "Sent", "kind": "columns", "config": { "group_by": "stage" } }));
    let view = views::create(&mut tx, ours, view).await.unwrap();
    tx.commit().await.unwrap();

    let mut tx = db.scoped(eve).await.unwrap();
    let seen = tables::detail(&mut tx, ours).await.unwrap();
    assert!(!seen.table.can_edit);
    assert_eq!(seen.views[0].config.group_by.as_deref(), Some("stage"));
    assert_eq!(
        query::find_rows(&mut tx, ours, &Query::default())
            .await
            .unwrap()
            .total,
        1
    );
    assert_eq!(
        put(&mut tx, Actor::user(eve.user_id), ours, row.clone())
            .await
            .unwrap_err()
            .kind,
        ErrorKind::Forbidden
    );
    assert_eq!(
        views::delete(&mut tx, ours, view.id).await.unwrap_err().kind,
        ErrorKind::Forbidden
    );
    assert_eq!(
        tables::delete(&mut tx, ours).await.unwrap_err().kind,
        ErrorKind::Forbidden
    );
    drop(tx);

    let mut tx = db.scoped(mallory).await.unwrap();
    assert!(tables::list(&mut tx, true).await.unwrap().is_empty());
    assert_eq!(
        put(&mut tx, Actor::user(mallory.user_id), ours, row)
            .await
            .unwrap_err()
            .kind,
        ErrorKind::NotFound
    );
    assert!(query::search(&mut tx, "acme", 5).await.unwrap().is_empty());
}

#[tokio::test]
async fn a_person_keeps_tables_on_their_home_screen() {
    let db = fresh_db().await;
    let tenant = Uuid::now_v7();
    let (ada, _) = user(&db, tenant, "ada").await;
    let (bob, _) = user(&db, tenant, "bob").await;
    let team = shared(&db, tenant, &[(ada.user_id, "owner"), (bob.user_id, "viewer")]).await;
    let me = Actor::user(ada.user_id);
    let on = |view_id| PinRequest {
        view_id,
        pinned: true,
    };
    let off = |view_id| PinRequest {
        view_id,
        pinned: false,
    };

    let mut tx = db.scoped(ada).await.unwrap();
    let id = applications(&mut tx, me, Some(team)).await.table.id;
    put(
        &mut tx,
        me,
        id,
        json!({ "rows": [
            { "cells": { "company": "Acme", "stage": "Sent", "monthly": 3500 } },
            { "cells": { "company": "Bolt", "stage": "To send", "monthly": 4000 } },
        ] }),
    )
    .await
    .unwrap();
    let sent = json!({ "conditions": [{ "field": "stage", "op": "is", "value": "Sent" }] });
    let list: ViewRequest = of(json!({ "name": "Sent", "kind": "grid", "config": { "filter": sent } }));
    let list = views::create(&mut tx, id, list).await.unwrap().id;
    let chart: ViewRequest = of(json!({ "name": "Pay", "kind": "chart",
        "config": { "group_by": "stage", "measure": { "field": "monthly", "measure": "sum" } } }));
    let chart = views::create(&mut tx, id, chart).await.unwrap().id;
    for view in [None, Some(list), Some(chart), Some(list)] {
        pins::set(&mut tx, id, on(view)).await.unwrap();
    }
    let kept = pins::list(&mut tx).await.unwrap();
    let said: Vec<_> = kept
        .iter()
        .map(|p| {
            (
                p.name.as_str(),
                p.count,
                p.measured.as_ref().and_then(|m| m.value),
            )
        })
        .collect();
    assert_eq!(
        said,
        [
            (kept[0].table_name.as_str(), 2, None),
            ("Sent", 1, None),
            ("Pay", 2, Some(7500.0))
        ]
    );
    let nowhere = pins::set(&mut tx, id, on(Some(Uuid::now_v7())))
        .await
        .unwrap_err();
    assert_eq!(nowhere.kind, ErrorKind::NotFound);
    tx.commit().await.unwrap();

    // Each has their own, a viewer too; what is deleted or put away leaves by itself.
    let mut tx = db.scoped(bob).await.unwrap();
    assert!(pins::list(&mut tx).await.unwrap().is_empty());
    pins::set(&mut tx, id, on(None)).await.unwrap();
    assert_eq!(pins::list(&mut tx).await.unwrap().len(), 1);
    tx.commit().await.unwrap();
    let mut tx = db.scoped(ada).await.unwrap();
    views::delete(&mut tx, id, list).await.unwrap();
    pins::set(&mut tx, id, off(None)).await.unwrap();
    let left = pins::list(&mut tx).await.unwrap();
    assert_eq!(left.iter().map(|p| p.view_id).collect::<Vec<_>>(), [Some(chart)]);
    tables::update(&mut tx, id, of(json!({ "archived": true })))
        .await
        .unwrap();
    assert!(pins::list(&mut tx).await.unwrap().is_empty());
}
