#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Integration tests: Row-Level Security isolates tenants, users and workspaces (ADR-0003).
//! Requires PostgreSQL (`make up`) and TEST_DATABASE_URL pointing at an owner role with CREATEDB.

use bragnan_db::{Db, Scope, sqlx, testing::fresh_db};
use uuid::Uuid;

struct Fixture {
    tenant: Uuid,
    user: Uuid,
    personal_ws: Uuid,
}

async fn seed_user(db: &Db, tenant: Uuid, email: &str) -> Fixture {
    let user = Uuid::now_v7();
    let ws = Uuid::now_v7();
    let pool = db.system();
    sqlx::query("INSERT INTO tenants (id, name) VALUES ($1, 't') ON CONFLICT DO NOTHING")
        .bind(tenant)
        .execute(pool)
        .await
        .expect("tenant");
    sqlx::query("INSERT INTO users (id, tenant_id, email, display_name) VALUES ($1, $2, $3, 'U')")
        .bind(user)
        .bind(tenant)
        .bind(email)
        .execute(pool)
        .await
        .expect("user");
    sqlx::query("INSERT INTO workspaces (id, tenant_id, kind, name, created_by) VALUES ($1, $2, 'personal', 'Personal', $3)")
        .bind(ws)
        .bind(tenant)
        .bind(user)
        .execute(pool)
        .await
        .expect("ws");
    sqlx::query(
        "INSERT INTO memberships (tenant_id, workspace_id, user_id, role) VALUES ($1, $2, $3, 'owner')",
    )
    .bind(tenant)
    .bind(ws)
    .bind(user)
    .execute(pool)
    .await
    .expect("membership");
    Fixture {
        tenant,
        user,
        personal_ws: ws,
    }
}

#[tokio::test]
async fn users_cannot_see_other_tenants_or_non_coworkers() {
    let db = fresh_db().await;
    let t1 = Uuid::now_v7();
    let t2 = Uuid::now_v7();
    let alice = seed_user(&db, t1, "alice@example.test").await;
    let bob = seed_user(&db, t1, "bob@example.test").await; // same tenant, no shared workspace
    let eve = seed_user(&db, t2, "eve@example.test").await; // other tenant

    let mut tx = db
        .scoped(Scope {
            tenant_id: alice.tenant,
            user_id: alice.user,
        })
        .await
        .expect("scoped");
    let visible: Vec<Uuid> = sqlx::query_scalar("SELECT id FROM users ORDER BY id")
        .fetch_all(&mut *tx)
        .await
        .expect("select users");
    assert_eq!(visible, vec![alice.user], "alice must only see herself");

    let ws: Vec<Uuid> = sqlx::query_scalar("SELECT id FROM workspaces")
        .fetch_all(&mut *tx)
        .await
        .expect("select ws");
    assert_eq!(ws, vec![alice.personal_ws]);

    let tenants: i64 = sqlx::query_scalar("SELECT count(*) FROM tenants")
        .fetch_one(&mut *tx)
        .await
        .expect("tenants");
    assert_eq!(tenants, 1);

    // Updating someone else silently affects zero rows.
    let updated = sqlx::query("UPDATE users SET display_name = 'pwned' WHERE id = $1")
        .bind(bob.user)
        .execute(&mut *tx)
        .await
        .expect("update");
    assert_eq!(updated.rows_affected(), 0);

    // Bootstrap tokens are owner-only.
    let err = sqlx::query("SELECT * FROM bootstrap_tokens")
        .fetch_all(&mut *tx)
        .await;
    assert!(err.is_err(), "bragnan_app must not read bootstrap tokens");
    tx.rollback().await.expect("rollback");

    // Writing into another tenant is rejected by WITH CHECK.
    let mut tx = db
        .scoped(Scope {
            tenant_id: alice.tenant,
            user_id: alice.user,
        })
        .await
        .expect("scoped");
    let res = sqlx::query(
        "INSERT INTO workspaces (id, tenant_id, kind, name, created_by) VALUES ($1, $2, 'team', 'x', $3)",
    )
    .bind(Uuid::now_v7())
    .bind(eve.tenant)
    .bind(alice.user)
    .execute(&mut *tx)
    .await;
    assert!(res.is_err(), "cross-tenant insert must be denied");
}

