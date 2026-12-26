#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The security check (ADR-0198), against PostgreSQL: what is found, what is left as it is, what administrators are
//! told, and the devices and tokens nobody uses.

use bragnan_agent::security_check::{self, State};
use bragnan_core::config::Config;
use bragnan_db::{Db, Scope, sqlx, testing::fresh_db};
use serde_json::json;
use uuid::Uuid;

mod common;
use common::seed;

fn config(more: &[(&str, &str)]) -> Config {
    Config::from_lookup(|k| match k {
        "BRAGNAN_MODE" => Some("test".into()),
        "BRAGNAN_PUBLIC_URL" => Some("http://localhost:3000".into()),
        "DATABASE_URL" => Some("postgres://unused@localhost/unused".into()),
        _ => more
            .iter()
            .find(|(key, _)| *key == k)
            .map(|(_, v)| (*v).to_owned()),
    })
    .expect("config")
}

async fn state(db: &Db, cfg: &Config, id: &str) -> State {
    let checks = security_check::instance(db, cfg).await;
    checks.iter().find(|c| c.id == id).unwrap().state
}

async fn run(db: &Db, sql: &'static str) {
    sqlx::query(sql).execute(db.system()).await.unwrap();
}

async fn messages(db: &Db, who: Scope) -> i64 {
    sqlx::query_scalar("SELECT count(*) FROM notifications WHERE kind = 'instance.security' AND user_id = $1")
        .bind(who.user_id)
        .fetch_one(db.system())
        .await
        .unwrap()
}

/// A second step at sign-in, which is all that a new instance lacks.
async fn second_step(db: &Db, who: Scope) {
    sqlx::query(
        "INSERT INTO user_totp (id, tenant_id, key_version, wrapped_dek, ciphertext, confirmed_at)
         VALUES ($1, $2, 1, '\\x00', '\\x00', now())",
    )
    .bind(who.user_id)
    .bind(who.tenant_id)
    .execute(db.system())
    .await
    .unwrap();
}

#[tokio::test]
async fn how_the_instance_is_set_up_is_looked_at() {
    let db = fresh_db().await;
    let cfg = config(&[]);
    let tenant = Uuid::now_v7();
    let ada = seed(&db, tenant, "ada@example.test", true).await;
    seed(&db, tenant, "bob@example.test", false).await;

    // Somebody who runs it with a password alone.
    assert_eq!(state(&db, &cfg, "admins_sign_in").await, State::Care);
    second_step(&db, ada).await;
    for id in [
        "admins_sign_in",
        "assistant_freedom",
        "sensitive_features",
        "new_accounts",
        "idle_accounts",
    ] {
        assert_eq!(state(&db, &cfg, id).await, State::Well, "{id}");
    }

    // The assistant acts without asking for Bob, who does not run the instance.
    run(&db, "UPDATE instance_settings SET autonomy_others = 'free'").await;
    let checks = security_check::instance(&db, &cfg).await;
    let freedom = checks.iter().find(|c| c.id == "assistant_freedom").unwrap();
    assert_eq!(
        (freedom.state, &freedom.facts),
        (State::Care, &json!({ "people": 1, "rules": 0 }))
    );
    run(
        &db,
        "UPDATE instance_settings SET autonomy_others = 'careful', ask_pay = false",
    )
    .await;
    let checks = security_check::instance(&db, &cfg).await;
    let freedom = checks.iter().find(|c| c.id == "assistant_freedom").unwrap();
    assert_eq!(freedom.facts, json!({ "people": 0, "rules": 1 }));

    // An account of long ago that nobody opened since, then one that somebody did.
    run(
        &db,
        "UPDATE users SET created_at = now() - interval '300 days' WHERE email = 'bob@example.test'",
    )
    .await;
    assert_eq!(state(&db, &cfg, "idle_accounts").await, State::Care);
    run(
        &db,
        "INSERT INTO sessions (id, tenant_id, user_id, token_hash, kind, expires_at)
         SELECT gen_random_uuid(), tenant_id, id, '\\x01', 'web', now() + interval '1 day'
           FROM users WHERE email = 'bob@example.test'",
    )
    .await;
    assert_eq!(state(&db, &cfg, "idle_accounts").await, State::Well);

    // Nothing to say about backups before the first one.
    assert_eq!(state(&db, &cfg, "backup_secrecy").await, State::Off);
    run(
        &db,
        "INSERT INTO backup_runs (ok, encrypted) VALUES (true, false)",
    )
    .await;
    assert_eq!(state(&db, &cfg, "backup_secrecy").await, State::Care);
    run(
        &db,
        "INSERT INTO backup_runs (ok, encrypted, at) VALUES (true, true, now() + interval '1 second')",
    )
    .await;
    assert_eq!(state(&db, &cfg, "backup_secrecy").await, State::Well);
}

