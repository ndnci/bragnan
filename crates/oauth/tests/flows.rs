#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Sign-in flows against the fake authorization server: configured apps (mail) and MCP servers
//! found by discovery, with PKCE, single-use state bound to the person, sealed tokens, refresh with
//! rotation, reconnection when the grant is gone, and revocation on removal.

use std::sync::Arc;

use axum::{
    Router,
    http::{StatusCode, header},
    response::IntoResponse,
    routing::post,
};
use bragnan_core::ErrorKind;
use bragnan_db::{Db, Scope, sqlx, testing::fresh_db};
use bragnan_oauth::testing::{self, FakeAuth, Options};
use bragnan_oauth::{Clients, Failure, Provider, Purpose, connections, discovery, flow};
use bragnan_vault::{Envelope, Keyring};
use serde_json::json;
use uuid::Uuid;

async fn seed(db: &Db, email: &str) -> Scope {
    let tenant = Uuid::now_v7();
    let user = Uuid::now_v7();
    sqlx::query("INSERT INTO tenants (id, name) VALUES ($1, 't')")
        .bind(tenant)
        .execute(db.system())
        .await
        .unwrap();
    sqlx::query("INSERT INTO users (id, tenant_id, email, display_name) VALUES ($1, $2, $3, 'U')")
        .bind(user)
        .bind(tenant)
        .bind(email)
        .execute(db.system())
        .await
        .unwrap();
    Scope {
        tenant_id: tenant,
        user_id: user,
    }
}

fn envelope() -> Envelope {
    Envelope::new(Arc::new(Keyring::from_key(1, [7u8; 32])))
}

fn clients(fake: &FakeAuth, more: &[&str]) -> Clients {
    let mut private = vec![fake.issuer.clone()];
    private.extend(more.iter().map(|s| (*s).to_owned()));
    Clients {
        google: Some(Arc::new(fake.app())),
        microsoft: None,
        dropbox: None,
        google_drive_full: false,
        redirect_uri: "http://bragnan.invalid/api/v1/oauth/callback".into(),
        private_origins: Arc::new(private),
        subscriptions: Arc::default(),
    }
}

fn mail(provider: Provider) -> flow::Start {
    flow::Start {
        provider,
        purpose: Purpose::Mail,
        target_id: None,
        connection_id: None,
        extra: json!({ "label": "Work" }),
        login_hint: None,
    }
}

/// Signs in with the configured app and returns the connection.
async fn connect(db: &Db, env: &Envelope, c: &Clients, fake: &FakeAuth, who: Scope) -> Uuid {
    let url = flow::begin(db, env, c, who, mail(Provider::Google), None)
        .await
        .unwrap();
    let back = fake.consent(&url).await;
    let done = flow::complete(db, env, c, who, &back["state"], Some(&back["code"]), None)
        .await
        .unwrap();
    done.connection_id
}

