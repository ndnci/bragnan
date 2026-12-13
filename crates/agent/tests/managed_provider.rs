#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The model provider supplied by the host of the instance (ADR-0050), against PostgreSQL.

use bragnan_agent::providers::{self, Managed, NewProvider, ProviderUpdate};
use bragnan_agent::routing::{self, Profile, RouteOwner};
use bragnan_core::config::{ManagedProfileModels, ManagedProviderConfig, Mode};
use bragnan_core::error::ErrorKind;
use bragnan_core::redact::Secret;
use bragnan_db::{Db, Scope, sqlx, testing::fresh_db};
use uuid::Uuid;
use zeroize::Zeroizing;

mod common;
use common::{env, seed};

fn settings(key: &str, model: Option<&str>) -> ManagedProviderConfig {
    ManagedProviderConfig {
        base_url: "https://models.example.test/v1/".into(),
        api_key: Secret::new(key.into()),
        name: "Included models".into(),
        model: model.map(Into::into),
        profiles: ManagedProfileModels::default(),
    }
}

/// The main models and the light model a person gets for work in their own space.
async fn models_of(db: &Db, who: Scope) -> (Result<Vec<String>, &'static str>, Option<String>) {
    let ws = personal_workspace(db, who).await;
    let mut tx = db.scoped(who).await.unwrap();
    let choices = routing::choices(&mut tx, who, ws).await.unwrap();
    let main = match choices.main {
        Ok(found) => Ok(found.unwrap_or_default().into_iter().map(|c| c.model).collect()),
        Err(e) => Err(e.code),
    };
    (main, choices.light.map(|c| c.model))
}

async fn choose_profile(db: &Db, who: Scope, profile: Profile) {
    let mut tx = db.scoped(who).await.unwrap();
    routing::set_user_profile(&mut tx, who, Some(profile))
        .await
        .unwrap();
    tx.commit().await.unwrap();
}

async fn ciphertext(db: &Db) -> Vec<u8> {
    sqlx::query_scalar("SELECT ciphertext FROM model_providers WHERE managed")
        .fetch_one(db.system())
        .await
        .unwrap()
}

async fn audited(db: &Db, action: &str) -> i64 {
    sqlx::query_scalar("SELECT count(*) FROM audit_log WHERE action = $1")
        .bind(action)
        .fetch_one(db.system())
        .await
        .unwrap()
}

async fn personal_workspace(db: &Db, scope: Scope) -> Uuid {
    sqlx::query_scalar("SELECT id FROM workspaces WHERE created_by = $1 AND kind = 'personal'")
        .bind(scope.user_id)
        .fetch_one(db.system())
        .await
        .unwrap()
}

#[tokio::test]
async fn nothing_happens_before_the_instance_is_set_up() {
    let db = fresh_db().await;
    let cfg = settings("key-first-0001", None);
    let out = providers::ensure_managed(&db, &env(), Mode::Production, Some(&cfg))
        .await
        .unwrap();
    assert_eq!(out, Managed::Waiting);
    assert_eq!(
        providers::ensure_managed(&db, &env(), Mode::Production, None)
            .await
            .unwrap(),
        Managed::Off
    );
}

