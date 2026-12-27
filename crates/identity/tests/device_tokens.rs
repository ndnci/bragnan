#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Device tokens: short access tokens, single-use refresh tokens and reuse detection.

use bragnan_db::testing::fresh_db;
use bragnan_identity::{
    auth::{self, LoginOutcome},
    bootstrap::{self, BootstrapInput, BootstrapState},
    session::{self, ACCESS_TTL, SessionKind, SessionMeta},
};

const PW: &str = "correct horse battery staple";

async fn setup() -> bragnan_db::Db {
    let db = fresh_db().await;
    let ttl = time::Duration::hours(1);
    let BootstrapState::Issued { token, .. } = bootstrap::ensure_token(&db, ttl).await.unwrap() else {
        panic!("token");
    };
    bootstrap::complete(
        &db,
        BootstrapInput {
            token: token.expose().clone(),
            email: "ada@example.test".into(),
            password: PW.into(),
            name: bragnan_identity::PersonName::split("Ada").unwrap(),
            locale: "en".into(),
            timezone: "UTC".into(),
        },
        ttl,
        &SessionMeta::default(),
    )
    .await
    .unwrap();
    db
}

async fn login(db: &bragnan_db::Db, kind: SessionKind) -> session::IssuedSession {
    match auth::login(
        db,
        "ada@example.test",
        PW.into(),
        kind,
        time::Duration::days(90),
        &SessionMeta::default(),
    )
    .await
    .unwrap()
    {
        LoginOutcome::Success(s) => s,
        LoginOutcome::SecondFactorRequired { .. } => panic!("no second factor here"),
        LoginOutcome::NoAccount => panic!("this account is there"),
    }
}

#[tokio::test]
async fn refresh_rotates_and_a_replayed_refresh_token_signs_the_device_out() {
    let db = setup().await;
    let meta = SessionMeta::default();
    let ttl = time::Duration::days(90);

    // Web sessions keep their cookie lifetime and have no refresh token.
    let web = login(&db, SessionKind::Web).await;
    assert!(web.refresh_token.is_none());
    assert!(web.expires_at > time::OffsetDateTime::now_utc() + time::Duration::days(80));

    let phone = login(&db, SessionKind::Mobile).await;
    let refresh1 = phone
        .refresh_token
        .as_ref()
        .expect("devices get a refresh token")
        .expose()
        .clone();
    assert!(refresh1.starts_with("bgr_"));
    assert!(phone.expires_at <= time::OffsetDateTime::now_utc() + ACCESS_TTL);
    assert!(
        session::authenticate(&db, phone.token.expose())
            .await
            .unwrap()
            .is_some()
    );

    // Refreshing replaces both tokens; the old access token stops working.
    let next = session::refresh(&db, &refresh1, ttl, &meta).await.unwrap();
    assert_eq!(next.id, phone.id);
    assert!(
        session::authenticate(&db, phone.token.expose())
            .await
            .unwrap()
            .is_none()
    );
    assert!(
        session::authenticate(&db, next.token.expose())
            .await
            .unwrap()
            .is_some()
    );
    let refresh2 = next.refresh_token.as_ref().unwrap().expose().clone();
    assert_ne!(refresh1, refresh2);

    // An access token ends after its short lifetime even though the session lives on.
    sqlx::query("UPDATE sessions SET access_expires_at = now() - interval '1 second' WHERE id = $1")
        .bind(phone.id)
        .execute(db.system())
        .await
        .unwrap();
    assert!(
        session::authenticate(&db, next.token.expose())
            .await
            .unwrap()
            .is_none()
    );
    let next = session::refresh(&db, &refresh2, ttl, &meta).await.unwrap();
    assert!(
        session::authenticate(&db, next.token.expose())
            .await
            .unwrap()
            .is_some()
    );

    // Someone replays an old refresh token: the device session ends for everyone holding it.
    assert!(session::refresh(&db, &refresh1, ttl, &meta).await.is_err());
    assert!(
        session::authenticate(&db, next.token.expose())
            .await
            .unwrap()
            .is_none()
    );
    let latest = next.refresh_token.unwrap().expose().clone();
    assert!(session::refresh(&db, &latest, ttl, &meta).await.is_err());
    let reason: String = sqlx::query_scalar(
        "SELECT metadata->>'reason' FROM audit_log WHERE action = 'auth.session.revoked' AND target_id = $1",
    )
    .bind(phone.id.to_string())
    .fetch_one(db.system())
    .await
    .unwrap();
    assert_eq!(reason, "refresh_token_reused");

    // The web session is untouched, and junk is refused.
    assert!(
        session::authenticate(&db, web.token.expose())
            .await
            .unwrap()
            .is_some()
    );
    assert!(session::refresh(&db, "bgr_nope", ttl, &meta).await.is_err());
    assert!(session::refresh(&db, "not-a-token", ttl, &meta).await.is_err());
}

#[tokio::test]
async fn revoking_a_device_stops_its_refresh_token() {
    let db = setup().await;
    let phone = login(&db, SessionKind::Cli).await;
    let ctx = session::authenticate(&db, phone.token.expose())
        .await
        .unwrap()
        .unwrap();
    assert!(session::revoke(&db, ctx.scope(), phone.id).await.unwrap());
    let refresh = phone.refresh_token.unwrap().expose().clone();
    assert!(
        session::refresh(&db, &refresh, time::Duration::days(90), &SessionMeta::default())
            .await
            .is_err()
    );
}
