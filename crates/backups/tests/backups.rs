#![allow(clippy::unwrap_used, clippy::expect_used)]
//! A member goes back to a backup: everything is as it was, and nobody else's data moves.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use base64::Engine;
use base64::engine::general_purpose::STANDARD as B64;
use bragnan_backups::tables::{ASIDE, Again, LEFT_OUT, Of, TABLES};
use bragnan_backups::{Backups, Reason, carry_out, delete, get, go_back, list, make_now, restores};
use bragnan_core::error::ErrorKind;
use bragnan_db::testing::fresh_db;
use bragnan_db::{Db, Scope, sqlx};
use bragnan_files::backends::Stores;
use bragnan_files::{self as files, Limits, Upload};
use bragnan_storage::stage::stage_bytes;
use bragnan_tasks::{Actor, Fields, NewTask};
use bragnan_vault::store::{NewSecret, SecretKind};
use bragnan_vault::{Envelope, Keyring};
use futures_util::StreamExt;
use serde_json::{Value, json};
use time::OffsetDateTime;
use uuid::Uuid;
use zeroize::Zeroizing;

struct World {
    x: Backups,
    ada: Scope,
    home: Uuid,
}

async fn member(db: &Db, tenant: Uuid, email: &str) -> (Scope, Uuid) {
    let (user, home) = (Uuid::now_v7(), Uuid::now_v7());
    let mut tx = db.system().begin().await.unwrap();
    for sql in [
        "INSERT INTO tenants (id, name) SELECT $1, 't' WHERE $2::uuid IS NOT NULL AND $3::uuid IS NOT NULL
         AND $4::text IS NOT NULL ON CONFLICT DO NOTHING",
        "INSERT INTO users (id, tenant_id, email, display_name, role_id)
         SELECT $2, $1, $4, 'Ada', provided_role($1, 'member') WHERE $3::uuid IS NOT NULL",
        "INSERT INTO workspaces (id, tenant_id, kind, name, created_by)
         SELECT $3, $1, 'personal', 'P', $2 WHERE $4::text IS NOT NULL",
        "INSERT INTO memberships (tenant_id, workspace_id, user_id, role)
         SELECT $1, $3, $2, 'owner' WHERE $4::text IS NOT NULL",
        "INSERT INTO agents (id, tenant_id, workspace_id, owner_user_id)
         SELECT gen_random_uuid(), $1, $3, $2 WHERE $4::text IS NOT NULL",
    ] {
        sqlx::query(sql)
            .bind(tenant)
            .bind(user)
            .bind(home)
            .bind(email)
            .execute(&mut *tx)
            .await
            .unwrap();
    }
    tx.commit().await.unwrap();
    let scope = Scope {
        tenant_id: tenant,
        user_id: user,
    };
    (scope, home)
}

async fn world() -> World {
    let db = fresh_db().await;
    let dir = std::env::temp_dir().join(format!("bragnan-backups-{}", Uuid::now_v7()));
    let env = Envelope::new(Arc::new(Keyring::from_key(1, [3u8; 32])));
    let (ada, home) = member(&db, Uuid::now_v7(), "ada@example.test").await;
    World {
        x: Backups {
            stores: Stores::new(env.clone(), dir),
            db,
            env,
        },
        ada,
        home,
    }
}

async fn file(x: &Backups, who: Scope, name: &str, bytes: &[u8]) -> Uuid {
    let staged = stage_bytes(&x.stores.staging_dir(), bytes).await.unwrap();
    let up = Upload {
        name: name.into(),
        ..Default::default()
    };
    let limits = Limits {
        default_quota: None,
        scanning: false,
    };
    let f = files::store_upload(&x.db, &x.stores, who, &up, &staged, limits)
        .await
        .unwrap();
    staged.discard().await;
    f.id
}

async fn read(x: &Backups, who: Scope, id: Uuid) -> Vec<u8> {
    let mut tx = x.db.scoped(who).await.unwrap();
    let d = files::download(&mut tx, id, None).await.unwrap();
    tx.commit().await.unwrap();
    let mut s = files::open(&x.stores, x.db.system(), &d).await.unwrap();
    let mut out = Vec::new();
    while let Some(c) = s.next().await {
        out.extend_from_slice(&c.unwrap());
    }
    out
}

