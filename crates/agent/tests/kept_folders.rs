#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Folders kept in the memory (ADR-0190), against a WebDAV stand-in and a real database: what a folder holds is read
//! once, read again when it changes, and forgotten a day after it left; what the person made Bragnan forget does not come
//! back; a drive that never answers is tried a limited number of times.

mod common;

use std::sync::Arc;

use bragnan_agent::kept_folders::{self, Folder, New};
use bragnan_core::config::DriveApis;
use bragnan_db::testing::fresh_db;
use bragnan_db::{Db, Scope, sqlx};
use bragnan_drives::service::Service;
use bragnan_drives::store::{self, NewWebDav};
use bragnan_drives::testing;
use bragnan_memory::forget;
use uuid::Uuid;

struct World {
    db: Db,
    service: Arc<Service>,
    ada: Scope,
    bob: Scope,
    drive: Uuid,
    server: testing::StandIn,
}

impl World {
    async fn new() -> Self {
        let db = fresh_db().await;
        let tenant = Uuid::now_v7();
        let ada = common::seed(&db, tenant, "ada@example.test", true).await;
        let bob = common::seed(&db, tenant, "bob@example.test", false).await;
        let env = common::env();
        let service = Arc::new(Service {
            env: env.clone(),
            clients: bragnan_oauth::Clients::default(),
            apis: DriveApis::default(),
            staging: std::env::temp_dir().join(format!("bragnan-kept-folders-{}", Uuid::now_v7())),
            max_bytes: 1024 * 1024,
        });
        let server = testing::webdav("ada", "pw").await;
        let n = NewWebDav {
            label: "Nextcloud".into(),
            url: server.url.clone(),
            username: "ada".into(),
            password: "pw".into(),
            allow_private: true,
        };
        let url = store::check_webdav(&n, true).unwrap();
        let drive = Uuid::now_v7();
        let mut tx = db.scoped(ada).await.unwrap();
        store::create_webdav(&mut tx, &env, ada, drive, &n, &url)
            .await
            .unwrap();
        tx.commit().await.unwrap();
        World {
            db,
            service,
            ada,
            bob,
            drive,
            server,
        }
    }

    async fn keep(&self, folder: &str) -> Result<Folder, bragnan_core::Error> {
        let new = New {
            drive_id: self.drive,
            folder,
            context_id: None,
        };
        kept_folders::add(&self.db, &self.service, self.ada, new).await
    }

    async fn folders(&self, who: Scope) -> Vec<Folder> {
        let mut tx = self.db.scoped(who).await.unwrap();
        kept_folders::list(&mut tx).await.unwrap()
    }

    /// One turn, once its time has come.
    async fn sweep(&self) -> usize {
        for later in [
            "UPDATE memory_folders SET next_at = now() - interval '1 second' WHERE next_at <> 'infinity'",
            "UPDATE tries SET next_at = now() - interval '1 second' WHERE next_at IS NOT NULL",
        ] {
            sqlx::query(later).execute(self.db.system()).await.unwrap();
        }
        kept_folders::sweep(&self.db, &self.service).await.unwrap()
    }

    /// The titles of the documents in Ada's memory that no other version replaced, in order.
    async fn documents(&self) -> Vec<String> {
        sqlx::query_scalar(
            "SELECT title FROM sources s WHERE user_id = $1
               AND NOT EXISTS (SELECT 1 FROM sources n WHERE n.replaces_id = s.id) ORDER BY title",
        )
        .bind(self.ada.user_id)
        .fetch_all(self.db.system())
        .await
        .unwrap()
    }

    async fn forget(&self, title: &str) {
        let id: Uuid =
            sqlx::query_scalar("SELECT id FROM sources WHERE title = $1 ORDER BY created_at DESC LIMIT 1")
                .bind(title)
                .fetch_one(self.db.system())
                .await
                .unwrap();
        let mut tx = self.db.scoped(self.ada).await.unwrap();
        forget::forget_source(&mut tx, id).await.unwrap();
        tx.commit().await.unwrap();
    }
}

