#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Habits and turns on a page that several people see (ADR-0304): the days of each are theirs alone, a turn moves once when two
//! people press together, and going back to an earlier version of the page takes back nothing of what was done.

use bragnan_core::error::{Error, ErrorKind};
use bragnan_db::testing::fresh_db;
use bragnan_db::{Db, Scope, Tx, sqlx};
use bragnan_pages::items::{ItemRequest, act};
use bragnan_pages::sharing::{self, ShareRequest};
use bragnan_pages::{
    Here, Page, PageRequest, TileRequest, add, change, create, get, habits, history, remove,
};
use serde_json::{Value, json};
use uuid::Uuid;

struct Lab {
    db: Db,
    ada: Scope,
    /// Sees the page.
    bob: Scope,
    /// Of the same instance, and not of the page.
    eve: Scope,
    page: Uuid,
}

async fn lab(bob_changes: bool) -> Lab {
    let db = fresh_db().await;
    let pool = db.system();
    let tenant = Uuid::now_v7();
    sqlx::query("INSERT INTO tenants (id, name) VALUES ($1, 't')")
        .bind(tenant)
        .execute(pool)
        .await
        .unwrap();
    let space = Uuid::now_v7();
    let mut people = Vec::new();
    for (name, role) in [("Ada", "owner"), ("Bob", "member"), ("Eve", "")] {
        let user = Uuid::now_v7();
        sqlx::query("INSERT INTO users (id, tenant_id, email, display_name) VALUES ($1, $2, $3, $4)")
            .bind(user)
            .bind(tenant)
            .bind(format!("{user}@example.test"))
            .bind(name)
            .execute(pool)
            .await
            .unwrap();
        if name == "Ada" {
            sqlx::query("INSERT INTO workspaces (id, tenant_id, kind, name, created_by) VALUES ($1, $2, 'family', 'S', $3)")
                .bind(space)
                .bind(tenant)
                .bind(user)
                .execute(pool)
                .await
                .unwrap();
        }
        if !role.is_empty() {
            sqlx::query(
                "INSERT INTO memberships (tenant_id, workspace_id, user_id, role) VALUES ($1, $2, $3, $4::member_role)",
            )
            .bind(tenant)
            .bind(space)
            .bind(user)
            .bind(role)
            .execute(pool)
            .await
            .unwrap();
        }
        people.push(Scope {
            tenant_id: tenant,
            user_id: user,
        });
    }
    let (ada, bob, eve) = (people[0], people[1], people[2]);
    let mut tx = db.scoped(ada).await.unwrap();
    let asked = PageRequest {
        name: Some("House".into()),
        ..PageRequest::default()
    };
    let page = create(&mut tx, &asked, &Here::assistant()).await.unwrap().id;
    let share = ShareRequest {
        user_id: Some(bob.user_id),
        workspace_id: None,
        can_change: bob_changes,
    };
    sharing::put(&mut tx, page, &share).await.unwrap();
    tx.commit().await.unwrap();
    Lab {
        db,
        ada,
        bob,
        eve,
        page,
    }
}

impl Lab {
    async fn put(&self, kind: &str, config: Value) -> Uuid {
        let mut tx = self.db.scoped(self.ada).await.unwrap();
        let req = TileRequest {
            kind: Some(kind.into()),
            config: Some(config),
            ..TileRequest::default()
        };
        let id = add(&mut tx, self.page, &req).await.unwrap().1;
        tx.commit().await.unwrap();
        self.later().await;
        id
    }
    /// An hour goes by: what is changed next is another version of the page.
    async fn later(&self) {
        sqlx::query("UPDATE page_versions SET changed_at = changed_at - interval '1 hour', created_at = created_at - interval '1 hour'")
            .execute(self.db.system())
            .await
            .unwrap();
    }
    async fn press(&self, who: Scope, tile: Uuid, req: Value) -> Result<Page, Error> {
        let mut tx = self.db.scoped(who).await.unwrap();
        let req: ItemRequest = serde_json::from_value(req).unwrap();
        let page = act(&mut tx, self.page, tile, &req).await?;
        tx.commit().await.unwrap();
        Ok(page)
    }
    async fn days(&self, who: Scope, tile: Uuid) -> Result<Value, Error> {
        let mut tx = self.db.scoped(who).await.unwrap();
        Ok(json!(habits::days(&mut tx, self.page, tile).await?.days))
    }
}

async fn config(tx: &mut Tx, page: Uuid, tile: Uuid) -> Value {
    let page = get(tx, page).await.unwrap();
    page.tiles.into_iter().find(|t| t.id == tile).unwrap().config
}

