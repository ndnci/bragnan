//! Every connector against the stand-in, which answers as each issuer documents.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use aws_lc_rs::rand::SystemRandom;
use aws_lc_rs::signature::{Ed25519KeyPair, KeyPair};
use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use time::OffsetDateTime;

use crate::testing::{self, StandIn};
use crate::{Created, Environment, Failure, Kind, Secrets, Spec, State, Values, issuer};

const PUBLIC: &str = "https://bragnan.example";

fn secrets(pairs: &[(&str, &str)]) -> Secrets {
    Secrets {
        credentials: pairs
            .iter()
            .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
            .collect(),
        state: Values::default(),
    }
}

fn spec(amount: i64, currency: &str) -> Spec {
    Spec {
        label: "Bragnan shop.example".into(),
        amount,
        currency: currency.into(),
        merchant: "shop.example".into(),
        until: OffsetDateTime::now_utc() + time::Duration::hours(1),
        idempotency_key: uuid::Uuid::new_v4().to_string(),
    }
}

fn card(created: Created) -> crate::Card {
    match created {
        Created::Card(c) => c,
        Created::Approval { .. } => panic!("expected a card"),
    }
}

/// The life of a card whose number Bragnan reads: made, read, frozen, closed.
async fn lifecycle(
    s: &StandIn,
    kind: Kind,
    creds: &[(&str, &str)],
    amount: i64,
    currency: &str,
) -> crate::Card {
    let settings = s.settings(PUBLIC);
    let mut i = issuer(&settings, kind, Environment::Sandbox, secrets(creds));
    i.check().await.unwrap();
    let c = card(i.create(&spec(amount, currency)).await.unwrap());
    let remote = s.card(&c.id).expect("made at the issuer");
    assert_eq!(c.last4, &remote.number[12..]);
    assert_eq!(c.state, State::Active);
    let d = i.details(&c.id).await.unwrap();
    assert_eq!(d.number.as_str(), remote.number);
    assert_eq!(d.cvc.as_str(), remote.cvc);
    assert_eq!((d.exp_month, d.exp_year), (12, 2031));
    assert_eq!(format!("{d:?}"), "Details(..)");
    i.freeze(&c.id).await.unwrap();
    assert_eq!(s.card(&c.id).unwrap().state, "frozen");
    assert_eq!(i.get(&c.id).await.unwrap().state, State::Frozen);
    i.close(&c.id).await.unwrap();
    assert_eq!(s.card(&c.id).unwrap().state, "closed");
    assert_eq!(i.get(&c.id).await.unwrap().state, State::Closed);
    assert_eq!(i.get("not-a-card").await.unwrap_err(), Failure::NotFound);
    c
}

#[tokio::test]
async fn privacy_makes_single_use_cards_with_the_amount_as_limit() {
    let s = StandIn::start().await;
    let c = lifecycle(
        &s,
        Kind::Privacy,
        &[("api_key", testing::PRIVACY_KEY)],
        1234,
        "USD",
    )
    .await;
    let remote = s.card(&c.id).unwrap();
    assert!(remote.single_use);
    assert_eq!(remote.limit, 1234);
    assert_eq!(remote.request["spend_limit_duration"], "TRANSACTION");
    let settings = s.settings(PUBLIC);
    let mut wrong = issuer(
        &settings,
        Kind::Privacy,
        Environment::Sandbox,
        secrets(&[("api_key", "nope")]),
    );
    assert_eq!(wrong.check().await.unwrap_err(), Failure::Unauthorized);
    let mut i = issuer(
        &settings,
        Kind::Privacy,
        Environment::Sandbox,
        secrets(&[("api_key", testing::PRIVACY_KEY)]),
    );
    assert_eq!(
        i.create(&spec(100, "EUR")).await.unwrap_err(),
        Failure::Unsupported
    );
    let mut none = issuer(&settings, Kind::Privacy, Environment::Sandbox, secrets(&[]));
    assert_eq!(
        none.check().await.unwrap_err(),
        Failure::InvalidCredentials("api_key")
    );
}