#[tokio::test]
async fn configured_app_signs_in_with_pkce_and_seals_the_tokens() {
    let db = fresh_db().await;
    let env = envelope();
    let fake = testing::start(Options::default()).await;
    let c = clients(&fake, &[]);
    let ada = seed(&db, "ada@example.test").await;

    let url = flow::begin(&db, &env, &c, ada, mail(Provider::Google), None)
        .await
        .unwrap();
    let parsed = bragnan_net::Url::parse(&url).unwrap();
    let q: std::collections::HashMap<_, _> = parsed.query_pairs().into_owned().collect();
    assert!(url.starts_with(&format!("{}/authorize?", fake.issuer)));
    assert_eq!(q["client_id"], testing::CLIENT_ID);
    assert_eq!(q["code_challenge_method"], "S256");
    assert_eq!(q["access_type"], "offline");
    assert!(q["scope"].contains("https://mail.google.com/"));
    assert!(q["state"].starts_with("bgs_"));
    assert!(!url.contains("test-secret"));

    // Only a hash of the state is stored.
    let stored: i64 =
        sqlx::query_scalar("SELECT count(*) FROM oauth_attempts WHERE state_hash = sha256($1::bytea)")
            .bind(q["state"].as_bytes())
            .fetch_one(db.system())
            .await
            .unwrap();
    assert_eq!(stored, 1);

    let back = fake.consent(&url).await;
    let done = flow::complete(&db, &env, &c, ada, &back["state"], Some(&back["code"]), None)
        .await
        .unwrap();
    assert_eq!(done.provider, Provider::Google);
    assert_eq!(done.purpose, Purpose::Mail);
    assert_eq!(done.account, "ada@example.org");
    assert_eq!(done.extra["label"], "Work");
    assert!(!done.renewed);

    // The state works once.
    let again = flow::complete(&db, &env, &c, ada, &back["state"], Some(&back["code"]), None).await;
    assert!(matches!(again, Err(Failure::Expired)));

    let mut tx = db.scoped(ada).await.unwrap();
    let list = connections::list(&mut tx).await.unwrap();
    tx.commit().await.unwrap();
    assert_eq!(list.len(), 1);
    assert_eq!(list[0].status, "active");
    assert!(list[0].has_refresh_token);
    assert!(
        list[0]
            .scopes_granted
            .iter()
            .any(|s| s == "https://mail.google.com/")
    );

    let token = connections::access_token(&db, &env, &c, ada, done.connection_id)
        .await
        .unwrap();
    assert!(fake.accepts(&token));

    // At rest, only ciphertext.
    let raw: Vec<u8> = sqlx::query_scalar("SELECT ciphertext FROM oauth_connections WHERE id = $1")
        .bind(done.connection_id)
        .fetch_one(db.system())
        .await
        .unwrap();
    let needle = token.as_bytes();
    assert!(!raw.windows(needle.len()).any(|w| w == needle));

    let log = fake.log();
    assert_eq!(log, vec!["authorize", "token:authorization_code"]);
}

#[tokio::test]
async fn the_attempt_belongs_to_the_person_who_started_it() {
    let db = fresh_db().await;
    let env = envelope();
    let fake = testing::start(Options::default()).await;
    let c = clients(&fake, &[]);
    let ada = seed(&db, "ada@example.test").await;
    let bob = seed(&db, "bob@example.test").await;

    let url = flow::begin(&db, &env, &c, ada, mail(Provider::Google), None)
        .await
        .unwrap();
    let back = fake.consent(&url).await;
    let stolen = flow::complete(&db, &env, &c, bob, &back["state"], Some(&back["code"]), None).await;
    assert!(matches!(stolen, Err(Failure::Expired)));
    let mut tx = db.scoped(bob).await.unwrap();
    assert!(connections::list(&mut tx).await.unwrap().is_empty());
    tx.commit().await.unwrap();

    // Bob's try did not use it up.
    flow::complete(&db, &env, &c, ada, &back["state"], Some(&back["code"]), None)
        .await
        .unwrap();
}

#[tokio::test]
async fn refusal_missing_scopes_and_unconfigured_providers() {
    let db = fresh_db().await;
    let env = envelope();
    let fake = testing::start(Options {
        deny: true,
        ..Options::default()
    })
    .await;
    let c = clients(&fake, &[]);
    let ada = seed(&db, "ada@example.test").await;

    let url = flow::begin(&db, &env, &c, ada, mail(Provider::Google), None)
        .await
        .unwrap();
    let back = fake.consent(&url).await;
    assert_eq!(back["error"], "access_denied");
    let r = flow::complete(&db, &env, &c, ada, &back["state"], None, Some(&back["error"])).await;
    assert!(matches!(r, Err(Failure::Denied)));

    fake.set_options(Options {
        granted: Some("openid email".into()),
        ..Options::default()
    });
    let url = flow::begin(&db, &env, &c, ada, mail(Provider::Google), None)
        .await
        .unwrap();
    let back = fake.consent(&url).await;
    let r = flow::complete(&db, &env, &c, ada, &back["state"], Some(&back["code"]), None).await;
    assert!(matches!(r, Err(Failure::MissingScopes)));

    let r = flow::begin(&db, &env, &c, ada, mail(Provider::Microsoft), None).await;
    assert_eq!(r.unwrap_err().kind, ErrorKind::Unavailable);

    // A forged state is refused without any request.
    let r = flow::complete(&db, &env, &c, ada, "bgs_forged", Some("code-1"), None).await;
    assert!(matches!(r, Err(Failure::Expired)));
}

