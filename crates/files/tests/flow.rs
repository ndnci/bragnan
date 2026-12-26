#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Files against a real database and the local store: uploads with sniffing and unique names,
//! versions, folders and the trash, quotas, workspace roles and tenant isolation, share links,
//! purge of trash and orphaned objects, and malware scanning with a fake clamd.

use std::path::PathBuf;
use std::sync::Arc;

use bragnan_core::error::ErrorKind;
use bragnan_db::testing::fresh_db;
use bragnan_db::{Db, Scope, sqlx};
use bragnan_files::links::{self, NewLink};
use bragnan_files::{self as files, Limits, Patch, Query, ScanStatus, Stores, Upload};
use bragnan_storage::stage::stage_bytes;
use bragnan_vault::{Envelope, Keyring};
use futures_util::StreamExt;
use time::{Duration, OffsetDateTime};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use uuid::Uuid;

const PNG: &[u8] = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR";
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

#[tokio::test]
async fn uploads_versions_folders_trash_and_purge() {
    let db = fresh_db().await;
    let stores = stores();
    let (me, ws) = seed(&db, None).await;

    // Type sniffed from the bytes, not the name; the same name gets a number.
    let a = upload(&db, &stores, me, named("photo.txt"), PNG, NO_SCAN)
        .await
        .unwrap();
    assert_eq!(
        (a.mime.as_str(), a.workspace_id, a.scan_status),
        ("image/png", ws, ScanStatus::Skipped)
    );
    let b = upload(&db, &stores, me, named("photo.txt"), b"plain words", NO_SCAN)
        .await
        .unwrap();
    assert_eq!(b.name, "photo (2).txt");
    assert_eq!(b.mime, "text/plain");
    assert!(
        matches!(upload(&db, &stores, me, named("../ .. "), b"x", NO_SCAN).await, Err(e) if e.kind == ErrorKind::Validation)
    );

    // A new version, then back to the first; old versions can go.
    let up = Upload {
        replace: Some(b.id),
        name: "ignored".into(),
        ..Default::default()
    };
    let b2 = upload(&db, &stores, me, up, b"plain words, revised", NO_SCAN)
        .await
        .unwrap();
    assert_eq!((b2.current_version, b2.versions, b2.size), (2, 2, 20));
    // Written from the first version: someone else saved the second one meanwhile, and nothing of
    // theirs is covered without a word. Written from the second, it is saved.
    let from = |version| Upload {
        replace: Some(b.id),
        base: Some(version),
        name: "photo (2).txt".into(),
        ..Default::default()
    };
    let e = upload(&db, &stores, me, from(1), b"another revision", NO_SCAN)
        .await
        .unwrap_err();
    assert_eq!(
        (e.kind, e.fields[0].code.as_str()),
        (ErrorKind::Conflict, "changed")
    );
    // Two people saving at the same moment: one of them is told.
    let (one, two) = tokio::join!(
        upload(&db, &stores, me, from(2), b"plain words, by one", NO_SCAN),
        upload(&db, &stores, me, from(2), b"plain words, by two", NO_SCAN)
    );
    assert!(one.is_ok() != two.is_ok(), "{one:?} {two:?}");
    let mut tx = db.scoped(me).await.unwrap();
    files::restore_version(&mut tx, b.id, 2).await.unwrap();
    files::delete_version(&mut tx, b.id, 3).await.unwrap();
    tx.commit().await.unwrap();
    let mut tx = db.scoped(me).await.unwrap();
    let d = files::download(&mut tx, b.id, None).await.unwrap();
    assert_eq!(bytes_of(&db, &stores, &d).await, b"plain words, revised");
    let back = files::restore_version(&mut tx, b.id, 1).await.unwrap();
    assert_eq!((back.current_version, back.size), (1, 11));
    assert!(
        files::delete_version(&mut tx, b.id, 1).await.is_err(),
        "the current version stays"
    );
    files::delete_version(&mut tx, b.id, 2).await.unwrap();
    assert_eq!(files::versions(&mut tx, b.id).await.unwrap().len(), 1);

    // Folders, moves, renames, tags, favorites, search.
    let docs = files::create_folder(&mut tx, None, None, "Docs").await.unwrap();
    assert!(
        files::create_folder(&mut tx, None, None, "docs").await.is_err(),
        "names are unique per folder"
    );
    let inner = files::create_folder(&mut tx, None, Some(docs.id), "Inner")
        .await
        .unwrap();
    assert!(
        files::update_folder(&mut tx, docs.id, None, Some(Some(inner.id)))
            .await
            .is_err(),
        "no cycles"
    );
    let moved = files::update(
        &mut tx,
        a.id,
        &Patch {
            name: Some("Holiday.png".into()),
            folder_id: Some(Some(inner.id)),
            tags: Some(vec!["Travel".into(), "travel".into(), " 2026 ".into()]),
        },
    )
    .await
    .unwrap();
    assert_eq!(moved.tags, vec!["travel", "2026"]);
    files::set_favorite(&mut tx, a.id, true).await.unwrap();
    let listing = files::list(
        &mut tx,
        &Query {
            folder_id: Some(inner.id),
            ..Default::default()
        },
    )
    .await
    .unwrap();
    assert_eq!(
        listing.path.iter().map(|f| f.name.as_str()).collect::<Vec<_>>(),
        ["Docs"]
    );
    assert_eq!(listing.files.len(), 1);
    assert!(listing.files[0].favorite);
    let found = files::list(
        &mut tx,
        &Query {
            q: Some("holi".into()),
            ..Default::default()
        },
    )
    .await
    .unwrap();
    assert_eq!(found.files.len(), 1);
    let tagged = files::list(
        &mut tx,
        &Query {
            tag: Some("travel".into()),
            ..Default::default()
        },
    )
    .await
    .unwrap();
    assert_eq!(tagged.files.len(), 1);
    let favs = files::list(
        &mut tx,
        &Query {
            favorites: true,
            ..Default::default()
        },
    )
    .await
    .unwrap();
    assert_eq!(favs.files.len(), 1);

    // Trashing a folder takes its contents; restoring brings them back.
    files::trash_folder(&mut tx, docs.id).await.unwrap();
    let trash = files::list(
        &mut tx,
        &Query {
            trash: true,
            ..Default::default()
        },
    )
    .await
    .unwrap();
    assert_eq!(
        trash.folders.iter().map(|f| f.id).collect::<Vec<_>>(),
        [docs.id],
        "only the top folder is listed"
    );
    assert!(trash.files.is_empty(), "its files come back with it");
    assert!(
        files::download(&mut tx, a.id, None).await.is_ok(),
        "members may still read trashed bytes"
    );
    files::restore_folder(&mut tx, docs.id).await.unwrap();
    assert!(files::get(&mut tx, a.id).await.unwrap().deleted_at.is_none());

    // Deleting forever needs the trash first.
    assert!(files::delete_forever(&mut tx, b.id).await.is_err());
    files::trash(&mut tx, b.id).await.unwrap();
    let u = files::usage(&mut tx, None).await.unwrap();
    assert_eq!((u.used, u.in_trash), (PNG.len() as i64 + 11, 11));
    tx.commit().await.unwrap();

    // Purge: trash past its retention and orphaned objects (the two versions deleted above).
    let now = OffsetDateTime::now_utc();
    let p = files::purge(db.system(), &stores, now, 30).await.unwrap();
    assert_eq!((p.files, p.objects, p.failed), (0, 2, 0));
    let p = files::purge(db.system(), &stores, now + Duration::days(31), 30)
        .await
        .unwrap();
    assert_eq!((p.files, p.objects), (1, 1));
    let left: i64 = sqlx::query_scalar("SELECT count(*) FROM storage_orphans")
        .fetch_one(db.system())
        .await
        .unwrap();
    assert_eq!(left, 0);
    let objects = std::fs::read_dir(
        stores
            .local_root()
            .join(me.tenant_id.to_string())
            .join(ws.to_string()),
    )
    .unwrap()
    .count();
    assert_eq!(objects, 1, "only the photo's bytes remain");

    // Quota: a user's own limit wins over the default.
    sqlx::query("UPDATE users SET storage_quota_bytes = 20 WHERE id = $1")
        .bind(me.user_id)
        .execute(db.system())
        .await
        .unwrap();
    let full = upload(&db, &stores, me, named("big.bin"), &[0u8; 64], NO_SCAN)
        .await
        .unwrap_err();
    assert_eq!(full.kind, ErrorKind::PayloadTooLarge);
    assert_eq!(full.fields[0].code, "quota");
}

