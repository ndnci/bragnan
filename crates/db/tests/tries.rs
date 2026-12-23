#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Trying again has an end (ADR-0127). Requires PostgreSQL (`make up`).

use bragnan_db::testing::fresh_db;
use bragnan_db::{sqlx, tries};

#[tokio::test]
async fn something_that_always_fails_is_tried_a_few_times_then_no_more() {
    let db = fresh_db().await;
    let pool = db.system();
    let (mut tried, mut told) = (0, 0);
    // Whoever tries comes back for ever; the time goes to the next try each time.
    for _ in 0..200 {
        if tries::may(pool, "mail:a").await.unwrap() {
            tried += 1;
            told += i32::from(
                tries::failed(pool, "mail:a", "refused", tries::PATIENT)
                    .await
                    .unwrap(),
            );
            assert!(!tries::may(pool, "mail:a").await.unwrap(), "never twice in a row");
        }
        sqlx::query("UPDATE tries SET next_at = now() - interval '1 second' WHERE next_at IS NOT NULL")
            .execute(pool)
            .await
            .unwrap();
    }
    assert_eq!((tried, told), (9, 1));
    let stopped = tries::stopped(pool).await.unwrap();
    assert_eq!(
        (stopped.len(), stopped[0].kind.as_str(), stopped[0].failures),
        (1, "mail", 9)
    );
    assert_eq!(
        tries::held(pool, &["mail:a".into(), "mail:b".into()])
            .await
            .unwrap(),
        ["mail:a"]
    );

    // Somebody asks: it starts over.
    assert_eq!(tries::forget_all(pool).await.unwrap(), 1);
    assert!(tries::may(pool, "mail:a").await.unwrap());
}

#[tokio::test]
async fn work_that_kills_the_process_is_counted_and_a_new_version_starts_over() {
    let db = fresh_db().await;
    let pool = db.system();
    // Counted before the work; nobody is left to say that it failed.
    let mut starts = 0;
    while tries::may(pool, "embed:a").await.unwrap() {
        tries::begin(pool, "embed:a", tries::COSTLY).await.unwrap();
        starts += 1;
        sqlx::query("UPDATE tries SET next_at = now() - interval '1 second' WHERE next_at IS NOT NULL")
            .execute(pool)
            .await
            .unwrap();
    }
    assert_eq!(starts, 3);
    // What went wrong is written when it is known.
    tries::explain(pool, "embed:a", "out of memory").await.unwrap();
    assert_eq!(tries::stopped(pool).await.unwrap()[0].error, "out of memory");

    sqlx::query("UPDATE tries SET version = '0.0.1'")
        .execute(pool)
        .await
        .unwrap();
    assert!(tries::may(pool, "embed:a").await.unwrap());
    assert!(tries::stopped(pool).await.unwrap().is_empty());
    tries::failed(pool, "embed:a", "again", tries::COSTLY)
        .await
        .unwrap();
    let failures: i32 = sqlx::query_scalar("SELECT failures FROM tries")
        .fetch_one(pool)
        .await
        .unwrap();
    assert_eq!(failures, 1);

    // What is remembered so that it is told once stays when somebody asks for everything again.
    assert!(
        tries::failed(pool, "sandbox", "refused", tries::ONCE)
            .await
            .unwrap()
    );
    assert!(
        !tries::failed(pool, "sandbox", "refused", tries::ONCE)
            .await
            .unwrap()
    );
    tries::forget_all(pool).await.unwrap();
    assert!(!tries::may(pool, "sandbox").await.unwrap());
}
