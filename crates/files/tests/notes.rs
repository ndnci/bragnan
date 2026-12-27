#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Linked notes and comments (ADR-0218) against a real database: names lead to files and survive a new name, an old version and
//! the trash; files from before are read, and one that cannot be is left; comments are for those of the space alone.

use std::sync::Arc;

use bragnan_core::error::ErrorKind;
use bragnan_db::testing::fresh_db;
use bragnan_db::{Db, Scope, sqlx, tries};
use bragnan_files::{self as files, File, Limits, Patch, Stores, Upload, comments, notes};
use bragnan_storage::stage::stage_bytes;
use bragnan_vault::{Envelope, Keyring};
use uuid::Uuid;

const LIMITS: Limits = Limits {
    default_quota: None,
    scanning: false,
};

struct Lab {
    db: Db,
    stores: Arc<Stores>,
    ada: Scope,
    bob: Scope,
    /// Of the same instance, not of the same space.
    eve: Scope,
    /// The space of Ada and Bob.
    home: Uuid,
}

async fn person(db: &Db, tenant: Uuid, name: &str) -> Scope {
    let user = Uuid::now_v7();
    sqlx::query("INSERT INTO users (id, tenant_id, email, display_name) VALUES ($1, $2, $3, $4)")
        .bind(user)
        .bind(tenant)
        .bind(format!("{user}@example.test"))
        .bind(name)
        .execute(db.system())
        .await
        .unwrap();
    let own = Uuid::now_v7();
    space(db, tenant, own, "personal", user).await;
    joins(db, tenant, own, user, "owner").await;
    Scope {
        tenant_id: tenant,
        user_id: user,
    }
}

async fn space(db: &Db, tenant: Uuid, id: Uuid, kind: &str, by: Uuid) {
    sqlx::query(
        "INSERT INTO workspaces (id, tenant_id, kind, name, created_by) VALUES ($1, $2, $3::workspace_kind, 'S', $4)",
    )
    .bind(id)
    .bind(tenant)
    .bind(kind)
    .bind(by)
    .execute(db.system())
    .await
    .unwrap();
}

async fn joins(db: &Db, tenant: Uuid, space: Uuid, user: Uuid, role: &str) {
    sqlx::query(
        "INSERT INTO memberships (tenant_id, workspace_id, user_id, role) VALUES ($1, $2, $3, $4::member_role)",
    )
    .bind(tenant)
    .bind(space)
    .bind(user)
    .bind(role)
    .execute(db.system())
    .await
    .unwrap();
}

async fn lab() -> Lab {
    let db = fresh_db().await;
    let tenant = Uuid::now_v7();
    sqlx::query("INSERT INTO tenants (id, name) VALUES ($1, 't')")
        .bind(tenant)
        .execute(db.system())
        .await
        .unwrap();
    let ada = person(&db, tenant, "Ada").await;
    let bob = person(&db, tenant, "Bob").await;
    let eve = person(&db, tenant, "Eve").await;
    let home = Uuid::now_v7();
    space(&db, tenant, home, "family", ada.user_id).await;
    joins(&db, tenant, home, ada.user_id, "owner").await;
    joins(&db, tenant, home, bob.user_id, "member").await;
    let folder = std::env::temp_dir().join(format!("bragnan-files-{}", Uuid::now_v7()));
    std::fs::create_dir_all(&folder).unwrap();
    let stores = Stores::new(Envelope::new(Arc::new(Keyring::from_key(1, [7u8; 32]))), folder);
    Lab {
        db,
        stores,
        ada,
        bob,
        eve,
        home,
    }
}

impl Lab {
    async fn write(&self, name: &str, text: &str, replace: Option<Uuid>) -> File {
        let up = Upload {
            workspace_id: Some(self.home),
            name: name.into(),
            replace,
            ..Default::default()
        };
        let staged = stage_bytes(&self.stores.staging_dir(), text.as_bytes())
            .await
            .unwrap();
        let file = files::store_upload(&self.db, &self.stores, self.ada, &up, &staged, LIMITS)
            .await
            .unwrap();
        staged.discard().await;
        file
    }

    async fn around(&self, id: Uuid) -> (Vec<(String, Option<Uuid>)>, Vec<Uuid>) {
        let mut tx = self.db.scoped(self.bob).await.unwrap();
        let a = notes::around(&mut tx, id).await.unwrap();
        (
            a.names
                .into_iter()
                .map(|n| (n.name, n.file.map(|f| f.id)))
                .collect(),
            a.from.into_iter().map(|f| f.id).collect(),
        )
    }

    async fn rename(&self, id: Uuid, name: &str) {
        let mut tx = self.db.scoped(self.bob).await.unwrap();
        let patch = Patch {
            name: Some(name.into()),
            ..Default::default()
        };
        files::update(&mut tx, id, &patch).await.unwrap();
        tx.commit().await.unwrap();
    }
}

