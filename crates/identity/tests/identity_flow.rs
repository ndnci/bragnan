#![allow(clippy::unwrap_used, clippy::expect_used)]
//! End-to-end identity flow against PostgreSQL: bootstrap → session → profile → login → revoke.

use bragnan_db::testing::fresh_db;
use bragnan_identity::{
    auth::{self, LoginOutcome},
    bootstrap::{self, BootstrapInput, BootstrapState},
    profile::{self, ProfileUpdate},
    session::{self, SessionKind, SessionMeta},
    workspace::{self, SharedKind},
};

const PW: &str = "correct horse battery staple";

fn input(token: &str) -> BootstrapInput {
    BootstrapInput {
        token: token.into(),
        email: "Admin@Example.test".into(),
        password: PW.into(),
        display_name: "Ada".into(),
        agent_name: "Nova".into(),
        locale: "fr".into(),
        timezone: "Europe/Paris".into(),
    }
}

#[tokio::test]
async fn bootstrap_is_one_time_and_creates_personal_space() {
    let db = fresh_db().await;
    let ttl = time::Duration::minutes(10);
    let BootstrapState::Issued { token, .. } = bootstrap::ensure_token(&db, ttl).await.expect("ensure")
    else {
        panic!("expected a fresh token");
    };
    assert!(matches!(
        bootstrap::ensure_token(&db, ttl).await.expect("ensure"),
        BootstrapState::Pending { .. }
    ));
    // Wrong token is rejected.
    let bad = bootstrap::complete(&db, input("bgb_wrong"), ttl, &SessionMeta::default()).await;
    assert!(bad.is_err());

    let out = bootstrap::complete(&db, input(token.expose()), ttl, &SessionMeta::default())
        .await
        .expect("bootstrap");
    // Token cannot be reused, and the instance is now closed for bootstrap.
    assert!(
        bootstrap::complete(&db, input(token.expose()), ttl, &SessionMeta::default())
            .await
            .is_err()
    );
    assert!(matches!(
        bootstrap::ensure_token(&db, ttl).await.expect("ensure"),
        BootstrapState::Initialized
    ));

    let ctx = session::authenticate(&db, out.session.token.expose())
        .await
        .expect("auth")
        .expect("valid session");
    assert_eq!(ctx.user_id, out.user_id);
    assert!(ctx.is_instance_admin);

    let me = profile::me(&db, ctx.scope()).await.expect("me");
    assert_eq!(me.user.email, "admin@example.test");
    assert_eq!(me.user.locale, "fr");
    assert_eq!(me.agent.as_ref().map(|a| a.name.as_str()), Some("Nova"));
    assert_eq!(me.workspaces.len(), 1);
    assert_eq!(me.workspaces[0].kind, "personal");
    assert_eq!(me.workspaces[0].role, "owner");

    let me = profile::update(
        &db,
        ctx.scope(),
        ProfileUpdate {
            agent_name: Some("Orion".into()),
            theme: Some("dark".into()),
            onboarding_done: Some(true),
            ..Default::default()
        },
    )
    .await
    .expect("update");
    assert_eq!(me.agent.map(|a| a.name), Some("Orion".into()));
    assert_eq!(me.user.theme, "dark");
    assert!(me.user.onboarding_done);
    assert!(
        profile::update(
            &db,
            ctx.scope(),
            ProfileUpdate {
                locale: Some("xx".into()),
                ..Default::default()
            }
        )
        .await
        .is_err()
    );

    let ws = workspace::create_shared(&db, ctx.scope(), SharedKind::Family, "Home")
        .await
        .expect("ws");
    let me = profile::me(&db, ctx.scope()).await.expect("me");
    assert!(
        me.workspaces
            .iter()
            .any(|w| w.id == ws && w.role == "owner" && w.kind == "family")
    );
}

