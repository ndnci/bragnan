#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Storage migrations against a real database: local disk → an in-process S3-compatible server,
//! with checksum verification, uploads during the copy, the atomic switch, rollback, deletion of
//! the source copies, a cancel, and failures that can be retried.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use axum::Router;
use axum::body::Bytes;
use axum::extract::{Path, State};
use axum::http::{Method, StatusCode};
use axum::response::{IntoResponse, Response};
use bragnan_core::error::ErrorKind;
use bragnan_db::testing::fresh_db;
use bragnan_db::{Db, Scope, sqlx};
use bragnan_files::backends::{self, NewS3};
use bragnan_files::migrate::{self, Request, Status};
use bragnan_files::{self as files, Limits, Stores, Upload};
use bragnan_storage::stage::stage_bytes;
use bragnan_vault::{Envelope, Keyring};
use futures_util::StreamExt;
use time::OffsetDateTime;
use uuid::Uuid;

#[derive(Default)]
struct Fake {
    objects: HashMap<String, Vec<u8>>,
    /// Keys whose PUT fails (to test retries).
    broken: bool,
}
type Shared = Arc<Mutex<Fake>>;

/// A minimal S3-compatible server (signatures are checked in the storage crate's own tests).
async fn handle(State(s): State<Shared>, method: Method, Path(key): Path<String>, body: Bytes) -> Response {
    let mut f = s.lock().unwrap();
    match method.as_str() {
        "PUT" if f.broken => (
            StatusCode::SERVICE_UNAVAILABLE,
            "<Error><Code>SlowDown</Code></Error>",
        )
            .into_response(),
        "PUT" => {
            f.objects.insert(key, body.to_vec());
            StatusCode::OK.into_response()
        }
        "GET" => match f.objects.get(&key) {
            Some(o) => o.clone().into_response(),
            None => StatusCode::NOT_FOUND.into_response(),
        },
        "HEAD" => match f.objects.get(&key) {
            Some(o) => ([("content-length", o.len().to_string())], "").into_response(),
            None => StatusCode::NOT_FOUND.into_response(),
        },
        "DELETE" => {
            f.objects.remove(&key);
            StatusCode::NO_CONTENT.into_response()
        }
        _ => StatusCode::BAD_REQUEST.into_response(),
    }
}

async fn fake_s3() -> (String, Shared) {
    let state: Shared = Arc::default();
    let app = Router::new()
        .route("/{*key}", axum::routing::any(handle))
        .layer(axum::extract::DefaultBodyLimit::disable())
        .with_state(state.clone());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    (format!("http://{addr}"), state)
}

fn scratch() -> PathBuf {
    let dir = std::env::temp_dir().join(format!("bragnan-migrate-{}", Uuid::now_v7()));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

async fn seed_admin(db: &Db) -> Scope {
    let (tenant, user, ws) = (Uuid::now_v7(), Uuid::now_v7(), Uuid::now_v7());
    let pool = db.system();
    sqlx::query("INSERT INTO tenants (id, name) VALUES ($1, 't')")
        .bind(tenant)
        .execute(pool)
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO users (id, tenant_id, email, display_name, role_id)
         VALUES ($1, $2, $3, 'Ada', provided_role($2, 'owner'))",
    )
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
    Scope {
        tenant_id: tenant,
        user_id: user,
    }
}

const LIMITS: Limits = Limits {
    default_quota: None,
    scanning: false,
};

async fn upload(db: &Db, stores: &Stores, scope: Scope, name: &str, bytes: &[u8]) -> files::File {
    let staged = stage_bytes(&stores.staging_dir(), bytes).await.unwrap();
    let up = Upload {
        name: name.into(),
        ..Default::default()
    };
    let f = files::store_upload(db, stores, scope, &up, &staged, LIMITS)
        .await
        .unwrap();
    staged.discard().await;
    f
}

async fn read(db: &Db, stores: &Stores, scope: Scope, id: Uuid) -> (Uuid, Vec<u8>) {
    let mut tx = db.scoped(scope).await.unwrap();
    let d = files::download(&mut tx, id, None).await.unwrap();
    tx.commit().await.unwrap();
    let mut s = files::open(stores, db.system(), &d).await.unwrap();
    let mut out = Vec::new();
    while let Some(c) = s.next().await {
        out.extend_from_slice(&c.unwrap());
    }
    (d.backend, out)
}