#[tokio::test]
async fn a_new_instance_gets_a_default_provider_everyone_can_use() {
    let db = fresh_db().await;
    let tenant = Uuid::now_v7();
    let ada = seed(&db, tenant, "ada@example.test", true).await;
    let bob = seed(&db, tenant, "bob@example.test", false).await;
    let cfg = settings("key-first-0001", Some("vendor/model-1"));

    let out = providers::ensure_managed(&db, &env(), Mode::Production, Some(&cfg))
        .await
        .unwrap();
    assert_eq!(out, Managed::Ready { changed: 1 });
    assert_eq!(audited(&db, "provider.managed.create").await, 1);

    // Someone who configured nothing gets it, with the host's model and key.
    let mut tx = db.scoped(bob).await.unwrap();
    let rows = providers::list(&mut tx).await.unwrap();
    assert_eq!(rows.len(), 1);
    let p = &rows[0];
    assert!(p.managed && p.is_default && p.enabled && p.has_key && p.owner_user_id.is_none());
    assert_eq!(
        (
            p.kind.as_str(),
            p.label.as_str(),
            p.base_url.as_deref(),
            p.key_hint.as_deref()
        ),
        (
            "openai_compatible",
            "Included models",
            Some("https://models.example.test/v1/"),
            Some("0001")
        )
    );
    assert!(!p.allow_private);
    let (_, adapter) = providers::config(&mut tx, &env(), bob, p.id).await.unwrap();
    assert_eq!(
        adapter.api_key.as_deref().map(String::as_str),
        Some("key-first-0001")
    );
    let ws = personal_workspace(&db, bob).await;
    let choices = routing::choices(&mut tx, bob, ws).await.unwrap();
    let main = choices.main.ok().flatten().expect("a model to use");
    assert_eq!(
        (main[0].provider.id, main[0].model.as_str()),
        (p.id, "vendor/model-1")
    );
    drop(tx);

    // Starting again with the same settings changes nothing: the key is not sealed a second time.
    let before = ciphertext(&db).await;
    let out = providers::ensure_managed(&db, &env(), Mode::Production, Some(&cfg))
        .await
        .unwrap();
    assert_eq!(out, Managed::Ready { changed: 0 });
    assert_eq!(ciphertext(&db).await, before);
    assert_eq!(audited(&db, "provider.managed.update").await, 0);

    // A new key, name or model from the host replaces the stored one.
    let mut next = settings("key-second-0002", Some("vendor/model-2"));
    next.name = "Hosted models".into();
    let out = providers::ensure_managed(&db, &env(), Mode::Production, Some(&next))
        .await
        .unwrap();
    assert_eq!(out, Managed::Ready { changed: 1 });
    assert_ne!(ciphertext(&db).await, before);
    assert_eq!(audited(&db, "provider.managed.update").await, 1);
    let mut tx = db.scoped(ada).await.unwrap();
    let rows = providers::list(&mut tx).await.unwrap();
    assert_eq!(rows.len(), 1, "still one provider");
    assert_eq!(
        (
            rows[0].label.as_str(),
            rows[0].default_model.as_deref(),
            rows[0].key_hint.as_deref()
        ),
        ("Hosted models", Some("vendor/model-2"), Some("0002"))
    );
    let (_, adapter) = providers::config(&mut tx, &env(), ada, rows[0].id).await.unwrap();
    assert_eq!(
        adapter.api_key.as_deref().map(String::as_str),
        Some("key-second-0002")
    );
    drop(tx);

    // Without a model in the settings, the stored one is kept.
    let out = providers::ensure_managed(
        &db,
        &env(),
        Mode::Production,
        Some(&ManagedProviderConfig {
            model: None,
            ..next.clone()
        }),
    )
    .await
    .unwrap();
    assert_eq!(out, Managed::Ready { changed: 0 });

    // The host takes it back: the row goes away.
    let out = providers::ensure_managed(&db, &env(), Mode::Production, None)
        .await
        .unwrap();
    assert_eq!(out, Managed::Off);
    assert_eq!(audited(&db, "provider.managed.remove").await, 1);
    let mut tx = db.scoped(ada).await.unwrap();
    assert!(providers::list(&mut tx).await.unwrap().is_empty());
}

