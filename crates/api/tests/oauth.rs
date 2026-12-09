//! OAuth connections (C-005) through the API: MCP servers signed in through the browser, the
//! callback bound to the session that started the sign-in, connections listed, checked and removed
//! (revoked at the service), and email sign-in offered only for configured providers.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::Arc;

use axum::{Router, body::Body};
use bragnan_api::{AppState, router};
use bragnan_core::config::Config;
use bragnan_db::testing::fresh_db;
use bragnan_identity::bootstrap::{self, BootstrapState};
use bragnan_oauth::testing::{self as auth, FakeAuth};
use http::{HeaderMap, Request, StatusCode, header};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use tower::ServiceExt;

const PASSWORD: &str = "correct horse battery staple";

async fn call(app: &Router, req: Request<Body>) -> (StatusCode, HeaderMap, Value) {
    let res = app.clone().oneshot(req).await.expect("response");
    let status = res.status();
    let headers = res.headers().clone();
    let bytes = res.into_body().collect().await.expect("body").to_bytes();
    (
        status,
        headers,
        serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    )
}

fn cookie(headers: &HeaderMap, name: &str) -> Option<String> {
    headers.get_all(header::SET_COOKIE).iter().find_map(|v| {
        let pair = v.to_str().ok()?.split(';').next()?;
        pair.strip_prefix(&format!("{name}="))
            .filter(|v| !v.is_empty())
            .map(str::to_owned)
    })
}

fn location(h: &HeaderMap) -> String {
    h[header::LOCATION].to_str().unwrap().to_owned()
}

struct Instance {
    app: Router,
    session: String,
    csrf: String,
}

impl Instance {
    fn web(&self, method: &str, uri: &str, body: Value) -> Request<Body> {
        Request::builder()
            .method(method)
            .uri(uri)
            .header(header::CONTENT_TYPE, "application/json")
            .header(
                header::COOKIE,
                format!("bragnan_session={}; bragnan_csrf={}", self.session, self.csrf),
            )
            .header("x-csrf-token", &self.csrf)
            .body(if body.is_null() {
                Body::empty()
            } else {
                Body::from(body.to_string())
            })
            .unwrap()
    }

    /// The browser coming back from the service with what it sent.
    async fn come_back(&self, query: &std::collections::HashMap<String, String>) -> String {
        let mut url = url::Url::parse("http://localhost/api/v1/oauth/callback").unwrap();
        url.query_pairs_mut().extend_pairs(query.iter());
        let uri = format!("{}?{}", url.path(), url.query().unwrap());
        let (s, h, _) = call(&self.app, self.web("GET", &uri, Value::Null)).await;
        assert_eq!(s, StatusCode::SEE_OTHER);
        location(&h)
    }
}

async fn instance(private: String, google: Option<&FakeAuth>) -> Instance {
    let db = fresh_db().await;
    let storage = std::env::temp_dir().join(format!("bragnan-oauth-{}", uuid::Uuid::now_v7()));
    let google = google.map(|f| f.issuer.clone());
    let cfg = Config::from_lookup(move |k| match k {
        "BRAGNAN_MODE" => Some("test".into()),
        "BRAGNAN_PUBLIC_URL" => Some("http://localhost:3000".into()),
        "DATABASE_URL" => Some("postgres://unused".into()),
        "BRAGNAN_STORAGE_DIR" => Some(storage.to_string_lossy().into_owned()),
        "BRAGNAN_MCP_PRIVATE" => Some(private.clone()),
        "BRAGNAN_OAUTH_GOOGLE_CLIENT_ID" => google.as_ref().map(|_| auth::CLIENT_ID.into()),
        "BRAGNAN_OAUTH_GOOGLE_CLIENT_SECRET" => google.as_ref().map(|_| auth::CLIENT_SECRET.into()),
        "BRAGNAN_OAUTH_GOOGLE_AUTH_URL" => google.as_ref().map(|i| format!("{i}/authorize")),
        "BRAGNAN_OAUTH_GOOGLE_TOKEN_URL" => google.as_ref().map(|i| format!("{i}/token")),
        "BRAGNAN_OAUTH_GOOGLE_REVOKE_URL" => google.as_ref().map(|i| format!("{i}/revoke")),
        _ => None,
    })
    .expect("config");
    let envelope = bragnan_vault::Envelope::new(Arc::new(bragnan_vault::Keyring::from_key(1, [9u8; 32])));
    let app = router(AppState::new(cfg, db.clone(), envelope));
    let BootstrapState::Issued { token, .. } = bootstrap::ensure_token(&db, time::Duration::minutes(5))
        .await
        .unwrap()
    else {
        panic!("token expected");
    };
    let (_, h, _) = call(
        &app,
        Request::post("/api/v1/setup/bootstrap")
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(
                json!({ "token": token.expose(), "email": "ada@example.test", "password": PASSWORD,
                        "display_name": "Ada", "agent_name": "Nova", "locale": "en", "timezone": "UTC" })
                .to_string(),
            ))
            .unwrap(),
    )
    .await;
    Instance {
        app,
        session: cookie(&h, "bragnan_session").unwrap(),
        csrf: cookie(&h, "bragnan_csrf").unwrap(),
    }
}