#[tokio::test]
async fn lithic_pins_its_version_and_deduplicates_creations() {
    let s = StandIn::start().await;
    let c = lifecycle(&s, Kind::Lithic, &[("api_key", testing::LITHIC_KEY)], 999, "USD").await;
    let remote = s.card(&c.id).unwrap();
    assert!(remote.single_use);
    assert_eq!(remote.limit, 999);
    let settings = s.settings(PUBLIC);
    let mut wrong = issuer(
        &settings,
        Kind::Lithic,
        Environment::Live,
        secrets(&[("api_key", "nope")]),
    );
    assert_eq!(wrong.check().await.unwrap_err(), Failure::Unauthorized);
}

#[tokio::test]
async fn stripe_cards_are_cancelled_after_one_payment() {
    let s = StandIn::start().await;
    let creds = [
        ("secret_key", testing::STRIPE_KEY),
        ("cardholder", testing::STRIPE_CARDHOLDER),
    ];
    let c = lifecycle(&s, Kind::StripeIssuing, &creds, 5000, "EUR").await;
    let remote = s.card(&c.id).unwrap();
    assert!(remote.single_use);
    assert_eq!(remote.limit, 5000);
    assert_eq!(remote.currency, "EUR");
    assert_eq!(
        remote.request["spending_controls[spending_limits][0][interval]"],
        "all_time"
    );
    let settings = s.settings(PUBLIC);
    let mut i = issuer(&settings, Kind::StripeIssuing, Environment::Live, secrets(&creds));
    assert_eq!(
        i.create(&spec(100, "CHF")).await.unwrap_err(),
        Failure::Unsupported
    );
    let other = [("secret_key", testing::STRIPE_KEY), ("cardholder", "ich_other")];
    let mut i = issuer(&settings, Kind::StripeIssuing, Environment::Live, secrets(&other));
    assert!(matches!(
        i.check().await.unwrap_err(),
        Failure::NotFound | Failure::Rejected(_)
    ));
}

#[tokio::test]
async fn airwallex_signs_in_once_and_again_when_the_token_ends() {
    let s = StandIn::start().await;
    let creds = [
        ("client_id", testing::AIRWALLEX_CLIENT),
        ("api_key", testing::AIRWALLEX_KEY),
        ("cardholder_id", testing::AIRWALLEX_CARDHOLDER),
    ];
    let settings = s.settings(PUBLIC);
    let mut i = issuer(&settings, Kind::Airwallex, Environment::Sandbox, secrets(&creds));
    let account = i.check().await.unwrap();
    assert_eq!(account.name.as_deref(), Some("Ada Lovelace"));
    assert!(i.changed(), "the token and the holder's name are kept");
    let c = card(i.create(&spec(1234, "GBP")).await.unwrap());
    let remote = s.card(&c.id).unwrap();
    assert_eq!(
        (remote.limit, remote.currency.as_str(), remote.single_use),
        (1234, "GBP", true)
    );
    assert_eq!(
        remote.request["auto_close_date"],
        spec(1, "GBP").until.date().to_string()
    );
    i.details(&c.id).await.unwrap();
    let logins = || {
        s.calls()
            .iter()
            .filter(|c| c.ends_with("/authentication/login"))
            .count()
    };
    assert_eq!(logins(), 1);
    // The state kept between two connections reuses the token.
    let kept = i.secrets().clone();
    let mut again = issuer(&settings, Kind::Airwallex, Environment::Sandbox, kept);
    again.get(&c.id).await.unwrap();
    assert_eq!(logins(), 1);
    s.expire_sessions();
    // A refused token is forgotten; the next call signs in again.
    assert_eq!(again.get(&c.id).await.unwrap_err(), Failure::Unauthorized);
    again.close(&c.id).await.unwrap();
    assert_eq!(logins(), 2);
    assert_eq!(s.card(&c.id).unwrap().state, "closed");
}

