#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Integration tests for the encrypted secret store: RLS isolation, sharing, audit, rotation.

use std::sync::Arc;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use bragnan_db::{Db, Scope, sqlx, testing::fresh_db};
use bragnan_vault::store::{self, MetaUpdate};
use bragnan_vault::{Envelope, Keyring, NewSecret, SecretKind};
use uuid::Uuid;
use zeroize::Zeroizing;

struct User {
    scope: Scope,
    ws: Uuid,
}

async fn seed_user(db: &Db, tenant: Uuid, email: &str) -> User {
    let user = Uuid::now_v7();
    let ws = Uuid::now_v7();
    let pool = db.system();
    sqlx::query("INSERT INTO tenants (id, name) VALUES ($1, 't') ON CONFLICT DO NOTHING")
        .bind(tenant)
        .execute(pool)
        .await
        .unwrap();
    sqlx::query("INSERT INTO users (id, tenant_id, email, display_name) VALUES ($1, $2, $3, 'U')")
        .bind(user)
        .bind(tenant)
        .bind(email)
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
    join(db, tenant, ws, user, "owner").await;
    User {
        scope: Scope {
            tenant_id: tenant,
            user_id: user,
        },
        ws,
    }
}

async fn join(db: &Db, tenant: Uuid, ws: Uuid, user: Uuid, role: &str) {
    sqlx::query("INSERT INTO memberships (tenant_id, workspace_id, user_id, role) VALUES ($1, $2, $3, $4::member_role)")
        .bind(tenant)
        .bind(ws)
        .bind(user)
        .bind(role)
        .execute(db.system())
        .await
        .unwrap();
}

fn envelope() -> Envelope {
    Envelope::new(Arc::new(Keyring::from_key(1, [42u8; 32])))
}

fn new_secret(ws: Uuid, name: &str, value: &str) -> NewSecret {
    NewSecret {
        workspace_id: ws,
        kind: SecretKind::ApiKey,
        name: name.into(),
        metadata: serde_json::json!({ "provider": "example" }),
        tags: vec!["Work".into(), "work".into()],
        fields: Zeroizing::new(serde_json::json!({ "api_key": value }).to_string()),
        expires_at: None,
        rotate_after: None,
    }
}

#[tokio::test]
async fn owner_round_trip_and_ciphertext_at_rest() {
    let db = fresh_db().await;
    let env = envelope();
    let alice = seed_user(&db, Uuid::now_v7(), "alice@example.test").await;

    let mut tx = db.scoped(alice.scope).await.unwrap();
    let meta = store::create(
        &mut tx,
        &env,
        alice.scope,
        new_secret(alice.ws, "OpenAI", "sk-test-plaintext-123"),
    )
    .await
    .unwrap();
    assert_eq!(meta.tags, vec!["work".to_string()]);
    let revealed = store::reveal(&mut tx, &env, alice.scope, meta.id, "test")
        .await
        .unwrap();
    assert!(revealed.contains("sk-test-plaintext-123"));
    tx.commit().await.unwrap();

    // The plaintext never reaches the database.
    let (blob,): (Vec<u8>,) = sqlx::query_as("SELECT ciphertext FROM secrets WHERE id = $1")
        .bind(meta.id)
        .fetch_one(db.system())
        .await
        .unwrap();
    assert!(!blob.windows(7).any(|w| w == b"sk-test"));
    // Reveals are audited, with the reason but without the value.
    let (n, md): (i64, serde_json::Value) = sqlx::query_as(
        "SELECT count(*), max(metadata::text)::jsonb FROM audit_log WHERE action = 'vault.reveal' AND target_id = $1",
    )
    .bind(meta.id.to_string())
    .fetch_one(db.system())
    .await
    .unwrap();
    assert_eq!(n, 1);
    assert_eq!(md["reason"], "test");
}

