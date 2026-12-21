#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The skills that come with Bragnan (ADR-0088): everyone has them, an update never overwrites what
//! a person changed nor brings back what they removed, and the original can be put back.

mod common;

use bragnan_agent::shipped_skills::{self, State};
use bragnan_agent::skills::{self, Draft, Skill, Status};
use bragnan_db::testing::fresh_db;
use bragnan_db::{Db, Scope, sqlx};
use serde_json::json;
use uuid::Uuid;

const INTACT: State = State {
    edited: false,
    update: false,
    retired: false,
};

/// The skills everyone has: those of a science kit come only with the kit (ADR-0100).
fn everyday() -> usize {
    shipped_skills::all()
        .values()
        .filter(|s| s.origin["kit"].is_null())
        .count()
}

async fn mine(db: &Db, who: Scope) -> Vec<Skill> {
    let mut tx = db.scoped(who).await.unwrap();
    let all = skills::list(&mut tx).await.unwrap();
    tx.commit().await.unwrap();
    all
}

async fn named(db: &Db, who: Scope, name: &str) -> Option<Skill> {
    mine(db, who).await.into_iter().find(|s| s.name == name)
}

async fn state(db: &Db, who: Scope, id: Uuid) -> State {
    let mut tx = db.scoped(who).await.unwrap();
    let states = shipped_skills::states(&mut tx).await.unwrap();
    tx.commit().await.unwrap();
    states[&id].1
}

async fn missing(db: &Db, who: Scope) -> Vec<String> {
    let mut tx = db.scoped(who).await.unwrap();
    let list = shipped_skills::missing(&mut tx).await.unwrap();
    tx.commit().await.unwrap();
    list.into_iter().map(|s| s.draft.name.clone()).collect()
}

async fn edit(db: &Db, who: Scope, s: &Skill, instructions: &str) {
    let mut tx = db.scoped(who).await.unwrap();
    let draft = Draft {
        name: s.name.clone(),
        description: s.description.clone(),
        instructions: instructions.into(),
        tools: s.tools.clone(),
    };
    skills::update(&mut tx, s.id, draft).await.unwrap();
    tx.commit().await.unwrap();
}

/// As after an update of Bragnan: the person received other contents than those of this version.
async fn as_from_an_older_version(db: &Db, who: Scope) {
    for q in [
        "UPDATE skill_shipped SET checksum = repeat('0', 64) WHERE user_id = $1",
        "UPDATE skill_sync SET bundle = 'older' WHERE user_id = $1",
    ] {
        sqlx::query(q)
            .bind(who.user_id)
            .execute(db.system())
            .await
            .unwrap();
    }
}

#[tokio::test]
async fn everyone_has_them_and_an_update_respects_what_each_person_did() {
    let db = fresh_db().await;
    let tenant = Uuid::now_v7();
    let ada = common::seed(&db, tenant, "ada@example.test", false).await;
    let bob = common::seed(&db, tenant, "bob@example.test", false).await;
    // Bob already has a skill with the name of a shipped one: it stays his.
    let mut tx = db.scoped(bob).await.unwrap();
    let own = Draft {
        name: "weekly-review".into(),
        description: "Mine".into(),
        instructions: "1. My way.".into(),
        tools: vec![],
    };
    skills::create(&mut tx, bob, own, "user", json!({}))
        .await
        .unwrap();
    tx.commit().await.unwrap();

    shipped_skills::sync(&db, ada).await.unwrap();
    shipped_skills::sync(&db, bob).await.unwrap();
    let all = mine(&db, ada).await;
    assert_eq!(all.len(), everyday());
    assert!(
        all.iter()
            .all(|s| s.status == Status::Active && s.source == "bragnan")
    );
    let his = named(&db, bob, "weekly-review").await.unwrap();
    assert_eq!((his.source.as_str(), his.description.as_str()), ("user", "Mine"));
    assert_eq!(missing(&db, bob).await, ["weekly-review"]);
    let mut tx = db.scoped(bob).await.unwrap();
    let taken = shipped_skills::restore(&mut tx, bob, "weekly-review")
        .await
        .unwrap_err();
    assert_eq!(taken.fields[0].code, "taken");
    drop(tx);

    // In the prompt, the person's own are described and the shipped ones only named.
    let mut tx = db.scoped(bob).await.unwrap();
    let index = skills::index(&mut tx).await.unwrap();
    assert_eq!(index.described, [("weekly-review".into(), "Mine".into())]);
    assert_eq!(index.named.len(), everyday() - 1);
    let close = skills::search(&mut tx, "plan the meals of the week")
        .await
        .unwrap();
    assert_eq!(close[0].0, "meal-planner");
    tx.commit().await.unwrap();

    // Ada changes one, turns one off and deletes one.
    let changed = named(&db, ada, "meal-planner").await.unwrap();
    edit(&db, ada, &changed, "1. Pasta every day.").await;
    let off = named(&db, ada, "gift-ideas").await.unwrap();
    let gone = named(&db, ada, "packing-list").await.unwrap();
    let mut tx = db.scoped(ada).await.unwrap();
    skills::set_status(&mut tx, off.id, Status::Disabled)
        .await
        .unwrap();
    skills::delete(&mut tx, gone.id).await.unwrap();
    tx.commit().await.unwrap();
    let edited = State {
        edited: true,
        ..INTACT
    };
    assert_eq!(state(&db, ada, changed.id).await, edited);
    assert_eq!(state(&db, ada, off.id).await, INTACT);

    // An update: the untouched ones follow, and what she did stays.
    as_from_an_older_version(&db, ada).await;
    sqlx::query("UPDATE skills SET instructions = 'older' WHERE user_id = $1 AND name IN ('gift-ideas', 'trip-planner')")
        .bind(ada.user_id)
        .execute(db.system())
        .await
        .unwrap();
    shipped_skills::sync(&db, ada).await.unwrap();
    let trip = named(&db, ada, "trip-planner").await.unwrap();
    assert_eq!(
        trip.instructions,
        shipped_skills::all()["trip-planner"].draft.instructions
    );
    assert_eq!(state(&db, ada, trip.id).await, INTACT);
    let still_off = named(&db, ada, "gift-ideas").await.unwrap();
    assert_eq!(still_off.status, Status::Disabled);
    assert_ne!(still_off.instructions, "older", "brought up to date all the same");
    assert!(named(&db, ada, "packing-list").await.is_none());
    assert_eq!(missing(&db, ada).await, ["packing-list"]);
    let kept = named(&db, ada, "meal-planner").await.unwrap();
    assert_eq!(kept.instructions, "1. Pasta every day.");
    let offered = State {
        edited: true,
        update: true,
        retired: false,
    };
    assert_eq!(state(&db, ada, kept.id).await, offered);

    // Both come back on request.
    let mut tx = db.scoped(ada).await.unwrap();
    for name in ["meal-planner", "packing-list"] {
        let s = shipped_skills::restore(&mut tx, ada, name).await.unwrap();
        assert_eq!(s.instructions, shipped_skills::all()[name].draft.instructions);
    }
    assert!(
        shipped_skills::restore(&mut tx, ada, "no-such-skill")
            .await
            .is_err()
    );
    tx.commit().await.unwrap();
    assert_eq!(state(&db, ada, kept.id).await, INTACT);
    assert!(missing(&db, ada).await.is_empty());
}