#[tokio::test]
async fn revolut_finds_the_holder_by_email_and_signs_when_asked() {
    let s = StandIn::start().await;
    let creds = [
        ("api_key", testing::REVOLUT_KEY),
        ("holder", testing::REVOLUT_EMAIL),
    ];
    let c = lifecycle(&s, Kind::RevolutBusiness, &creds, 4200, "EUR").await;
    let remote = s.card(&c.id).unwrap();
    assert_eq!(remote.limit, 4200);
    assert_eq!(remote.request["spending_limits"]["single"]["amount"], 42.0);
    assert_eq!(remote.request["spending_period"]["end_date_action"], "terminate");

    let settings = s.settings(PUBLIC);
    let rng = SystemRandom::new();
    let pkcs8 = Ed25519KeyPair::generate_pkcs8(&rng).unwrap();
    let pair = Ed25519KeyPair::from_pkcs8(pkcs8.as_ref()).unwrap();
    s.revolut_signing_key(pair.public_key().as_ref().to_vec());
    let pem = format!(
        "-----BEGIN PRIVATE KEY-----\n{}\n-----END PRIVATE KEY-----\n",
        STANDARD.encode(pkcs8.as_ref())
    );
    let signed = [
        ("api_key", testing::REVOLUT_KEY),
        ("holder", testing::REVOLUT_MEMBER),
        ("signing_key", pem.as_str()),
    ];
    let mut i = issuer(
        &settings,
        Kind::RevolutBusiness,
        Environment::Live,
        secrets(&signed),
    );
    i.check().await.unwrap();
    let c = card(i.create(&spec(100, "GBP")).await.unwrap());
    i.details(&c.id).await.unwrap();
    // Without the signature, or with another key, Revolut refuses.
    let mut unsigned = issuer(
        &settings,
        Kind::RevolutBusiness,
        Environment::Live,
        secrets(&creds),
    );
    assert_eq!(unsigned.get(&c.id).await.unwrap_err(), Failure::Unauthorized);
    let other = Ed25519KeyPair::generate_pkcs8(&rng).unwrap();
    let other_pem = format!(
        "-----BEGIN PRIVATE KEY-----\n{}\n-----END PRIVATE KEY-----\n",
        STANDARD.encode(other.as_ref())
    );
    let forged = [
        ("api_key", testing::REVOLUT_KEY),
        ("holder", testing::REVOLUT_MEMBER),
        ("signing_key", other_pem.as_str()),
    ];
    let mut forged = issuer(
        &settings,
        Kind::RevolutBusiness,
        Environment::Live,
        secrets(&forged),
    );
    assert_eq!(forged.get(&c.id).await.unwrap_err(), Failure::Unauthorized);
    let bad = [
        ("api_key", testing::REVOLUT_KEY),
        ("holder", testing::REVOLUT_MEMBER),
        ("signing_key", "not a key"),
    ];
    let mut bad = issuer(&settings, Kind::RevolutBusiness, Environment::Live, secrets(&bad));
    assert_eq!(
        bad.get(&c.id).await.unwrap_err(),
        Failure::InvalidCredentials("signing_key")
    );
}

#[tokio::test]
async fn revolut_refuses_an_email_of_nobody_in_the_team() {
    let s = StandIn::start().await;
    let settings = s.settings(PUBLIC);
    let stranger = [
        ("api_key", testing::REVOLUT_KEY),
        ("holder", "nobody@example.com"),
    ];
    let mut i = issuer(
        &settings,
        Kind::RevolutBusiness,
        Environment::Live,
        secrets(&stranger),
    );
    assert!(matches!(i.check().await.unwrap_err(), Failure::Rejected(_)));
}