async fn task(x: &Backups, who: Scope, title: &str) -> Uuid {
    let mut tx = x.db.scoped(who).await.unwrap();
    let t = bragnan_tasks::create(
        &mut tx,
        Actor::user(who.user_id),
        NewTask {
            workspace_id: None,
            title: title.into(),
            fields: Fields::default(),
            proposed: false,
        },
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();
    t.id
}

async fn secret(x: &Backups, who: Scope, home: Uuid, name: &str, value: &str) -> Uuid {
    let mut tx = x.db.scoped(who).await.unwrap();
    let s = bragnan_vault::store::create(
        &mut tx,
        &x.env,
        who,
        NewSecret {
            workspace_id: home,
            kind: SecretKind::ApiKey,
            name: name.into(),
            metadata: json!({}),
            tags: vec![],
            fields: Zeroizing::new(json!({ "value": value }).to_string()),
            expires_at: None,
            rotate_after: None,
        },
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();
    s.id
}

/// A conversation with a request that ended, its steps and what it told as it went.
async fn talk(db: &Db, who: Scope, home: Uuid, said: &str, private: bool) -> Uuid {
    let (talk, message, run, step) = (Uuid::now_v7(), Uuid::now_v7(), Uuid::now_v7(), Uuid::now_v7());
    let pool = db.system();
    sqlx::query(
        "INSERT INTO conversations (id, tenant_id, workspace_id, user_id, agent_id, title, private)
         SELECT $1, $2, $3, $4, a.id, $5, CASE WHEN $6 THEN 'blank' END FROM agents a WHERE a.owner_user_id = $4",
    )
    .bind(talk)
    .bind(who.tenant_id)
    .bind(home)
    .bind(who.user_id)
    .bind(said)
    .bind(private)
    .execute(pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO messages (id, tenant_id, conversation_id, user_id, role, content) VALUES ($1, $2, $3, $4, 'user', $5)",
    )
    .bind(message)
    .bind(who.tenant_id)
    .bind(talk)
    .bind(who.user_id)
    .bind(said)
    .execute(pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO runs (id, tenant_id, workspace_id, user_id, agent_id, conversation_id, input_message_id, trigger,
                           status, finished_at)
         SELECT $1, $2, $3, $4, a.id, $5, $6, 'user', 'succeeded', now() FROM agents a WHERE a.owner_user_id = $4",
    )
    .bind(run)
    .bind(who.tenant_id)
    .bind(home)
    .bind(who.user_id)
    .bind(talk)
    .bind(message)
    .execute(pool)
    .await
    .unwrap();
    sqlx::query("UPDATE messages SET run_id = $1 WHERE id = $2")
        .bind(run)
        .bind(message)
        .execute(pool)
        .await
        .unwrap();
    sqlx::query("INSERT INTO run_steps (id, tenant_id, run_id, kind, title, status) VALUES ($1, $2, $3, 'tool', 'Recall', 'succeeded')")
        .bind(step)
        .bind(who.tenant_id)
        .bind(run)
        .execute(pool)
        .await
        .unwrap();
    sqlx::query("INSERT INTO run_events (tenant_id, run_id, seq, type, step_id, payload) VALUES ($1, $2, 1, 'step.started', $3, '{}')")
        .bind(who.tenant_id)
        .bind(run)
        .bind(step)
        .execute(pool)
        .await
        .unwrap();
    talk
}

/// Everything of the tables a backup holds, whoever it is of; the seals aside, which are renewed.
async fn everything(db: &Db) -> BTreeMap<String, BTreeSet<String>> {
    let mut out = BTreeMap::new();
    for t in TABLES {
        let rows: Vec<Value> = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
            "SELECT to_jsonb(x) - ARRAY['key_version', 'wrapped_dek', 'ciphertext'] FROM {} x",
            t.name
        )))
        .fetch_all(db.system())
        .await
        .unwrap();
        out.insert(t.name.to_owned(), rows.iter().map(Value::to_string).collect());
    }
    out
}