#[tokio::test]
async fn open_attempts_are_limited() {
    let db = fresh_db().await;
    let env = envelope();
    let fake = testing::start(Options::default()).await;
    let c = clients(&fake, &[]);
    let ada = seed(&db, "ada@example.test").await;
    for _ in 0..10 {
        flow::begin(&db, &env, &c, ada, mail(Provider::Google), None)
            .await
            .unwrap();
    }
    let r = flow::begin(&db, &env, &c, ada, mail(Provider::Google), None).await;
    assert_eq!(r.unwrap_err().kind, ErrorKind::RateLimited);
}

#[tokio::test]
async fn tokens_are_refreshed_with_rotation_and_a_lost_grant_needs_a_new_sign_in() {
    let db = fresh_db().await;
    let env = envelope();
    // Shorter than the refresh margin: every use refreshes.
    let fake = testing::start(Options {
        expires_in: 30,
        ..Options::default()
    })
    .await;
    let c = clients(&fake, &[]);
    let ada = seed(&db, "ada@example.test").await;
    let id = connect(&db, &env, &c, &fake, ada).await;

    let first = connections::access_token(&db, &env, &c, ada, id).await.unwrap();
    let second = connections::access_token(&db, &env, &c, ada, id).await.unwrap();
    assert_ne!(*first, *second);
    assert!(fake.accepts(&second));
    let refreshes = fake.log().iter().filter(|l| *l == "token:refresh_token").count();
    // The rotated refresh token was kept: the second refresh succeeded.
    assert_eq!(refreshes, 2);

    let mut tx = db.scoped(ada).await.unwrap();
    let conn = connections::get(&mut tx, id).await.unwrap();
    tx.commit().await.unwrap();
    assert!(conn.refreshed_at.is_some());
    assert_eq!(conn.status, "active");

    // The person withdrew access at the provider.
    fake.revoke_everything();
    let e = connections::access_token(&db, &env, &c, ada, id)
        .await
        .unwrap_err();
    assert_eq!(e.kind, ErrorKind::Conflict);
    let mut tx = db.scoped(ada).await.unwrap();
    assert_eq!(
        connections::get(&mut tx, id).await.unwrap().status,
        "needs_reconnect"
    );
    tx.commit().await.unwrap();

    // No more requests until the person signs in again.
    let before = fake.log().len();
    let e = connections::access_token(&db, &env, &c, ada, id)
        .await
        .unwrap_err();
    assert_eq!(e.kind, ErrorKind::Conflict);
    assert_eq!(fake.log().len(), before);

    // Checking reports the state instead of failing.
    let checked = connections::check(&db, &env, &c, ada, id).await.unwrap();
    assert_eq!(checked.status, "needs_reconnect");
}

#[tokio::test]
async fn signing_in_again_renews_the_same_connection() {
    let db = fresh_db().await;
    let env = envelope();
    let fake = testing::start(Options::default()).await;
    let c = clients(&fake, &[]);
    let ada = seed(&db, "ada@example.test").await;
    let id = connect(&db, &env, &c, &fake, ada).await;
    fake.revoke_everything();
    assert!(connections::check(&db, &env, &c, ada, id).await.is_ok());

    let start = flow::Start {
        connection_id: Some(id),
        ..mail(Provider::Google)
    };
    let url = flow::begin(&db, &env, &c, ada, start, None).await.unwrap();
    let back = fake.consent(&url).await;
    let done = flow::complete(&db, &env, &c, ada, &back["state"], Some(&back["code"]), None)
        .await
        .unwrap();
    assert!(done.renewed);
    assert_eq!(done.connection_id, id);
    let mut tx = db.scoped(ada).await.unwrap();
    let list = connections::list(&mut tx).await.unwrap();
    tx.commit().await.unwrap();
    assert_eq!(list.len(), 1);
    assert_eq!(list[0].status, "active");
}