#[tokio::test]
async fn roles_isolation_and_share_links() {
    let db = fresh_db().await;
    let stores = stores();
    let (owner, ws) = seed(&db, None).await;
    let (viewer, own) = seed(&db, Some(owner.tenant_id)).await;
    let (stranger, _) = seed(&db, None).await;
    sqlx::query(
        "INSERT INTO memberships (tenant_id, workspace_id, user_id, role) VALUES ($1, $2, $3, 'viewer')",
    )
    .bind(owner.tenant_id)
    .bind(ws)
    .bind(viewer.user_id)
    .execute(db.system())
    .await
    .unwrap();
    let f = upload(&db, &stores, owner, named("plan.pdf"), b"%PDF-1.7 body", NO_SCAN)
        .await
        .unwrap();
    assert_eq!(f.mime, "application/pdf");

    // A viewer reads but cannot change; another tenant sees nothing.
    let mut tx = db.scoped(viewer).await.unwrap();
    let seen = files::get(&mut tx, f.id).await.unwrap();
    assert!(!seen.can_edit);
    assert!(files::download(&mut tx, f.id, None).await.is_ok());
    assert_eq!(
        files::trash(&mut tx, f.id).await.unwrap_err().kind,
        ErrorKind::Forbidden
    );
    assert!(
        files::create_folder(&mut tx, Some(ws), None, "Mine")
            .await
            .is_err()
    );
    tx.rollback().await.unwrap();
    let up = Upload {
        replace: Some(f.id),
        name: "x".into(),
        ..Default::default()
    };
    assert!(
        upload(&db, &stores, viewer, up, b"overwrite", NO_SCAN)
            .await
            .is_err()
    );
    let mut tx = db.scoped(stranger).await.unwrap();
    assert_eq!(
        files::get(&mut tx, f.id).await.unwrap_err().kind,
        ErrorKind::NotFound
    );
    assert_eq!(
        files::download(&mut tx, f.id, None).await.unwrap_err().kind,
        ErrorKind::NotFound
    );
    assert!(
        files::list(
            &mut tx,
            &Query {
                workspace_id: Some(ws),
                ..Default::default()
            }
        )
        .await
        .is_err()
    );
    tx.rollback().await.unwrap();

    // Searched by its words in any order: in one's own space, or in every space one can read, and in no other.
    for (who, q, everywhere, found) in [
        (owner, "PDF plan", false, 1),
        (owner, "plan holiday", false, 0),
        (viewer, "plan", false, 0),
        (viewer, "plan", true, 1),
        (stranger, "plan", true, 0),
        (viewer, "", true, 0),
    ] {
        let mut tx = db.scoped(who).await.unwrap();
        let asked = Query {
            workspace_id: (who.user_id == viewer.user_id).then_some(own),
            q: Some(q.into()),
            everywhere,
            ..Default::default()
        };
        let listing = files::list(&mut tx, &asked).await.unwrap();
        assert_eq!(listing.files.len(), found, "{q}, everywhere: {everywhere}");
        tx.rollback().await.unwrap();
    }

    // Share links: limited downloads, expiry, revocation; one answer for every refusal.
    let now = OffsetDateTime::now_utc();
    let mut tx = db.scoped(owner).await.unwrap();
    assert!(
        links::create(
            &mut tx,
            f.id,
            &NewLink {
                expires_in_hours: 0,
                max_downloads: None
            },
            now
        )
        .await
        .is_err()
    );
    let once = links::create(
        &mut tx,
        f.id,
        &NewLink {
            expires_in_hours: 24,
            max_downloads: Some(1),
        },
        now,
    )
    .await
    .unwrap();
    let open = links::create(
        &mut tx,
        f.id,
        &NewLink {
            expires_in_hours: 1,
            max_downloads: None,
        },
        now,
    )
    .await
    .unwrap();
    assert!(once.token.starts_with("bfl_"));
    tx.commit().await.unwrap();
    let stored: Vec<u8> = sqlx::query_scalar("SELECT token_hash FROM file_links WHERE id = $1")
        .bind(once.link.id)
        .fetch_one(db.system())
        .await
        .unwrap();
    assert_ne!(stored, once.token.as_bytes(), "only a hash is stored");
    let d = links::resolve(db.system(), &once.token, now).await.unwrap();
    assert_eq!(bytes_of(&db, &stores, &d).await, b"%PDF-1.7 body");
    assert_eq!(
        links::resolve(db.system(), &once.token, now)
            .await
            .unwrap_err()
            .kind,
        ErrorKind::NotFound
    );
    assert!(links::resolve(db.system(), &open.token, now).await.is_ok());
    assert!(
        links::resolve(db.system(), &open.token, now + Duration::hours(2))
            .await
            .is_err()
    );
    // A link stops while the role of its maker does not allow sharing, and works again after.
    for (role, works) in [("restricted", false), ("member", true)] {
        bragnan_db::testing::give_role(&db, owner.user_id, role).await;
        let open = links::resolve(db.system(), &open.token, now).await;
        assert_eq!(open.is_ok(), works, "{role}");
    }
    assert!(links::resolve(db.system(), "bfl_nope", now).await.is_err());
    let mut tx = db.scoped(stranger).await.unwrap();
    assert!(links::revoke(&mut tx, open.link.id).await.is_err());
    tx.rollback().await.unwrap();
    let mut tx = db.scoped(owner).await.unwrap();
    links::revoke(&mut tx, open.link.id).await.unwrap();
    let listed = links::list(&mut tx, f.id).await.unwrap();
    assert_eq!(listed.len(), 2);
    assert_eq!(listed.iter().find(|l| l.id == once.link.id).unwrap().downloads, 1);
    // A trashed file is not served through its links.
    let again = links::create(
        &mut tx,
        f.id,
        &NewLink {
            expires_in_hours: 1,
            max_downloads: None,
        },
        now,
    )
    .await
    .unwrap();
    files::trash(&mut tx, f.id).await.unwrap();
    tx.commit().await.unwrap();
    assert!(links::resolve(db.system(), &open.token, now).await.is_err());
    assert!(links::resolve(db.system(), &again.token, now).await.is_err());
}

