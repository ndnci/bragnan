// A base64 sample value, on purpose. cspell:ignore Vjcm
//! Each client against a fake platform that answers as the real one is written to.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use bragnan_core::redact::Secret;
use bragnan_platforms::testing::{APP_NAME, ENVIRONMENT, Fake, RESOURCE, TOKEN};
use bragnan_platforms::{
    Deployment, Domains, Error, Installation, Platform, PlatformApi, Service, State, Variable, connect,
    detect, find,
};
use time::{Duration, OffsetDateTime};

const ALL: [Platform; 3] = [Platform::Coolify, Platform::Dokploy, Platform::Openship];

fn client(fake: &Fake, platform: Platform, token: &str) -> Box<dyn PlatformApi> {
    connect(platform, &fake.address, Secret::new(token.into()), RESOURCE).unwrap()
}

fn installation(platform: Platform) -> Installation {
    detect(|k| match k {
        "BRAGNAN_PLATFORM" => Some(platform.as_str().into()),
        "COOLIFY_RESOURCE_UUID" => Some(RESOURCE.into()),
        "BRAGNAN_PLATFORM_APP" => Some(APP_NAME.into()),
        _ => None,
    })
    .unwrap()
}

fn version(v: &str) -> Vec<Variable> {
    vec![Variable::version(v).unwrap()]
}

fn asked(ago: Duration, id: Option<&str>) -> Deployment {
    Deployment {
        id: id.map(str::to_owned),
        requested_at: OffsetDateTime::now_utc() - ago,
    }
}

#[tokio::test]
async fn a_test_changes_nothing_and_finds_this_deployment() {
    for p in ALL {
        let fake = Fake::start(p).await;
        let r = client(&fake, p, TOKEN).test().await.unwrap();
        assert_eq!(r.id, RESOURCE);
        let found = find(&installation(p), &fake.address, Secret::new(TOKEN.into()))
            .await
            .unwrap();
        assert_eq!(found.len(), 1, "{p:?}: {found:?}");
        assert_eq!(found[0].id, RESOURCE);
        assert!(fake.changes().is_empty(), "{p:?}: {:?}", fake.changes());
        assert_eq!(fake.shared().env, ENVIRONMENT);
        assert_eq!(fake.shared().deployments, 0);
    }
}

#[tokio::test]
async fn refusals_have_stable_codes() {
    for p in ALL {
        let fake = Fake::start(p).await;
        assert_eq!(
            client(&fake, p, "7|another-token").test().await,
            Err(Error::Unauthorized),
            "{p:?}"
        );
        fake.shared().read_only = true;
        let c = client(&fake, p, TOKEN);
        assert_eq!(c.set(version("0.3.0")).await, Err(Error::Forbidden), "{p:?}");
        assert_eq!(c.deploy().await, Err(Error::Forbidden), "{p:?}");
        let other = connect(p, &fake.address, Secret::new(TOKEN.into()), "another-one").unwrap();
        let e = other.test().await.unwrap_err();
        assert!(matches!(e, Error::NotFound | Error::Forbidden), "{p:?}: {e:?}");
        // Nobody listens there.
        let gone = connect(p, "http://127.0.0.1:9", Secret::new(TOKEN.into()), RESOURCE).unwrap();
        assert_eq!(gone.test().await, Err(Error::Unreachable), "{p:?}");
    }
}

#[tokio::test]
async fn coolify_says_which_permission_is_missing_before_it_is_needed() {
    let fake = Fake::start(Platform::Coolify).await;
    let c = client(&fake, Platform::Coolify, TOKEN);
    fake.shared().no_deploy = true;
    assert_eq!(c.test().await, Err(Error::Forbidden));
    fake.shared().no_deploy = false;
    fake.shared().read_only = true;
    assert_eq!(c.test().await, Err(Error::Forbidden));
    fake.shared().api_disabled = true;
    assert_eq!(c.test().await, Err(Error::ApiDisabled));
}