#[tokio::test]
async fn one_that_is_no_longer_shipped_stays_and_says_so() {
    let db = fresh_db().await;
    let ada = common::seed(&db, Uuid::now_v7(), "ada@example.test", false).await;
    shipped_skills::sync(&db, ada).await.unwrap();
    let s = named(&db, ada, "chart-maker").await.unwrap();
    sqlx::query("UPDATE skill_shipped SET name = 'a-former-skill' WHERE skill_id = $1")
        .bind(s.id)
        .execute(db.system())
        .await
        .unwrap();
    sqlx::query("UPDATE skill_sync SET bundle = 'older'")
        .execute(db.system())
        .await
        .unwrap();
    shipped_skills::sync(&db, ada).await.unwrap();
    assert!(named(&db, ada, "chart-maker").await.is_some());
    assert!(state(&db, ada, s.id).await.retired);
}

#[tokio::test]
async fn two_requests_at_once_install_them_once() {
    let db = fresh_db().await;
    let ada = common::seed(&db, Uuid::now_v7(), "ada@example.test", false).await;
    let all = futures_util::future::join_all((0..4).map(|_| shipped_skills::sync(&db, ada))).await;
    assert!(all.into_iter().all(|r| r.is_ok()));
    assert_eq!(mine(&db, ada).await.len(), everyday());
}

#[tokio::test]
async fn the_skills_of_a_kit_come_and_go_with_the_kit() {
    let db = fresh_db().await;
    let ada = common::seed(&db, Uuid::now_v7(), "ada@example.test", false).await;
    let kit = bragnan_agent::kits::find("data").unwrap();
    let [first, second] = [&kit.skills[0], &kit.skills[1]];
    shipped_skills::sync(&db, ada).await.unwrap();
    assert!(named(&db, ada, first).await.is_none());
    assert!(
        missing(&db, ada).await.is_empty(),
        "not offered to put back either"
    );

    let ready = |folder: String| {
        let db = db.clone();
        async move {
            sqlx::query(
                "INSERT INTO instance_kits (kit, version, folder, state) VALUES ('data', '1', $1, 'ready')
                 ON CONFLICT (kit) DO UPDATE SET folder = $1, state = 'ready'",
            )
            .bind(folder)
            .execute(db.system())
            .await
            .unwrap();
        }
    };
    ready(kit.folder()).await;
    shipped_skills::sync(&db, ada).await.unwrap();
    let one = named(&db, ada, first).await.unwrap();
    assert_eq!(one.source, "bragnan");
    let two = named(&db, ada, second).await.unwrap();
    edit(&db, ada, &two, "1. My own way.").await;
    assert_eq!(mine(&db, ada).await.len(), everyday() + 2);

    // Uninstalled: the untouched one goes, the one she changed is hers and stays.
    sqlx::query("DELETE FROM instance_kits")
        .execute(db.system())
        .await
        .unwrap();
    shipped_skills::sync(&db, ada).await.unwrap();
    assert!(named(&db, ada, first).await.is_none());
    assert_eq!(
        named(&db, ada, second).await.unwrap().instructions,
        "1. My own way."
    );
    assert!(missing(&db, ada).await.is_empty());

    // Installed again: it comes back.
    ready(kit.folder()).await;
    shipped_skills::sync(&db, ada).await.unwrap();
    assert!(named(&db, ada, first).await.is_some());
}
