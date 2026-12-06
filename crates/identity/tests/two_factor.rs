#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Two-step sign-in against PostgreSQL: enrolment, replay protection, challenge lockout, recovery
//! codes and key rotation.

use std::sync::Arc;

use bragnan_db::testing::fresh_db;
use bragnan_identity::{
    auth::{self, LoginOutcome},
    bootstrap::{self, BootstrapInput, BootstrapState},
    mfa::{self, Factor},
    session::{SessionKind, SessionMeta},
};
use bragnan_vault::{Envelope, Keyring, totp::Totp};

const PW: &str = "correct horse battery staple";

fn now() -> u64 {
    time::OffsetDateTime::now_utc().unix_timestamp() as u64
}

async fn challenge(db: &bragnan_db::Db) -> String {
    let out = auth::login(
        db,
        "ada@example.test",
        PW.into(),
        SessionKind::Mobile,
        time::Duration::hours(1),
        &SessionMeta::default(),
    )
    .await
    .unwrap();
    let LoginOutcome::SecondFactorRequired { challenge, .. } = out else {
        panic!("a second factor should be required");
    };
    challenge.expose().clone()
}

#[tokio::test]
async fn totp_enrolment_login_lockout_and_recovery() {
    let db = fresh_db().await;
    let env = Envelope::new(Arc::new(Keyring::from_key(1, [3u8; 32])));
    let ttl = time::Duration::hours(1);
    let BootstrapState::Issued { token, .. } = bootstrap::ensure_token(&db, ttl).await.unwrap() else {
        panic!("token");
    };
    let out = bootstrap::complete(
        &db,
        BootstrapInput {
            token: token.expose().clone(),
            email: "ada@example.test".into(),
            password: PW.into(),
            display_name: "Ada".into(),
            agent_name: "Nova".into(),
            locale: "en".into(),
            timezone: "UTC".into(),
        },
        ttl,
        &SessionMeta::default(),
    )
    .await
    .unwrap();
    let ctx = bragnan_identity::session::authenticate(&db, out.session.token.expose())
        .await
        .unwrap()
        .unwrap();
    let scope = ctx.scope();

    // Setting up does not turn it on until a code confirms it.
    let mut tx = db.scoped(scope).await.unwrap();
    let setup = mfa::begin_setup(&mut tx, &env, scope, "Bragnan", "ada@example.test")
        .await
        .unwrap();
    assert!(
        setup
            .uri
            .starts_with("otpauth://totp/Bragnan:ada%40example.test?secret=")
    );
    assert!(!mfa::status(&mut tx, scope).await.unwrap().enabled);
    tx.commit().await.unwrap();
    let totp = Totp::parse(&setup.secret).unwrap();
    // Nothing is stored in clear.
    let raw: Vec<u8> = sqlx::query_scalar("SELECT ciphertext FROM user_totp")
        .fetch_one(db.system())
        .await
        .unwrap();
    assert!(!String::from_utf8_lossy(&raw).contains(setup.secret.as_str()));

    let mut tx = db.scoped(scope).await.unwrap();
    assert!(mfa::confirm_setup(&mut tx, &env, scope, "12345").await.is_err());
    let first = totp.code_at(now()).0;
    let codes = mfa::confirm_setup(&mut tx, &env, scope, &first).await.unwrap();
    assert_eq!(codes.len(), mfa::RECOVERY_CODES);
    assert!(codes.iter().all(|c| c.expose().len() == 11));
    tx.commit().await.unwrap();

    // The password alone no longer signs in.
    let c = challenge(&db).await;
    // The code used to confirm cannot be replayed.
    let replay = mfa::complete_login(
        &db,
        &env,
        &c,
        &Factor::Code(first.clone()),
        ttl.into(),
        &SessionMeta::default(),
    )
    .await;
    assert!(replay.is_err());
    let (session, kind) = mfa::complete_login(
        &db,
        &env,
        &c,
        &Factor::Code(totp.code_at(now() + 30).0),
        ttl.into(),
        &SessionMeta::default(),
    )
    .await
    .unwrap();
    assert_eq!(kind, SessionKind::Mobile);
    assert!(session.token.expose().starts_with("bgs_"));
    // A used challenge is gone.
    assert!(
        mfa::complete_login(
            &db,
            &env,
            &c,
            &Factor::Recovery(codes[0].expose().clone()),
            ttl.into(),
            &SessionMeta::default()
        )
        .await
        .is_err()
    );

    // Five wrong answers lock a challenge, even for a right one afterwards.
    let c = challenge(&db).await;
    for _ in 0..mfa::MAX_ATTEMPTS {
        assert!(
            mfa::complete_login(
                &db,
                &env,
                &c,
                &Factor::Code("000000".into()),
                ttl.into(),
                &SessionMeta::default()
            )
            .await
            .is_err()
        );
    }
    let locked = mfa::complete_login(
        &db,
        &env,
        &c,
        &Factor::Recovery(codes[0].expose().clone()),
        ttl.into(),
        &SessionMeta::default(),
    )
    .await;
    assert_eq!(locked.unwrap_err().kind, bragnan_core::ErrorKind::Unauthenticated);

    // A recovery code works once, in any case and spacing.
    let c = challenge(&db).await;
    let typed = codes[0].expose().to_uppercase().replace('-', " ");
    mfa::complete_login(
        &db,
        &env,
        &c,
        &Factor::Recovery(typed.clone()),
        ttl.into(),
        &SessionMeta::default(),
    )
    .await
    .unwrap();
    let c = challenge(&db).await;
    assert!(
        mfa::complete_login(
            &db,
            &env,
            &c,
            &Factor::Recovery(typed),
            ttl.into(),
            &SessionMeta::default()
        )
        .await
        .is_err()
    );
    let mut tx = db.scoped(scope).await.unwrap();
    assert_eq!(mfa::status(&mut tx, scope).await.unwrap().recovery_codes_left, 9);
    tx.commit().await.unwrap();

    // Key rotation covers the seed.
    use base64::{Engine, engine::general_purpose::STANDARD};
    let ring = format!(
        "v1:{}\nv2:{}",
        STANDARD.encode([3u8; 32]),
        STANDARD.encode([4u8; 32])
    );
    let rotated = Envelope::new(Arc::new(Keyring::parse(&ring).unwrap()));
    assert!(bragnan_vault::rewrap::rewrap_batch(&db, &rotated).await.unwrap() >= 1);
    // (Forget the steps already used so the current code is accepted again.)
    sqlx::query("UPDATE user_totp SET last_step = 0")
        .execute(db.system())
        .await
        .unwrap();
    let c = challenge(&db).await;
    let rotated_only = Envelope::new(Arc::new(Keyring::from_key(2, [4u8; 32])));
    mfa::complete_login(
        &db,
        &rotated_only,
        &c,
        &Factor::Code(totp.code_at(now()).0),
        ttl.into(),
        &SessionMeta::default(),
    )
    .await
    .unwrap();

    // Turning it off needs a factor, then the password is enough again.
    let mut tx = db.scoped(scope).await.unwrap();
    assert!(
        mfa::disable(&mut tx, &rotated_only, scope, &Factor::Code("000000".into()))
            .await
            .is_err()
    );
    tx.rollback().await.unwrap();
    let mut tx = db.scoped(scope).await.unwrap();
    mfa::disable(
        &mut tx,
        &rotated_only,
        scope,
        &Factor::Recovery(codes[1].expose().clone()),
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();
    let out = auth::login(
        &db,
        "ada@example.test",
        PW.into(),
        SessionKind::Web,
        ttl,
        &SessionMeta::default(),
    )
    .await
    .unwrap();
    assert!(matches!(out, LoginOutcome::Success(_)));

    // An operator can turn it off for someone who lost everything.
    let mut tx = db.scoped(scope).await.unwrap();
    let again = mfa::begin_setup(&mut tx, &env, scope, "Bragnan", "ada@example.test")
        .await
        .unwrap();
    let again = Totp::parse(&again.secret).unwrap();
    mfa::confirm_setup(&mut tx, &env, scope, &again.code_at(now()).0)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    assert!(mfa::admin_reset(&db, "ADA@example.test").await.unwrap());
    assert!(!mfa::admin_reset(&db, "ada@example.test").await.unwrap());
    assert!(mfa::admin_reset(&db, "nobody@example.test").await.is_err());
    let out = auth::login(
        &db,
        "ada@example.test",
        PW.into(),
        SessionKind::Web,
        ttl,
        &SessionMeta::default(),
    )
    .await
    .unwrap();
    assert!(matches!(out, LoginOutcome::Success(_)));
}
