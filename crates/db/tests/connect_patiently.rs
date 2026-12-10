//! Start-up connection: waits for an unreachable database, but not for an invalid URL.

use std::time::{Duration, Instant};

use bragnan_core::ErrorKind;
use bragnan_db::Db;

#[tokio::test]
async fn an_unreachable_database_is_retried_until_the_patience_runs_out() {
    // A name that does not resolve, like the database's service name while its container restarts
    // (sqlx itself gives up on that at once; .invalid never resolves).
    let started = Instant::now();
    let Err(err) = Db::connect_patiently(
        "postgres://u:p@bragnan-database.invalid:5432/db",
        1,
        Duration::from_secs(2),
    )
    .await
    else {
        panic!("connected to a closed port");
    };
    let waited = started.elapsed();
    assert_eq!(err.kind, ErrorKind::Unavailable);
    assert!(waited >= Duration::from_millis(1400), "gave up after {waited:?}");
    assert!(waited < Duration::from_secs(30), "waited {waited:?}");
}

#[tokio::test]
async fn an_invalid_url_fails_at_once() {
    let started = Instant::now();
    let Err(err) = Db::connect_patiently("not a url", 1, Duration::from_secs(30)).await else {
        panic!("accepted an invalid URL");
    };
    assert_eq!(err.kind, ErrorKind::Internal);
    assert!(started.elapsed() < Duration::from_secs(1));
}