#[tokio::test]
async fn removing_a_connection_revokes_it_and_hides_it_from_others() {
    let db = fresh_db().await;
    let env = envelope();
    let fake = testing::start(Options::default()).await;
    let c = clients(&fake, &[]);
    let ada = seed(&db, "ada@example.test").await;
    let bob = seed(&db, "bob@example.test").await;
    let id = connect(&db, &env, &c, &fake, ada).await;

    // Someone else's connection does not exist for Bob.
    let e = connections::remove(&db, &env, &c, bob, id).await.unwrap_err();
    assert_eq!(e.kind, ErrorKind::NotFound);
    let e = connections::access_token(&db, &env, &c, bob, id)
        .await
        .unwrap_err();
    assert_eq!(e.kind, ErrorKind::NotFound);

    assert!(connections::remove(&db, &env, &c, ada, id).await.unwrap());
    assert_eq!(fake.revoked().len(), 1);
    assert!(fake.revoked()[0].starts_with("rt-"));
    let mut tx = db.scoped(ada).await.unwrap();
    assert!(connections::list(&mut tx).await.unwrap().is_empty());
    tx.commit().await.unwrap();
    let audited: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM audit_log WHERE action = 'oauth.connection.removed' AND target_id = $1",
    )
    .bind(id.to_string())
    .fetch_one(db.system())
    .await
    .unwrap();
    assert_eq!(audited, 1);
}

/// An MCP server that only answers "sign in first", pointing at the fake's resource metadata.
async fn protected_server(fake: &FakeAuth) -> String {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}/mcp", listener.local_addr().unwrap());
    let challenge = format!(r#"Bearer resource_metadata="{}""#, fake.resource_metadata_url());
    let app = Router::new().route(
        "/mcp",
        post(move || {
            let challenge = challenge.clone();
            async move { (StatusCode::UNAUTHORIZED, [(header::WWW_AUTHENTICATE, challenge)]).into_response() }
        }),
    );
    tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });
    fake.protect(&url);
    url
}

fn origin(url: &str) -> String {
    bragnan_net::Url::parse(url)
        .unwrap()
        .origin()
        .ascii_serialization()
}

#[tokio::test]
async fn mcp_servers_are_found_registered_and_signed_in_for_their_resource() {
    let db = fresh_db().await;
    let env = envelope();
    let fake = testing::start(Options::default()).await;
    let server = protected_server(&fake).await;
    let c = clients(&fake, &[&origin(&server)]);
    let ada = seed(&db, "ada@example.test").await;

    let found = discovery::discover(&c, &server).await.unwrap();
    assert_eq!(found.issuer, fake.issuer);
    assert_eq!(found.resource, server);
    assert_eq!(found.scopes, vec!["notes"]);
    let client = discovery::register(&c, &found).await.unwrap();
    assert!(client.client_id.starts_with("dyn-client-"));
    assert!(client.client_secret.is_none());

    let start = flow::Start {
        provider: Provider::Mcp,
        purpose: Purpose::Mcp,
        target_id: None,
        connection_id: None,
        extra: json!({}),
        login_hint: None,
    };
    let sign_in = flow::McpSignIn {
        server: found,
        client,
        name: "Notes".into(),
    };
    let url = flow::begin(&db, &env, &c, ada, start, Some(flow::Own::Mcp(sign_in)))
        .await
        .unwrap();
    assert!(url.contains("resource="));
    let back = fake.consent(&url).await;
    let done = flow::complete(&db, &env, &c, ada, &back["state"], Some(&back["code"]), None)
        .await
        .unwrap();
    assert_eq!(done.provider, Provider::Mcp);
    assert_eq!(done.account, "Notes");

    let token = connections::access_token(&db, &env, &c, ada, done.connection_id)
        .await
        .unwrap();
    // Issued for this server only.
    assert!(fake.accepts(&token));
    fake.expire_access_tokens();
    let renewed = connections::check(&db, &env, &c, ada, done.connection_id)
        .await
        .unwrap();
    assert_eq!(renewed.status, "active");
    assert!(
        connections::remove(&db, &env, &c, ada, done.connection_id)
            .await
            .unwrap()
    );
}

