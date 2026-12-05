#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Secret broker: handles let one tool of one run use a vault item toward one site; the model
//! only ever sees the handle.

mod common;

use bragnan_agent::runs::{self, Outcome, StartRun};
use bragnan_agent::tools::{Registry, ToolCtx, ToolError};
use bragnan_db::testing::fresh_db;
use bragnan_db::{Scope, sqlx};
use bragnan_vault::broker::{self, Grant};
use bragnan_vault::store::{self, NewSecret, SecretKind};
use serde_json::json;
use tokio_util::sync::CancellationToken;
use uuid::Uuid;
use zeroize::Zeroizing;

async fn personal(db: &bragnan_db::Db, scope: Scope) -> Uuid {
    sqlx::query_scalar("SELECT id FROM workspaces WHERE created_by = $1")
        .bind(scope.user_id)
        .fetch_one(db.system())
        .await
        .unwrap()
}

async fn secret(
    db: &bragnan_db::Db,
    scope: Scope,
    kind: SecretKind,
    name: &str,
    fields: &str,
    url: &str,
) -> Uuid {
    let ws = personal(db, scope).await;
    let mut tx = db.scoped(scope).await.unwrap();
    let meta = store::create(
        &mut tx,
        &common::env(),
        scope,
        NewSecret {
            workspace_id: ws,
            kind,
            name: name.into(),
            metadata: json!({ "url": url }),
            tags: vec![],
            fields: Zeroizing::new(fields.into()),
            expires_at: None,
            rotate_after: None,
        },
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();
    meta.id
}

#[tokio::test]
async fn handles_are_bound_to_run_tool_and_site_and_end_with_the_run() {
    let db = fresh_db().await;
    let tenant = Uuid::now_v7();
    let me = common::seed(&db, tenant, "ada@example.test", false).await;
    let other = common::seed(&db, tenant, "bob@example.test", false).await;
    let env = common::env();
    let key = secret(
        &db,
        me,
        SecretKind::ApiKey,
        "Weather API",
        r#"{"key":"wk-1234567890abcdef"}"#,
        "https://api.weather.test/",
    )
    .await;
    let provider = secret(
        &db,
        me,
        SecretKind::ProviderKey,
        "Provider",
        r#"{"api_key":"pk-zzzz"}"#,
        "",
    )
    .await;
    let (run, _) = runs::start(
        &db,
        me,
        StartRun {
            text: "Weather?".into(),
            ..Default::default()
        },
    )
    .await
    .unwrap();
    let (other_run, _) = runs::start(
        &db,
        me,
        StartRun {
            text: "Other".into(),
            ..Default::default()
        },
    )
    .await
    .unwrap();

    // The tool finds the item by site and gives back a handle, never the key.
    let registry = Registry::builtin();
    let find = registry.get("find_credentials").expect("registered");
    let ctx = |run_id| ToolCtx {
        db: db.clone(),
        scope: me,
        run_id,
        step_id: Uuid::now_v7(),
        idempotency_key: format!("{run_id}:c1"),
        cancel: CancellationToken::new(),
        embedder: None,
        envelope: env.clone(),
    };
    let out = find
        .call(ctx(run.id), json!({ "site": "api.weather.test" }))
        .await
        .unwrap();
    assert!(out.content.contains("Weather API"), "{}", out.content);
    assert!(!out.content.contains("wk-1234567890abcdef"));
    let handle = out
        .content
        .split_whitespace()
        .find(|w| w.starts_with("vh_"))
        .expect("a handle")
        .to_owned();
    let none = find
        .call(ctx(run.id), json!({ "site": "elsewhere.test" }))
        .await
        .unwrap();
    assert!(!none.content.contains("vh_"));

    let mut tx = db.scoped(me).await.unwrap();
    let ok = broker::resolve(
        &mut tx,
        &env,
        me,
        &handle,
        run.id,
        "call_api",
        "eu.api.weather.test",
    )
    .await
    .unwrap();
    assert_eq!(ok.field("key"), Some("wk-1234567890abcdef"));
    assert_eq!(
        broker::redact("key=wk-1234567890abcdef", &ok.values()),
        "key=[secret]"
    );
    drop(ok);
    for (h, run_id, tool, host) in [
        (handle.as_str(), other_run.id, "call_api", "api.weather.test"),
        (handle.as_str(), run.id, "other_tool", "api.weather.test"),
        (handle.as_str(), run.id, "call_api", "weather.test.evil.test"),
        ("vh_unknown", run.id, "call_api", "api.weather.test"),
    ] {
        assert!(
            broker::resolve(&mut tx, &env, me, h, run_id, tool, host)
                .await
                .is_err(),
            "{tool} {host}"
        );
    }
    // Provider keys are never handed out.
    assert!(
        broker::issue(
            &mut tx,
            me,
            Grant {
                secret_id: provider,
                run_id: run.id,
                tool: "call_api",
                site: "x.test",
                ttl: broker::DEFAULT_TTL
            }
        )
        .await
        .is_err()
    );
    tx.commit().await.unwrap();

    // Someone else cannot use the handle, even with the right run id.
    let mut tx = db.scoped(other).await.unwrap();
    assert!(
        broker::resolve(
            &mut tx,
            &env,
            other,
            &handle,
            run.id,
            "call_api",
            "api.weather.test"
        )
        .await
        .is_err()
    );
    tx.rollback().await.unwrap();

    // The use is in the item's history with the tool's name.
    let mut tx = db.scoped(me).await.unwrap();
    let history = bragnan_vault::items::history(&mut tx, key).await.unwrap();
    assert!(
        history
            .iter()
            .any(|h| h.reason.as_deref() == Some("broker:call_api"))
    );
    assert!(
        history
            .iter()
            .any(|h| h.action == "vault.grant" && h.actor_type == "agent")
    );
    tx.commit().await.unwrap();

    // When the run ends, its handles stop working.
    runs::finish(&db, me, run.id, Outcome::Succeeded).await.unwrap();
    let mut tx = db.scoped(me).await.unwrap();
    assert!(
        broker::resolve(&mut tx, &env, me, &handle, run.id, "call_api", "api.weather.test")
            .await
            .is_err()
    );
    tx.commit().await.unwrap();
}

#[tokio::test]
async fn call_api_refuses_hand_made_credentials_and_plain_http() {
    let db = fresh_db().await;
    let me = common::seed(&db, Uuid::now_v7(), "ada@example.test", false).await;
    let (run, _) = runs::start(
        &db,
        me,
        StartRun {
            text: "x".into(),
            ..Default::default()
        },
    )
    .await
    .unwrap();
    let registry = Registry::builtin();
    let call = registry.get("call_api").expect("registered");
    let ctx = ToolCtx {
        db: db.clone(),
        scope: me,
        run_id: run.id,
        step_id: Uuid::now_v7(),
        idempotency_key: format!("{}:c1", run.id),
        cancel: CancellationToken::new(),
        embedder: None,
        envelope: common::env(),
    };
    for args in [
        json!({ "method": "GET", "url": "http://api.example.test/" }),
        json!({ "method": "GET", "url": "https://api.example.test/", "headers": { "Authorization": "Bearer x" } }),
        json!({ "method": "GET", "url": "https://127.0.0.1/" }),
        json!({ "method": "GET", "url": "https://api.example.test/", "credential": { "handle": "vh_nope", "as": "bearer" } }),
    ] {
        let err = call.call(ctx.clone(), args.clone()).await.unwrap_err();
        assert!(
            matches!(err, ToolError::Invalid(_) | ToolError::Failed(_)),
            "{args}"
        );
    }
}