#[tokio::test]
async fn names_lead_to_files_whatever_happens_to_them() {
    let l = lab().await;
    let trip = l
        .write("Trip.md", "With [[budget]] and [[Hotel]]. `[[Code]]`", None)
        .await;
    assert_eq!(trip.mime, notes::MARKDOWN);
    assert_eq!(
        l.around(trip.id).await.0,
        [("budget".into(), None), ("Hotel".into(), None)]
    );

    // A file made later answers to its name, whatever the case.
    let budget = l.write("Budget.md", "300 for two", None).await;
    assert_eq!(l.around(trip.id).await.0[0].1, Some(budget.id));
    assert_eq!(l.around(budget.id).await.1, [trip.id]);

    // A new name breaks nothing; a file that takes the old name comes first.
    l.rename(budget.id, "Money.md").await;
    assert_eq!(l.around(trip.id).await.0[0].1, Some(budget.id));
    assert_eq!(l.around(budget.id).await.1, [trip.id]);
    let other = l.write("BUDGET.md", "", None).await;
    assert_eq!(l.around(trip.id).await.0[0].1, Some(other.id));
    assert!(l.around(budget.id).await.1.is_empty());

    // In the trash, a file answers to nothing, and names nothing.
    let mut tx = l.db.scoped(l.ada).await.unwrap();
    files::trash(&mut tx, other.id).await.unwrap();
    tx.commit().await.unwrap();
    assert_eq!(l.around(trip.id).await.0[0].1, Some(budget.id));

    // Another version names other files; going back names the first ones again.
    l.write("Trip.md", "Nothing any more", Some(trip.id)).await;
    assert!(l.around(trip.id).await.0.is_empty());
    assert!(l.around(budget.id).await.1.is_empty());
    let mut tx = l.db.scoped(l.ada).await.unwrap();
    files::restore_version(&mut tx, trip.id, 1).await.unwrap();
    tx.commit().await.unwrap();
    assert_eq!(l.around(budget.id).await.1, [trip.id]);

    let mut tx = l.db.scoped(l.bob).await.unwrap();
    let to = notes::follow(&mut tx, trip.id, "MONEY.md#Dates|the money")
        .await
        .unwrap();
    assert_eq!(to.map(|f| f.id), Some(budget.id));
    assert!(notes::follow(&mut tx, trip.id, "Hotel").await.unwrap().is_none());
    drop(tx);
    let mut tx = l.db.scoped(l.eve).await.unwrap();
    assert_eq!(
        notes::around(&mut tx, trip.id).await.unwrap_err().kind,
        ErrorKind::NotFound
    );
    let seen: i64 =
        sqlx::query_scalar("SELECT (SELECT count(*) FROM note_links) + (SELECT count(*) FROM note_names)")
            .fetch_one(&mut *tx)
            .await
            .unwrap();
    assert_eq!(seen, 0);
}

#[tokio::test]
async fn files_from_before_are_read_and_one_that_cannot_be_is_left() {
    let l = lab().await;
    let pool = l.db.system();
    let good = l.write("Good.md", "[[Lost]]", None).await;
    let lost = l.write("Lost.md", "[[Good]]", None).await;
    sqlx::query("DELETE FROM note_links").execute(pool).await.unwrap();
    sqlx::query("UPDATE file_versions SET links_read_at = NULL")
        .execute(pool)
        .await
        .unwrap();
    // The content of one is gone.
    sqlx::query("UPDATE file_versions SET object_key = 'gone/' || id::text WHERE file_id = $1")
        .bind(lost.id)
        .execute(pool)
        .await
        .unwrap();
    assert_eq!(notes::read_old(pool, &l.stores).await.unwrap(), 1);
    assert_eq!(l.around(lost.id).await.1, [good.id]);

    // It is tried again after each delay, a number of times, then never.
    let left = "SELECT count(*) FROM file_versions WHERE links_read_at IS NULL";
    let mut turns = 1;
    while sqlx::query_scalar::<_, i64>(left).fetch_one(pool).await.unwrap() > 0 {
        assert!(turns < 50, "it must end");
        // Before its delay, it is not tried.
        assert_eq!(notes::read_old(pool, &l.stores).await.unwrap(), 0);
        let key = format!("note_links:{}", lost.id);
        assert!(!tries::may(pool, &key).await.unwrap());
        sqlx::query("UPDATE tries SET next_at = now() - interval '1 second'")
            .execute(pool)
            .await
            .unwrap();
        assert_eq!(notes::read_old(pool, &l.stores).await.unwrap(), 0);
        turns += 1;
    }
    assert!(turns > 1);
    assert!(l.around(lost.id).await.0.is_empty());
}

fn said(body: &str) -> comments::New {
    comments::New {
        body: body.into(),
        ..Default::default()
    }
}