#[tokio::test]
async fn shared_workspace_exposes_only_coworkers() {
    let db = fresh_db().await;
    let t = Uuid::now_v7();
    let alice = seed_user(&db, t, "alice@example.test").await;
    let bob = seed_user(&db, t, "bob@example.test").await;
    let carol = seed_user(&db, t, "carol@example.test").await;

    // Alice creates a family workspace through RLS and adds Bob.
    let family = Uuid::now_v7();
    let mut tx = db
        .scoped(Scope {
            tenant_id: t,
            user_id: alice.user,
        })
        .await
        .expect("scoped");
    sqlx::query("INSERT INTO workspaces (id, tenant_id, kind, name, created_by) VALUES ($1, $2, 'family', 'Home', $3)")
        .bind(family)
        .bind(t)
        .bind(alice.user)
        .execute(&mut *tx)
        .await
        .expect("create family ws");
    // The creator is not yet a member: the first owner membership is inserted by the system path.
    tx.commit().await.expect("commit");
    sqlx::query(
        "INSERT INTO memberships (tenant_id, workspace_id, user_id, role) VALUES ($1, $2, $3, 'owner')",
    )
    .bind(t)
    .bind(family)
    .bind(alice.user)
    .execute(db.system())
    .await
    .expect("owner membership");

    let mut tx = db
        .scoped(Scope {
            tenant_id: t,
            user_id: alice.user,
        })
        .await
        .expect("scoped");
    sqlx::query(
        "INSERT INTO memberships (tenant_id, workspace_id, user_id, role) VALUES ($1, $2, $3, 'member')",
    )
    .bind(t)
    .bind(family)
    .bind(bob.user)
    .execute(&mut *tx)
    .await
    .expect("owner adds bob");
    tx.commit().await.expect("commit");

    // Bob (member) sees Alice but not Carol; he cannot add members.
    let mut tx = db
        .scoped(Scope {
            tenant_id: t,
            user_id: bob.user,
        })
        .await
        .expect("scoped");
    let mut visible: Vec<Uuid> = sqlx::query_scalar("SELECT id FROM users")
        .fetch_all(&mut *tx)
        .await
        .expect("users");
    visible.sort();
    let mut expected = vec![alice.user, bob.user];
    expected.sort();
    assert_eq!(visible, expected);
    assert!(!visible.contains(&carol.user));
    let res = sqlx::query(
        "INSERT INTO memberships (tenant_id, workspace_id, user_id, role) VALUES ($1, $2, $3, 'member')",
    )
    .bind(t)
    .bind(family)
    .bind(carol.user)
    .execute(&mut *tx)
    .await;
    assert!(res.is_err(), "members cannot invite");
}

#[tokio::test]
async fn missing_identity_denies_everything() {
    let db = fresh_db().await;
    let t = Uuid::now_v7();
    seed_user(&db, t, "alice@example.test").await;
    let mut tx = db.system().begin().await.expect("begin");
    sqlx::query("SET LOCAL ROLE bragnan_app")
        .execute(&mut *tx)
        .await
        .expect("role");
    let n: i64 = sqlx::query_scalar("SELECT count(*) FROM users")
        .fetch_one(&mut *tx)
        .await
        .expect("count");
    assert_eq!(n, 0, "no identity set => no rows");
}

#[tokio::test]
async fn users_cannot_grant_themselves_privileges() {
    let db = fresh_db().await;
    let f = seed_user(&db, Uuid::now_v7(), "mallory@example.test").await;
    let (tenant, user) = (f.tenant, f.user);
    let scope = Scope {
        tenant_id: tenant,
        user_id: user,
    };
    let mut tx = db.scoped(scope).await.unwrap();
    let err = sqlx::query("UPDATE users SET is_instance_admin = true WHERE id = $1")
        .bind(user)
        .execute(&mut *tx)
        .await
        .unwrap_err();
    assert!(err.to_string().contains("permission denied"), "{err}");
    drop(tx);
    let mut tx = db.scoped(scope).await.unwrap();
    let ok = sqlx::query("UPDATE users SET display_name = 'Ada L.' WHERE id = $1")
        .bind(user)
        .execute(&mut *tx)
        .await
        .unwrap();
    assert_eq!(ok.rows_affected(), 1);
}