/// Every table is in a backup or left out with its reason, once, and each comes after those it needs.
#[tokio::test]
async fn no_table_is_forgotten() {
    let db = fresh_db().await;
    let there: BTreeSet<String> = sqlx::query_scalar::<_, String>(
        "SELECT table_name::text FROM information_schema.tables
         WHERE table_schema = 'public' AND table_type = 'BASE TABLE' AND table_name <> '_sqlx_migrations'",
    )
    .fetch_all(db.system())
    .await
    .unwrap()
    .into_iter()
    .collect();
    let named: Vec<&str> = TABLES
        .iter()
        .map(|t| t.name)
        .chain(LEFT_OUT.iter().map(|(n, _)| *n))
        .collect();
    let said: BTreeSet<String> = named.iter().map(|n| (*n).to_owned()).collect();
    assert_eq!(named.len(), said.len(), "a table is named twice");
    assert_eq!(
        there, said,
        "a new table goes in `TABLES`, or in `LEFT_OUT` with the reason"
    );

    let place = |n: &str| TABLES.iter().position(|t| t.name == n);
    let links: Vec<(String, String)> = sqlx::query_as(
        "SELECT DISTINCT c.relname::text, r.relname::text FROM pg_constraint k
         JOIN pg_class c ON c.oid = k.conrelid JOIN pg_class r ON r.oid = k.confrelid
         JOIN pg_attribute a ON a.attrelid = k.conrelid AND a.attnum = k.conkey[array_length(k.conkey, 1)]
         WHERE k.contype = 'f' AND a.attnotnull AND c.oid <> r.oid",
    )
    .fetch_all(db.system())
    .await
    .unwrap();
    for (from, to) in links {
        if let (Some(a), Some(b)) = (place(&from), place(&to)) {
            assert!(b < a, "{from} needs {to}, which comes later");
        }
    }
    for t in TABLES {
        if let Of::Row(_, parent) = t.of {
            assert!(place(parent) < place(t.name), "{} before {parent}", t.name);
        }
    }
    assert!(TABLES.iter().any(|t| t.again == Again::Kept));

    // A name that only one row may have can pass from one row to another: those rows step aside. In these it
    // cannot: a row never changes it.
    let steady = [
        "app_secrets",
        "automation_scripts",
        "automation_sign_ins",
        "automations",
        "bank_accounts",
        "bank_lines",
        "calendar_accounts",
        "calendar_calendars",
        "calendar_events",
        "card_limits",
        "chunks",
        "contacts",
        "conversations",
        "data_pins",
        "data_rows",
        "data_tables",
        "file_versions",
        "habits",
        "health_days",
        "home_hubs",
        "homes",
        "pages",
        "packs",
        "page_values",
        "relations",
        "secrets",
        "subjects",
        "task_links",
        "task_lists",
        "topic_corrections",
        "transcripts",
    ];
    let named: Vec<String> = sqlx::query_scalar(
        "SELECT DISTINCT c.relname::text FROM pg_index i JOIN pg_class c ON c.oid = i.indrelid
         WHERE i.indisunique AND NOT i.indisprimary AND c.relnamespace = 'public'::regnamespace",
    )
    .fetch_all(db.system())
    .await
    .unwrap();
    let undecided: Vec<&str> = TABLES
        .iter()
        .filter(|t| t.again == Again::AsItWas && named.iter().any(|n| n == t.name))
        .filter(|t| ASIDE.iter().any(|(n, _)| *n == t.name) == steady.contains(&t.name))
        .map(|t| t.name)
        .collect();
    assert!(
        undecided.is_empty(),
        "{undecided:?}: can two rows exchange what only one may have? Say it in `ASIDE`, or here"
    );
}