#[tokio::test]
async fn a_folder_is_read_then_kept_up_to_date() {
    let w = World::new().await;
    let tree = &w.server.tree;
    tree.put("Work/plan.md", b"The plan of the year.");
    tree.put("Work/Clients/acme.md", b"Acme pays in thirty days.");
    tree.put("Work/photo.png", b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR");
    tree.put("Work/.cache/secret.md", b"Written by a program.");
    tree.put("Work/empty.md", b"");
    tree.put("private.md", b"Not in the folder.");

    let kept = w.keep("Work").await.unwrap();
    assert_eq!((kept.name.as_str(), kept.drive.as_str()), ("Work", "Nextcloud"));
    let again = w.keep("Work").await.unwrap_err();
    assert_eq!(again.fields[0].code, "folder_kept");
    assert!(w.keep("Nowhere").await.is_err());
    assert!(w.folders(w.bob).await.is_empty());

    assert_eq!(w.sweep().await, 2);
    assert_eq!(w.documents().await, ["acme.md", "plan.md"]);
    let f = &w.folders(w.ada).await[0];
    assert_eq!((f.documents, f.skipped, f.waiting), (2, 1, 0));
    assert!(f.seen_at.is_some() && f.error.is_none() && !f.truncated);
    let queued: i64 = sqlx::query_scalar("SELECT count(*) FROM jobs WHERE kind = 'memory.ingest'")
        .fetch_one(w.db.system())
        .await
        .unwrap();
    assert_eq!(queued, 2);

    // Nothing changed: nothing is read again.
    assert_eq!(w.sweep().await, 0);

    // A new version takes the place of the one before.
    tree.put("Work/plan.md", b"The plan of the year, second edition.");
    assert_eq!(w.sweep().await, 1);
    assert_eq!(w.documents().await, ["acme.md", "plan.md"]);

    // What left the folder stays a day, in case it comes back.
    w.service
        .delete(&w.db, w.ada, w.drive, "Work/plan.md")
        .await
        .unwrap();
    w.sweep().await;
    assert_eq!(w.documents().await, ["acme.md", "plan.md"]);
    sqlx::query("UPDATE memory_folder_files SET gone_at = gone_at - interval '25 hours'")
        .execute(w.db.system())
        .await
        .unwrap();
    w.sweep().await;
    assert_eq!(w.documents().await, ["acme.md"]);
}

#[tokio::test]
async fn what_the_person_forgets_does_not_come_back() {
    let w = World::new().await;
    let tree = &w.server.tree;
    tree.put("Work/a.md", b"First.");
    tree.put("Work/b.md", b"Second.");
    let id = w.keep("Work").await.unwrap().id;
    assert_eq!(w.sweep().await, 2);

    w.forget("a.md").await;
    tree.put("Work/a.md", b"First, and more.");
    assert_eq!(w.sweep().await, 0);
    assert_eq!(w.documents().await, ["b.md"]);

    // No longer kept: its documents stay, unless the person says otherwise.
    assert!(
        kept_folders::remove(&w.db, w.bob, id, true).await.is_err(),
        "only its owner"
    );
    kept_folders::remove(&w.db, w.ada, id, false).await.unwrap();
    assert_eq!(w.documents().await, ["b.md"]);
    let id = w.keep("Work").await.unwrap().id;
    w.sweep().await;
    assert_eq!(w.documents().await, ["a.md", "b.md"]);
    // b.md was in the memory before this folder was: it is not of it, and stays.
    kept_folders::remove(&w.db, w.ada, id, true).await.unwrap();
    assert_eq!(w.documents().await, ["b.md"]);
    assert!(w.folders(w.ada).await.is_empty());
}

#[tokio::test]
async fn a_long_folder_is_read_a_part_at_a_time() {
    let w = World::new().await;
    for n in 0..30 {
        w.server
            .tree
            .put(&format!("Work/{n:02}.md"), format!("Note number {n}.").as_bytes());
    }
    w.keep("Work").await.unwrap();
    assert_eq!(w.sweep().await, 25);
    assert_eq!(w.folders(w.ada).await[0].waiting, 5);
    assert_eq!(w.sweep().await, 5);
    assert_eq!(w.folders(w.ada).await[0].waiting, 0);
    assert_eq!(w.documents().await.len(), 30);
}

#[tokio::test]
async fn a_folder_that_always_fails_is_given_up() {
    let w = World::new().await;
    w.server.tree.put("Work/a.md", b"First.");
    let id = w.keep("Work").await.unwrap().id;
    w.service.delete(&w.db, w.ada, w.drive, "Work").await.unwrap();

    let mut looks = 0;
    while !w.folders(w.ada).await[0].stopped {
        w.sweep().await;
        looks += 1;
        assert!(looks < 20, "it ends");
    }
    assert_eq!(w.folders(w.ada).await[0].error.as_deref(), Some("not_found"));
    let asked = w.server.tree.log().len();
    for _ in 0..3 {
        w.sweep().await;
    }
    assert_eq!(w.server.tree.log().len(), asked, "nothing more is asked");

    // Until the person asks.
    w.server.tree.put("Work/a.md", b"First.");
    let back = kept_folders::check(&w.db, w.ada, id).await.unwrap();
    assert!(!back.stopped && back.error.is_none());
    assert_eq!(w.sweep().await, 1);
}

/// How many sweeps wait in the queue.
async fn asked(w: &World) -> i64 {
    sqlx::query_scalar("SELECT count(*) FROM jobs WHERE kind = $1")
        .bind(kept_folders::FOLDERS_KIND)
        .fetch_one(w.db.system())
        .await
        .unwrap()
}

#[tokio::test]
async fn a_chosen_folder_is_looked_at_at_once_and_by_one_sweep() {
    let w = World::new().await;
    w.server.tree.put("Work/a.md", b"First.");
    assert_eq!(asked(&w).await, 0);
    let id = w.keep("Work").await.unwrap().id;
    assert_eq!(asked(&w).await, 1, "nobody waits for the next turn");

    // Side by side, as when a look is asked for during the turn of every few minutes.
    let (one, two) = tokio::join!(
        kept_folders::sweep(&w.db, &w.service),
        kept_folders::sweep(&w.db, &w.service)
    );
    assert_eq!(one.unwrap() + two.unwrap(), 1);

    // Asked for ten times in a row, it is a turn or two, not ten.
    for _ in 0..10 {
        kept_folders::check(&w.db, w.ada, id).await.unwrap();
    }
    assert!((1..=3).contains(&asked(&w).await));
}

#[tokio::test]
async fn one_that_waits_does_not_hold_the_others() {
    let w = World::new().await;
    for n in 0..11 {
        w.server.tree.put(&format!("Gone{n}/a.md"), b"First.");
        w.keep(&format!("Gone{n}")).await.unwrap();
        w.service
            .delete(&w.db, w.ada, w.drive, &format!("Gone{n}"))
            .await
            .unwrap();
    }
    // Two turns: each looks at ten.
    for _ in 0..2 {
        kept_folders::sweep(&w.db, &w.service).await.unwrap();
    }
    w.server.tree.put("Work/a.md", b"Second.");
    w.keep("Work").await.unwrap();
    // Those that failed wait for their time, and are still due: the new one is looked at all the same.
    assert_eq!(kept_folders::sweep(&w.db, &w.service).await.unwrap(), 1);
}