#[tokio::test]
async fn login_and_revocation() {
    let db = fresh_db().await;
    let ttl = time::Duration::minutes(10);
    let BootstrapState::Issued { token, .. } = bootstrap::ensure_token(&db, ttl).await.expect("ensure")
    else {
        panic!("expected token");
    };
    let boot = bootstrap::complete(&db, input(token.expose()), ttl, &SessionMeta::default())
        .await
        .expect("bootstrap");

    let wrong = auth::login(
        &db,
        "admin@example.test",
        "nope nope nope".into(),
        SessionKind::Web,
        ttl,
        &SessionMeta::default(),
    )
    .await;
    assert!(wrong.is_err());
    let unknown = auth::login(
        &db,
        "ghost@example.test",
        PW.into(),
        SessionKind::Web,
        ttl,
        &SessionMeta::default(),
    )
    .await;
    assert_eq!(
        unknown.err().map(|e| e.message),
        Some(auth::invalid_credentials().message),
        "unknown accounts get the same error"
    );

    let LoginOutcome::Success(s) = auth::login(
        &db,
        " ADMIN@example.test ",
        PW.into(),
        SessionKind::Mobile,
        ttl,
        &SessionMeta::default(),
    )
    .await
    .expect("login") else {
        panic!("no MFA configured");
    };
    let ctx = session::authenticate(&db, s.token.expose())
        .await
        .expect("auth")
        .expect("ok");
    let sessions = session::list(&db, ctx.scope()).await.expect("list");
    assert_eq!(sessions.len(), 2);

    // Revoke the bootstrap web session from the mobile session.
    assert!(
        session::revoke(&db, ctx.scope(), boot.session.id)
            .await
            .expect("revoke")
    );
    assert!(
        session::authenticate(&db, boot.session.token.expose())
            .await
            .expect("auth")
            .is_none()
    );
    assert!(
        session::authenticate(&db, s.token.expose())
            .await
            .expect("auth")
            .is_some()
    );
    assert!(
        session::authenticate(&db, "bgs_forged")
            .await
            .expect("auth")
            .is_none()
    );
    assert!(
        session::authenticate(&db, "garbage")
            .await
            .expect("auth")
            .is_none()
    );
}

fn first_admin(password: &str) -> bootstrap::FirstAdmin {
    bootstrap::FirstAdmin {
        email: "Owner@Example.test".into(),
        password: password.into(),
        display_name: "Grace".into(),
        agent_name: "Nova".into(),
        locale: "en".into(),
        timezone: "UTC".into(),
    }
}

#[tokio::test]
async fn first_admin_from_the_console_closes_bootstrap() {
    let db = fresh_db().await;
    let ttl = time::Duration::minutes(10);
    // A setup link handed out earlier...
    let BootstrapState::Issued { token: link, .. } = bootstrap::ensure_token(&db, ttl).await.expect("ensure")
    else {
        panic!("expected a fresh token");
    };
    // ...survives an attempt that fails the checks (weak password), and nothing is created.
    let weak = bootstrap::create_first_admin(&db, first_admin("short"), ttl, ttl).await;
    assert!(weak.is_err());
    assert!(!bootstrap::is_initialized(&db).await.expect("state"));
    assert!(matches!(
        bootstrap::ensure_token(&db, ttl).await.expect("ensure"),
        BootstrapState::Pending { .. }
    ));

    let out = bootstrap::create_first_admin(&db, first_admin(PW), ttl, ttl)
        .await
        .expect("first admin");
    let ctx = session::authenticate(&db, out.session.token.expose())
        .await
        .expect("auth")
        .expect("valid session");
    assert_eq!(ctx.user_id, out.user_id);

    // The earlier link no longer works, and a second administrator cannot be created this way.
    assert!(
        bootstrap::complete(&db, input(link.expose()), ttl, &SessionMeta::default())
            .await
            .is_err()
    );
    let again = bootstrap::create_first_admin(&db, first_admin(PW), ttl, ttl).await;
    assert_eq!(again.expect_err("closed").kind, bragnan_core::ErrorKind::Conflict);
}