/// A one-shot clamd: answers every connection with `reply` after reading the stream.
async fn fake_clamd(reply: &'static str) -> String {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap().to_string();
    tokio::spawn(async move {
        loop {
            let Ok((mut s, _)) = listener.accept().await else {
                return;
            };
            tokio::spawn(async move {
                let mut cmd = [0u8; 6];
                s.read_exact(&mut cmd).await.unwrap();
                if &cmd == b"zPING\0" {
                    s.write_all(b"PONG\0").await.unwrap();
                    return;
                }
                // The rest of `zINSTREAM`.
                s.read_exact(&mut [0u8; 4]).await.unwrap();
                loop {
                    let mut len = [0u8; 4];
                    s.read_exact(&mut len).await.unwrap();
                    let n = u32::from_be_bytes(len) as usize;
                    if n == 0 {
                        break;
                    }
                    let mut chunk = vec![0u8; n];
                    s.read_exact(&mut chunk).await.unwrap();
                }
                s.write_all(reply.as_bytes()).await.unwrap();
            });
        }
    });
    addr
}

#[tokio::test]
async fn scanning_quarantines_infected_files() {
    let db = fresh_db().await;
    let stores = stores();
    let (me, _) = seed(&db, None).await;
    let scanning = Limits {
        default_quota: None,
        scanning: true,
    };
    let bad = upload(
        &db,
        &stores,
        me,
        named("bad.zip"),
        b"EICAR-like test bytes",
        scanning,
    )
    .await
    .unwrap();
    assert_eq!(bad.scan_status, ScanStatus::Pending);

    // Scanner down: the file stays pending.
    assert_eq!(
        files::scan_pending(db.system(), &stores, "127.0.0.1:1")
            .await
            .unwrap(),
        0
    );
    let infected = fake_clamd("stream: Eicar-Test-Signature FOUND\0").await;
    assert_eq!(
        files::scan_pending(db.system(), &stores, &infected)
            .await
            .unwrap(),
        1
    );

    let mut tx = db.scoped(me).await.unwrap();
    let f = files::get(&mut tx, bad.id).await.unwrap();
    assert_eq!(
        (f.scan_status, f.scan_detail.as_deref()),
        (ScanStatus::Infected, Some("Eicar-Test-Signature"))
    );
    assert_eq!(
        files::download(&mut tx, bad.id, None).await.unwrap_err().kind,
        ErrorKind::Forbidden
    );
    let now = OffsetDateTime::now_utc();
    assert!(
        links::create(
            &mut tx,
            bad.id,
            &NewLink {
                expires_in_hours: 1,
                max_downloads: None
            },
            now
        )
        .await
        .is_err()
    );
    tx.rollback().await.unwrap();
    let notified: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM notifications WHERE user_id = $1 AND kind = 'file.quarantined'",
    )
    .bind(me.user_id)
    .fetch_one(db.system())
    .await
    .unwrap();
    assert_eq!(notified, 1);

    // A clean file.
    let good = upload(&db, &stores, me, named("notes.txt"), b"fine", scanning)
        .await
        .unwrap();
    let clean = fake_clamd("stream: OK\0").await;
    assert_eq!(
        files::scan_pending(db.system(), &stores, &clean).await.unwrap(),
        1
    );
    let mut tx = db.scoped(me).await.unwrap();
    assert_eq!(
        files::get(&mut tx, good.id).await.unwrap().scan_status,
        ScanStatus::Clean
    );
}