#[tokio::test]
async fn coolify_updates_and_restarts() {
    let fake = Fake::start(Platform::Coolify).await;
    let c = client(&fake, Platform::Coolify, TOKEN);
    // Values are hidden from a token without read:sensitive.
    assert_eq!(c.version().await, Ok(None));
    c.set(version("0.3.0")).await.unwrap();
    let d = c.deploy().await.unwrap();
    assert_eq!(d.id, None);
    assert_eq!(
        fake.changes(),
        [
            format!("PATCH /api/v1/services/{RESOURCE}/envs/bulk"),
            format!("POST /api/v1/services/{RESOURCE}/restart?latest=false"),
        ]
    );
    let sent = fake.shared().received[1].body.clone();
    assert_eq!(
        sent,
        serde_json::json!({ "data": [{ "key": "BRAGNAN_VERSION", "value": "0.3.0" }] })
    );
    fake.shared().status = "running:healthy".into();
    assert_eq!(
        c.deployment(&d).await,
        Ok(State::Running),
        "it was not restarted yet"
    );
    assert_eq!(
        c.deployment(&asked(Duration::minutes(2), None)).await,
        Ok(State::Succeeded)
    );
    fake.shared().status = "exited".into();
    assert_eq!(
        c.deployment(&asked(Duration::minutes(5), None)).await,
        Ok(State::Failed)
    );
}

#[tokio::test]
async fn dokploy_changes_two_lines_of_the_environment() {
    let fake = Fake::start(Platform::Dokploy).await;
    let c = client(&fake, Platform::Dokploy, TOKEN);
    assert_eq!(c.version().await, Ok(Some("0.2.0".into())));
    c.set(vec![
        Variable::version("0.3.0").unwrap(),
        Variable::Services([Service::Voice].into()),
    ])
    .await
    .unwrap();
    let expected = ENVIRONMENT
        .replace("BRAGNAN_VERSION=0.2.0", "BRAGNAN_VERSION=0.3.0")
        .replace("COMPOSE_PROFILES=", "COMPOSE_PROFILES=voice");
    assert_eq!(fake.shared().env, expected, "everything else is as it was");
    assert_eq!(c.version().await, Ok(Some("0.3.0".into())));

    let d = c.deploy().await.unwrap();
    assert_eq!(c.deployment(&d).await, Ok(State::Running), "queued");
    for (status, state) in [
        ("running", State::Running),
        ("done", State::Succeeded),
        ("error", State::Failed),
        ("cancelled", State::Failed),
    ] {
        fake.shared().status = status.into();
        assert_eq!(c.deployment(&d).await, Ok(state), "{status}");
    }
}

#[tokio::test]
async fn dokploy_never_writes_an_environment_it_did_not_read_whole() {
    let fake = Fake::start(Platform::Dokploy).await;
    let c = client(&fake, Platform::Dokploy, TOKEN);
    for env in ["", "SOMETHING=else\n"] {
        fake.shared().env = env.into();
        assert_eq!(c.set(version("0.3.0")).await, Err(Error::Refused));
        assert_eq!(fake.shared().env, env);
    }
    fake.shared().env = ENVIRONMENT.into();
    fake.shared().no_env_file = true;
    assert_eq!(c.test().await, Err(Error::Refused));
    assert!(fake.changes().is_empty());
}

#[tokio::test]
async fn openship_changes_the_tag_of_bragnan_images_only() {
    let fake = Fake::start(Platform::Openship).await;
    let c = client(&fake, Platform::Openship, TOKEN);
    assert_eq!(c.version().await, Ok(Some("0.2.0".into())));
    c.set(version("0.3.0")).await.unwrap();
    let images: Vec<String> = fake.shared().images.iter().map(|(_, i)| i.clone()).collect();
    assert_eq!(
        images,
        [
            "pgvector/pgvector:0.8.1-pg17",
            "ghcr.io/owner/bragnan-server:0.3.0",
            "ghcr.io/owner/bragnan-server:0.3.0",
            "ghcr.io/owner/bragnan-web:0.3.0",
        ]
    );
    let d = c.deploy().await.unwrap();
    assert_eq!(d.id.as_deref(), Some("dep_1"));
    let sent = fake
        .shared()
        .received
        .iter()
        .rfind(|r| r.method == "POST")
        .unwrap()
        .body
        .clone();
    assert_eq!(
        sent["serviceIds"],
        serde_json::json!(["svc_api", "svc_worker", "svc_web"]),
        "not the database"
    );
    for (status, state) in [
        ("queued", State::Running),
        ("building", State::Running),
        ("ready", State::Succeeded),
        ("failed", State::Failed),
        ("action_required", State::Failed),
    ] {
        fake.shared().status = status.into();
        assert_eq!(c.deployment(&d).await, Ok(state), "{status}");
    }
    // The format has no optional services.
    assert_eq!(
        c.set(vec![Variable::Services([Service::Voice].into())]).await,
        Err(Error::Refused)
    );
}

