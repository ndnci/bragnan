#![allow(clippy::unwrap_used, clippy::expect_used)]
// Sample two-step keys. cspell:ignore jbsw ehpk
//! Secret broker: handles let one tool of one run use a vault item toward one site; the model
//! only ever sees the handle.

mod common;

use bragnan_agent::runs::{self, Outcome, StartRun};
use bragnan_agent::tools::browser::fill_value;
use bragnan_agent::tools::{Effect, Registry, Risk, ToolCtx, ToolError};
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
    let mut metadata = json!({ "url": url });
    if let Some(names) = bragnan_vault::extra::names(&serde_json::from_str(fields).unwrap()) {
        metadata["extra"] = names;
    }
    let mut tx = db.scoped(scope).await.unwrap();
    let meta = store::create(
        &mut tx,
        &common::env(),
        scope,
        NewSecret {
            workspace_id: ws,
            kind,
            name: name.into(),
            metadata,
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
        outside: false,
        plain: Default::default(),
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
        outside: false,
        plain: Default::default(),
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

/// A sign-in form gets the logins saved for its own site, filled in by browser_act only; the
/// two-step code is computed on the server from the saved key (ADR-0041).
#[tokio::test]
async fn browser_handles_fill_a_sign_in_form_on_its_own_site_only() {
    let db = fresh_db().await;
    let me = common::seed(&db, Uuid::now_v7(), "ada@example.test", false).await;
    let env = common::env();
    let seed = "GEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQ";
    let fields = json!({ "username": "ada", "password": "correct-horse-battery", "totp": seed });
    let fields = fields.to_string();
    let url = "https://forge.test/login";
    secret(&db, me, SecretKind::Login, "Forge", &fields, url).await;
    secret(
        &db,
        me,
        SecretKind::Login,
        "Bank",
        r#"{"username":"ada","password":"another-long-one",
            "extra":[{"id":"a1","label":"Customer number","value":"4207-1138"}]}"#,
        "https://bank.test/",
    )
    .await;
    let (run, _) = runs::start(
        &db,
        me,
        StartRun {
            text: "Sign in to the forge".into(),
            ..Default::default()
        },
    )
    .await
    .unwrap();
    let registry = Registry::builtin();
    let find = registry.get("find_credentials").expect("registered");
    let ctx = || ToolCtx {
        db: db.clone(),
        scope: me,
        run_id: run.id,
        step_id: Uuid::now_v7(),
        idempotency_key: format!("{}:c1", run.id),
        cancel: CancellationToken::new(),
        embedder: None,
        envelope: env.clone(),
        outside: false,
        plain: Default::default(),
    };
    let handle_in = |content: &str| {
        content
            .split_whitespace()
            .find(|w| w.starts_with("vh_"))
            .map(str::to_owned)
    };

    let args = json!({ "site": "forge.test", "for": "browser" });
    let out = find.call(ctx(), args).await.unwrap();
    assert!(out.content.contains("Forge"), "{}", out.content);
    assert!(out.content.contains("browser_act"), "{}", out.content);
    assert!(!out.content.contains("Bank"), "{}", out.content);
    assert!(!out.content.contains("correct-horse"));
    let forge = handle_in(&out.content).expect("a handle");

    // A page on another site cannot get the forge's login by naming it.
    let args = json!({ "site": "evil.test", "query": "Forge", "for": "browser" });
    let other = find.call(ctx(), args).await.unwrap();
    assert_eq!(handle_in(&other.content), None, "{}", other.content);

    let mut tx = db.scoped(me).await.unwrap();
    for (tool, host) in [("call_api", "forge.test"), ("browser_act", "evil.test")] {
        assert!(
            broker::resolve(&mut tx, &env, me, &forge, run.id, tool, host)
                .await
                .is_err(),
            "{tool} {host}"
        );
    }
    let act = "browser_act";
    let item = broker::resolve(&mut tx, &env, me, &forge, run.id, act, "www.forge.test")
        .await
        .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(fill_value(&item, "username").unwrap().as_str(), "ada");
    let password = fill_value(&item, "password").unwrap();
    assert_eq!(password.as_str(), "correct-horse-battery");
    let code = fill_value(&item, "totp").unwrap();
    assert_eq!(code.len(), 6);
    assert!(code.chars().all(|c| c.is_ascii_digit()));
    assert!(matches!(fill_value(&item, "notes"), Err(ToolError::Invalid(_))));

    // A login without a two-step key says so instead of filling anything.
    let args = json!({ "site": "bank.test", "for": "browser" });
    let bank = find.call(ctx(), args).await.unwrap();
    // A field the person added is known by its name, and filled in like the others (ADR-0273).
    assert!(bank.content.contains("“Customer number”"), "{}", bank.content);
    assert!(!bank.content.contains("4207-1138"), "{}", bank.content);
    let bank = handle_in(&bank.content).expect("a handle");
    let mut tx = db.scoped(me).await.unwrap();
    let item = broker::resolve(&mut tx, &env, me, &bank, run.id, act, "bank.test")
        .await
        .unwrap();
    tx.commit().await.unwrap();
    assert!(matches!(fill_value(&item, "totp"), Err(ToolError::Invalid(_))));
    assert_eq!(item.extra("customer number"), Some("4207-1138"));
    assert_eq!(item.extra("Branch"), None);
    assert_eq!(
        broker::redact("no 4207-1138 here", &item.values()),
        "no [secret] here"
    );
}

/// A new login gets a password made on the server: the model only gets a handle for the browser,
/// and running the call again saves nothing more (ADR-0042).
#[tokio::test]
async fn new_logins_get_a_server_made_password_the_model_never_sees() {
    let db = fresh_db().await;
    let me = common::seed(&db, Uuid::now_v7(), "ada@example.test", false).await;
    let env = common::env();
    let (run, _) = runs::start(
        &db,
        me,
        StartRun {
            text: "Sign me up on the shop".into(),
            ..Default::default()
        },
    )
    .await
    .unwrap();
    let registry = Registry::builtin();
    let create = registry.get("create_credential").expect("registered");
    assert_eq!(create.def().effect, Effect::Write);
    assert_eq!(create.def().risk, Risk::Sensitive);
    let ctx = || ToolCtx {
        db: db.clone(),
        scope: me,
        run_id: run.id,
        step_id: Uuid::now_v7(),
        idempotency_key: format!("{}:c1", run.id),
        cancel: CancellationToken::new(),
        embedder: None,
        envelope: env.clone(),
        outside: false,
        plain: Default::default(),
    };
    let args = json!({ "site": "shop.test", "username": "ada@example.test" });
    let out = create.call(ctx(), args.clone()).await.unwrap();
    let handle = out
        .content
        .split_whitespace()
        .find(|w| w.starts_with("vh_"))
        .expect("a handle")
        .to_owned();

    let mut tx = db.scoped(me).await.unwrap();
    let act = "browser_act";
    let item = broker::resolve(&mut tx, &env, me, &handle, run.id, act, "shop.test")
        .await
        .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(item.field("username"), Some("ada@example.test"));
    let password = item.field("password").expect("a password").to_owned();
    assert_eq!(password.len(), 20);
    assert!(!out.content.contains(&password));
    assert!(!out.summary.contains(&password));

    // The same call again (a retry) reuses the login it saved.
    let again = create.call(ctx(), args).await.unwrap();
    assert!(again.content.contains("vh_"));
    let sql = "SELECT kind, tags, metadata FROM secrets WHERE owner_user_id = $1";
    let saved: Vec<(String, Vec<String>, serde_json::Value)> = sqlx::query_as(sql)
        .bind(me.user_id)
        .fetch_all(db.system())
        .await
        .unwrap();
    assert_eq!(saved.len(), 1);
    let (kind, tags, metadata) = &saved[0];
    assert_eq!(kind, "login");
    assert_eq!(tags, &["created-by-bragnan"]);
    assert_eq!(metadata["url"], "https://shop.test/");

    // It is then found for the browser like any saved login.
    let find = registry.get("find_credentials").expect("registered");
    let args = json!({ "site": "shop.test", "for": "browser" });
    let found = find.call(ctx(), args).await.unwrap();
    assert!(found.content.contains("vh_"), "{}", found.content);
}

/// A new login stays pending until the request that saved it says how the sign-up went; only
/// that request may confirm it, remove it or add the site's two-step key (ADR-0042).
#[tokio::test]
async fn new_logins_are_pending_until_the_sign_up_is_confirmed() {
    let db = fresh_db().await;
    let me = common::seed(&db, Uuid::now_v7(), "ada@example.test", false).await;
    let env = common::env();
    let start = |text: &str| StartRun {
        text: text.into(),
        ..Default::default()
    };
    let (run, _) = runs::start(&db, me, start("Sign me up on the shop"))
        .await
        .unwrap();
    let (other, _) = runs::start(&db, me, start("Something else")).await.unwrap();
    let registry = Registry::builtin();
    let create = registry.get("create_credential").expect("registered");
    let confirm = registry.get("confirm_credential").expect("registered");
    assert_eq!(confirm.def().risk, Risk::Low);
    let ctx = |run_id: Uuid, key: &str| ToolCtx {
        db: db.clone(),
        scope: me,
        run_id,
        step_id: Uuid::now_v7(),
        idempotency_key: format!("{run_id}:{key}"),
        cancel: CancellationToken::new(),
        embedder: None,
        envelope: env.clone(),
        outside: false,
        plain: Default::default(),
    };
    let handle_in = |text: &str| {
        text.split_whitespace()
            .find(|w| w.starts_with("vh_"))
            .expect("a handle")
            .trim_end_matches(['.', ','])
            .to_owned()
    };
    let pending = || async {
        let sql = "SELECT name, (metadata->>'pending')::boolean, metadata->>'two_factor'
                   FROM secrets WHERE owner_user_id = $1 ORDER BY name";
        sqlx::query_as::<_, (String, Option<bool>, Option<String>)>(sql)
            .bind(me.user_id)
            .fetch_all(db.system())
            .await
            .unwrap()
    };

    let args = json!({ "site": "shop.test", "username": "ada@example.test" });
    let out = create.call(ctx(run.id, "c1"), args).await.unwrap();
    assert!(out.content.contains("confirm_credential"), "{}", out.content);
    let handle = handle_in(&out.content);
    assert_eq!(pending().await, vec![("shop.test".into(), Some(true), None)]);

    // Another request cannot confirm or remove it, even with the handle.
    let mut tx = db.scoped(me).await.unwrap();
    let id = broker::secret_of(&mut tx, &handle, run.id).await.unwrap();
    assert!(broker::secret_of(&mut tx, &handle, other.id).await.is_err());
    assert!(
        bragnan_vault::created::discard(&mut tx, me, id, other.id)
            .await
            .is_err()
    );
    drop(tx);
    let args = json!({ "handle": handle, "signed_up": false });
    assert!(confirm.call(ctx(other.id, "x"), args).await.is_err());

    // The site's two-step key goes to the login; a code is then computed from it.
    let mut tx = db.scoped(me).await.unwrap();
    bragnan_vault::created::add_two_factor(&mut tx, &env, me, id, run.id, "jbsw y3dp ehpk 3pxp")
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let mut tx = db.scoped(me).await.unwrap();
    let item = broker::resolve(&mut tx, &env, me, &handle, run.id, "browser_act", "shop.test")
        .await
        .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(item.field("totp"), Some("JBSWY3DPEHPK3PXP"));
    assert_eq!(fill_value(&item, "totp").unwrap().len(), 6);

    // Confirmed: kept as an ordinary login, and no longer changeable by the request.
    let args = json!({ "handle": handle, "signed_up": true });
    confirm.call(ctx(run.id, "k"), args.clone()).await.unwrap();
    assert_eq!(
        pending().await,
        vec![("shop.test".into(), None, Some("true".into()))]
    );
    assert!(confirm.call(ctx(run.id, "k2"), args).await.is_err());

    // A sign-up that did not happen removes its login.
    let args = json!({ "site": "forum.test", "username": "ada" });
    let out = create.call(ctx(run.id, "c2"), args).await.unwrap();
    let args = json!({ "handle": handle_in(&out.content), "signed_up": false });
    confirm.call(ctx(run.id, "d"), args).await.unwrap();
    assert_eq!(pending().await.len(), 1);
}
