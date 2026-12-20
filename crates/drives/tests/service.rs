//! Drives against a real database: a drive is its owner's only (other people of the instance and
//! of other instances never see it, row-level security), credentials are sealed, an
//! administrator shares their own drive with chosen workspaces (read only, or also writing), a
//! person who is not an administrator cannot share, and copies into Bragnan's files are counted
//! against the quota and scanned.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::Arc;

use bragnan_core::config::DriveApis;
use bragnan_core::error::ErrorKind;
use bragnan_db::testing::fresh_db;
use bragnan_db::{Db, Scope, sqlx};
use bragnan_drives::service::Service;
use bragnan_drives::store::{self, NewWebDav, Share};
use bragnan_drives::testing;
use bragnan_files::{Limits, ScanStatus, Stores, Upload};
use bragnan_vault::{Envelope, Keyring};
use futures_util::StreamExt;
use uuid::Uuid;

struct World {
    db: Db,
    env: Envelope,
    service: Arc<Service>,
    stores: Arc<Stores>,
    /// Instance administrator.
    admin: Scope,
    /// A member of the team workspace.
    member: Scope,
    /// Same instance, not in the team.
    outsider: Scope,
    /// Another instance.
    stranger: Scope,
    team: Uuid,
    /// A shared workspace the administrator is not in.
    other_team: Uuid,
}

async fn user(db: &Db, tenant: Uuid, name: &str, admin: bool) -> Scope {
    let id = Uuid::now_v7();
    let pool = db.system();
    sqlx::query("INSERT INTO tenants (id, name) VALUES ($1, 't') ON CONFLICT DO NOTHING")
        .bind(tenant)
        .execute(pool)
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO users (id, tenant_id, email, display_name, role_id)
         VALUES ($1, $2, $3, $4, provided_role($2, CASE WHEN $5 THEN 'owner' ELSE 'member' END))",
    )
    .bind(id)
    .bind(tenant)
    .bind(format!("{id}@example.test"))
    .bind(name)
    .bind(admin)
    .execute(pool)
    .await
    .unwrap();
    let ws = workspace(db, tenant, id, "personal").await;
    let _ = ws;
    Scope {
        tenant_id: tenant,
        user_id: id,
    }
}

async fn workspace(db: &Db, tenant: Uuid, owner: Uuid, kind: &str) -> Uuid {
    let ws = Uuid::now_v7();
    sqlx::query(
        "INSERT INTO workspaces (id, tenant_id, kind, name, created_by) VALUES ($1, $2, $4::workspace_kind, 'W', $3)",
    )
    .bind(ws)
    .bind(tenant)
    .bind(owner)
    .bind(kind)
    .execute(db.system())
    .await
    .unwrap();
    join(db, tenant, ws, owner, "owner").await;
    ws
}

async fn join(db: &Db, tenant: Uuid, ws: Uuid, user: Uuid, role: &str) {
    sqlx::query(
        "INSERT INTO memberships (tenant_id, workspace_id, user_id, role) VALUES ($1, $2, $3, $4::member_role)",
    )
    .bind(tenant)
    .bind(ws)
    .bind(user)
    .bind(role)
    .execute(db.system())
    .await
    .unwrap();
}

async fn world() -> World {
    let db = fresh_db().await;
    let tenant = Uuid::now_v7();
    let admin = user(&db, tenant, "Ada", true).await;
    let member = user(&db, tenant, "Bob", false).await;
    let outsider = user(&db, tenant, "Cy", false).await;
    let stranger = user(&db, Uuid::now_v7(), "Dee", true).await;
    let team = workspace(&db, tenant, admin.user_id, "team").await;
    join(&db, tenant, team, member.user_id, "member").await;
    let other_team = workspace(&db, tenant, outsider.user_id, "team").await;
    let env = Envelope::new(Arc::new(Keyring::from_key(1, [7u8; 32])));
    let dir = std::env::temp_dir().join(format!("bragnan-drives-{}", Uuid::now_v7()));
    let stores = Stores::new(env.clone(), dir.clone());
    let service = Arc::new(Service {
        env: env.clone(),
        clients: bragnan_oauth::Clients::default(),
        apis: DriveApis::default(),
        staging: dir.join("tmp"),
        max_bytes: 1024 * 1024,
    });
    World {
        db,
        env,
        service,
        stores,
        admin,
        member,
        outsider,
        stranger,
        team,
        other_team,
    }
}

