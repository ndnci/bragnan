//! Per-test databases do not pile up: a run drops what earlier runs left behind.
#![allow(clippy::unwrap_used)]

use std::time::Duration;

use bragnan_db::sqlx::{self, Connection, PgConnection};
use bragnan_db::testing::{drop_stale, throwaway_name};

async fn exists(admin: &mut PgConnection, name: &str) -> bool {
    sqlx::query_scalar::<_, bool>("SELECT EXISTS (SELECT 1 FROM pg_database WHERE datname = $1)")
        .bind(name)
        .fetch_one(admin)
        .await
        .unwrap()
}

#[tokio::test]
async fn databases_of_finished_runs_are_dropped_and_current_ones_kept() {
    let url = std::env::var("TEST_DATABASE_URL")
        .or_else(|_| std::env::var("DATABASE_URL"))
        .expect("TEST_DATABASE_URL (run `make up`)");
    let mut admin = PgConnection::connect(&url).await.unwrap();
    // A prefix of its own, so that this test never races the other tests' databases.
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .subsec_nanos();
    let prefix = format!("bragnan_sweep_{nanos}_");
    let finished = format!("{prefix}1000_aaaaaaaaaaaa");
    let current = throwaway_name(&prefix);
    let former = format!("{prefix}{}", "ab".repeat(16));
    for name in [&finished, &current, &former] {
        sqlx::query(sqlx::AssertSqlSafe(format!("CREATE DATABASE {name}")))
            .execute(&mut admin)
            .await
            .unwrap();
    }
    // A connection to the former-style database: it may belong to a run still going on.
    let busy_url = format!("{}/{former}", url.rsplit_once('/').unwrap().0);
    let busy = PgConnection::connect(&busy_url).await.unwrap();

    assert_eq!(
        drop_stale(&mut admin, &prefix, Duration::from_secs(3600)).await,
        1
    );
    assert!(!exists(&mut admin, &finished).await);
    assert!(exists(&mut admin, &current).await);
    assert!(exists(&mut admin, &former).await);

    busy.close().await.unwrap();
    assert_eq!(
        drop_stale(&mut admin, &prefix, Duration::from_secs(3600)).await,
        1
    );
    assert!(!exists(&mut admin, &former).await);

    sqlx::query(sqlx::AssertSqlSafe(format!("DROP DATABASE {current}")))
        .execute(&mut admin)
        .await
        .unwrap();
}