async fn told(l: &Lab, who: Scope) -> i64 {
    sqlx::query_scalar("SELECT count(*) FROM notifications WHERE user_id = $1 AND kind = $2")
        .bind(who.user_id)
        .bind(comments::NOTIFIED_AS)
        .fetch_one(l.db.system())
        .await
        .unwrap()
}

#[tokio::test]
async fn people_of_a_space_comment_answer_and_settle() {
    let l = lab().await;
    let file = l.write("Trip.md", "We leave on the 4th.", None).await;

    let mut tx = l.db.scoped(l.bob).await.unwrap();
    let new = comments::New {
        quote: Some("on the 4th".into()),
        ..said(" The 5th is cheaper. ")
    };
    let first = comments::add(&mut tx, file.id, &new, false).await.unwrap();
    tx.commit().await.unwrap();
    assert_eq!(
        (first.body.as_str(), first.quote.as_deref(), first.mine),
        ("The 5th is cheaper.", Some("on the 4th"), true)
    );
    // Whoever added the file is told, not whoever wrote.
    assert_eq!((told(&l, l.ada).await, told(&l, l.bob).await), (1, 0));

    let mut tx = l.db.scoped(l.ada).await.unwrap();
    let answer = comments::New {
        parent_id: Some(first.id),
        ..said("Then the 5th.")
    };
    let answer = comments::add(&mut tx, file.id, &answer, true).await.unwrap();
    assert!(answer.by_assistant);
    // An answer has none of its own.
    let deeper = comments::New {
        parent_id: Some(answer.id),
        ..said("And back?")
    };
    let e = comments::add(&mut tx, file.id, &deeper, false).await.unwrap_err();
    assert_eq!(e.fields[0].field, "parent_id");
    // Only its author changes or deletes one; anyone who may write settles it.
    let patch = comments::Patch {
        body: Some("The 6th".into()),
        resolved: None,
    };
    let e = comments::update(&mut tx, first.id, &patch).await.unwrap_err();
    assert_eq!(e.kind, ErrorKind::Forbidden);
    let e = comments::delete(&mut tx, first.id).await.unwrap_err();
    assert_eq!(e.kind, ErrorKind::Forbidden);
    let patch = comments::Patch {
        body: None,
        resolved: Some(true),
    };
    let settled = comments::update(&mut tx, first.id, &patch).await.unwrap();
    assert_eq!(settled.resolved_by.as_deref(), Some("Ada"));
    tx.commit().await.unwrap();
    assert_eq!((told(&l, l.ada).await, told(&l, l.bob).await), (1, 1));

    let long = "a".repeat(comments::MAX_BODY + 1);
    let mut tx = l.db.scoped(l.bob).await.unwrap();
    for (body, code) in [("  ", "required"), (long.as_str(), "too_long")] {
        let e = comments::add(&mut tx, file.id, &said(body), false)
            .await
            .unwrap_err();
        assert_eq!(e.fields[0].code, code);
    }
    // The answers go with it.
    comments::delete(&mut tx, first.id).await.unwrap();
    assert!(comments::list(&mut tx, file.id).await.unwrap().is_empty());
    tx.commit().await.unwrap();
}

#[tokio::test]
async fn whoever_only_reads_writes_nothing_and_others_see_nothing() {
    let l = lab().await;
    let file = l.write("Trip.md", "We leave on the 4th.", None).await;
    let mut tx = l.db.scoped(l.ada).await.unwrap();
    comments::add(&mut tx, file.id, &said("Bring the maps"), false)
        .await
        .unwrap();
    tx.commit().await.unwrap();

    sqlx::query("UPDATE memberships SET role = 'viewer' WHERE workspace_id = $1 AND user_id = $2")
        .bind(l.home)
        .bind(l.bob.user_id)
        .execute(l.db.system())
        .await
        .unwrap();
    let mut tx = l.db.scoped(l.bob).await.unwrap();
    let all = comments::list(&mut tx, file.id).await.unwrap();
    assert_eq!((all.len(), all[0].mine), (1, false));
    let e = comments::add(&mut tx, file.id, &said("Me too"), false)
        .await
        .unwrap_err();
    assert_eq!(e.kind, ErrorKind::Forbidden);
    let patch = comments::Patch {
        body: None,
        resolved: Some(true),
    };
    let e = comments::update(&mut tx, all[0].id, &patch).await.unwrap_err();
    assert_eq!(e.kind, ErrorKind::Forbidden);
    drop(tx);

    let mut tx = l.db.scoped(l.eve).await.unwrap();
    assert_eq!(
        comments::list(&mut tx, file.id).await.unwrap_err().kind,
        ErrorKind::NotFound
    );
    // The database refuses it too, whatever the code asks.
    let seen: i64 = sqlx::query_scalar("SELECT count(*) FROM file_comments")
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    assert_eq!(seen, 0);
}
