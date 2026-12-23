#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Python apps (ADR-0049): only an instance administrator turns them on or off; the worker then
//! keeps the pinned runtime in the apps folder, or deletes it, and says why when it cannot.

use std::path::PathBuf;

use axum::{
    Router,
    http::{StatusCode, header},
    response::IntoResponse,
    routing::get,
};
use bragnan_apps::python::{self, instance};
use bragnan_core::error::ErrorKind;
use bragnan_db::{Db, Scope, sqlx, testing::fresh_db};
use uuid::Uuid;

async fn person(db: &Db, admin: bool) -> Scope {
    let (tenant, id) = (Uuid::now_v7(), Uuid::now_v7());
    sqlx::query("INSERT INTO tenants (id, name) VALUES ($1, 't')")
        .bind(tenant)
        .execute(db.system())
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO users (id, tenant_id, email, display_name, locale, timezone, role_id)
         VALUES ($1, $2, $3, 'A', 'en', 'UTC', provided_role($2, CASE WHEN $4 THEN 'owner' ELSE 'member' END))",
    )
    .bind(id)
    .bind(tenant)
    .bind(format!("{id}@example.test"))
    .bind(admin)
    .execute(db.system())
    .await
    .unwrap();
    Scope {
        tenant_id: tenant,
        user_id: id,
    }
}

async fn switch(db: &Db, who: Scope, on: bool) -> Result<(), bragnan_core::Error> {
    let mut tx = db.scoped(who).await?;
    instance::set(&mut tx, who, on).await?;
    tx.commit().await.unwrap();
    Ok(())
}

fn folder() -> PathBuf {
    std::env::temp_dir().join(format!("bragnan-python-runtime-{}", Uuid::now_v7()))
}

#[tokio::test]
async fn administrators_switch_python_apps_and_the_worker_follows() {
    let db = fresh_db().await;
    let admin = person(&db, true).await;
    let ada = person(&db, false).await;
    let apps = folder();
    let local = bragnan_net::Policy::AllowPrivate;

    let s = instance::status(&db).await.unwrap();
    assert!(!s.enabled);
    assert_eq!(s.state, "off");
    let e = switch(&db, ada, true).await.unwrap_err();
    assert_eq!(e.kind, ErrorKind::Forbidden);

    switch(&db, admin, true).await.unwrap();
    let audited: i64 =
        sqlx::query_scalar("SELECT count(*) FROM audit_log WHERE action = 'admin.apps.python'")
            .fetch_one(db.system())
            .await
            .unwrap();
    assert_eq!(audited, 1);

    // This test build does not say where its release is: the reason says what to do instead.
    instance::reconcile(&db, &apps, local, false).await.unwrap();
    let s = instance::status(&db).await.unwrap();
    assert!(s.enabled && !s.downloadable);
    assert_eq!(s.state, "failed");
    assert!(s.error.unwrap().contains(&python::asset_name()));

    // A file that is not the pinned runtime is never used.
    std::fs::create_dir_all(apps.join("runtimes")).unwrap();
    std::fs::write(python::path(&apps), b"\0asm tampered").unwrap();
    instance::reconcile(&db, &apps, local, false).await.unwrap();
    assert_eq!(instance::status(&db).await.unwrap().state, "failed");

    // Turned off: the file is deleted.
    switch(&db, admin, false).await.unwrap();
    instance::reconcile(&db, &apps, local, false).await.unwrap();
    assert_eq!(instance::status(&db).await.unwrap().state, "off");
    assert!(!python::path(&apps).exists());
    let _ = std::fs::remove_dir_all(&apps);
}

#[tokio::test]
async fn the_runtime_is_downloaded_through_redirects_and_checked() {
    let app = Router::new()
        .route(
            "/release/runtime.wasm",
            get(|| async {
                (StatusCode::FOUND, [(header::LOCATION, "/files/runtime.wasm")]).into_response()
            }),
        )
        .route(
            "/files/runtime.wasm",
            get(|| async { b"\0asm not the runtime".to_vec() }),
        );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });

    let apps = folder();
    let url = format!("http://{addr}/release/runtime.wasm");
    // The redirect is followed, then the bytes are refused: they are not the pinned runtime.
    let e = python::download(&apps, &url, bragnan_net::Policy::AllowPrivate)
        .await
        .unwrap_err();
    assert!(e.contains("not the Python runtime"), "{e}");
    assert!(!python::path(&apps).exists());
    // Production only reaches public hosts.
    let e = python::download(&apps, &url, bragnan_net::Policy::PublicOnly)
        .await
        .unwrap_err();
    assert!(!e.is_empty());
    let _ = std::fs::remove_dir_all(&apps);
}
