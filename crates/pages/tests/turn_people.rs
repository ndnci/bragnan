#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Who takes turns on a page (ADR-0308): accounts and groups, followed while the turn stays with the same person, whom the form
//! offers, and who is told of their turn, once, until they no longer want to be.

use bragnan_core::error::Error;
use bragnan_db::testing::fresh_db;
use bragnan_db::{Db, Scope, sqlx};
use bragnan_pages::items::{ItemRequest, act};
use bragnan_pages::people::{offered, sweep, tell_me};
use bragnan_pages::sharing::{self, ShareRequest};
use bragnan_pages::{Here, Page, PageRequest, Tile, TileRequest, add, change, create, get};
use serde_json::{Value, json};
use time::{Duration, OffsetDateTime};
use uuid::Uuid;

struct Lab {
    db: Db,
    /// Whose page it is, in both spaces.
    ada: Scope,
    /// In the house, and may change the page.
    bob: Scope,
    /// In the choir alone: does not see the page.
    cleo: Scope,
    /// Shares nothing with anyone.
    eve: Scope,
    choir: Uuid,
    page: Uuid,
}

async fn lab() -> Lab {
    let db = fresh_db().await;
    let pool = db.system();
    let tenant = Uuid::now_v7();
    sqlx::query("INSERT INTO tenants (id, name) VALUES ($1, 't')")
        .bind(tenant)
        .execute(pool)
        .await
        .unwrap();
    let mut people = Vec::new();
    for name in ["Ada", "Bob", "Cleo", "Eve"] {
        let user = Uuid::new_v4();
        sqlx::query("INSERT INTO users (id, tenant_id, email, display_name) VALUES ($1, $2, $3, $4)")
            .bind(user)
            .bind(tenant)
            .bind(format!("{user}@example.test"))
            .bind(name)
            .execute(pool)
            .await
            .unwrap();
        people.push(Scope {
            tenant_id: tenant,
            user_id: user,
        });
    }
    let [ada, bob, cleo, eve] = people[..] else {
        panic!()
    };
    let mut spaces = Vec::new();
    for (name, member) in [("House", bob), ("Choir", cleo)] {
        let space = Uuid::now_v7();
        sqlx::query(
            "INSERT INTO workspaces (id, tenant_id, kind, name, created_by) VALUES ($1, $2, 'family', $3, $4)",
        )
        .bind(space)
        .bind(tenant)
        .bind(name)
        .bind(ada.user_id)
        .execute(pool)
        .await
        .unwrap();
        for (who, role) in [(ada, "owner"), (member, "member")] {
            join(&db, space, who, role).await;
        }
        spaces.push(space);
    }
    let mut tx = db.scoped(ada).await.unwrap();
    let asked = PageRequest {
        name: Some("Chores".into()),
        ..PageRequest::default()
    };
    let page = create(&mut tx, &asked, &Here::assistant()).await.unwrap().id;
    let share = ShareRequest {
        user_id: Some(bob.user_id),
        workspace_id: None,
        can_change: true,
    };
    sharing::put(&mut tx, page, &share).await.unwrap();
    tx.commit().await.unwrap();
    Lab {
        db,
        ada,
        bob,
        cleo,
        eve,
        choir: spaces[1],
        page,
    }
}

async fn join(db: &Db, space: Uuid, who: Scope, role: &str) {
    sqlx::query(
        "INSERT INTO memberships (tenant_id, workspace_id, user_id, role) VALUES ($1, $2, $3, $4::member_role)",
    )
    .bind(who.tenant_id)
    .bind(space)
    .bind(who.user_id)
    .bind(role)
    .execute(db.system())
    .await
    .unwrap();
}

async fn leave(db: &Db, space: Uuid, who: Scope) {
    sqlx::query("DELETE FROM memberships WHERE workspace_id = $1 AND user_id = $2")
        .bind(space)
        .bind(who.user_id)
        .execute(db.system())
        .await
        .unwrap();
}

fn day(ahead: i64) -> String {
    (OffsetDateTime::now_utc().date() + Duration::days(ahead)).to_string()
}

/// Noon today, and so many days later: everyone here lives by UTC.
fn noon(ahead: i64) -> OffsetDateTime {
    OffsetDateTime::now_utc().replace_time(time::macros::time!(12:00)) + Duration::days(ahead)
}

impl Lab {
    async fn put(&self, who: Scope, config: Value) -> Result<Tile, Error> {
        let mut tx = self.db.scoped(who).await.unwrap();
        let req = TileRequest {
            kind: Some("turns".into()),
            config: Some(config),
            ..TileRequest::default()
        };
        let (page, id) = add(&mut tx, self.page, &req).await?;
        tx.commit().await.unwrap();
        Ok(tile(page, id))
    }