#[tokio::test]
async fn mcp_discovery_refuses_what_it_cannot_use_safely() {
    let fake = testing::start(Options {
        pkce: false,
        ..Options::default()
    })
    .await;
    let server = protected_server(&fake).await;
    let c = clients(&fake, &[&origin(&server)]);
    assert!(matches!(
        discovery::discover(&c, &server).await,
        Err(Failure::NoPkce)
    ));

    fake.set_options(Options {
        registration: false,
        ..Options::default()
    });
    let found = discovery::discover(&c, &server).await.unwrap();
    assert!(matches!(
        discovery::register(&c, &found).await,
        Err(Failure::NoRegistration)
    ));

    // One that reads a client's own document instead takes Bragnan's, once it has a public address.
    fake.set_options(Options {
        registration: false,
        client_documents: true,
        ..Options::default()
    });
    let found = discovery::discover(&c, &server).await.unwrap();
    assert!(matches!(
        discovery::register(&c, &found).await,
        Err(Failure::NoRegistration)
    ));
    assert!(discovery::client_document(&c).is_none());
    let public = Clients {
        redirect_uri: "https://bragnan.example/api/v1/oauth/callback".into(),
        ..c.clone()
    };
    let client = discovery::register(&public, &found).await.unwrap();
    assert_eq!(
        client.client_id,
        "https://bragnan.example/api/v1/oauth/client.json"
    );
    assert!(client.client_secret.is_none());
    let document = discovery::client_document(&public).unwrap();
    assert_eq!(document["client_id"], client.client_id);
    assert_eq!(document["redirect_uris"], json!([public.redirect_uri]));
    assert_eq!(document["token_endpoint_auth_method"], "none");
    assert_eq!(document["application_type"], "web");

    // A server on a private network that was not allowed is never contacted.
    let closed = clients(&fake, &[]);
    assert!(matches!(
        discovery::discover(&closed, &server).await,
        Err(Failure::NotAllowed | Failure::InvalidResponse)
    ));

    // A server that does not ask for a sign-in is not an OAuth server.
    let fake_issuer = format!("{}/token", fake.issuer);
    assert!(matches!(
        discovery::discover(&c, &fake_issuer).await,
        Err(Failure::NotOAuth)
    ));
}

#[tokio::test]
async fn an_answer_from_another_server_is_refused() {
    let db = fresh_db().await;
    let env = envelope();
    let fake = testing::start(Options {
        names_itself: true,
        ..Options::default()
    })
    .await;
    let server = protected_server(&fake).await;
    let c = clients(&fake, &[&origin(&server)]);
    let ada = seed(&db, "ada@example.test").await;
    for (iss, taken) in [
        (Some("https://evil.example"), false),
        (None, false),
        (Some(fake.issuer.as_str()), true),
    ] {
        let found = discovery::discover(&c, &server).await.unwrap();
        let client = discovery::register(&c, &found).await.unwrap();
        let start = flow::Start {
            provider: Provider::Mcp,
            purpose: Purpose::Mcp,
            target_id: None,
            connection_id: None,
            extra: json!({}),
            login_hint: None,
        };
        let sign_in = flow::McpSignIn {
            server: found,
            client,
            name: "Notes".into(),
        };
        let url = flow::begin(&db, &env, &c, ada, start, Some(flow::Own::Mcp(sign_in)))
            .await
            .unwrap();
        let back = fake.consent(&url).await;
        let done =
            flow::complete_from(&db, &env, &c, ada, &back["state"], iss, Some(&back["code"]), None).await;
        assert_eq!(done.is_ok(), taken, "{iss:?}");
    }
    let asked = fake.log().iter().filter(|l| l.starts_with("token")).count();
    assert_eq!(asked, 1, "the code of the others went nowhere");
}