#[tokio::test]
async fn mcp_servers_sign_in_through_the_browser() {
    let fake = auth::start(auth::Options::default()).await;
    let checker = fake.clone();
    let server = bragnan_mcp::testing::start_oauth(
        Arc::new(move |t: &str| checker.accepts(t)),
        &fake.resource_metadata_url(),
    )
    .await;
    fake.protect(&server.url);
    let i = instance(format!("{},{}", server.origin, fake.issuer), None).await;

    // Without a token, the form learns that this server wants a sign-in.
    let (s, _, v) = call(
        &i.app,
        i.web(
            "POST",
            "/api/v1/mcp/servers",
            json!({ "name": "Notes", "url": server.url }),
        ),
    )
    .await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY, "{v}");
    assert_eq!(v["fields"][0]["code"], "sign_in_required");

    let (s, _, v) = call(
        &i.app,
        i.web(
            "POST",
            "/api/v1/mcp/servers/sign-in",
            json!({ "name": "Notes", "url": server.url }),
        ),
    )
    .await;
    assert_eq!(s, StatusCode::CREATED, "{v}");
    let id = v["server"]["id"].as_str().unwrap().to_owned();
    assert_eq!(v["server"]["status"], "sign_in");
    let back = fake.consent(v["url"].as_str().unwrap()).await;

    // Someone without the session is sent to sign in to Bragnan first, and the attempt survives.
    let mut url = url::Url::parse("http://localhost/api/v1/oauth/callback").unwrap();
    url.query_pairs_mut().extend_pairs(back.iter());
    let (s, h, _) = call(
        &i.app,
        Request::get(format!("{}?{}", url.path(), url.query().unwrap()))
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(s, StatusCode::SEE_OTHER);
    assert_eq!(location(&h), "http://localhost:3000/login");

    assert_eq!(
        i.come_back(&back).await,
        "http://localhost:3000/#oauth=connected&section=mcp"
    );
    // The same answer twice is refused.
    assert_eq!(
        i.come_back(&back).await,
        "http://localhost:3000/#oauth=expired&section=connections"
    );

    let (_, _, list) = call(&i.app, i.web("GET", "/api/v1/mcp/servers", Value::Null)).await;
    let s0 = &list["servers"][0];
    assert_eq!(
        (s0["status"].as_str(), s0["oauth"].as_bool()),
        (Some("ok"), Some(true))
    );
    assert!(!s0["tools"].as_array().unwrap().is_empty());

    let (_, _, conns) = call(&i.app, i.web("GET", "/api/v1/oauth/connections", Value::Null)).await;
    assert_eq!(conns.as_array().unwrap().len(), 1, "{conns}");
    assert_eq!(conns[0]["provider"], "mcp");
    assert_eq!(conns[0]["used_by"], "Notes");
    assert!(!conns.to_string().contains("at-"), "no token is ever returned");
    let conn = conns[0]["id"].as_str().unwrap().to_owned();

    let (s, _, v) = call(
        &i.app,
        i.web(
            "POST",
            &format!("/api/v1/oauth/connections/{conn}/check"),
            Value::Null,
        ),
    )
    .await;
    assert_eq!((s, v["status"].as_str()), (StatusCode::OK, Some("active")));

    // API tokens cannot manage connections.
    let (_, _, t) = call(
        &i.app,
        i.web(
            "POST",
            "/api/v1/me/tokens",
            json!({ "name": "Script", "access": "full", "expires_in_days": 30, "password": PASSWORD }),
        ),
    )
    .await;
    let (s, _, _) = call(
        &i.app,
        Request::get("/api/v1/oauth/connections")
            .header(
                header::AUTHORIZATION,
                format!("Bearer {}", t["token"].as_str().unwrap()),
            )
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(s, StatusCode::FORBIDDEN);

    // Disconnecting revokes at the service; the server then needs a new sign-in.
    let (s, _, v) = call(
        &i.app,
        i.web(
            "DELETE",
            &format!("/api/v1/oauth/connections/{conn}"),
            Value::Null,
        ),
    )
    .await;
    assert_eq!((s, v["revoked"].as_bool()), (StatusCode::OK, Some(true)));
    let (_, _, list) = call(&i.app, i.web("GET", "/api/v1/mcp/servers", Value::Null)).await;
    assert_eq!(list["servers"][0]["status"], "unauthorized");

    let (s, _, v) = call(
        &i.app,
        i.web("POST", &format!("/api/v1/mcp/servers/{id}/sign-in"), Value::Null),
    )
    .await;
    assert_eq!(s, StatusCode::CREATED, "{v}");
    let back = fake.consent(v["url"].as_str().unwrap()).await;
    assert_eq!(
        i.come_back(&back).await,
        "http://localhost:3000/#oauth=connected&section=mcp"
    );
    let (_, _, list) = call(&i.app, i.web("GET", "/api/v1/mcp/servers", Value::Null)).await;
    assert_eq!(list["servers"][0]["status"], "ok");

    // Removing the server removes its connection.
    let (s, _, _) = call(
        &i.app,
        i.web("DELETE", &format!("/api/v1/mcp/servers/{id}"), Value::Null),
    )
    .await;
    assert!(s.is_success());
    let (_, _, conns) = call(&i.app, i.web("GET", "/api/v1/oauth/connections", Value::Null)).await;
    assert_eq!(conns, json!([]));
}

#[tokio::test]
async fn email_sign_in_is_offered_only_for_configured_providers() {
    let fake = auth::start(auth::Options {
        deny: true,
        ..auth::Options::default()
    })
    .await;
    let i = instance(String::new(), Some(&fake)).await;

    let (_, _, v) = call(&i.app, i.web("GET", "/api/v1/oauth/providers", Value::Null)).await;
    assert_eq!(v, json!({ "google": true, "microsoft": false }));

    let (s, _, v) = call(
        &i.app,
        i.web(
            "POST",
            "/api/v1/mail/accounts/oauth",
            json!({ "provider": "microsoft", "label": "Work" }),
        ),
    )
    .await;
    assert_eq!(
        (s, v["fields"][0]["code"].as_str()),
        (StatusCode::UNPROCESSABLE_ENTITY, Some("not_configured"))
    );

    let (s, _, v) = call(
        &i.app,
        i.web(
            "POST",
            "/api/v1/mail/accounts/oauth",
            json!({ "provider": "google", "label": "Work" }),
        ),
    )
    .await;
    assert_eq!(s, StatusCode::CREATED, "{v}");
    let url = v["url"].as_str().unwrap();
    assert!(url.starts_with(&format!("{}/authorize?", fake.issuer)));
    assert!(url.contains("redirect_uri=http%3A%2F%2Flocalhost%3A3000%2Fapi%2Fv1%2Foauth%2Fcallback"));
    assert!(!url.contains(auth::CLIENT_SECRET));

    // The person cancels at Google.
    let back = fake.consent(url).await;
    assert_eq!(
        i.come_back(&back).await,
        "http://localhost:3000/#oauth=denied&section=connections"
    );
    let (_, _, conns) = call(&i.app, i.web("GET", "/api/v1/oauth/connections", Value::Null)).await;
    assert_eq!(conns, json!([]));
}