#[tokio::test]
async fn nobody_inside_the_instance_changes_or_removes_it() {
    let db = fresh_db().await;
    let tenant = Uuid::now_v7();
    let ada = seed(&db, tenant, "ada@example.test", true).await;
    let cfg = settings("key-first-0001", Some("vendor/model-1"));
    providers::ensure_managed(&db, &env(), Mode::Production, Some(&cfg))
        .await
        .unwrap();

    let mut tx = db.scoped(ada).await.unwrap();
    let managed = providers::list(&mut tx).await.unwrap().remove(0);
    for up in [
        ProviderUpdate {
            label: Some("Mine".into()),
            ..Default::default()
        },
        ProviderUpdate {
            api_key: Some(Zeroizing::new("sk-other-0123456789".into())),
            ..Default::default()
        },
        ProviderUpdate {
            base_url: Some(Some("https://elsewhere.example.test".into())),
            ..Default::default()
        },
        ProviderUpdate {
            default_model: Some(Some("other".into())),
            ..Default::default()
        },
        ProviderUpdate {
            enabled: Some(false),
            ..Default::default()
        },
    ] {
        let e = providers::update(&mut tx, &env(), ada, managed.id, up)
            .await
            .unwrap_err();
        assert_eq!(e.kind, ErrorKind::Conflict);
    }
    let e = providers::delete(&mut tx, ada, managed.id).await.unwrap_err();
    assert_eq!(e.kind, ErrorKind::Conflict);
    drop(tx);

    // Not even with direct SQL as the request role: row security refuses both.
    let mut tx = db.scoped(ada).await.unwrap();
    let gone = sqlx::query("DELETE FROM model_providers WHERE managed")
        .execute(&mut *tx)
        .await
        .unwrap()
        .rows_affected();
    assert_eq!(gone, 0);
    let forged = sqlx::query(
        "INSERT INTO model_providers (id, tenant_id, kind, label, base_url, created_by, managed)
         VALUES ($1, $2, 'openai_compatible', 'Forged', 'https://x.example.test', $3, true)",
    )
    .bind(Uuid::now_v7())
    .bind(Uuid::now_v7())
    .bind(ada.user_id)
    .execute(&mut *tx)
    .await;
    assert!(forged.is_err());
    drop(tx);

    // An administrator adds a shared provider and makes it the default; the choice survives a
    // restart, and the managed one can be chosen again.
    let mut tx = db.scoped(ada).await.unwrap();
    let own = providers::create(
        &mut tx,
        &env(),
        ada,
        Mode::Production,
        NewProvider {
            kind: "openai".into(),
            api_key: Some(Zeroizing::new("sk-own-0123456789".into())),
            shared: true,
            ..Default::default()
        },
    )
    .await
    .unwrap();
    assert!(!own.is_default, "the managed provider is already the default");
    let own = providers::update(
        &mut tx,
        &env(),
        ada,
        own.id,
        ProviderUpdate {
            is_default: Some(true),
            ..Default::default()
        },
    )
    .await
    .unwrap();
    assert!(own.is_default);
    assert!(!providers::get(&mut tx, managed.id).await.unwrap().is_default);
    tx.commit().await.unwrap();

    providers::ensure_managed(&db, &env(), Mode::Production, Some(&cfg))
        .await
        .unwrap();
    let mut tx = db.scoped(ada).await.unwrap();
    assert!(!providers::get(&mut tx, managed.id).await.unwrap().is_default);
    let back = providers::update(
        &mut tx,
        &env(),
        ada,
        managed.id,
        ProviderUpdate {
            is_default: Some(true),
            ..Default::default()
        },
    )
    .await
    .unwrap();
    assert!(back.is_default && back.managed);
}

#[tokio::test]
async fn development_on_a_workstation_never_gets_a_real_provider() {
    if bragnan_core::isolation::current() == bragnan_core::isolation::Isolation::Vm {
        return;
    }
    let db = fresh_db().await;
    seed(&db, Uuid::now_v7(), "ada@example.test", true).await;
    let cfg = settings("key-first-0001", None);
    let out = providers::ensure_managed(&db, &env(), Mode::Development, Some(&cfg))
        .await
        .unwrap();
    assert_eq!(out, Managed::Unavailable);
    let n: i64 = sqlx::query_scalar("SELECT count(*) FROM model_providers")
        .fetch_one(db.system())
        .await
        .unwrap();
    assert_eq!(n, 0);
}

fn with_profiles(model: Option<&str>, profiles: ManagedProfileModels) -> ManagedProviderConfig {
    ManagedProviderConfig {
        profiles,
        ..settings("key-first-0001", model)
    }
}

