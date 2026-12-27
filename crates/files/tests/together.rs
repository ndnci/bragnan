#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Writing together (ADR-0219) against a real database: one room for a file, whoever comes first; changes in their order; what is
//! saved and what is not; and nobody in it who may not change the file.

use std::sync::Arc;

use bragnan_core::error::{Error, ErrorKind};
use bragnan_db::testing::fresh_db;
use bragnan_db::{Db, Scope, sqlx};
use bragnan_files::{self as files, File, Limits, Stores, Upload, together};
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
    async fn write(&self, text: &str, replace: Option<Uuid>) -> File {
        let up = Upload {
            workspace_id: Some(self.home),
            name: "Trip.md".into(),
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

    async fn enter(
        &self,
        who: Scope,
        f: &File,
        seed: &[u8],
        replaces: Option<Uuid>,
    ) -> Result<together::Room, Error> {
        let mut tx = self.db.scoped(who).await.unwrap();
        let room = together::enter(&mut tx, f.id, f.current_version, seed, replaces).await?;
        tx.commit().await.unwrap();
        Ok(room)
    }

    async fn change(&self, who: Scope, room: Uuid, data: &[u8], whole: Option<i64>) -> Result<i64, Error> {
        let mut tx = self.db.scoped(who).await.unwrap();
        let seq = together::change(&mut tx, room, data, whole).await?;
        tx.commit().await.unwrap();
        Ok(seq)
    }

    async fn saved(&self, who: Scope, room: Uuid, version: i32, seq: i64) -> Result<(), Error> {
        let mut tx = self.db.scoped(who).await.unwrap();
        together::saved(&mut tx, room, version, seq).await?;
        tx.commit().await.unwrap();
        Ok(())
    }

    /// The changes after one, and the room as it is.
    async fn read(&self, who: Scope, room: Uuid, after: i64) -> (Vec<(i64, Vec<u8>)>, together::Room) {
        let mut tx = self.db.scoped(who).await.unwrap();
        (
            together::changes(&mut tx, room, after).await.unwrap(),
            together::get(&mut tx, room).await.unwrap(),
        )
    }
}

#[tokio::test]
async fn a_file_has_one_room_and_its_changes_are_in_order() {
    let l = lab().await;
    let file = l.write("We leave", None).await;
    // Both enter at once: one makes the room, the other finds it.
    let (a, b) = tokio::join!(
        l.enter(l.ada, &file, b"seed of Ada", None),
        l.enter(l.bob, &file, b"seed of Bob", None)
    );
    let (a, b) = (a.unwrap(), b.unwrap());
    assert_eq!(a, b);
    let (first, _) = l.read(l.bob, a.id, 0).await;
    assert_eq!((first.len(), first[0].0), (1, 1));

    // Many at once: each has its number, and none is missed.
    let sent = futures_util::future::join_all((0..20u8).map(|i| {
        let l = &l;
        let who = if i % 2 == 0 { l.ada } else { l.bob };
        async move { l.change(who, a.id, &[i + 1], None).await.unwrap() }
    }))
    .await;
    let mut numbers = sent.clone();
    numbers.sort_unstable();
    assert_eq!(numbers, (2..=21).collect::<Vec<i64>>());
    let (all, room) = l.read(l.ada, a.id, 1).await;
    assert_eq!((all.len(), room.seq, room.saved_seq), (20, 21, 1));

    // All of them in one: those it holds are forgotten, one that came meanwhile is not.
    l.change(l.bob, a.id, b"later", None).await.unwrap();
    assert_eq!(l.change(l.ada, a.id, b"whole", Some(21)).await.unwrap(), 23);
    let (all, _) = l.read(l.ada, a.id, 0).await;
    assert_eq!(all, [(22, b"later".to_vec()), (23, b"whole".to_vec())]);
}

#[tokio::test]
async fn what_is_not_saved_stays_and_what_is_saved_gives_its_place() {
    let l = lab().await;
    let first = l.write("One", None).await;
    let room = l.enter(l.ada, &first, b"one", None).await.unwrap();
    let seq = l.change(l.ada, room.id, b"two", None).await.unwrap();

    // Not saved, and the file has another version meanwhile: the room is still the one there is.
    let second = l.write("Two", Some(first.id)).await;
    assert_eq!(l.enter(l.bob, &second, b"new", None).await.unwrap().id, room.id);
    // Whoever opened the older version opens the file again first.
    let e = l.enter(l.bob, &first, b"old", None).await.unwrap_err();
    assert_eq!(e.kind, ErrorKind::Conflict);

    // Saved: the next version made elsewhere has a room of its own.
    l.saved(l.ada, room.id, 2, seq).await.unwrap();
    // Putting the changes in one adds nothing: it is still saved.
    l.change(l.ada, room.id, b"whole", Some(seq)).await.unwrap();
    let (_, now) = l.read(l.ada, room.id, 0).await;
    assert_eq!((now.version, now.saved_seq), (2, now.seq));
    assert_eq!(l.enter(l.bob, &second, b"same", None).await.unwrap().id, room.id);
    let third = l.write("Three", Some(first.id)).await;
    let fresh = l.enter(l.bob, &third, b"three", None).await.unwrap();
    assert_ne!(fresh.id, room.id);
    let e = l.change(l.ada, room.id, b"too late", None).await.unwrap_err();
    assert_eq!(e.kind, ErrorKind::NotFound);

    // Left by somebody on purpose, with what was not saved; asked twice, once.
    l.change(l.bob, fresh.id, b"four", None).await.unwrap();
    let (x, y) = tokio::join!(
        l.enter(l.ada, &third, b"three", Some(fresh.id)),
        l.enter(l.bob, &third, b"three", Some(fresh.id))
    );
    let x = x.unwrap();
    assert_eq!(x, y.unwrap());
    assert_ne!(x.id, fresh.id);

    // A version that does not exist, or a change that was not made, is not saved.
    assert!(l.saved(l.ada, x.id, 9, 1).await.is_err());
    assert!(l.saved(l.ada, x.id, 3, 9).await.is_err());
}

#[tokio::test]
async fn whoever_may_not_change_the_file_is_not_in_the_room() {
    let l = lab().await;
    let file = l.write("One", None).await;
    let room = l.enter(l.ada, &file, b"one", None).await.unwrap();
    sqlx::query("UPDATE memberships SET role = 'viewer' WHERE workspace_id = $1 AND user_id = $2")
        .bind(l.home)
        .bind(l.bob.user_id)
        .execute(l.db.system())
        .await
        .unwrap();
    for (who, kind) in [(l.bob, ErrorKind::Forbidden), (l.eve, ErrorKind::NotFound)] {
        assert_eq!(l.enter(who, &file, b"x", None).await.unwrap_err().kind, kind);
        assert_eq!(
            l.change(who, room.id, b"x", None).await.unwrap_err().kind,
            ErrorKind::NotFound
        );
        let mut tx = l.db.scoped(who).await.unwrap();
        assert!(together::here(&mut tx, room.id, "c", None, false).await.is_err());
        let seen: i64 = sqlx::query_scalar(
            "SELECT (SELECT count(*) FROM file_rooms) + (SELECT count(*) FROM file_room_changes)",
        )
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        assert_eq!(seen, 0);
    }
}

#[tokio::test]
async fn a_room_stays_small_and_is_forgotten() {
    let l = lab().await;
    let file = l.write("One", None).await;
    let room = l.enter(l.ada, &file, b"one", None).await.unwrap();
    let big = vec![1u8; together::MAX_CHANGE];
    let mut kept = 0;
    let e = loop {
        match l.change(l.ada, room.id, &big, None).await {
            Ok(_) => kept += 1,
            Err(e) => break e,
        }
    };
    assert_eq!((kept, e.fields[0].code.as_str()), (3, "too_large"));
    let more = vec![1u8; together::MAX_CHANGE + 1];
    assert!(l.change(l.ada, room.id, &more, None).await.is_err());
    // Put in one, there is room again.
    let seq = l.read(l.ada, room.id, 0).await.1.seq;
    l.change(l.ada, room.id, b"all", Some(seq)).await.unwrap();

    let pool = l.db.system();
    let ago = |days: i32| {
        sqlx::query("UPDATE file_rooms SET touched_at = now() - make_interval(days => $1)")
            .bind(days)
            .execute(pool)
    };
    ago(2).await.unwrap();
    assert_eq!(together::clean(pool).await.unwrap(), 0, "something is not saved");
    let seq = l.read(l.ada, room.id, 0).await.1.seq;
    l.saved(l.ada, room.id, 1, seq).await.unwrap();
    assert_eq!(together::clean(pool).await.unwrap(), 0, "somebody was just there");
    ago(2).await.unwrap();
    assert_eq!(together::clean(pool).await.unwrap(), 1);
}