    async fn set(&self, who: Scope, id: Uuid, config: Value) -> Result<Tile, Error> {
        let mut tx = self.db.scoped(who).await.unwrap();
        let req = TileRequest {
            config: Some(config),
            ..TileRequest::default()
        };
        let page = change(&mut tx, self.page, id, &req).await?;
        tx.commit().await.unwrap();
        Ok(tile(page, id))
    }

    async fn seen(&self, who: Scope, id: Uuid) -> Tile {
        let mut tx = self.db.scoped(who).await.unwrap();
        tile(get(&mut tx, self.page).await.unwrap(), id)
    }

    async fn press(&self, who: Scope, id: Uuid, turn: &str) {
        let mut tx = self.db.scoped(who).await.unwrap();
        let req = ItemRequest {
            turn: Some(turn.into()),
            ..ItemRequest::default()
        };
        act(&mut tx, self.page, id, &req).await.unwrap();
        tx.commit().await.unwrap();
    }

    /// What was said to somebody: its title, its text and what it opens.
    async fn told(&self, who: Scope) -> Vec<(String, String, Value)> {
        sqlx::query_as(
            "SELECT title, body, subject FROM notifications WHERE user_id = $1 AND kind = 'turn.yours' ORDER BY created_at, id",
        )
        .bind(who.user_id)
        .fetch_all(self.db.system())
        .await
        .unwrap()
    }
}

fn tile(page: Page, id: Uuid) -> Tile {
    page.tiles.into_iter().find(|t| t.id == id).unwrap()
}

