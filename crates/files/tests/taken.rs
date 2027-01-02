#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The day pictures were taken (ADR-0304) against a real database: read once, kept when a picture is edited, and shown on that day
//! of a later year to those of the space alone.

use std::sync::Arc;
use std::time::Duration;

use bragnan_db::testing::fresh_db;
use bragnan_db::{Db, Scope, sqlx};
use bragnan_files::{self as files, File, Limits, Stores, Upload, taken};
use bragnan_storage::stage::stage_bytes;
use bragnan_vault::{Envelope, Keyring};
use time::macros::date;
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

/// A photo as a camera makes it, cut after what it wrote.
fn photo(said: &str) -> Vec<u8> {
    let mut tiff = b"II*\0\x08\0\0\0\x01\0\x69\x87\x04\0\x01\0\0\0\x1a\0\0\0\0\0\0\0".to_vec();
    tiff.extend(b"\x01\0\x03\x90\x02\0\x14\0\0\0\x2c\0\0\0\0\0\0\0");
    tiff.extend(said.as_bytes());
    tiff.push(0);
    let mut out = b"\xff\xd8\xff\xe1".to_vec();
    out.extend(((tiff.len() + 8) as u16).to_be_bytes());
    out.extend(b"Exif\0\0");
    out.extend(tiff);
    out.extend(b"\xff\xdb\0\x43");
    out
}

impl Lab {
    async fn keep(&self, name: &str, bytes: &[u8], replace: Option<Uuid>) -> File {
        let up = Upload {
            workspace_id: Some(self.home),
            name: name.into(),
            replace,
            ..Default::default()
        };
        let staged = stage_bytes(&self.stores.staging_dir(), bytes).await.unwrap();
        let file = files::store_upload(&self.db, &self.stores, self.ada, &up, &staged, LIMITS)
            .await
            .unwrap();
        staged.discard().await;
        file
    }
    async fn read(&self) -> u64 {
        taken::read_new(self.db.system(), &self.stores, || true)
            .await
            .unwrap()
    }
    async fn seen(&self, who: Scope, day: time::Date) -> (Vec<(String, String)>, bool) {
        let mut tx = self.db.scoped(who).await.unwrap();
        let m = taken::on_this_day(&mut tx, day).await.unwrap();
        // The day as the apps receive it.
        let day = |p: &taken::Memory| {
            serde_json::to_value(p).unwrap()["taken_on"]
                .as_str()
                .unwrap()
                .to_owned()
        };
        let all = m.pictures.iter();
        (all.map(|p| (p.file.name.clone(), day(p))).collect(), m.around)
    }
}

fn of(all: &[(&str, &str)]) -> Vec<(String, String)> {
    all.iter().map(|(a, b)| ((*a).into(), (*b).into())).collect()
}

#[tokio::test]
async fn pictures_come_back_on_their_day() {
    let l = lab().await;
    let beach = l.keep("beach.jpg", &photo("2023:07:14 18:30:00"), None).await;
    l.keep("IMG_20240714_101500.png", b"\x89PNG\r\n\x1a\n....", None)
        .await;
    // What the camera wrote counts before the name.
    l.keep("IMG_20240714_999.jpg", &photo("2022:07:16 08:00:00"), None)
        .await;
    l.keep("drawing.png", b"\x89PNG\r\n\x1a\n....", None).await;
    l.keep("2024-07-14.md", b"# Notes", None).await;
    let mut told = sqlx::postgres::PgListener::connect_with(l.db.system())
        .await
        .unwrap();
    told.listen("bragnan_changes").await.unwrap();
    assert_eq!(l.read().await, 4, "a note is no picture");
    // An open page is told that there is something new to show, and the drawing says no day.
    for _ in 0..3 {
        let word = tokio::time::timeout(Duration::from_secs(5), told.recv()).await;
        assert_eq!(word.unwrap().unwrap().payload(), format!("files:s:{}", l.home));
    }
    let more = tokio::time::timeout(Duration::from_millis(200), told.recv()).await;
    assert!(more.is_err(), "{more:?}");
    assert_eq!(l.read().await, 0, "each is read once");

    let day = date!(2026 - 07 - 14);
    let both = of(&[
        ("IMG_20240714_101500.png", "2024-07-14"),
        ("beach.jpg", "2023-07-14"),
    ]);
    assert_eq!(l.seen(l.ada, day).await, (both.clone(), false));
    assert_eq!(l.seen(l.bob, day).await, (both, false));
    assert_eq!(l.seen(l.eve, day).await, (vec![], false), "of another space");
    // The day itself is no memory.
    assert_eq!(
        l.seen(l.ada, date!(2024 - 07 - 14)).await.0,
        of(&[("beach.jpg", "2023-07-14")])
    );
    // Nothing that very day: those of the days around it, and not further.
    assert_eq!(
        l.seen(l.ada, date!(2026 - 07 - 18)).await,
        (of(&[("IMG_20240714_999.jpg", "2022-07-16")]), true)
    );
    assert_eq!(l.seen(l.ada, date!(2026 - 07 - 25)).await, (vec![], false));

    // One that is edited here loses what the camera wrote, not its day; one in the trash is not shown.
    l.keep("beach.jpg", b"\x89PNG\r\n\x1a\ncropped", Some(beach.id))
        .await;
    assert_eq!(l.read().await, 1);
    assert_eq!(l.seen(l.ada, day).await.0.len(), 2);
    let mut tx = l.db.scoped(l.ada).await.unwrap();
    files::trash(&mut tx, beach.id).await.unwrap();
    tx.commit().await.unwrap();
    assert_eq!(l.seen(l.ada, day).await.0.len(), 1);
}

#[tokio::test]
async fn a_picture_that_cannot_be_read_is_left() {
    let l = lab().await;
    l.keep("IMG_20240714_101500.jpg", &photo("2023:07:14 18:30:00"), None)
        .await;
    // Its content is gone.
    sqlx::query("UPDATE file_versions SET object_key = 'gone/' || id::text")
        .execute(l.db.system())
        .await
        .unwrap();
    let mut tries = 0;
    while l.read().await == 0 {
        tries += 1;
        assert!(tries < 10, "it is tried without end");
        sqlx::query("UPDATE tries SET next_at = now() - interval '1 second'")
            .execute(l.db.system())
            .await
            .unwrap();
    }
    assert!(tries > 0);
    // The day of its name, then.
    let seen = l.seen(l.ada, date!(2026 - 07 - 14)).await.0;
    assert_eq!(seen, of(&[("IMG_20240714_101500.jpg", "2024-07-14")]));
}