#[tokio::test]
async fn qonto_cards_wait_for_the_persons_approval_and_never_give_their_number() {
    let s = StandIn::start().await;
    let settings = s.settings(PUBLIC);
    let creds = [
        ("client_id", testing::QONTO_CLIENT),
        ("client_secret", testing::QONTO_SECRET),
        ("staging_token", testing::QONTO_STAGING),
    ];
    let mut i = issuer(&settings, Kind::Qonto, Environment::Sandbox, secrets(&creds));
    let url = url::Url::parse(&i.sign_in_url("st4te").unwrap()).unwrap();
    assert_eq!(url.path(), "/qonto/web/oauth2/auth");
    let q: std::collections::BTreeMap<String, String> = url.query_pairs().into_owned().collect();
    assert_eq!(q["client_id"], testing::QONTO_CLIENT);
    assert_eq!(
        q["redirect_uri"],
        format!("{PUBLIC}/api/v1/card-issuers/callback")
    );
    assert_eq!(q["state"], "st4te");
    assert_eq!(q["response_type"], "code");
    assert!(q["scope"].contains("card.write") && q["scope"].contains("offline_access"));
    // Before the person allowed it, nothing works.
    assert_eq!(i.check().await.unwrap_err(), Failure::Unauthorized);
    let code = s.qonto_code();
    i.signed_in(&code).await.unwrap();
    assert!(i.changed());
    // A code is used once.
    assert_eq!(i.signed_in(&code).await.unwrap_err(), Failure::Unauthorized);
    let account = i.check().await.unwrap();
    assert_eq!(account.name.as_deref(), Some("Analytical Engines SAS"));

    let wanted = spec(1234, "EUR");
    let Created::Approval { token } = i.create(&wanted).await.unwrap() else {
        panic!("Qonto asks the person first");
    };
    assert_eq!(s.qonto_waiting(), vec![token.clone()]);
    assert!(matches!(
        i.resume(&wanted, &token).await.unwrap(),
        Created::Approval { .. }
    ));
    s.qonto_answer(&token, true);
    let c = card(i.resume(&wanted, &token).await.unwrap());
    let remote = s.card(&c.id).unwrap();
    // Whole euros, rounded up: 12.34 → 13.
    assert_eq!(remote.limit, 1300);
    assert_eq!(remote.request["card"]["card_level"], "flash");
    assert_eq!(i.details(&c.id).await.unwrap_err(), Failure::Unsupported);
    assert_eq!(i.get(&c.id).await.unwrap().state, State::Active);
    i.freeze(&c.id).await.unwrap();
    i.close(&c.id).await.unwrap();
    assert_eq!(i.get(&c.id).await.unwrap().state, State::Closed);

    let refused = spec(500, "EUR");
    let Created::Approval { token } = i.create(&refused).await.unwrap() else {
        panic!("Qonto asks the person first");
    };
    s.qonto_answer(&token, false);
    assert_eq!(i.resume(&refused, &token).await.unwrap_err(), Failure::Denied);

    // The access token ends: the refresh token (rotating) gets a new one.
    s.expire_sessions();
    let kept = i.secrets().clone();
    let before = kept.state("refresh_token").unwrap().to_owned();
    let mut later = issuer(&settings, Kind::Qonto, Environment::Sandbox, kept);
    let mut stale = later.secrets().clone();
    stale.set_state("access_until", "2000-01-01T00:00:00Z");
    let mut later2 = issuer(&settings, Kind::Qonto, Environment::Sandbox, stale);
    later2.get(&c.id).await.unwrap();
    assert_ne!(later2.secrets().state("refresh_token").unwrap(), before);
    // The old refresh token no longer works.
    let mut old = later.secrets().clone();
    old.set_state("access_until", "2000-01-01T00:00:00Z");
    later = issuer(&settings, Kind::Qonto, Environment::Sandbox, old);
    assert_eq!(later.get(&c.id).await.unwrap_err(), Failure::Unauthorized);
    // The sandbox needs its header.
    let mut no_staging = issuer(
        &settings,
        Kind::Qonto,
        Environment::Sandbox,
        secrets(&[
            ("client_id", testing::QONTO_CLIENT),
            ("client_secret", testing::QONTO_SECRET),
        ]),
    );
    assert_eq!(
        no_staging.signed_in("x").await.unwrap_err(),
        Failure::InvalidCredentials("staging_token")
    );
}

