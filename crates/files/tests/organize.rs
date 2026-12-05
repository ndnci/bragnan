#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Auto-organize rules against a real database: opt-in moves and suggestions on new top-level
//! files, duplicates kept as suggestions, name clashes, accept, dismiss, undo, preview, running a
//! rule on existing files, roles and tenant isolation.

use std::path::PathBuf;
use std::sync::Arc;

use bragnan_core::error::ErrorKind;
use bragnan_db::testing::fresh_db;
use bragnan_db::{Db, Scope, sqlx};
use bragnan_files::organize::{self, ActionQuery, Mode, RuleInput, Status};
use bragnan_files::{self as files, Limits, Stores, Upload};
use bragnan_storage::stage::stage_bytes;
use bragnan_vault::{Envelope, Keyring};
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

fn stores() -> Arc<Stores> {
    Stores::new(
        Envelope::new(Arc::new(Keyring::from_key(1, [7u8; 32]))),
        scratch(),
    )
}

fn rule(name: &str, target: Uuid) -> RuleInput {
    RuleInput {
        name: name.into(),
        enabled: true,
        target_folder_id: target,
        ..Default::default()
    }
}

async fn actions(db: &Db, scope: Scope, status: Option<Status>) -> Vec<organize::Action> {
    let mut tx = db.scoped(scope).await.unwrap();
    organize::list_actions(
        &mut tx,
        &ActionQuery {
            workspace_id: None,
            status,
        },
    )
    .await
    .unwrap()
}