#[tokio::test]
async fn going_back_puts_everything_as_it_was() {
    let w = world().await;
    let (x, ada) = (&w.x, w.ada);
    let (bob, bob_home) = member(&x.db, ada.tenant_id, "bob@example.test").await;
    task(x, bob, "Bob's task").await;
    talk(&x.db, bob, bob_home, "Bob's question", false).await;

    let kept = file(x, ada, "notes.md", b"# Notes").await;
    let gone = file(x, ada, "gone.txt", b"deleted since").await;
    let bread = task(x, ada, "Buy bread").await;
    let key = secret(x, ada, w.home, "Weather", "k-1").await;
    let question = talk(&x.db, ada, w.home, "What is the weather?", false).await;
    let whisper = talk(&x.db, ada, w.home, "A secret question", true).await;

    let backup = make_now(x, ada, Reason::BeforeImport).await.unwrap();
    let mut tx = x.db.scoped(ada).await.unwrap();
    let b = get(&mut tx, backup).await.unwrap();
    assert_eq!((b.status.as_str(), b.reason), ("ready", Reason::BeforeImport));
    assert_eq!(
        (
            b.counts.files,
            b.counts.tasks,
            b.counts.vault,
            b.counts.conversations
        ),
        (2, 1, 1, 1),
        "a private request is in no backup"
    );
    assert!(b.bytes > 0);
    tx.commit().await.unwrap();
    let before = everything(&x.db).await;

    // Things change: some are added, some are changed, some are deleted for good.
    let events: i64 = sqlx::query_scalar("SELECT count(*) FROM app_events")
        .fetch_one(x.db.system())
        .await
        .unwrap();
    task(x, ada, "Added since").await;
    talk(&x.db, ada, w.home, "Asked since", false).await;
    file(x, ada, "since.txt", b"since").await;
    let mut tx = x.db.scoped(ada).await.unwrap();
    bragnan_tasks::delete(&mut tx, Actor::user(ada.user_id), bread)
        .await
        .unwrap();
    bragnan_vault::store::delete(&mut tx, ada, key).await.unwrap();
    files::trash(&mut tx, gone).await.unwrap();
    files::delete_forever(&mut tx, gone).await.unwrap();
    sqlx::query("DELETE FROM conversations WHERE id = $1")
        .bind(question)
        .execute(&mut *tx)
        .await
        .unwrap();
    sqlx::query("UPDATE files SET name = 'renamed.md' WHERE id = $1")
        .bind(kept)
        .execute(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    // The storage is cleaned: the content that the backup needs stays.
    files::purge(
        x.db.system(),
        &x.stores,
        OffsetDateTime::now_utc() + time::Duration::days(60),
        30,
    )
    .await
    .unwrap();
    let mut tx = x.db.scoped(ada).await.unwrap();
    assert_eq!(get(&mut tx, backup).await.unwrap().held_bytes, 13);
    tx.commit().await.unwrap();

    let r = go_back(x, ada, backup).await.unwrap();
    assert_eq!(
        go_back(x, ada, backup).await.unwrap_err().kind,
        ErrorKind::Conflict,
        "one at a time"
    );
    carry_out(x, ada, r.id).await.unwrap();

    let after = everything(&x.db).await;
    for (table, rows) in &before {
        assert_eq!(rows, &after[table], "{table}");
    }
    assert_eq!(read(x, ada, gone).await, b"deleted since");
    let mut tx = x.db.scoped(ada).await.unwrap();
    let open = bragnan_vault::store::reveal(&mut tx, &x.env, ada, key, "test")
        .await
        .unwrap();
    assert!(open.contains("k-1"));
    let done = restores(&mut tx).await.unwrap().remove(0);
    assert_eq!(done.status, "done");
    assert_eq!((done.report["tasks"].back, done.report["tasks"].removed), (1, 1));
    assert_eq!(done.report["files"].changed, 1);
    assert_eq!(list(&mut tx).await.unwrap().len(), 2, "and one of the present");
    let there: i64 = sqlx::query_scalar("SELECT count(*) FROM conversations WHERE id = $1")
        .bind(whisper)
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    assert_eq!(there, 1, "a private request is left alone");
    tx.commit().await.unwrap();
    let now: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM app_events WHERE created_at > (SELECT created_at FROM member_restores LIMIT 1)",
    )
    .fetch_one(x.db.system())
    .await
    .unwrap();
    assert_eq!(now, 0, "going back starts no automation ({events} before)");

    // And back again, to what there was just before.
    let again = go_back(x, ada, done.before_id.unwrap()).await.unwrap();
    carry_out(x, ada, again.id).await.unwrap();
    let titles: Vec<String> = sqlx::query_scalar("SELECT title FROM tasks WHERE workspace_id = $1")
        .bind(w.home)
        .fetch_all(x.db.system())
        .await
        .unwrap();
    assert_eq!(titles, ["Added since"]);

    // Once deleted, a backup keeps nothing any more, and nobody reaches another's.
    assert_eq!(
        delete(x, bob, backup).await.unwrap_err().kind,
        ErrorKind::NotFound
    );
    for b in {
        let mut tx = x.db.scoped(ada).await.unwrap();
        list(&mut tx).await.unwrap()
    } {
        delete(x, ada, b.id).await.unwrap();
    }
    let left: i64 = sqlx::query_scalar("SELECT count(*) FROM member_backup_objects")
        .fetch_one(x.db.system())
        .await
        .unwrap();
    assert_eq!(left, 0);
}