fn ago(days: i64) -> String {
    (time::OffsetDateTime::now_utc().date() - time::Duration::days(days)).to_string()
}

#[tokio::test]
async fn the_days_of_each_person_are_theirs_alone() {
    let lab = lab(false).await;
    let tile = lab
        .put(
            "habits",
            json!({ "items": [{ "id": "read", "text": "Read" }, { "id": "run", "text": "Run", "times": 3 }] }),
        )
        .await;
    let on = |item: &str, day: i64| json!({ "item": item, "on": true, "day": ago(day) });
    lab.press(lab.ada, tile, on("read", 1)).await.unwrap();
    lab.press(lab.ada, tile, on("read", 0)).await.unwrap();
    lab.press(lab.ada, tile, on("read", 0)).await.unwrap();
    // Whoever only sees the page keeps habits of their own on it.
    lab.press(lab.bob, tile, on("run", 2)).await.unwrap();
    assert_eq!(
        lab.days(lab.ada, tile).await.unwrap(),
        json!({ "read": [ago(1), ago(0)] })
    );
    assert_eq!(lab.days(lab.bob, tile).await.unwrap(), json!({ "run": [ago(2)] }));
    // The owner of the page never reads the days of somebody else, in the table neither.
    let mut tx = lab.db.scoped(lab.ada).await.unwrap();
    let seen: i64 = sqlx::query_scalar("SELECT count(*) FROM page_habits")
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    assert_eq!(seen, 2);
    drop(tx);
    assert_eq!(
        lab.days(lab.eve, tile).await.unwrap_err().kind,
        ErrorKind::NotFound
    );
    assert!(lab.press(lab.eve, tile, on("read", 0)).await.is_err());

    let off = json!({ "item": "read", "on": false, "day": ago(0) });
    lab.press(lab.ada, tile, off).await.unwrap();
    assert_eq!(
        lab.days(lab.ada, tile).await.unwrap(),
        json!({ "read": [ago(1)] })
    );
    // Neither long ago nor what is to come, nor a habit that is not there.
    for wrong in [
        on("read", 40),
        on("read", -3),
        on("swim", 0),
        json!({ "item": "read" }),
    ] {
        assert!(lab.press(lab.ada, tile, wrong).await.is_err());
    }
}

#[tokio::test]
async fn habits_come_back_with_their_days() {
    let lab = lab(false).await;
    let tile = lab
        .put("habits", json!({ "items": [{ "id": "read", "text": "Read" }] }))
        .await;
    lab.press(
        lab.ada,
        tile,
        json!({ "item": "read", "on": true, "day": ago(0) }),
    )
    .await
    .unwrap();
    let mut tx = lab.db.scoped(lab.ada).await.unwrap();
    remove(&mut tx, lab.page, tile).await.unwrap();
    tx.commit().await.unwrap();
    assert!(lab.days(lab.ada, tile).await.is_err());
    let mut tx = lab.db.scoped(lab.ada).await.unwrap();
    history::go_back(&mut tx, lab.page, None).await.unwrap();
    tx.commit().await.unwrap();
    assert_eq!(
        lab.days(lab.ada, tile).await.unwrap(),
        json!({ "read": [ago(0)] })
    );
    // The days of long ago go.
    sqlx::query("UPDATE page_habits SET day = current_date - 500")
        .execute(lab.db.system())
        .await
        .unwrap();
    assert_eq!(habits::sweep(&lab.db).await.unwrap(), 1);
}