fn webdav(url: &str, private: bool) -> NewWebDav {
    NewWebDav {
        label: "Home cloud".into(),
        url: url.into(),
        username: "ada".into(),
        password: "a-very-secret-password".into(),
        allow_private: private,
    }
}

async fn add_webdav(
    w: &World,
    scope: Scope,
    n: &NewWebDav,
    admin: bool,
) -> Result<store::Drive, bragnan_core::Error> {
    let url = store::check_webdav(n, admin)?;
    let mut tx = w.db.scoped(scope).await?;
    let d = store::create_webdav(&mut tx, &w.env, scope, Uuid::now_v7(), n, &url).await?;
    tx.commit().await.unwrap();
    Ok(d)
}

async fn visible(w: &World, scope: Scope) -> Vec<Uuid> {
    let mut tx = w.db.scoped(scope).await.unwrap();
    let all = store::list(&mut tx).await.unwrap();
    tx.commit().await.unwrap();
    all.into_iter().map(|d| d.id).collect()
}

async fn set_shares(
    w: &World,
    scope: Scope,
    admin: bool,
    drive: Uuid,
    shares: &[Share],
) -> Result<Vec<Share>, bragnan_core::Error> {
    let mut tx = w.db.scoped(scope).await.unwrap();
    let r = store::set_shares(&mut tx, scope, admin, drive, shares).await;
    if r.is_ok() {
        tx.commit().await.unwrap();
    }
    r
}

fn share(ws: Uuid, can_write: bool) -> Share {
    Share {
        workspace_id: ws,
        workspace_name: String::new(),
        can_write,
    }
}

#[tokio::test]
async fn a_drive_is_its_owners_alone() {
    let w = world().await;
    let server = testing::webdav("ada", "a-very-secret-password").await;
    server.tree.put("Docs/plan.txt", b"plan");

    let d = add_webdav(&w, w.admin, &webdav(&server.url, true), true)
        .await
        .unwrap();
    assert_eq!(d.access, "owner");
    assert_eq!(d.key_hint.as_deref(), Some("ada"));
    // The password is sealed: nowhere in the row in clear.
    let (cfg, ct): (serde_json::Value, Vec<u8>) =
        sqlx::query_as("SELECT config, ciphertext FROM drives WHERE id = $1")
            .bind(d.id)
            .fetch_one(w.db.system())
            .await
            .unwrap();
    assert!(!cfg.to_string().contains("secret"));
    assert!(!String::from_utf8_lossy(&ct).contains("a-very-secret-password"));

    let l = w.service.list(&w.db, w.admin, d.id, "Docs").await.unwrap();
    assert_eq!(l.entries[0].name, "plan.txt");

    // Nobody else sees it, nor uses it: same instance or another one.
    for other in [w.member, w.outsider, w.stranger] {
        assert!(visible(&w, other).await.is_empty());
        let e = w.service.list(&w.db, other, d.id, "").await.err().unwrap();
        assert_eq!(e.kind, ErrorKind::NotFound);
        let e = w
            .service
            .download(&w.db, other, d.id, "Docs/plan.txt")
            .await
            .err()
            .unwrap();
        assert_eq!(e.kind, ErrorKind::NotFound);
        let mut tx = w.db.scoped(other).await.unwrap();
        assert_eq!(
            store::rename(&mut tx, d.id, "Mine").await.err().unwrap().kind,
            ErrorKind::NotFound
        );
        assert_eq!(
            store::delete(&mut tx, other, d.id).await.err().unwrap().kind,
            ErrorKind::NotFound
        );
        // Not even its share rows.
        let n: i64 = sqlx::query_scalar("SELECT count(*) FROM drives")
            .fetch_one(&mut *tx)
            .await
            .unwrap();
        assert_eq!(n, 0);
    }

    // A person who is not an administrator may not reach a private network…
    let e = store::check_webdav(&webdav(&server.url, true), false)
        .err()
        .unwrap();
    assert_eq!(e.fields[0].code, "admin_only");
    let own = add_webdav(&w, w.member, &webdav(&server.url, false), false)
        .await
        .unwrap();
    // …so a loopback address is refused by the egress guard.
    let e = w.service.list(&w.db, w.member, own.id, "").await.err().unwrap();
    assert_eq!(e.fields[0].code, "not_allowed");
    // And the administrator does not see the member's drive either.
    assert_eq!(visible(&w, w.admin).await, [d.id]);

    // Removing it removes it.
    assert!(!w.service.remove(&w.db, w.admin, d.id).await.unwrap());
    assert!(visible(&w, w.admin).await.is_empty());
}