#[tokio::test]
async fn each_profile_uses_the_model_the_host_chose_for_it() {
    let db = fresh_db().await;
    let tenant = Uuid::now_v7();
    seed(&db, tenant, "ada@example.test", true).await;
    let bob = seed(&db, tenant, "bob@example.test", false).await;
    let cfg = with_profiles(
        Some("vendor/default"),
        ManagedProfileModels {
            economical: Some("vendor/small".into()),
            balanced: None,
            performance: Some("vendor/large".into()),
            light: Some("vendor/tiny".into()),
        },
    );
    providers::ensure_managed(&db, &env(), Mode::Production, Some(&cfg))
        .await
        .unwrap();

    // Nothing chosen: the balanced profile, which the host left to the default model.
    assert_eq!(
        models_of(&db, bob).await,
        (Ok(vec!["vendor/default".into()]), Some("vendor/tiny".into()))
    );
    choose_profile(&db, bob, Profile::Economical).await;
    assert_eq!(
        models_of(&db, bob).await,
        (Ok(vec!["vendor/small".into()]), Some("vendor/tiny".into()))
    );
    choose_profile(&db, bob, Profile::Performance).await;
    assert_eq!(
        models_of(&db, bob).await,
        (Ok(vec!["vendor/large".into()]), Some("vendor/tiny".into()))
    );
    // Private mode never leaves the person's own machines: the host's models are not offered.
    choose_profile(&db, bob, Profile::LocalPrivate).await;
    assert_eq!(models_of(&db, bob).await, (Err("no_local_model"), None));

    // The settings are the truth: changed, they apply to everyone; removed, the default is back.
    let next = with_profiles(
        Some("vendor/default"),
        ManagedProfileModels {
            performance: Some("vendor/larger".into()),
            ..ManagedProfileModels::default()
        },
    );
    let out = providers::ensure_managed(&db, &env(), Mode::Production, Some(&next))
        .await
        .unwrap();
    assert_eq!(out, Managed::Ready { changed: 1 });
    choose_profile(&db, bob, Profile::Performance).await;
    assert_eq!(
        models_of(&db, bob).await,
        (Ok(vec!["vendor/larger".into()]), None)
    );
    choose_profile(&db, bob, Profile::Economical).await;
    assert_eq!(
        models_of(&db, bob).await,
        (Ok(vec!["vendor/default".into()]), None)
    );
    let out = providers::ensure_managed(&db, &env(), Mode::Production, Some(&next))
        .await
        .unwrap();
    assert_eq!(out, Managed::Ready { changed: 0 });
}

#[tokio::test]
async fn a_persons_own_choices_replace_the_hosts() {
    let db = fresh_db().await;
    let tenant = Uuid::now_v7();
    seed(&db, tenant, "ada@example.test", true).await;
    let bob = seed(&db, tenant, "bob@example.test", false).await;
    let cfg = with_profiles(
        None,
        ManagedProfileModels {
            economical: Some("vendor/small".into()),
            light: Some("vendor/tiny".into()),
            ..ManagedProfileModels::default()
        },
    );
    providers::ensure_managed(&db, &env(), Mode::Production, Some(&cfg))
        .await
        .unwrap();

    // No model for the profile and no default: the light model never answers alone.
    assert_eq!(models_of(&db, bob).await, (Err("no_model_selected"), None));
    choose_profile(&db, bob, Profile::Economical).await;
    assert_eq!(
        models_of(&db, bob).await,
        (Ok(vec!["vendor/small".into()]), Some("vendor/tiny".into()))
    );

    // Their own list for the profile replaces the host's entirely, light model included.
    let mut tx = db.scoped(bob).await.unwrap();
    let managed = providers::list(&mut tx).await.unwrap()[0].id;
    routing::set_routes(
        &mut tx,
        bob,
        RouteOwner::User,
        Profile::Economical,
        &[(managed, "vendor/mine".into())],
        None,
    )
    .await
    .unwrap();
    // The host's provider is not a local one, whatever its address.
    let refused = routing::set_routes(
        &mut tx,
        bob,
        RouteOwner::User,
        Profile::LocalPrivate,
        &[(managed, "vendor/mine".into())],
        None,
    )
    .await;
    assert!(refused.is_err());
    tx.commit().await.unwrap();
    assert_eq!(models_of(&db, bob).await, (Ok(vec!["vendor/mine".into()]), None));

    // A provider of their own comes before any shared one: the host's models are not used.
    let mut tx = db.scoped(bob).await.unwrap();
    providers::create(
        &mut tx,
        &env(),
        bob,
        Mode::Production,
        NewProvider {
            kind: "openai".into(),
            api_key: Some(Zeroizing::new("sk-own-key-0002".into())),
            default_model: Some("own/model".into()),
            ..NewProvider::default()
        },
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();
    choose_profile(&db, bob, Profile::Performance).await;
    assert_eq!(models_of(&db, bob).await, (Ok(vec!["own/model".into()]), None));
}