#[tokio::test]
async fn sign_ups_open_to_anybody_and_sensitive_features() {
    let db = fresh_db().await;
    let service = |issuer: &'static str, create: &'static str| {
        config(&[
            ("BRAGNAN_OIDC_ISSUER", issuer),
            ("BRAGNAN_OIDC_CLIENT_ID", "bragnan"),
            ("BRAGNAN_OIDC_CREATE_ACCOUNTS", create),
        ])
    };
    let all = "https://accounts.google.com";
    let organization = "https://login.microsoftonline.com/7f1f0a52-0000-4000-8000-000000000000/v2.0";
    for (cfg, expected) in [
        (service(all, "true"), State::Care),
        (service(all, "false"), State::Well),
        (service("https://id.example.test", "true"), State::Well),
        (service(organization, "true"), State::Well),
        (
            service("https://login.microsoftonline.com/common/v2.0", "true"),
            State::Care,
        ),
    ] {
        assert_eq!(state(&db, &cfg, "new_accounts").await, expected);
    }

    let checks = security_check::instance(&db, &config(&[("BRAGNAN_FEATURE_YOUR_BROWSER", "on")])).await;
    let on = checks.iter().find(|c| c.id == "sensitive_features").unwrap();
    assert_eq!(
        (on.state, &on.facts),
        (State::Care, &json!({ "count": 1, "features": ["your_browser"] }))
    );
}

#[tokio::test]
async fn what_is_left_as_it_is_comes_back_when_it_changes() {
    let db = fresh_db().await;
    let cfg = config(&[]);
    let tenant = Uuid::now_v7();
    let ada = seed(&db, tenant, "ada@example.test", true).await;
    let bob = seed(&db, tenant, "bob@example.test", false).await;
    let left = || async {
        let checks = security_check::instance(&db, &cfg).await;
        security_check::accepted(&db, &checks)
            .await
            .unwrap()
            .contains_key("admins_sign_in")
    };

    let accept = |who: Scope, id: &'static str, yes: bool| security_check::accept(&db, &cfg, who, id, yes);
    assert!(accept(bob, "admins_sign_in", true).await.is_err());
    assert!(!left().await, "only who looks after the server decides");
    assert!(accept(ada, "database", true).await.is_err(), "not a choice");
    assert!(
        accept(ada, "idle_accounts", true).await.is_err(),
        "nothing to leave"
    );

    accept(ada, "admins_sign_in", true).await.unwrap();
    assert!(left().await);
    // Not said to anybody: it was a decision.
    assert_eq!(security_check::tell(&db, &cfg).await.unwrap(), 0);

    // One more administrator with a password alone: something else is found.
    let eve = seed(&db, tenant, "eve@example.test", true).await;
    assert!(!left().await);
    second_step(&db, eve).await;
    assert!(left().await);
    accept(ada, "admins_sign_in", false).await.unwrap();
    assert!(!left().await);
}