/// The master key changes, and the old one is thrown away: a backup made before still opens.
#[tokio::test]
async fn a_backup_outlives_the_master_key() {
    let w = world().await;
    let key = secret(&w.x, w.ada, w.home, "Weather", "k-1").await;
    let backup = make_now(&w.x, w.ada, Reason::Asked).await.unwrap();
    let both = Envelope::new(Arc::new(
        Keyring::parse(&format!(
            "v1:{}\nv2:{}",
            B64.encode([3u8; 32]),
            B64.encode([4u8; 32])
        ))
        .unwrap(),
    ));
    while bragnan_vault::rewrap::rewrap_batch(&w.x.db, &both).await.unwrap() > 0 {}
    let x = Backups {
        env: Envelope::new(Arc::new(Keyring::from_key(2, [4u8; 32]))),
        ..w.x.clone()
    };
    let mut tx = x.db.scoped(w.ada).await.unwrap();
    bragnan_vault::store::delete(&mut tx, w.ada, key).await.unwrap();
    tx.commit().await.unwrap();
    let r = go_back(&x, w.ada, backup).await.unwrap();
    carry_out(&x, w.ada, r.id).await.unwrap();
    let mut tx = x.db.scoped(w.ada).await.unwrap();
    let open = bragnan_vault::store::reveal(&mut tx, &x.env, w.ada, key, "test")
        .await
        .unwrap();
    assert!(open.contains("k-1"));
}

/// While Bragnan works for the member, going back waits.
#[tokio::test]
async fn nothing_is_put_back_under_a_request() {
    let w = world().await;
    talk(&w.x.db, w.ada, w.home, "Hello", false).await;
    let backup = make_now(&w.x, w.ada, Reason::Asked).await.unwrap();
    sqlx::query("UPDATE runs SET status = 'running'")
        .execute(w.x.db.system())
        .await
        .unwrap();
    let e = go_back(&w.x, w.ada, backup).await.unwrap_err();
    assert_eq!(e.kind, ErrorKind::Conflict);
    assert!(e.message.contains("working"), "{}", e.message);
}

