#![allow(clippy::unwrap_used, clippy::expect_used)]
//! First and last names (ADR-0120): the names there were are split without losing anything, and the whole name
//! follows the two others, or gives them.
//! Requires PostgreSQL (`make up`) and TEST_DATABASE_URL pointing at an owner role with CREATEDB.

use bragnan_db::{Db, sqlx, testing::fresh_db};
use uuid::Uuid;

const MIGRATION: &str = include_str!("../migrations/20270323000001_first_and_last_name.sql");

async fn run(db: &Db, sql: &'static str) {
    sqlx::raw_sql(sql).execute(db.system()).await.expect(sql);
}

async fn person(db: &Db, whole: &str) -> Uuid {
    let id = Uuid::now_v7();
    sqlx::query("WITH t AS (INSERT INTO tenants (id, name) VALUES ($1, 't')) SELECT 1")
        .bind(id)
        .execute(db.system())
        .await
        .unwrap();
    sqlx::query("INSERT INTO users (id, tenant_id, email, display_name) VALUES ($1, $1, $2, $3)")
        .bind(id)
        .bind(format!("{id}@example.test"))
        .bind(whole)
        .execute(db.system())
        .await
        .unwrap();
    id
}

async fn names(db: &Db, id: Uuid) -> (String, String, String) {
    sqlx::query_as("SELECT display_name, first_name, last_name FROM users WHERE id = $1")
        .bind(id)
        .fetch_one(db.system())
        .await
        .unwrap()
}

fn all(whole: &str, first: &str, last: &str) -> (String, String, String) {
    (whole.into(), first.into(), last.into())
}

#[tokio::test]
async fn the_names_there_were_are_split_and_none_is_lost() {
    let db = fresh_db().await;
    // As it was before.
    run(
        &db,
        "DROP TRIGGER users_name_in_step ON users;
         DROP FUNCTION users_name_in_step();
         ALTER TABLE users DROP COLUMN first_name, DROP COLUMN last_name;
         ALTER TABLE users DROP CONSTRAINT users_display_name_check;
         ALTER TABLE users ADD CONSTRAINT users_display_name_check CHECK (length(display_name) BETWEEN 1 AND 120);",
    )
    .await;
    let long = "x".repeat(120);
    let mut people = Vec::new();
    for (whole, first, last) in [
        ("Ahliman HUSEYNOV", "Ahliman", "HUSEYNOV"),
        ("Ada", "Ada", ""),
        ("Ludwig  van Beethoven", "Ludwig", "van Beethoven"),
        (" Grace Hopper ", "Grace", "Hopper"),
        (long.as_str(), long.as_str(), ""),
    ] {
        people.push((person(&db, whole).await, all(whole, first, last)));
    }
    run(&db, MIGRATION).await;
    for (id, expected) in &people {
        assert_eq!(names(&db, *id).await, *expected);
    }
}

#[tokio::test]
async fn the_whole_name_and_the_two_others_stay_in_step() {
    let db = fresh_db().await;
    let id = person(&db, "Ada Lovelace").await;
    assert_eq!(names(&db, id).await, all("Ada Lovelace", "Ada", "Lovelace"));
    for (set, expected) in [
        ("last_name = 'King'", all("Ada King", "Ada", "King")),
        (
            "first_name = 'Ada Augusta', last_name = ''",
            all("Ada Augusta", "Ada Augusta", ""),
        ),
        // What a version from before the two names writes.
        (
            "display_name = 'Grace van Hopper'",
            all("Grace van Hopper", "Grace", "van Hopper"),
        ),
        ("theme = 'dark'", all("Grace van Hopper", "Grace", "van Hopper")),
    ] {
        sqlx::query(sqlx::AssertSqlSafe(format!(
            "UPDATE users SET {set} WHERE id = $1"
        )))
        .bind(id)
        .execute(db.system())
        .await
        .unwrap();
        assert_eq!(names(&db, id).await, expected, "{set}");
    }
}