async fn s3_backend(db: &Db, stores: &Stores, scope: Scope, endpoint: &str) -> Uuid {
    let env = Envelope::new(Arc::new(Keyring::from_key(1, [7u8; 32])));
    let mut tx = db.scoped(scope).await.unwrap();
    let b = backends::create_s3(
        &mut tx,
        &env,
        scope.tenant_id,
        &NewS3 {
            label: "Bucket".into(),
            endpoint: endpoint.into(),
            region: "test-1".into(),
            bucket: "bragnan".into(),
            prefix: String::new(),
            path_style: true,
            access_key: "AKTEST".into(),
            secret_key: "secret-test-key".into(),
            allow_private: true,
        },
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(stores.test(db.system(), b.id).await.unwrap(), Ok(()));
    b.id
}

async fn state(db: &Db, scope: Scope, id: Uuid) -> migrate::Migration {
    let mut tx = db.scoped(scope).await.unwrap();
    let m = migrate::get(&mut tx, id).await.unwrap();
    tx.commit().await.unwrap();
    m
}

#[tokio::test]
async fn local_to_s3_switch_rollback_and_source_deletion() {
    let db = fresh_db().await;
    let stores = Stores::new(
        Envelope::new(Arc::new(Keyring::from_key(1, [7u8; 32]))),
        scratch(),
    );
    let admin = seed_admin(&db).await;
    let a = upload(&db, &stores, admin, "a.txt", b"first file").await;
    let b = upload(&db, &stores, admin, "b.txt", b"second file, longer").await;
    let local = read(&db, &stores, admin, a.id).await.0;
    let (endpoint, fake) = fake_s3().await;
    let s3 = s3_backend(&db, &stores, admin, &endpoint).await;

    // Preview, then start: new uploads go to the target right away.
    let req = Request {
        source_id: local,
        target_id: s3,
    };
    let mut tx = db.scoped(admin).await.unwrap();
    let p = migrate::preview(&mut tx, &req).await.unwrap();
    assert_eq!((p.objects, p.bytes), (2, 29));
    assert!(
        migrate::preview(
            &mut tx,
            &Request {
                source_id: s3,
                target_id: s3
            }
        )
        .await
        .is_err()
    );
    let m = migrate::start(&mut tx, &req).await.unwrap();
    assert_eq!(
        (m.status, m.total_objects, m.total_bytes),
        (Status::Copying, 2, 29)
    );
    assert_eq!(
        migrate::start(&mut tx, &req).await.unwrap_err().kind,
        ErrorKind::Conflict,
        "one migration at a time"
    );
    tx.commit().await.unwrap();
    let c = upload(&db, &stores, admin, "c.txt", b"arrived during the copy").await;
    assert_eq!(
        read(&db, &stores, admin, c.id).await.0,
        s3,
        "new uploads go to the target"
    );

    // Copy and verify; files still read from the source until the switch.
    let progress = migrate::copy_batch(db.system(), &stores, 50).await.unwrap();
    assert_eq!(progress.copied, 2);
    assert_eq!(state(&db, admin, m.id).await.status, Status::Ready);
    assert_eq!(
        read(&db, &stores, admin, a.id).await,
        (local, b"first file".to_vec())
    );
    assert_eq!(fake.lock().unwrap().objects.len(), 3);

    // The switch moves every version at once.
    let mut tx = db.scoped(admin).await.unwrap();
    let m2 = migrate::switch(&mut tx, m.id).await.unwrap();
    tx.commit().await.unwrap();
    assert_eq!(m2.status, Status::Switched);
    assert_eq!(
        read(&db, &stores, admin, a.id).await,
        (s3, b"first file".to_vec())
    );
    assert_eq!(
        read(&db, &stores, admin, b.id).await,
        (s3, b"second file, longer".to_vec())
    );

    // Roll back: versions point at the source again; the target copies are queued and purged.
    let mut tx = db.scoped(admin).await.unwrap();
    let m3 = migrate::rollback(&mut tx, m.id).await.unwrap();
    tx.commit().await.unwrap();
    assert_eq!(m3.status, Status::RolledBack);
    assert_eq!(read(&db, &stores, admin, a.id).await.0, local);
    files::purge(db.system(), &stores, OffsetDateTime::now_utc(), 30)
        .await
        .unwrap();
    assert_eq!(
        fake.lock().unwrap().objects.len(),
        1,
        "only the file uploaded to S3 remains there"
    );
    assert_eq!(read(&db, &stores, admin, c.id).await.0, s3);

    // Again, to the end: the source copies are deleted separately.
    let mut tx = db.scoped(admin).await.unwrap();
    // The rollback made the source active again; starting makes the target active once more.
    let m = migrate::start(
        &mut tx,
        &Request {
            source_id: local,
            target_id: s3,
        },
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();
    migrate::copy_batch(db.system(), &stores, 50).await.unwrap();
    let mut tx = db.scoped(admin).await.unwrap();
    migrate::switch(&mut tx, m.id).await.unwrap();
    let done = migrate::delete_source(&mut tx, m.id).await.unwrap();
    tx.commit().await.unwrap();
    assert_eq!(done.status, Status::SourceDeleted);
    let p = files::purge(db.system(), &stores, OffsetDateTime::now_utc(), 30)
        .await
        .unwrap();
    assert_eq!(p.objects, 2);
    assert_eq!(
        read(&db, &stores, admin, b.id).await,
        (s3, b"second file, longer".to_vec())
    );
    let local_files = stores.local_root().join(admin.tenant_id.to_string());
    let left = walk(&local_files);
    assert_eq!(left, 0, "nothing left on the local disk");
}

fn walk(dir: &std::path::Path) -> usize {
    let Ok(rd) = std::fs::read_dir(dir) else { return 0 };
    rd.flatten()
        .map(|e| if e.path().is_dir() { walk(&e.path()) } else { 1 })
        .sum()
}

#[tokio::test]
async fn failures_retry_checksums_and_cancel() {
    let db = fresh_db().await;
    let stores = Stores::new(
        Envelope::new(Arc::new(Keyring::from_key(1, [7u8; 32]))),
        scratch(),
    );
    let admin = seed_admin(&db).await;
    let a = upload(&db, &stores, admin, "a.txt", b"some bytes").await;
    let local = read(&db, &stores, admin, a.id).await.0;
    let (endpoint, fake) = fake_s3().await;
    let s3 = s3_backend(&db, &stores, admin, &endpoint).await;

    // A store that refuses writes: three attempts, then the item fails; a retry copies it.
    fake.lock().unwrap().broken = true;
    let mut tx = db.scoped(admin).await.unwrap();
    let m = migrate::start(
        &mut tx,
        &Request {
            source_id: local,
            target_id: s3,
        },
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();
    for _ in 0..3 {
        migrate::copy_batch(db.system(), &stores, 50).await.unwrap();
    }
    let failed = state(&db, admin, m.id).await;
    assert_eq!((failed.status, failed.failed_objects), (Status::Failed, 1));
    assert!(failed.last_error.unwrap().contains("SlowDown"));
    let mut tx = db.scoped(admin).await.unwrap();
    assert!(
        migrate::switch(&mut tx, m.id).await.is_err(),
        "no switch with failed items"
    );
    migrate::retry(&mut tx, m.id).await.unwrap();
    tx.commit().await.unwrap();
    fake.lock().unwrap().broken = false;
    migrate::copy_batch(db.system(), &stores, 50).await.unwrap();
    assert_eq!(state(&db, admin, m.id).await.status, Status::Ready);

    // Cancel before the switch: the source is active again and the copy is queued for deletion.
    let mut tx = db.scoped(admin).await.unwrap();
    let c = migrate::cancel(&mut tx, m.id).await.unwrap();
    tx.commit().await.unwrap();
    assert_eq!(c.status, Status::Cancelled);
    let active: Uuid =
        sqlx::query_scalar("SELECT id FROM storage_backends WHERE tenant_id = $1 AND is_active")
            .bind(admin.tenant_id)
            .fetch_one(db.system())
            .await
            .unwrap();
    assert_eq!(active, local);
    files::purge(db.system(), &stores, OffsetDateTime::now_utc(), 30)
        .await
        .unwrap();
    assert!(fake.lock().unwrap().objects.is_empty());

    // A source object that no longer matches its checksum is never copied.
    let key: String = sqlx::query_scalar("SELECT object_key FROM file_versions WHERE file_id = $1")
        .bind(a.id)
        .fetch_one(db.system())
        .await
        .unwrap();
    std::fs::write(stores.local_root().join(&key), b"tampered!!").unwrap();
    let mut tx = db.scoped(admin).await.unwrap();
    let m = migrate::start(
        &mut tx,
        &Request {
            source_id: local,
            target_id: s3,
        },
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();
    for _ in 0..3 {
        migrate::copy_batch(db.system(), &stores, 50).await.unwrap();
    }
    let m = state(&db, admin, m.id).await;
    assert_eq!(m.status, Status::Failed);
    assert!(m.last_error.unwrap().contains("checksum"));
    assert!(fake.lock().unwrap().objects.is_empty());

    // Not an administrator: nothing is visible or possible.
    bragnan_db::testing::give_role(&db, admin.user_id, "member").await;
    let mut tx = db.scoped(admin).await.unwrap();
    assert!(migrate::list(&mut tx).await.unwrap().is_empty());
    assert!(migrate::cancel(&mut tx, m.id).await.is_err());
}

/// What Bragnan keeps for a member outside of their files (the archive of an import) lives in the same
/// storage: it moves with the files, is never purged as unused, and goes when its line goes.
#[tokio::test]
async fn what_is_kept_beside_the_files_moves_with_them() {
    let db = fresh_db().await;
    let stores = Stores::new(
        Envelope::new(Arc::new(Keyring::from_key(1, [7u8; 32]))),
        scratch(),
    );
    let admin = seed_admin(&db).await;
    let a = upload(&db, &stores, admin, "a.txt", b"a file").await;
    let (local, store) = stores.active(db.system(), admin.tenant_id).await.unwrap();
    let kept = Uuid::now_v7();
    let key = format!("{}/kept/{kept}", admin.tenant_id);
    let staged = stage_bytes(&stores.staging_dir(), b"sealed archive")
        .await
        .unwrap();
    store.put(&key, &staged).await.unwrap();
    sqlx::query(
        "INSERT INTO kept_files (id, tenant_id, user_id, kind, backend_id, object_key, size, sha256,
                                 plain_size, key_version, wrapped_dek, ciphertext)
         VALUES ($1, $2, $3, 'import_archive', $4, $5, $6, $7, 10, 1, '\\x00', '\\x00')",
    )
    .bind(kept)
    .bind(admin.tenant_id)
    .bind(admin.user_id)
    .bind(local)
    .bind(&key)
    .bind(staged.size as i64)
    .bind(&staged.sha256)
    .execute(db.system())
    .await
    .unwrap();
    staged.discard().await;

    let (endpoint, fake) = fake_s3().await;
    let s3 = s3_backend(&db, &stores, admin, &endpoint).await;
    let req = Request {
        source_id: local,
        target_id: s3,
    };
    let mut tx = db.scoped(admin).await.unwrap();
    let p = migrate::preview(&mut tx, &req).await.unwrap();
    assert_eq!((p.objects, p.bytes), (2, 20), "the file and what is kept");
    let m = migrate::start(&mut tx, &req).await.unwrap();
    tx.commit().await.unwrap();
    assert_eq!(
        migrate::copy_batch(db.system(), &stores, 50)
            .await
            .unwrap()
            .copied,
        2
    );
    let mut tx = db.scoped(admin).await.unwrap();
    migrate::switch(&mut tx, m.id).await.unwrap();
    migrate::delete_source(&mut tx, m.id).await.unwrap();
    tx.commit().await.unwrap();
    files::purge(db.system(), &stores, OffsetDateTime::now_utc(), 30)
        .await
        .unwrap();

    let on: Uuid = sqlx::query_scalar("SELECT backend_id FROM kept_files WHERE id = $1")
        .bind(kept)
        .fetch_one(db.system())
        .await
        .unwrap();
    assert_eq!(on, s3);
    assert_eq!(read(&db, &stores, admin, a.id).await.0, s3);
    let there = |f: &Shared| {
        let f = f.lock().unwrap();
        f.objects
            .iter()
            .find(|(k, _)| k.ends_with(&key))
            .map(|(_, bytes)| bytes.clone())
    };
    assert_eq!(there(&fake).as_deref(), Some(&b"sealed archive"[..]));
    let left = walk(&stores.local_root().join(admin.tenant_id.to_string()));
    assert_eq!(left, 0, "nothing left on the local disk");

    // Deleted by its owner: its object goes at the next purge, the file stays.
    let mut tx = db.scoped(admin).await.unwrap();
    sqlx::query("DELETE FROM kept_files WHERE id = $1")
        .bind(kept)
        .execute(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    files::purge(db.system(), &stores, OffsetDateTime::now_utc(), 30)
        .await
        .unwrap();
    assert_eq!(there(&fake), None);
    assert_eq!(read(&db, &stores, admin, a.id).await.1, b"a file".to_vec());
}