#[tokio::test]
async fn administrators_are_told_once_of_what_is_new() {
    let db = fresh_db().await;
    let cfg = config(&[]);
    let tenant = Uuid::now_v7();
    let ada = seed(&db, tenant, "ada@example.test", true).await;
    let bob = seed(&db, tenant, "bob@example.test", false).await;

    assert_eq!(security_check::tell(&db, &cfg).await.unwrap(), 1);
    assert_eq!((messages(&db, ada).await, messages(&db, bob).await), (1, 0));
    assert_eq!(security_check::tell(&db, &cfg).await.unwrap(), 0, "said already");
    assert_eq!(messages(&db, ada).await, 1);

    // Put right, then back: it is said again.
    run(&db, "UPDATE instance_settings SET ask_erase = false").await;
    assert_eq!(security_check::tell(&db, &cfg).await.unwrap(), 1);
    run(&db, "UPDATE instance_settings SET ask_erase = true").await;
    assert_eq!(security_check::tell(&db, &cfg).await.unwrap(), 0);
    run(&db, "UPDATE instance_settings SET ask_erase = false").await;
    assert_eq!(security_check::tell(&db, &cfg).await.unwrap(), 1);
}

#[tokio::test]
async fn devices_and_tokens_nobody_uses_are_closed_at_once() {
    let db = fresh_db().await;
    let tenant = Uuid::now_v7();
    let ada = seed(&db, tenant, "ada@example.test", true).await;
    let bob = seed(&db, tenant, "bob@example.test", false).await;
    let session = |who: Scope, days: i32, device: Option<Uuid>| {
        let db = db.clone();
        async move {
            let id = Uuid::now_v7();
            sqlx::query(
                "INSERT INTO sessions (id, tenant_id, user_id, token_hash, kind, expires_at, last_seen_at, device_session_id)
                 VALUES ($1, $2, $3, $4, 'web', now() + interval '30 days', now() - make_interval(days => $5), $6)",
            )
            .bind(id)
            .bind(who.tenant_id)
            .bind(who.user_id)
            .bind(id.as_bytes().to_vec())
            .bind(days)
            .bind(device)
            .execute(db.system())
            .await
            .unwrap();
            id
        }
    };
    let forgotten = session(ada, 200, None).await;
    let window = session(ada, 200, Some(forgotten)).await;
    let current = session(ada, 0, None).await;
    // A computer whose window was used today is not forgotten.
    let computer = session(ada, 200, None).await;
    let used = session(ada, 0, Some(computer)).await;
    let bobs = session(bob, 200, None).await;
    for (name, days) in [("old", 200), ("new", 3)] {
        sqlx::query(
            "INSERT INTO api_tokens (id, tenant_id, user_id, name, token_hash, hint, access, expires_at, created_at)
             VALUES ($1, $2, $3, $4, sha256(convert_to($4, 'UTF8')), 'abcd', 'read', now() + interval '30 days',
                     now() - make_interval(days => $5))",
        )
        .bind(Uuid::now_v7())
        .bind(tenant)
        .bind(ada.user_id)
        .bind(name)
        .bind(days)
        .execute(db.system())
        .await
        .unwrap();
    }

    let count = || async {
        let mut tx = db.scoped(ada).await.unwrap();
        security_check::idle_access(&mut tx).await.unwrap()
    };
    assert_eq!(count().await, (1, 1));
    assert_eq!(security_check::close_idle_access(&db, ada).await.unwrap(), (1, 1));
    assert_eq!(count().await, (0, 0));
    let mut closed: Vec<Uuid> = sqlx::query_scalar("SELECT id FROM sessions WHERE revoked_at IS NOT NULL")
        .fetch_all(db.system())
        .await
        .unwrap();
    closed.sort();
    let mut expected = vec![forgotten, window];
    expected.sort();
    assert_eq!(closed, expected);
    for open in [current, computer, used, bobs] {
        assert!(!closed.contains(&open));
    }
}