#[tokio::test]
async fn a_turn_moves_once_and_stays_when_the_page_goes_back() {
    let lab = lab(true).await;
    let people = json!([{ "id": "kim", "text": "Kim" }, { "id": "sam", "text": "Sam" }, { "id": "lou", "text": "Lou" }]);
    let tile = lab
        .put(
            "turns",
            json!({ "text": "Water the plants", "items": people, "every": "done" }),
        )
        .await;
    let done = || json!({ "turn": "done", "item": "kim", "day": ago(0) });
    // Both saw that it was the turn of Kim, and both press.
    let (one, two) = tokio::join!(lab.press(lab.ada, tile, done()), lab.press(lab.bob, tile, done()));
    assert_eq!([&one, &two].iter().filter(|r| r.is_ok()).count(), 1);
    let refused = if one.is_err() { one } else { two }.unwrap_err();
    assert_eq!(refused.kind, ErrorKind::Conflict);
    let mut tx = lab.db.scoped(lab.ada).await.unwrap();
    let now = config(&mut tx, lab.page, tile).await;
    assert_eq!(
        (&now["turn"]["count"], &now["turn"]["done"]),
        (&json!(1), &json!(ago(0)))
    );

    // Somebody joins: it stays the turn of Sam.
    let mut more = now.clone();
    more["items"]
        .as_array_mut()
        .unwrap()
        .insert(0, json!({ "text": "Max" }));
    let req = TileRequest {
        config: Some(more),
        ..TileRequest::default()
    };
    change(&mut tx, lab.page, tile, &req).await.unwrap();
    tx.commit().await.unwrap();
    lab.press(
        lab.bob,
        tile,
        json!({ "turn": "swap", "item": "sam", "with": "kim" }),
    )
    .await
    .unwrap();
    assert!(
        lab.press(lab.bob, tile, json!({ "turn": "swap", "with": "nobody" }))
            .await
            .is_err()
    );
    lab.press(lab.ada, tile, json!({ "turn": "done", "item": "kim" }))
        .await
        .unwrap();

    // The page as it was when there were three of them: whose turn it is goes on from now.
    let mut tx = lab.db.scoped(lab.ada).await.unwrap();
    let back = history::go_back(&mut tx, lab.page, None).await.unwrap();
    let now = &back.tiles[0].config;
    assert_eq!(now["items"], people);
    assert_eq!(now["turn"]["count"], 2);
    tx.commit().await.unwrap();
    lab.press(lab.ada, tile, json!({ "turn": "skip", "item": "lou" }))
        .await
        .unwrap();

    // What was pressed is no change of the page.
    let mut tx = lab.db.scoped(lab.ada).await.unwrap();
    for v in history::list(&mut tx, lab.page).await.unwrap() {
        assert!(v.change.added + v.change.changed <= 1);
    }
}

#[tokio::test]
async fn who_only_sees_a_page_passes_no_turn() {
    let lab = lab(false).await;
    let tile = lab
        .put("turns", json!({ "text": "Bins", "items": ["Kim", "Sam"] }))
        .await;
    let refused = lab
        .press(lab.bob, tile, json!({ "turn": "skip" }))
        .await
        .unwrap_err();
    assert_eq!(refused.kind, ErrorKind::Forbidden);
    // Only what goes by what is done can be done.
    let refused = lab
        .press(lab.ada, tile, json!({ "turn": "done" }))
        .await
        .unwrap_err();
    assert_eq!(refused.fields[0].field, "turn");
}

#[tokio::test]
async fn a_conversation_on_a_page_is_one_of_its_space() {
    let l = lab(true).await;
    let of = |who: Scope| {
        sqlx::query_scalar::<_, Uuid>("SELECT workspace_id FROM memberships WHERE user_id = $1")
            .bind(who.user_id)
    };
    let space = of(l.ada).fetch_one(l.db.system()).await.unwrap();
    let thread = Uuid::now_v7();
    sqlx::query(
        "INSERT INTO space_threads (id, tenant_id, workspace_id, title) VALUES ($1, $2, $3, 'The roof')",
    )
    .bind(thread)
    .bind(l.ada.tenant_id)
    .bind(space)
    .execute(l.db.system())
    .await
    .unwrap();
    let asked = async |who: Scope, page: Uuid, config: Value| {
        let mut tx = l.db.scoped(who).await.unwrap();
        let req = TileRequest {
            kind: Some("space".into()),
            config: Some(config),
            ..TileRequest::default()
        };
        let made = add(&mut tx, page, &req).await;
        made.map(|(page, id)| page.tiles.into_iter().find(|t| t.id == id).unwrap().config)
            .map_err(|e| {
                e.fields
                    .first()
                    .map_or_else(String::new, |f| format!("{}: {}", f.field, f.code))
            })
    };
    for config in [
        json!({ "space_id": space }),
        json!({ "space_id": space, "thread_id": thread }),
    ] {
        assert_eq!(asked(l.ada, l.page, config.clone()).await.unwrap(), config);
    }
    for (wrong, said) in [
        (json!({}), "space_id: required"),
        (json!({ "space_id": Uuid::now_v7() }), "space_id: invalid"),
        (
            json!({ "space_id": space, "thread_id": Uuid::now_v7() }),
            "thread_id: invalid",
        ),
    ] {
        assert_eq!(asked(l.ada, l.page, wrong).await.unwrap_err(), said);
    }
    // Eve has a page of their own, and is not in the space.
    let mut tx = l.db.scoped(l.eve).await.unwrap();
    let req = PageRequest {
        name: Some("Mine".into()),
        ..PageRequest::default()
    };
    let theirs = create(&mut tx, &req, &Here::assistant()).await.unwrap().id;
    tx.commit().await.unwrap();
    assert_eq!(
        asked(l.eve, theirs, json!({ "space_id": space }))
            .await
            .unwrap_err(),
        "space_id: invalid"
    );
}