#[tokio::test]
async fn the_token_goes_to_the_typed_address_only() {
    // A public address without HTTPS is refused before anything is sent.
    let c = connect(
        Platform::Coolify,
        "http://1.1.1.1:8000",
        Secret::new(TOKEN.into()),
        RESOURCE,
    )
    .unwrap();
    assert_eq!(c.test().await, Err(Error::HttpsRequired));
    // Metadata services are never reached, even as a typed address.
    let c = connect(
        Platform::Coolify,
        "http://169.254.169.254",
        Secret::new(TOKEN.into()),
        RESOURCE,
    )
    .unwrap();
    assert_eq!(c.test().await, Err(Error::Unreachable));
    // A redirect is not followed.
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = format!("http://{}", listener.local_addr().unwrap());
    let app = axum::Router::new()
        .fallback(|| async { axum::response::Redirect::permanent("https://example.org/") });
    tokio::spawn(async move { axum::serve(listener, app).await });
    let c = connect(Platform::Dokploy, &address, Secret::new(TOKEN.into()), RESOURCE).unwrap();
    assert_eq!(c.test().await, Err(Error::Redirected));
}

#[tokio::test]
async fn domains_are_set_on_coolify_and_dokploy_and_the_main_one_becomes_the_address() {
    for p in [Platform::Coolify, Platform::Dokploy] {
        let fake = Fake::start(p).await;
        let api = client(&fake, p, TOKEN);
        // An extra domain next to the main one.
        let extra = Domains::new("bragnan.example.org", &["mydomain.example".into()]).unwrap();
        api.domains(&extra).await.unwrap();
        let hosts = |f: &Fake| {
            f.shared()
                .domains
                .iter()
                .map(|(_, h)| h.clone())
                .collect::<Vec<_>>()
        };
        assert_eq!(hosts(&fake), ["bragnan.example.org", "mydomain.example"], "{p:?}");
        assert_eq!(
            fake.shared().deployments,
            1,
            "{p:?}: the proxy learns them at a deployment"
        );
        assert_eq!(
            fake.shared().env,
            ENVIRONMENT,
            "{p:?}: the address did not change"
        );
        // The extra one becomes the main one; the former main one stays and redirects.
        let swapped = Domains::new("mydomain.example", &["bragnan.example.org".into()]).unwrap();
        api.domains(&swapped).await.unwrap();
        let mut now = hosts(&fake);
        now.sort();
        assert_eq!(now, ["bragnan.example.org", "mydomain.example"], "{p:?}");
        assert!(
            fake.shared()
                .env
                .contains("BRAGNAN_PUBLIC_URL=https://mydomain.example\n"),
            "{p:?}: {}",
            fake.shared().env
        );
        assert!(
            fake.shared().env.contains("BRAGNAN_MASTER_KEY=c2VjcmV0IQ=="),
            "{p:?}"
        );
        // Removing it leaves the main one alone.
        api.domains(&Domains::new("mydomain.example", &[]).unwrap())
            .await
            .unwrap();
        assert_eq!(hosts(&fake), ["mydomain.example"], "{p:?}");
        assert_eq!(fake.shared().deployments, 3, "{p:?}");
    }
    // OpenShip's API is not used for domains: its administrators follow the guide.
    let fake = Fake::start(Platform::Openship).await;
    let d = Domains::new("bragnan.example.org", &[]).unwrap();
    assert_eq!(
        client(&fake, Platform::Openship, TOKEN)
            .domains(&d)
            .await
            .unwrap_err(),
        Error::Refused
    );
    assert!(fake.changes().is_empty());
}
