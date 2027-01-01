#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Several files and folders at once (ADR-0276): moved, copied, trashed and deleted together, with what happens to a name that
//! is taken, a folder put into itself, a full storage and another space.

use std::path::PathBuf;
use std::sync::Arc;

use bragnan_core::error::ErrorKind;
use bragnan_db::testing::fresh_db;
use bragnan_db::{Db, Scope, sqlx};
use bragnan_files::arrange::{Action, Arrange, Arranged, MOST, Taken, arrange};
use bragnan_files::{self as files, Limits, Query, Stores, Upload};
use bragnan_storage::stage::stage_bytes;
use bragnan_vault::{Envelope, Keyring};
use futures_util::StreamExt;
use uuid::Uuid;

const NO_SCAN: Limits = Limits {
    default_quota: None,
    scanning: false,
};

fn scratch() -> PathBuf {
    let dir = std::env::temp_dir().join(format!("bragnan-files-{}", Uuid::now_v7()));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

async fn seed(db: &Db, tenant: Option<Uuid>) -> (Scope, Uuid) {
    let tenant = tenant.unwrap_or_else(Uuid::now_v7);
    let (user, ws) = (Uuid::now_v7(), Uuid::now_v7());
    let pool = db.system();
    sqlx::query("INSERT INTO tenants (id, name) VALUES ($1, 't') ON CONFLICT DO NOTHING")
        .bind(tenant)
        .execute(pool)
        .await
        .unwrap();
    sqlx::query("INSERT INTO users (id, tenant_id, email, display_name) VALUES ($1, $2, $3, 'Ada')")
        .bind(user)
        .bind(tenant)
        .bind(format!("{user}@example.test"))
        .execute(pool)
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO workspaces (id, tenant_id, kind, name, created_by) VALUES ($1, $2, 'personal', 'P', $3)",
    )
    .bind(ws)
    .bind(tenant)
    .bind(user)
    .execute(pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO memberships (tenant_id, workspace_id, user_id, role) VALUES ($1, $2, $3, 'owner')",
    )
    .bind(tenant)
    .bind(ws)
    .bind(user)
    .execute(pool)
    .await
    .unwrap();
    (
        Scope {
            tenant_id: tenant,
            user_id: user,
        },
        ws,
    )
}

async fn upload(
    db: &Db,
    stores: &Stores,
    scope: Scope,
    up: Upload,
    bytes: &[u8],
    limits: Limits,
) -> Result<files::File, bragnan_core::error::Error> {
    let staged = stage_bytes(&stores.staging_dir(), bytes).await.unwrap();
    let r = files::store_upload(db, stores, scope, &up, &staged, limits).await;
    staged.discard().await;
    r
}

fn named(name: &str) -> Upload {
    Upload {
        name: name.into(),
        ..Default::default()
    }
}

async fn bytes_of(db: &Db, stores: &Stores, d: &files::Download) -> Vec<u8> {
    let mut s = files::open(stores, db.system(), d).await.unwrap();
    let mut out = Vec::new();
    while let Some(c) = s.next().await {
        out.extend_from_slice(&c.unwrap());
    }
    out
}

fn stores() -> Arc<Stores> {
    Stores::new(
        Envelope::new(Arc::new(Keyring::from_key(1, [7u8; 32]))),
        scratch(),
    )
}

/// A person with the files `names` (a path such as `a/b.txt`), and how to act on them.
struct Desk {
    db: Db,
    stores: Arc<Stores>,
    me: Scope,
    space: Uuid,
}

impl Desk {
    async fn new() -> Self {
        let db = fresh_db().await;
        let (me, space) = seed(&db, None).await;
        Desk {
            db,
            stores: stores(),
            me,
            space,
        }
    }

    async fn folder(&self, space: Uuid, parent: Option<Uuid>, name: &str) -> Uuid {
        let mut tx = self.db.scoped(self.me).await.unwrap();
        let made = files::create_folder(&mut tx, Some(space), parent, name)
            .await
            .unwrap();
        tx.commit().await.unwrap();
        made.id
    }

    async fn file(&self, folder: Option<Uuid>, name: &str, words: &str) -> Uuid {
        let up = Upload {
            folder_id: folder,
            workspace_id: Some(self.space),
            ..named(name)
        };
        upload(&self.db, &self.stores, self.me, up, words.as_bytes(), NO_SCAN)
            .await
            .unwrap()
            .id
    }

    async fn does(&self, ask: Arrange) -> Result<Arranged, bragnan_core::error::Error> {
        arrange(&self.db, &self.stores, self.me, &ask, NO_SCAN).await
    }