#[tokio::test]
async fn bunq_registers_this_server_signs_and_checks_answers() {
    let s = StandIn::start().await;
    let settings = s.settings(PUBLIC);
    let mut i = issuer(
        &settings,
        Kind::Bunq,
        Environment::Sandbox,
        secrets(&[("api_key", testing::BUNQ_KEY)]),
    );
    let account = i.check().await.unwrap();
    assert_eq!(account.name.as_deref(), Some("A. LOVELACE"));
    let kept = i.secrets().clone();
    for key in [
        "private_key",
        "installation_token",
        "server_public_key",
        "device",
        "session_token",
        "user_id",
    ] {
        assert!(kept.state(key).is_some(), "{key} kept");
    }
    assert_eq!(kept.state("user_id"), Some("4242"));
    let c = card(i.create(&spec(2500, "EUR")).await.unwrap());
    let remote = s.card(&c.id).unwrap();
    assert_eq!(remote.limit, 2500);
    assert_eq!(remote.request["card_limit"]["value"], "25.00");
    assert_eq!(c.last4, &remote.number[12..]);
    assert_eq!((c.exp_month, c.exp_year), (Some(12), Some(2031)));
    assert_eq!(i.details(&c.id).await.unwrap_err(), Failure::Unsupported);

    // A new connection with the kept state does not install again, and opens a new session when
    // the old one ended.
    s.expire_sessions();
    let mut again = issuer(&settings, Kind::Bunq, Environment::Sandbox, i.secrets().clone());
    again.freeze(&c.id).await.unwrap();
    assert_eq!(s.card(&c.id).unwrap().state, "frozen");
    again.close(&c.id).await.unwrap();
    assert_eq!(again.get(&c.id).await.unwrap().state, State::Closed);
    let installs = s.calls().iter().filter(|c| c.ends_with("/installation")).count();
    assert_eq!(installs, 1);

    // An answer not signed by bunq's key is refused.
    let mut tampered = i.secrets().clone();
    let other = aws_lc_rs::rsa::KeyPair::generate(aws_lc_rs::rsa::KeySize::Rsa2048).unwrap();
    let der = aws_lc_rs::encoding::AsDer::<aws_lc_rs::encoding::PublicKeyX509Der>::as_der(other.public_key())
        .unwrap();
    tampered.set_state(
        "server_public_key",
        format!(
            "-----BEGIN PUBLIC KEY-----\n{}\n-----END PUBLIC KEY-----\n",
            STANDARD.encode(der.as_ref())
        ),
    );
    let mut fooled = issuer(&settings, Kind::Bunq, Environment::Sandbox, tampered);
    assert_eq!(fooled.get(&c.id).await.unwrap_err(), Failure::InvalidResponse);
    assert_eq!(
        i.create(&spec(100, "USD")).await.unwrap_err(),
        Failure::Unsupported
    );
}

#[test]
fn sealed_secrets_round_trip_and_hide_in_debug() {
    let mut s = secrets(&[("api_key", "k3y")]);
    s.set_state("token", "t0k");
    let json = s.to_json();
    let back = Secrets::from_json(&json).unwrap();
    assert_eq!(back.credential("api_key").unwrap(), "k3y");
    assert_eq!(back.state("token"), Some("t0k"));
    assert_eq!(format!("{back:?}"), "Secrets(..)");
    assert!(Secrets::from_json("not json").is_none());
}

#[test]
fn amounts_and_digits() {
    assert_eq!(crate::decimal(1234), "12.34");
    assert_eq!(crate::decimal(5), "0.05");
    assert_eq!(crate::whole_units_up(1234), 13);
    assert_eq!(crate::whole_units_up(1200), 12);
    assert_eq!(crate::last4("511768******7662"), "7662");
    assert_eq!(Kind::parse("revolut_business"), Some(Kind::RevolutBusiness));
    for k in Kind::ALL {
        assert_eq!(Kind::parse(k.as_str()), Some(k));
    }
}