#[tokio::test]
async fn administrators_share_their_drives_with_chosen_workspaces() {
    let w = world().await;
    let server = testing::webdav("ada", "a-very-secret-password").await;
    server.tree.put("Docs/plan.txt", b"the plan");
    let d = add_webdav(&w, w.admin, &webdav(&server.url, true), true)
        .await
        .unwrap();

    // Not with a personal workspace, nor one the administrator is not in.
    let e = set_shares(&w, w.admin, true, d.id, &[share(w.other_team, false)])
        .await
        .err()
        .unwrap();
    assert_eq!(e.fields[0].code, "invalid");
    // Read only with the team.
    let s = set_shares(&w, w.admin, true, d.id, &[share(w.team, false)])
        .await
        .unwrap();
    assert_eq!(s.len(), 1);

    // The member sees it, read only; the outsider and the stranger still do not.
    let mut tx = w.db.scoped(w.member).await.unwrap();
    let seen = store::get(&mut tx, d.id).await.unwrap();
    tx.commit().await.unwrap();
    assert_eq!(
        (seen.access.as_str(), seen.owner_name.as_deref()),
        ("read", Some("Ada"))
    );
    assert_eq!(
        seen.shares, 0,
        "who else it is shared with is the owner's business"
    );
    assert!(visible(&w, w.outsider).await.is_empty());
    assert!(visible(&w, w.stranger).await.is_empty());

    let l = w.service.list(&w.db, w.member, d.id, "Docs").await.unwrap();
    assert_eq!(l.entries.len(), 1);
    let mut dl = w
        .service
        .download(&w.db, w.member, d.id, "Docs/plan.txt")
        .await
        .unwrap();
    let mut bytes = Vec::new();
    while let Some(c) = dl.body.next().await {
        bytes.extend_from_slice(&c.unwrap());
    }
    assert_eq!(bytes, b"the plan");
    for e in [
        w.service
            .delete(&w.db, w.member, d.id, "Docs/plan.txt")
            .await
            .err()
            .unwrap(),
        w.service
            .rename(&w.db, w.member, d.id, "Docs/plan.txt", "x.txt")
            .await
            .err()
            .unwrap(),
    ] {
        assert_eq!(e.kind, ErrorKind::Forbidden);
    }
    assert!(server.tree.exists("Docs/plan.txt"));
    // The member changes neither the drive nor its shares.
    let mut tx = w.db.scoped(w.member).await.unwrap();
    assert_eq!(
        store::rename(&mut tx, d.id, "Mine").await.err().unwrap().kind,
        ErrorKind::Forbidden
    );
    assert_eq!(
        store::shares(&mut tx, d.id).await.err().unwrap().kind,
        ErrorKind::Forbidden
    );
    tx.commit().await.unwrap();
    let e = set_shares(&w, w.member, false, d.id, &[]).await.err().unwrap();
    assert_eq!(e.kind, ErrorKind::Forbidden);

    // Writing too, then: the member renames there.
    set_shares(&w, w.admin, true, d.id, &[share(w.team, true)])
        .await
        .unwrap();
    let e = w
        .service
        .rename(&w.db, w.member, d.id, "Docs/plan.txt", "plan v2.txt")
        .await
        .unwrap();
    assert_eq!(e.id, "Docs/plan v2.txt");
    // Recorded under the member's name, like every change.
    let renamed: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM audit_log WHERE action = 'drive.item.renamed' AND actor_id = $1 AND target_id = $2",
    )
    .bind(w.member.user_id)
    .bind(d.id.to_string())
    .fetch_one(w.db.system())
    .await
    .unwrap();
    assert_eq!(renamed, 1);

    // Stopping the share hides it again.
    set_shares(&w, w.admin, true, d.id, &[]).await.unwrap();
    assert!(visible(&w, w.member).await.is_empty());
}