fn names(tile: &Tile) -> Vec<&str> {
    tile.config["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|i| i["text"].as_str().unwrap())
        .collect()
}

fn whose(tile: &Tile) -> String {
    bragnan_core::turns::told(&tile.config, OffsetDateTime::now_utc().date())
        .unwrap()
        .0
}

#[tokio::test]
async fn a_form_offers_those_of_the_page_and_of_the_spaces_in_common() {
    let lab = lab().await;
    let all = async |who: Scope, q: &str| {
        let mut tx = lab.db.scoped(who).await.unwrap();
        let found = offered(&mut tx, lab.page, q).await.unwrap();
        let named = |all: &[bragnan_pages::people::PagePerson]| -> Vec<String> {
            all.iter().map(|p| p.name.clone()).collect()
        };
        let spaces: Vec<(String, Vec<String>)> = found
            .spaces
            .iter()
            .map(|s| (s.name.clone(), named(&s.people)))
            .collect();
        (named(&found.page), spaces)
    };
    let strings = |all: &[&str]| -> Vec<String> { all.iter().map(|s| (*s).to_owned()).collect() };
    let two = strings(&["Ada", "Bob"]);
    assert_eq!(
        all(lab.ada, "").await,
        (
            two.clone(),
            vec![
                ("Choir".into(), strings(&["Ada", "Cleo"])),
                ("House".into(), two.clone())
            ]
        )
    );
    // Bob is not in the choir, and nobody tells him who is.
    assert_eq!(all(lab.bob, "").await, (two.clone(), vec![("House".into(), two)]));
    assert_eq!(
        all(lab.ada, "CLE").await,
        (vec![], vec![("Choir".into(), strings(&["Cleo"]))])
    );
    // With how they look.
    sqlx::query("UPDATE users SET avatar_drawn = 'm2' WHERE id = $1")
        .bind(lab.bob.user_id)
        .execute(lab.db.system())
        .await
        .unwrap();
    let mut tx = lab.db.scoped(lab.ada).await.unwrap();
    let found = offered(&mut tx, lab.page, "bob").await.unwrap();
    assert_eq!(found.page[0].avatar.drawn.as_deref(), Some("m2"));
    drop(tx);
    // Who does not see the page finds nobody, and who only sees it neither.
    assert_eq!(all(lab.cleo, "").await, (vec![], vec![]));
    sqlx::query("UPDATE page_shares SET can_change = false")
        .execute(lab.db.system())
        .await
        .unwrap();
    assert_eq!(all(lab.bob, "").await, (vec![], vec![]));
}

#[tokio::test]
async fn only_people_and_groups_within_reach_can_be_named() {
    let lab = lab().await;
    let config = |items: Value, with: Value| json!({ "text": "The bins", "items": items, "with": with });
    let refused = async |who: Scope, items: Value, with: Value| {
        let error = lab.put(who, config(items, with)).await.unwrap_err();
        (error.fields[0].field.clone(), error.fields[0].code.clone())
    };
    let said = |field: &str, code: &str| (field.to_owned(), code.to_owned());
    // In words, as the assistant and the terminal say it.
    let made = lab
        .put(
            lab.ada,
            config(json!(["Gran", "@cleo", "@Bob", "@bob"]), json!([])),
        )
        .await
        .unwrap();
    assert_eq!(names(&made), ["Gran", "Cleo", "Bob"]);
    assert_eq!(made.config["items"][1]["user"], json!(lab.cleo.user_id));
    assert_eq!(made.config["with"], Value::Null);
    let eve = json!([{ "text": "Eve", "user": lab.eve.user_id }, "Gran"]);
    assert_eq!(refused(lab.ada, eve, json!([])).await, said("items", "unknown"));
    assert_eq!(
        refused(lab.ada, json!(["@Eve", "Gran"]), json!([])).await,
        said("items", "unknown")
    );
    // Bob may change the page, and reaches nobody of a space he is not in.
    let cleo = json!([{ "text": "Cleo", "user": lab.cleo.user_id }, "Gran"]);
    assert_eq!(refused(lab.bob, cleo, json!([])).await, said("items", "unknown"));
    assert_eq!(
        refused(lab.bob, json!([]), json!([lab.choir])).await,
        said("with", "invalid")
    );
    // He leaves who is there already, by the name of their line alone too.
    let same: Vec<Value> = made.config["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|i| json!({ "id": i["id"], "text": i["text"] }))
        .collect();
    let kept = lab
        .set(lab.bob, made.id, config(json!(same), json!([])))
        .await
        .unwrap();
    assert_eq!(kept.config["items"], made.config["items"]);
}

#[tokio::test]
async fn a_group_is_followed_and_the_turn_stays_with_the_same_person() {
    let lab = lab().await;
    let made = lab
        .put(
            lab.ada,
            json!({
                "text": "The bins", "with": ["page", "choir"], "items": ["Gran"], "every": "week",
                "turn": { "from": day(-8), "first": "Gran" }
            }),
        )
        .await
        .unwrap();
    assert_eq!(names(&made), ["Gran", "Ada", "Bob", "Cleo"]);
    assert_eq!(made.config["with"], json!(["page", lab.choir]));
    assert_eq!(whose(&made), "Ada");
    // Eve joins the choir: she is there at once, for whoever looks, and the turn is still that of Ada.
    join(&lab.db, lab.choir, lab.eve, "member").await;
    let now = lab.seen(lab.bob, made.id).await;
    assert_eq!(names(&now), ["Gran", "Ada", "Bob", "Cleo", "Eve"]);
    assert_eq!(whose(&now), "Ada");
    // What is kept is the same.
    sweep(lab.db.system(), noon(0), None).await.unwrap();
    assert_eq!(lab.seen(lab.ada, made.id).await.config, now.config);
    // Cleo leaves, and comes back: after the others.
    leave(&lab.db, lab.choir, lab.cleo).await;
    sweep(lab.db.system(), noon(0), None).await.unwrap();
    assert_eq!(
        names(&lab.seen(lab.ada, made.id).await),
        ["Gran", "Ada", "Bob", "Eve"]
    );
    join(&lab.db, lab.choir, lab.cleo, "member").await;
    let now = lab.seen(lab.ada, made.id).await;
    assert_eq!(names(&now), ["Gran", "Ada", "Bob", "Eve", "Cleo"]);
    assert_eq!(whose(&now), "Ada");
    // Without the group, those it brought are gone.
    let mut config = now.config.clone();
    config["with"] = json!(["page"]);
    let now = lab.set(lab.ada, made.id, config).await.unwrap();
    assert_eq!(names(&now), ["Gran", "Ada", "Bob"]);
    // The page is no longer shown to Bob.
    sqlx::query("DELETE FROM page_shares")
        .execute(lab.db.system())
        .await
        .unwrap();
    assert_eq!(names(&lab.seen(lab.ada, made.id).await), ["Gran", "Ada"]);
}

#[tokio::test]
async fn each_is_told_of_their_turn_once_until_they_no_longer_want_it() {
    let lab = lab().await;
    let made = lab
        .put(
            lab.ada,
            json!({
                "text": "Water the plants", "items": ["@Ada", "@Bob", "@Cleo"], "every": "day",
                "turn": { "from": day(0), "first": "@Ada" }
            }),
        )
        .await
        .unwrap();
    let pool = lab.db.system();
    // Ada said that it is hers: she knows.
    assert_eq!(made.told, Some(true));
    assert_eq!(sweep(pool, noon(0), None).await.unwrap(), 0);
    // The day after, in the morning, and once.
    assert_eq!(sweep(pool, noon(1) - Duration::hours(6), None).await.unwrap(), 0);
    assert_eq!(sweep(pool, noon(1), None).await.unwrap(), 1);
    assert_eq!(sweep(pool, noon(1), None).await.unwrap(), 0);
    let page = json!({ "kind": "page", "id": lab.page });
    assert_eq!(
        lab.told(lab.bob).await,
        [(
            "Your turn: Water the plants".into(),
            "Chores. After you: Cleo.".into(),
            page
        )]
    );
    // Cleo does not see the page: she is told, and it leads nowhere.
    assert_eq!(sweep(pool, noon(2), None).await.unwrap(), 1);
    assert_eq!(lab.told(lab.cleo).await[0].2, json!({}));
    // Bob turns it off for this widget: that is his alone. Then on again.
    let quiet = async |on: bool| {
        let mut tx = lab.db.scoped(lab.bob).await.unwrap();
        let page = tell_me(&mut tx, lab.page, made.id, on).await.unwrap();
        tx.commit().await.unwrap();
        tile(page, made.id).told
    };
    assert_eq!(quiet(false).await, Some(false));
    assert_eq!(lab.seen(lab.ada, made.id).await.told, Some(true));
    assert_eq!(sweep(pool, noon(4), None).await.unwrap(), 0);
    assert_eq!(quiet(true).await, Some(true));
    assert_eq!(sweep(pool, noon(4), None).await.unwrap(), 0);
    assert_eq!(sweep(pool, noon(7), None).await.unwrap(), 1);
    assert_eq!(lab.told(lab.bob).await.len(), 2);
    // Who takes no turn has nothing to turn off.
    let names = lab
        .put(lab.ada, json!({ "text": "The bins", "items": ["Gran", "@Cleo"] }))
        .await
        .unwrap();
    assert_eq!(names.told, None);
    let mut tx = lab.db.scoped(lab.bob).await.unwrap();
    assert!(tell_me(&mut tx, lab.page, names.id, false).await.is_err());
}

#[tokio::test]
async fn a_press_tells_at_once_whoever_gets_the_turn() {
    let lab = lab().await;
    let made = lab
        .put(
            lab.ada,
            json!({ "text": "The dishes", "items": ["@Ada", "@Bob"], "every": "done" }),
        )
        .await
        .unwrap();
    let pool = lab.db.system();
    let waiting = async || -> i64 {
        sqlx::query_scalar("SELECT count(*) FROM jobs WHERE kind = 'pages.turns'")
            .fetch_one(pool)
            .await
            .unwrap()
    };
    let before = waiting().await;
    assert_eq!(sweep(pool, noon(0), Some(made.id)).await.unwrap(), 0);
    lab.press(lab.ada, made.id, "done").await;
    assert_eq!(waiting().await, before + 1);
    // In the middle of the night too: the quiet hours of Bob are his own setting.
    let night = noon(0) - Duration::hours(10);
    assert_eq!(sweep(pool, night, Some(made.id)).await.unwrap(), 1);
    assert_eq!(sweep(pool, night, Some(made.id)).await.unwrap(), 0);
    assert_eq!(lab.told(lab.bob).await.len(), 1);
    // Bob passes it back: Ada is told, he is not.
    lab.press(lab.bob, made.id, "skip").await;
    assert_eq!(sweep(pool, night, Some(made.id)).await.unwrap(), 1);
    assert_eq!(
        (lab.told(lab.ada).await.len(), lab.told(lab.bob).await.len()),
        (1, 1)
    );
    // And again, when it comes back to him.
    lab.press(lab.ada, made.id, "skip").await;
    assert_eq!(sweep(pool, night, Some(made.id)).await.unwrap(), 1);
    assert_eq!(lab.told(lab.bob).await.len(), 2);
    lab.press(lab.bob, made.id, "skip").await;
    sweep(pool, night, Some(made.id)).await.unwrap();
    // Whose account is closed stays on the list, takes no turn, and is told nothing.
    sqlx::query("UPDATE users SET disabled_at = now() WHERE id = $1")
        .bind(lab.bob.user_id)
        .execute(pool)
        .await
        .unwrap();
    let now = lab.seen(lab.ada, made.id).await;
    assert_eq!(names(&now), ["Ada", "Bob"]);
    assert_eq!(now.config["items"][1]["gone"], json!(true));
    lab.press(lab.ada, made.id, "done").await;
    assert_eq!(sweep(pool, noon(0), None).await.unwrap(), 0);
    let now = lab.seen(lab.ada, made.id).await;
    assert_eq!(whose(&now), "Ada");
    assert_eq!(now.faces.len(), 1);
    // Saved again as it is, the line stays; opened again, the account takes its turns as before.
    let kept = lab.set(lab.ada, made.id, now.config.clone()).await.unwrap();
    assert_eq!(kept.config["items"], now.config["items"]);
    sqlx::query("UPDATE users SET disabled_at = NULL WHERE id = $1")
        .bind(lab.bob.user_id)
        .execute(pool)
        .await
        .unwrap();
    let now = lab.seen(lab.ada, made.id).await;
    assert_eq!(now.config["items"][1]["gone"], Value::Null);
    lab.press(lab.ada, made.id, "done").await;
    assert_eq!(whose(&lab.seen(lab.ada, made.id).await), "Bob");
}