/// Two files exchanged their names, another model became the default one, their order changed: nothing is in
/// the way of what it was. What came of a password manager is linked to it again.
#[tokio::test]
async fn what_was_exchanged_goes_back() {
    let w = world().await;
    let (x, ada) = (&w.x, w.ada);
    let pool = x.db.system();
    let a = file(x, ada, "a.md", b"a").await;
    let b = file(x, ada, "b.md", b"b").await;
    let (one, two) = (Uuid::now_v7(), Uuid::now_v7());
    for (id, first) in [(one, true), (two, false)] {
        sqlx::query(
            "INSERT INTO model_providers (id, tenant_id, owner_user_id, kind, label, is_default, created_by)
             VALUES ($1, $2, $3, 'openai', 'P', $4, $3)",
        )
        .bind(id)
        .bind(ada.tenant_id)
        .bind(ada.user_id)
        .bind(first)
        .execute(pool)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO media_routes (id, tenant_id, user_id, makes, position, provider_id, model)
             VALUES ($1, $2, $3, 'image', $4, $1, 'm')",
        )
        .bind(id)
        .bind(ada.tenant_id)
        .bind(ada.user_id)
        .bind(i16::from(!first))
        .execute(pool)
        .await
        .unwrap();
        // Two people, of whom one is the member.
        sqlx::query(
            "WITH e AS (INSERT INTO entities (id, tenant_id, workspace_id, user_id, kind, name)
                        VALUES ($1, $2, $3, $4, 'person', 'Someone') RETURNING id)
             INSERT INTO people (entity_id, tenant_id, user_id, is_self) SELECT id, $2, $4, $5 FROM e",
        )
        .bind(id)
        .bind(ada.tenant_id)
        .bind(w.home)
        .bind(ada.user_id)
        .bind(first)
        .execute(pool)
        .await
        .unwrap();
    }
    let token = secret(x, ada, w.home, "Token", "t").await;
    let item = secret(x, ada, w.home, "Item", "i").await;
    let source = Uuid::now_v7();
    sqlx::query(
        "INSERT INTO vault_sources (id, tenant_id, workspace_id, owner_user_id, kind, name, url, vault_ids,
                                    token_secret_id)
         VALUES ($1, $2, $3, $4, '1password_connect', 'S', 'https://s.example', '{v}', $5)",
    )
    .bind(source)
    .bind(ada.tenant_id)
    .bind(w.home)
    .bind(ada.user_id)
    .bind(token)
    .execute(pool)
    .await
    .unwrap();
    sqlx::query("UPDATE secrets SET source_id = $1, source_ref = 'v/i' WHERE id = $2")
        .bind(source)
        .bind(item)
        .execute(pool)
        .await
        .unwrap();
    let before = everything(&x.db).await;
    let backup = make_now(x, ada, Reason::Asked).await.unwrap();

    for (sql, first, second) in [
        (
            "UPDATE files SET name = 'c.md' WHERE id = $1 AND $2::uuid IS NOT NULL",
            a,
            b,
        ),
        (
            "UPDATE files SET name = 'a.md' WHERE id = $2 AND $1::uuid IS NOT NULL",
            a,
            b,
        ),
        (
            "UPDATE files SET name = 'b.md' WHERE id = $1 AND $2::uuid IS NOT NULL",
            a,
            b,
        ),
        (
            "UPDATE model_providers SET is_default = false WHERE id = $1 AND $2::uuid IS NOT NULL",
            one,
            two,
        ),
        (
            "UPDATE model_providers SET is_default = true WHERE id = $2 AND $1::uuid IS NOT NULL",
            one,
            two,
        ),
        (
            "UPDATE people SET is_self = false WHERE entity_id = $1 AND $2::uuid IS NOT NULL",
            one,
            two,
        ),
        (
            "UPDATE people SET is_self = true WHERE entity_id = $2 AND $1::uuid IS NOT NULL",
            one,
            two,
        ),
        (
            "UPDATE media_routes SET position = 2 WHERE id = $1 AND $2::uuid IS NOT NULL",
            one,
            two,
        ),
        (
            "UPDATE media_routes SET position = 0 WHERE id = $2 AND $1::uuid IS NOT NULL",
            one,
            two,
        ),
        (
            "UPDATE media_routes SET position = 1 WHERE id = $1 AND $2::uuid IS NOT NULL",
            one,
            two,
        ),
        (
            "DELETE FROM vault_sources WHERE id = $1 AND $2::uuid IS NOT NULL",
            source,
            item,
        ),
    ] {
        sqlx::query(sql)
            .bind(first)
            .bind(second)
            .execute(pool)
            .await
            .unwrap();
    }
    let r = go_back(x, ada, backup).await.unwrap();
    carry_out(x, ada, r.id).await.unwrap();
    let after = everything(&x.db).await;
    for (table, rows) in &before {
        assert_eq!(rows, &after[table], "{table}");
    }
    let mut tx = x.db.scoped(ada).await.unwrap();
    let done = restores(&mut tx).await.unwrap().remove(0);
    assert_eq!((done.report["files"].changed, done.report["files"].back), (2, 0));
    assert_eq!(
        (
            done.report["media_routes"].changed,
            done.report["media_routes"].back
        ),
        (2, 0)
    );
}