#[tokio::test]
async fn only_administrators_share_and_only_their_own_drives() {
    let w = world().await;
    let server = testing::webdav("ada", "a-very-secret-password").await;
    let mine = add_webdav(&w, w.member, &webdav(&server.url, false), false)
        .await
        .unwrap();
    // The API says no…
    let e = set_shares(&w, w.member, false, mine.id, &[share(w.team, false)])
        .await
        .err()
        .unwrap();
    assert_eq!(e.kind, ErrorKind::Forbidden);
    // …and so does the database, whatever the code would do.
    let mut tx = w.db.scoped(w.member).await.unwrap();
    let r = sqlx::query(
        "INSERT INTO drive_shares (drive_id, workspace_id, tenant_id, owner_id) VALUES ($1, $2, app_tenant(), app_user())",
    )
    .bind(mine.id)
    .bind(w.team)
    .execute(&mut *tx)
    .await;
    assert!(r.is_err(), "a member must not share");
    drop(tx);
    // An administrator cannot share somebody else's drive.
    let mut tx = w.db.scoped(w.admin).await.unwrap();
    let r = sqlx::query(
        "INSERT INTO drive_shares (drive_id, workspace_id, tenant_id, owner_id) VALUES ($1, $2, app_tenant(), app_user())",
    )
    .bind(mine.id)
    .bind(w.team)
    .execute(&mut *tx)
    .await;
    assert!(r.is_err(), "nobody shares another person's drive");
    drop(tx);
    assert!(visible(&w, w.admin).await.is_empty());
}

#[tokio::test]
async fn copies_into_files_are_counted_and_scanned_and_go_back() {
    let w = world().await;
    let server = testing::webdav("ada", "a-very-secret-password").await;
    server.tree.put("Docs/report.txt", b"quarterly report");
    let d = add_webdav(&w, w.admin, &webdav(&server.url, true), true)
        .await
        .unwrap();
    let scanning = Limits {
        default_quota: None,
        scanning: true,
    };
    let f = w
        .service
        .import(
            &w.db,
            &w.stores,
            w.admin,
            d.id,
            "Docs/report.txt",
            None,
            None,
            scanning,
        )
        .await
        .unwrap();
    assert_eq!(f.name, "report.txt");
    assert_eq!(f.size, 16);
    assert_eq!(f.scan_status, ScanStatus::Pending, "scanned like any upload");
    assert_eq!(f.provenance["source"], "drive");

    // The quota applies.
    let tight = Limits {
        default_quota: Some(20),
        scanning: false,
    };
    let e = w
        .service
        .import(
            &w.db,
            &w.stores,
            w.admin,
            d.id,
            "Docs/report.txt",
            None,
            None,
            tight,
        )
        .await
        .err()
        .unwrap();
    assert_eq!(e.kind, ErrorKind::PayloadTooLarge);

    // And back into the drive, next to the original.
    let staged = bragnan_storage::stage::stage_bytes(&w.stores.staging_dir(), b"draft")
        .await
        .unwrap();
    let up = Upload {
        name: "draft.md".into(),
        ..Upload::default()
    };
    let file = bragnan_files::store_upload(&w.db, &w.stores, w.admin, &up, &staged, scanning)
        .await
        .unwrap();
    staged.discard().await;
    let e = w
        .service
        .export(&w.db, &w.stores, w.admin, d.id, file.id, "Docs")
        .await
        .unwrap();
    assert_eq!(e.id, "Docs/draft.md");
    assert_eq!(server.tree.read("Docs/draft.md").as_deref(), Some(&b"draft"[..]));
    // Someone else's file cannot be sent there, nor into someone else's drive.
    let e = w
        .service
        .export(&w.db, &w.stores, w.outsider, d.id, file.id, "Docs")
        .await
        .err()
        .unwrap();
    assert_eq!(e.kind, ErrorKind::NotFound);
}