#[tokio::test]
async fn rules_move_suggest_dedupe_and_undo() {
    let db = fresh_db().await;
    let stores = stores();
    let (me, _ws) = seed(&db, None).await;

    let mut tx = db.scoped(me).await.unwrap();
    let invoices = files::create_folder(&mut tx, None, None, "Invoices")
        .await
        .unwrap();
    let photos = files::create_folder(&mut tx, None, None, "Photos").await.unwrap();
    // Nothing happens without a rule.
    tx.commit().await.unwrap();
    let plain = upload(
        &db,
        &stores,
        me,
        named("Invoice January.pdf"),
        b"%PDF-1.4 jan",
        NO_SCAN,
    )
    .await
    .unwrap();
    assert_eq!(plain.folder_id, None);
    assert!(actions(&db, me, None).await.is_empty());

    // Validation: a rule needs a condition and a folder of its workspace.
    let mut tx = db.scoped(me).await.unwrap();
    assert!(
        organize::create_rule(&mut tx, &rule("Empty", invoices.id))
            .await
            .is_err()
    );
    assert!(
        organize::create_rule(
            &mut tx,
            &RuleInput {
                extensions: vec!["pdf".into()],
                ..rule("Bad", Uuid::now_v7())
            }
        )
        .await
        .is_err()
    );
    let by_name = organize::create_rule(
        &mut tx,
        &RuleInput {
            mode: Mode::Move,
            name_contains: Some("invoice".into()),
            extensions: vec![".PDF".into()],
            add_tags: vec!["Finance".into()],
            ..rule("Invoices", invoices.id)
        },
    )
    .await
    .unwrap();
    assert_eq!(by_name.extensions, vec!["pdf"]);
    assert_eq!(by_name.add_tags, vec!["finance"]);
    let images = organize::create_rule(
        &mut tx,
        &RuleInput {
            mime_prefix: Some("image/".into()),
            ..rule("Photos", photos.id)
        },
    )
    .await
    .unwrap();
    assert_eq!(images.mode, Mode::Suggest);
    assert!(images.position > by_name.position);
    // The preview shows what a rule would sort among the files already there.
    let p = organize::preview(
        &mut tx,
        &RuleInput {
            extensions: vec!["pdf".into()],
            ..rule("Draft", invoices.id)
        },
    )
    .await
    .unwrap();
    assert_eq!(p.total, 1);
    assert_eq!(p.files[0].file_id, plain.id);
    tx.commit().await.unwrap();

    // A move rule moves at once and tags; a suggest rule only suggests; others are left alone.
    let feb = upload(
        &db,
        &stores,
        me,
        named("Invoice February.pdf"),
        b"%PDF-1.4 feb",
        NO_SCAN,
    )
    .await
    .unwrap();
    assert_eq!(feb.folder_id, Some(invoices.id));
    assert_eq!(feb.tags, vec!["finance"]);
    let beach = upload(&db, &stores, me, named("beach.png"), PNG, NO_SCAN)
        .await
        .unwrap();
    assert_eq!(beach.folder_id, None);
    let notes = upload(&db, &stores, me, named("notes.txt"), b"hello", NO_SCAN)
        .await
        .unwrap();
    assert_eq!(notes.folder_id, None);
    // A file someone put in a folder stays there.
    let placed = upload(
        &db,
        &stores,
        me,
        Upload {
            folder_id: Some(invoices.id),
            ..named("Invoice placed.png")
        },
        PNG,
        NO_SCAN,
    )
    .await
    .unwrap();
    assert_eq!(placed.folder_id, Some(invoices.id));

    let open = actions(&db, me, Some(Status::Suggested)).await;
    assert_eq!(open.len(), 1);
    assert_eq!(open[0].file_id, beach.id);
    assert_eq!(open[0].to_folder_name, "Photos");
    let applied = actions(&db, me, Some(Status::Applied)).await;
    assert_eq!(applied.len(), 1);
    assert_eq!(applied[0].file_id, feb.id);
    assert_eq!(applied[0].rule_name, "Invoices");

    // Accept the suggestion; it cannot be decided twice.
    let mut tx = db.scoped(me).await.unwrap();
    let a = organize::accept(&mut tx, open[0].id).await.unwrap();
    assert_eq!(a.status, Status::Applied);
    assert_eq!(
        files::get(&mut tx, beach.id).await.unwrap().folder_id,
        Some(photos.id)
    );
    let again = organize::dismiss(&mut tx, open[0].id).await.unwrap_err();
    assert_eq!(again.kind, ErrorKind::Conflict);

    // Undo puts the file back without the tags the move added.
    let u = organize::undo(&mut tx, applied[0].id).await.unwrap();
    assert_eq!(u.status, Status::Undone);
    let back = files::get(&mut tx, feb.id).await.unwrap();
    assert_eq!(back.folder_id, None);
    assert!(back.tags.is_empty());
    // Running the rule on existing files moves January, not February (its move was undone).
    let run = organize::run_rule(&mut tx, by_name.id).await.unwrap();
    assert_eq!((run.moved, run.suggested), (1, 0));
    assert_eq!(
        files::get(&mut tx, plain.id).await.unwrap().folder_id,
        Some(invoices.id)
    );
    assert_eq!(files::get(&mut tx, feb.id).await.unwrap().folder_id, None);
    tx.commit().await.unwrap();

    // The same content already in the target folder: only a suggestion, naming the copy.
    let copy = upload(
        &db,
        &stores,
        me,
        named("Invoice January copy.pdf"),
        b"%PDF-1.4 jan",
        NO_SCAN,
    )
    .await
    .unwrap();
    assert_eq!(copy.folder_id, None);
    let open = actions(&db, me, Some(Status::Suggested)).await;
    assert_eq!(open.len(), 1);
    assert_eq!(open[0].duplicate_of, Some(plain.id));
    assert_eq!(open[0].duplicate_name.as_deref(), Some("Invoice January.pdf"));
    let mut tx = db.scoped(me).await.unwrap();
    organize::dismiss(&mut tx, open[0].id).await.unwrap();
    // A dismissed suggestion does not come back when the rule runs again.
    let run = organize::run_rule(&mut tx, by_name.id).await.unwrap();
    assert_eq!((run.moved, run.suggested), (0, 0));
    tx.commit().await.unwrap();

    // A name clash in the target folder numbers the name; undo restores it.
    let clash = upload(
        &db,
        &stores,
        me,
        named("Invoice placed.pdf"),
        b"%PDF-1.4 other",
        NO_SCAN,
    )
    .await
    .unwrap();
    // "Invoice placed.png" is a different name: no clash.
    assert_eq!(clash.name, "Invoice placed.pdf");
    let mut tx = db.scoped(me).await.unwrap();
    files::update(
        &mut tx,
        placed.id,
        &files::Patch {
            name: Some("Invoice March.pdf".into()),
            ..Default::default()
        },
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();
    let march = upload(
        &db,
        &stores,
        me,
        named("Invoice March.pdf"),
        b"%PDF-1.4 mar",
        NO_SCAN,
    )
    .await
    .unwrap();
    assert_eq!(march.folder_id, Some(invoices.id));
    assert_eq!(march.name, "Invoice March (2).pdf");
    let moved = actions(&db, me, Some(Status::Applied)).await;
    let m = moved.iter().find(|a| a.file_id == march.id).unwrap();
    assert_eq!(m.new_name.as_deref(), Some("Invoice March (2).pdf"));
    let mut tx = db.scoped(me).await.unwrap();
    organize::undo(&mut tx, m.id).await.unwrap();
    let back = files::get(&mut tx, march.id).await.unwrap();
    assert_eq!((back.folder_id, back.name.as_str()), (None, "Invoice March.pdf"));
    // A file moved by hand since cannot be undone blindly.
    let c = actions(&db, me, Some(Status::Applied))
        .await
        .into_iter()
        .find(|a| a.file_id == clash.id)
        .unwrap();
    files::update(
        &mut tx,
        clash.id,
        &files::Patch {
            folder_id: Some(Some(photos.id)),
            ..Default::default()
        },
    )
    .await
    .unwrap();
    assert_eq!(
        organize::undo(&mut tx, c.id).await.unwrap_err().kind,
        ErrorKind::Conflict
    );

    // Disabled rules do nothing; deleting a rule keeps the history.
    organize::update_rule(
        &mut tx,
        images.id,
        &RuleInput {
            enabled: false,
            mime_prefix: Some("image/".into()),
            ..rule("Photos", photos.id)
        },
    )
    .await
    .unwrap();
    organize::delete_rule(&mut tx, by_name.id).await.unwrap();
    tx.commit().await.unwrap();
    let later = upload(
        &db,
        &stores,
        me,
        named("sunset.png"),
        b"\x89PNG\r\n\x1a\nsunset",
        NO_SCAN,
    )
    .await
    .unwrap();
    assert_eq!(later.folder_id, None);
    assert!(actions(&db, me, Some(Status::Suggested)).await.is_empty());
    let history = actions(&db, me, None).await;
    assert!(
        history
            .iter()
            .any(|a| a.rule_id.is_none() && a.rule_name == "Invoices")
    );
}

#[tokio::test]
async fn rules_follow_roles_and_tenants() {
    let db = fresh_db().await;
    let (owner, ws) = seed(&db, None).await;
    let (viewer, _) = seed(&db, Some(owner.tenant_id)).await;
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
    let mut tx = db.scoped(owner).await.unwrap();
    let docs = files::create_folder(&mut tx, None, None, "Docs").await.unwrap();
    let r = organize::create_rule(
        &mut tx,
        &RuleInput {
            extensions: vec!["txt".into()],
            ..rule("Text", docs.id)
        },
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();

    // A viewer sees the rules but cannot write or run them.
    let mut tx = db.scoped(viewer).await.unwrap();
    assert_eq!(organize::list_rules(&mut tx, Some(ws)).await.unwrap().len(), 1);
    let input = RuleInput {
        workspace_id: Some(ws),
        extensions: vec!["txt".into()],
        ..rule("Mine", docs.id)
    };
    assert_eq!(
        organize::create_rule(&mut tx, &input).await.unwrap_err().kind,
        ErrorKind::Validation
    );
    assert_eq!(
        organize::run_rule(&mut tx, r.id).await.unwrap_err().kind,
        ErrorKind::Forbidden
    );
    assert_eq!(
        organize::delete_rule(&mut tx, r.id).await.unwrap_err().kind,
        ErrorKind::Forbidden
    );
    drop(tx);

    // Another tenant sees nothing.
    let mut tx = db.scoped(stranger).await.unwrap();
    assert_eq!(
        organize::list_rules(&mut tx, Some(ws)).await.unwrap_err().kind,
        ErrorKind::NotFound
    );
    assert_eq!(
        organize::get_rule(&mut tx, r.id).await.unwrap_err().kind,
        ErrorKind::NotFound
    );
}