    /// The names in a folder, those of its folders first and with a slash.
    async fn names(&self, space: Uuid, folder: Option<Uuid>) -> Vec<String> {
        let q = Query {
            workspace_id: Some(space),
            folder_id: folder,
            ..Query::default()
        };
        let l = self.list(&q).await;
        let folders = l.folders.iter().map(|d| format!("{}/", d.name));
        folders.chain(l.files.iter().map(|f| f.name.clone())).collect()
    }

    async fn list(&self, q: &Query) -> files::Listing {
        let mut tx = self.db.scoped(self.me).await.unwrap();
        files::list(&mut tx, q).await.unwrap()
    }

    async fn words(&self, file: Uuid) -> String {
        let mut tx = self.db.scoped(self.me).await.unwrap();
        let d = files::download(&mut tx, file, None).await.unwrap();
        drop(tx);
        String::from_utf8(bytes_of(&self.db, &self.stores, &d).await).unwrap()
    }
}

fn ask(action: Action, files: &[Uuid], folders: &[Uuid], to: Option<Uuid>) -> Arrange {
    Arrange {
        action,
        files: files.to_vec(),
        folders: folders.to_vec(),
        folder_id: to,
        workspace_id: None,
        when_taken: None,
    }
}

#[tokio::test]
async fn a_name_that_is_taken_is_asked_about_and_nothing_moves_before() {
    let d = Desk::new().await;
    let to = d.folder(d.space, None, "Letters").await;
    let old = d.file(Some(to), "note.txt", "old").await;
    let new = d.file(None, "Note.txt", "new").await;
    let other = d.file(None, "other.txt", "other").await;
    let mut move_both = ask(Action::Move, &[new, other], &[], Some(to));

    let asked = d.does(move_both.clone()).await.unwrap();
    assert_eq!(asked.done, 0);
    assert_eq!(asked.taken.len(), 1);
    assert_eq!(
        (asked.taken[0].name.as_str(), asked.taken[0].folder),
        ("Note.txt", false)
    );
    assert_eq!(
        d.names(d.space, None).await,
        ["Letters/", "Note.txt", "other.txt"]
    );

    move_both.when_taken = Some(Taken::Skip);
    assert_eq!(d.does(move_both.clone()).await.unwrap().done, 1);
    assert_eq!(d.names(d.space, None).await, ["Letters/", "Note.txt"]);

    let mut again = ask(Action::Move, &[new], &[], Some(to));
    again.when_taken = Some(Taken::Replace);
    assert_eq!(d.does(again).await.unwrap().files, [new]);
    assert_eq!(d.names(d.space, Some(to)).await, ["Note.txt", "other.txt"]);
    assert_eq!(d.words(new).await, "new");
    let mut tx = d.db.scoped(d.me).await.unwrap();
    assert!(
        files::get(&mut tx, old).await.unwrap().deleted_at.is_some(),
        "the one replaced can be found again"
    );
}

#[tokio::test]
async fn a_folder_is_copied_whole_beside_itself_and_never_goes_into_itself() {
    let d = Desk::new().await;
    let trip = d.folder(d.space, None, "Trip").await;
    let maps = d.folder(d.space, Some(trip), "Maps").await;
    d.file(Some(trip), "plan.txt", "leave at nine").await;
    let map = d.file(Some(maps), "town.txt", "streets").await;

    let done = d.does(ask(Action::Copy, &[], &[trip], None)).await.unwrap();
    assert_eq!((done.done, done.folders.len(), done.failed.len()), (1, 1, 0));
    assert_eq!(d.names(d.space, None).await, ["Trip/", "Trip (2)/"]);
    let copy = done.folders[0];
    assert_eq!(d.names(d.space, Some(copy)).await, ["Maps/", "plan.txt"]);
    let inside = Query {
        q: Some("town".into()),
        ..Query::default()
    };
    let towns = d.list(&inside).await.files;
    assert_eq!(towns.len(), 2);
    let copied = towns.iter().find(|f| f.id != map).unwrap();
    assert_eq!(d.words(copied.id).await, "streets");
    assert_eq!(copied.provenance["source"], "copy");

    for action in [Action::Move, Action::Copy] {
        let e = d.does(ask(action, &[], &[trip], Some(maps))).await.unwrap_err();
        assert_eq!(e.fields[0].code, "cycle");
    }
}