#[tokio::test]
async fn isolation_and_read_only_sharing() {
    let db = fresh_db().await;
    let env = envelope();
    let tenant = Uuid::now_v7();
    let alice = seed_user(&db, tenant, "alice@example.test").await;
    let bob = seed_user(&db, tenant, "bob@example.test").await;
    let eve = seed_user(&db, Uuid::now_v7(), "eve@example.test").await;

    let mut tx = db.scoped(alice.scope).await.unwrap();
    let id = store::create(&mut tx, &env, alice.scope, new_secret(alice.ws, "Key", "value-1"))
        .await
        .unwrap()
        .id;
    // Bob is not in Alice's personal workspace: sharing with him is refused.
    assert!(
        store::share(&mut tx, alice.scope, id, bob.scope.user_id)
            .await
            .is_err()
    );
    tx.commit().await.unwrap();

    for other in [&bob, &eve] {
        let mut tx = db.scoped(other.scope).await.unwrap();
        assert!(store::list(&mut tx, None).await.unwrap().is_empty());
        assert!(store::reveal(&mut tx, &env, other.scope, id, "x").await.is_err());
        assert!(store::delete(&mut tx, other.scope, id).await.is_err());
    }

    // Shared workspace: Alice creates a secret there and shares it with Bob.
    let shared_ws = Uuid::now_v7();
    sqlx::query(
        "INSERT INTO workspaces (id, tenant_id, kind, name, created_by) VALUES ($1, $2, 'team', 'Team', $3)",
    )
    .bind(shared_ws)
    .bind(tenant)
    .bind(alice.scope.user_id)
    .execute(db.system())
    .await
    .unwrap();
    join(&db, tenant, shared_ws, alice.scope.user_id, "owner").await;
    join(&db, tenant, shared_ws, bob.scope.user_id, "member").await;

    let mut tx = db.scoped(alice.scope).await.unwrap();
    let team = store::create(
        &mut tx,
        &env,
        alice.scope,
        new_secret(shared_ws, "Team key", "value-2"),
    )
    .await
    .unwrap()
    .id;
    store::share(&mut tx, alice.scope, team, bob.scope.user_id)
        .await
        .unwrap();
    tx.commit().await.unwrap();

    let mut tx = db.scoped(bob.scope).await.unwrap();
    let listed = store::list(&mut tx, None).await.unwrap();
    assert_eq!(listed.iter().map(|m| m.id).collect::<Vec<_>>(), vec![team]);
    assert!(
        store::reveal(&mut tx, &env, bob.scope, team, "x")
            .await
            .unwrap()
            .contains("value-2")
    );
    // Read-only: Bob cannot modify, re-share or delete.
    assert!(
        store::update_meta(
            &mut tx,
            bob.scope,
            team,
            MetaUpdate {
                name: Some("mine".into()),
                ..Default::default()
            }
        )
        .await
        .is_err()
    );
    assert!(store::delete(&mut tx, bob.scope, team).await.is_err());
    tx.rollback().await.unwrap();

    // Bob copies it; Alice sees it in the item's history, Bob sees only his own accesses.
    let mut tx = db.scoped(bob.scope).await.unwrap();
    store::reveal(&mut tx, &env, bob.scope, team, "user.copy")
        .await
        .unwrap();
    let as_bob = bragnan_vault::items::get(&mut tx, team).await.unwrap();
    assert!(as_bob.shared_with_me);
    let mine = bragnan_vault::items::history(&mut tx, team).await.unwrap();
    assert!(mine.iter().all(|h| h.reason.as_deref() == Some("user.copy")));
    tx.commit().await.unwrap();
    let mut tx = db.scoped(alice.scope).await.unwrap();
    let history = bragnan_vault::items::history(&mut tx, team).await.unwrap();
    assert!(history.iter().any(|h| h.action == "vault.reveal"
        && h.reason.as_deref() == Some("user.copy")
        && h.actor_name.is_some()));
    assert!(history.iter().any(|h| h.action == "vault.create"));
    tx.commit().await.unwrap();

    // Revoking the share removes access.
    let mut tx = db.scoped(alice.scope).await.unwrap();
    store::unshare(&mut tx, alice.scope, team, bob.scope.user_id)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let mut tx = db.scoped(bob.scope).await.unwrap();
    assert!(store::list(&mut tx, None).await.unwrap().is_empty());
}

#[tokio::test]
async fn validation_refuses_secrets_in_clear_metadata_and_bad_fields() {
    let db = fresh_db().await;
    let env = envelope();
    let alice = seed_user(&db, Uuid::now_v7(), "alice@example.test").await;
    let mut tx = db.scoped(alice.scope).await.unwrap();

    let mut s = new_secret(alice.ws, "Key", "v");
    s.metadata = serde_json::json!({ "password": "oops" });
    assert_eq!(
        store::create(&mut tx, &env, alice.scope, s)
            .await
            .unwrap_err()
            .fields[0]
            .code,
        "contains_secret"
    );

    let mut s = new_secret(alice.ws, "Key", "v");
    s.fields = Zeroizing::new("\"just a string\"".into());
    assert!(store::create(&mut tx, &env, alice.scope, s).await.is_err());

    let s = new_secret(alice.ws, "   ", "v");
    assert!(store::create(&mut tx, &env, alice.scope, s).await.is_err());

    // Expired secrets cannot be revealed.
    let mut s = new_secret(alice.ws, "Old", "v");
    s.expires_at = Some(time::OffsetDateTime::now_utc() - time::Duration::hours(1));
    let id = store::create(&mut tx, &env, alice.scope, s).await.unwrap().id;
    assert!(store::reveal(&mut tx, &env, alice.scope, id, "x").await.is_err());
}

#[tokio::test]
async fn rotation_rewraps_every_secret_to_the_new_key() {
    let db = fresh_db().await;
    let alice = seed_user(&db, Uuid::now_v7(), "alice@example.test").await;
    let old = envelope();
    let mut tx = db.scoped(alice.scope).await.unwrap();
    let mut ids = Vec::new();
    for i in 0..3 {
        ids.push(
            store::create(
                &mut tx,
                &old,
                alice.scope,
                new_secret(alice.ws, &format!("K{i}"), &format!("v{i}")),
            )
            .await
            .unwrap()
            .id,
        );
    }
    tx.commit().await.unwrap();

    let ring = format!(
        "v1:{}\nv2:{}",
        STANDARD.encode([42u8; 32]),
        STANDARD.encode([7u8; 32])
    );
    let rotated = Envelope::new(Arc::new(Keyring::parse(&ring).unwrap()));
    assert_eq!(
        bragnan_vault::rewrap::rewrap_batch(&db, &rotated).await.unwrap(),
        3
    );
    assert_eq!(
        bragnan_vault::rewrap::rewrap_batch(&db, &rotated).await.unwrap(),
        0
    );
    assert_eq!(bragnan_vault::rewrap::status(&db).await.unwrap(), vec![(2, 3)]);

    // Only the new key is needed from now on.
    let only_new = Envelope::new(Arc::new(Keyring::from_key(2, [7u8; 32])));
    let mut tx = db.scoped(alice.scope).await.unwrap();
    for (i, id) in ids.iter().enumerate() {
        assert!(
            store::reveal(&mut tx, &only_new, alice.scope, *id, "x")
                .await
                .unwrap()
                .contains(&format!("v{i}"))
        );
    }
}