#[tokio::test]
async fn what_is_in_a_chosen_folder_goes_with_it_once() {
    let d = Desk::new().await;
    let papers = d.folder(d.space, None, "Papers").await;
    let bill = d.file(Some(papers), "bill.txt", "12").await;
    let alone = d.file(None, "alone.txt", "1").await;

    let done = d
        .does(ask(Action::Trash, &[bill, alone], &[papers], None))
        .await
        .unwrap();
    assert_eq!(done.done, 2);
    assert!(d.names(d.space, None).await.is_empty());
    // For good only from the trash, and with everything that went there with it.
    let done = d
        .does(ask(Action::Restore, &[alone], &[papers], None))
        .await
        .unwrap();
    assert_eq!(done.done, 2);
    assert_eq!(d.names(d.space, Some(papers)).await, ["bill.txt"]);
    assert!(d.does(ask(Action::Delete, &[], &[papers], None)).await.is_err());
    d.does(ask(Action::Trash, &[], &[papers], None)).await.unwrap();
    d.does(ask(Action::Delete, &[], &[papers], None)).await.unwrap();
    let mut tx = d.db.scoped(d.me).await.unwrap();
    assert_eq!(
        files::get(&mut tx, bill).await.unwrap_err().kind,
        ErrorKind::NotFound
    );
    let left: i64 = sqlx::query_scalar("SELECT count(*) FROM storage_orphans")
        .fetch_one(d.db.system())
        .await
        .unwrap();
    assert_eq!(left, 1, "its bytes are to be removed");
}

#[tokio::test]
async fn to_another_space_it_is_copied_then_leaves() {
    let d = Desk::new().await;
    let club = Uuid::now_v7();
    sqlx::query(
        "INSERT INTO workspaces (id, tenant_id, kind, name, created_by) VALUES ($1, $2, 'team', 'Club', $3)",
    )
    .bind(club)
    .bind(d.me.tenant_id)
    .bind(d.me.user_id)
    .execute(d.db.system())
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO memberships (tenant_id, workspace_id, user_id, role) VALUES ($1, $2, $3, 'member')",
    )
    .bind(d.me.tenant_id)
    .bind(club)
    .bind(d.me.user_id)
    .execute(d.db.system())
    .await
    .unwrap();
    let rules = d.file(None, "rules.txt", "be on time").await;
    let there = d.folder(club, None, "Season").await;

    let done = d
        .does(ask(Action::Move, &[rules], &[], Some(there)))
        .await
        .unwrap();
    assert_eq!(d.names(club, Some(there)).await, ["rules.txt"]);
    assert_eq!(d.words(done.files[0]).await, "be on time");
    assert!(d.names(d.space, None).await.is_empty());
    // A page shows a folder by its id alone: the space is the one it is in.
    let alone = Query {
        folder_id: Some(there),
        ..Query::default()
    };
    assert_eq!(d.list(&alone).await.workspace_id, club);

    // Somebody who may only read there puts nothing in it.
    sqlx::query("UPDATE memberships SET role = 'viewer' WHERE workspace_id = $1")
        .bind(club)
        .execute(d.db.system())
        .await
        .unwrap();
    let mine = d.file(None, "mine.txt", "x").await;
    assert!(
        d.does(ask(Action::Copy, &[mine], &[], Some(there)))
            .await
            .is_err()
    );
    assert!(d.does(ask(Action::Trash, &done.files, &[], None)).await.is_err());
}

#[tokio::test]
async fn a_copy_that_does_not_fit_and_too_many_at_once_are_refused_before_anything() {
    let d = Desk::new().await;
    let big = d.file(None, "big.txt", "0123456789").await;
    let limits = Limits {
        default_quota: Some(15),
        scanning: false,
    };
    let e = arrange(
        &d.db,
        &d.stores,
        d.me,
        &ask(Action::Copy, &[big], &[], None),
        limits,
    )
    .await
    .unwrap_err();
    assert_eq!(e.kind, ErrorKind::PayloadTooLarge);
    assert_eq!(d.names(d.space, None).await, ["big.txt"]);

    let e = d
        .does(ask(Action::Trash, &vec![big; MOST + 1], &[], None))
        .await
        .unwrap_err();
    assert_eq!(e.fields[0].code, "too_many_files");
}

#[tokio::test]
async fn favorites_hold_folders_and_the_recent_files_come_first() {
    let d = Desk::new().await;
    let photos = d.folder(d.space, None, "Photos").await;
    d.file(Some(photos), "first.txt", "1").await;
    d.file(None, "second.txt", "2").await;
    let mut tx = d.db.scoped(d.me).await.unwrap();
    let kept = files::set_folder_favorite(&mut tx, photos, true).await.unwrap();
    assert!(kept.favorite && kept.can_edit);
    assert_eq!(kept.items, 1);
    tx.commit().await.unwrap();

    let favorites = Query {
        favorites: true,
        ..Query::default()
    };
    assert_eq!(d.list(&favorites).await.folders[0].id, photos);
    let recent = Query {
        recent: true,
        ..Query::default()
    };
    let l = d.list(&recent).await;
    assert!(l.folders.is_empty());
    assert_eq!(
        l.files.iter().map(|f| f.name.as_str()).collect::<Vec<_>>(),
        ["second.txt", "first.txt"]
    );
}
