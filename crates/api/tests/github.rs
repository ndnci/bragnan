// cspell:ignore êtes mentionné vous
//! GitHub (ADR-0078) through the API, against a stand-in GitHub on this computer: the app made
//! from a manifest by an administrator only, a person's connection through the web flow with PKCE,
//! installations learned from the person's own token (never from the setup address), tokens
//! renewed and a refused one asking for a new connection, app drafts pushed one commit per
//! revision (an empty repository, a branch that moved on GitHub), deliveries checked, deduplicated
//! and given only to people who can see the repository, and disconnection revoking the token.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeMap;
use std::sync::Arc;

use axum::{Router, body::Body};
use bragnan_api::{AppState, router};
use bragnan_core::config::Config;
use bragnan_db::testing::fresh_db;
use bragnan_db::{Scope, sqlx};
use bragnan_github::testing::{self as gh, Standin};
use bragnan_identity::bootstrap::{self, BootstrapState};
use http::{HeaderMap, Request, StatusCode, header};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use tower::ServiceExt;
use uuid::Uuid;

const PASSWORD: &str = "correct horse battery staple";

async fn call(app: &Router, req: Request<Body>) -> (StatusCode, HeaderMap, Vec<u8>) {
    let res = app.clone().oneshot(req).await.expect("response");
    let status = res.status();
    let headers = res.headers().clone();
    let bytes = res.into_body().collect().await.expect("body").to_bytes();
    (status, headers, bytes.to_vec())
}

fn cookie(headers: &HeaderMap, name: &str) -> Option<String> {
    headers.get_all(header::SET_COOKIE).iter().find_map(|v| {
        let pair = v.to_str().ok()?.split(';').next()?;
        pair.strip_prefix(&format!("{name}="))
            .filter(|v| !v.is_empty())
            .map(str::to_owned)
    })
}

#[derive(Clone)]
struct Who {
    session: String,
    csrf: String,
}

fn who(h: &HeaderMap) -> Who {
    Who {
        session: cookie(h, "bragnan_session").unwrap(),
        csrf: cookie(h, "bragnan_csrf").unwrap(),
    }
}

struct Instance {
    app: Router,
    db: bragnan_db::Db,
    envelope: bragnan_vault::Envelope,
    settings: bragnan_github::Settings,
    ada: Who,
    bob: Who,
}

fn envelope() -> bragnan_vault::Envelope {
    bragnan_vault::Envelope::new(Arc::new(bragnan_vault::Keyring::from_key(1, [7u8; 32])))
}

impl Instance {
    fn req(w: &Who, method: &str, uri: &str, body: Value) -> Request<Body> {
        Request::builder()
            .method(method)
            .uri(uri)
            .header(header::CONTENT_TYPE, "application/json")
            .header(
                header::COOKIE,
                format!("bragnan_session={}; bragnan_csrf={}", w.session, w.csrf),
            )
            .header("x-csrf-token", &w.csrf)
            .body(if body.is_null() {
                Body::empty()
            } else {
                Body::from(body.to_string())
            })
            .unwrap()
    }

    async fn as_(&self, w: &Who, method: &str, uri: &str, body: Value) -> (StatusCode, Value) {
        let (s, _, b) = call(&self.app, Self::req(w, method, uri, body)).await;
        (s, serde_json::from_slice(&b).unwrap_or(Value::Null))
    }

    async fn ada(&self, method: &str, uri: &str, body: Value) -> (StatusCode, Value) {
        self.as_(&self.ada, method, uri, body).await
    }

    async fn bob(&self, method: &str, uri: &str, body: Value) -> (StatusCode, Value) {
        self.as_(&self.bob, method, uri, body).await
    }

    /// A browser step: the status and where it is sent next.
    async fn visit(&self, w: &Who, uri: &str) -> (StatusCode, String, HeaderMap, String) {
        let (s, h, b) = call(&self.app, Self::req(w, "GET", uri, Value::Null)).await;
        let location = h
            .get(header::LOCATION)
            .map(|l| l.to_str().unwrap().to_owned())
            .unwrap_or_default();
        (s, location, h, String::from_utf8_lossy(&b).into_owned())
    }

    async fn deliver(&self, event: &str, id: &str, payload: &Value) -> StatusCode {
        let body = payload.to_string();
        let mut req = Request::builder()
            .method("POST")
            .uri("/api/v1/github/webhook")
            .header(header::CONTENT_TYPE, "application/json");
        for (k, v) in Standin::delivery(event, id, body.as_bytes()) {
            req = req.header(k, v);
        }
        call(&self.app, req.body(Body::from(body)).unwrap()).await.0
    }

    async fn scope_of(&self, email: &str) -> Scope {
        let (user_id, tenant_id): (Uuid, Uuid) =
            sqlx::query_as("SELECT id, tenant_id FROM users WHERE email = $1")
                .bind(email)
                .fetch_one(self.db.system())
                .await
                .unwrap();
        Scope { tenant_id, user_id }
    }
}

async fn instance(github: &Standin) -> Instance {
    let db = fresh_db().await;
    let storage = std::env::temp_dir().join(format!("bragnan-github-{}", Uuid::now_v7()));
    let url = github.url.clone();
    let cfg = Config::from_lookup(move |k| match k {
        "BRAGNAN_MODE" => Some("test".into()),
        "BRAGNAN_FEATURE_GITHUB" => Some("on".into()),
        "BRAGNAN_PUBLIC_URL" => Some("http://localhost:3000".into()),
        "DATABASE_URL" => Some("postgres://unused".into()),
        "BRAGNAN_STORAGE_DIR" => Some(storage.to_string_lossy().into_owned()),
        "BRAGNAN_GITHUB_URL" | "BRAGNAN_GITHUB_API_URL" => Some(url.clone()),
        _ => None,
    })
    .expect("config");
    let settings = bragnan_github::Settings::from_config(&cfg);
    let app = router(AppState::new(cfg, db.clone(), envelope()));
    let BootstrapState::Issued { token, .. } = bootstrap::ensure_token(&db, time::Duration::minutes(5))
        .await
        .unwrap()
    else {
        panic!("token expected");
    };
    let public = |uri: &str, body: Value| {
        Request::post(uri)
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(body.to_string()))
            .unwrap()
    };
    let (_, h, _) = call(
        &app,
        public(
            "/api/v1/setup/bootstrap",
            json!({ "token": token.expose(), "email": "ada@example.test", "password": PASSWORD,
                    "display_name": "Ada", "locale": "fr", "timezone": "Europe/Paris" }),
        ),
    )
    .await;
    let ada = who(&h);
    let partial = Instance {
        app: app.clone(),
        db: db.clone(),
        envelope: envelope(),
        settings: settings.clone(),
        ada: ada.clone(),
        bob: ada.clone(),
    };
    let (_, home) = partial
        .ada(
            "POST",
            "/api/v1/workspaces",
            json!({ "kind": "family", "name": "Home" }),
        )
        .await;
    let (_, inv) = partial
        .ada(
            "POST",
            "/api/v1/invitations",
            json!({ "email": "bob@example.test", "workspace_id": home["id"], "role": "member" }),
        )
        .await;
    let token = inv["link"]
        .as_str()
        .unwrap()
        .split("token=")
        .nth(1)
        .unwrap()
        .to_owned();
    let (_, h, _) = call(
        &app,
        public(
            "/api/v1/invitations/accept",
            json!({ "token": token, "display_name": "Bob", "password": "another long passphrase",
                    "locale": "en", "timezone": "UTC" }),
        ),
    )
    .await;
    Instance {
        app,
        db,
        envelope: envelope(),
        settings,
        ada,
        bob: who(&h),
    }
}

fn query_of(location: &str) -> BTreeMap<String, String> {
    url::Url::parse(location)
        .unwrap()
        .query_pairs()
        .into_owned()
        .collect()
}

/// The administrator makes the app from its manifest; returns nothing, asserts each step.
async fn make_app(i: &Instance, github: &Standin) {
    let (s, v) = i.ada("GET", "/api/v1/admin/github", Value::Null).await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert_eq!(v["app"], Value::Null);
    assert_eq!(v["webhooks_blocked"], "not_https");
    assert_eq!(v["default_name"], "Bragnan localhost");

    // Members cannot make it, nor see the administrators' view.
    let (s, _) = i.bob("GET", "/api/v1/admin/github", Value::Null).await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    let (s, location, _, _) = i
        .visit(
            &i.bob,
            "/api/v1/admin/github/manifest?owner=personal&name=Bragnan%20test",
        )
        .await;
    assert_eq!(s, StatusCode::SEE_OTHER);
    assert_eq!(
        location,
        "http://localhost:3000/admin/github-app#github=forbidden"
    );
    let (_, location, _, _) = i
        .visit(
            &i.ada,
            "/api/v1/admin/github/manifest?owner=organization&organization=-bad&name=x",
        )
        .await;
    assert_eq!(location, "http://localhost:3000/admin/github-app#github=invalid");

    // The page posts the manifest to GitHub, and only there.
    let (s, _, h, html) = i
        .visit(
            &i.ada,
            &format!(
                "/api/v1/admin/github/manifest?owner=organization&organization={}&name=Bragnan%20test",
                gh::ORG
            ),
        )
        .await;
    assert_eq!(s, StatusCode::OK, "{html}");
    let csp = h[header::CONTENT_SECURITY_POLICY].to_str().unwrap();
    assert!(csp.contains(&format!("form-action {}", github.url)), "{csp}");
    assert!(html.contains("lang=\"fr\""), "in Ada's language");
    assert!(html.contains("Continuer sur GitHub"));
    let action = html
        .split("action=\"")
        .nth(1)
        .unwrap()
        .split('"')
        .next()
        .unwrap()
        .replace("&amp;", "&");
    assert!(action.starts_with(&format!(
        "{}/organizations/{}/settings/apps/new?state=",
        github.url,
        gh::ORG
    )));
    let manifest: Value = serde_json::from_str(
        &html
            .split("name=\"manifest\" value=\"")
            .nth(1)
            .unwrap()
            .split('"')
            .next()
            .unwrap()
            .replace("&quot;", "\"")
            .replace("&#39;", "'")
            .replace("&amp;", "&"),
    )
    .unwrap();
    assert_eq!(manifest["name"], "Bragnan test");
    assert_eq!(
        manifest["hook_attributes"]["active"], false,
        "no events to a local address"
    );
    let state = query_of(&action)["state"].clone();

    // Another person's state, or a wrong code, gets nowhere.
    let (_, location, _, _) = i
        .visit(
            &i.ada,
            &format!("/api/v1/github/manifest/callback?code=wrong&state={state}"),
        )
        .await;
    assert_eq!(location, "http://localhost:3000/admin/github-app#github=expired");
    let (_, location, _, html) = i
        .visit(
            &i.ada,
            "/api/v1/admin/github/manifest?owner=personal&name=Bragnan%20test",
        )
        .await;
    assert!(location.is_empty(), "a new attempt: {location}");
    let action = html
        .split("action=\"")
        .nth(1)
        .unwrap()
        .split('"')
        .next()
        .unwrap()
        .replace("&amp;", "&");
    let state = query_of(&action)["state"].clone();
    let (_, location, _, _) = i
        .visit(
            &i.ada,
            &format!(
                "/api/v1/github/manifest/callback?code={}&state={state}",
                gh::MANIFEST_CODE
            ),
        )
        .await;
    assert_eq!(location, "http://localhost:3000/admin/github-app#github=created");
    // Used once.
    let (_, location, _, _) = i
        .visit(
            &i.ada,
            &format!(
                "/api/v1/github/manifest/callback?code={}&state={state}",
                gh::MANIFEST_CODE
            ),
        )
        .await;
    assert_eq!(location, "http://localhost:3000/admin/github-app#github=expired");

    let (_, v) = i.ada("GET", "/api/v1/admin/github", Value::Null).await;
    assert_eq!(v["app"]["slug"], "bragnan-standin");
    assert_eq!(v["app"]["owner_login"], gh::ORG);
    assert_eq!(
        v["app"]["install_url"],
        format!("{}/apps/bragnan-standin/installations/new", github.url)
    );
    let text = v.to_string();
    for secret in [gh::CLIENT_SECRET, gh::WEBHOOK_SECRET, "PRIVATE KEY"] {
        assert!(!text.contains(secret), "never returned: {secret}");
    }
    // The key works: GitHub accepts the app's signed token.
    let (_, v) = i.ada("POST", "/api/v1/admin/github/test", Value::Null).await;
    assert_eq!(v, json!({ "ok": true, "error": null }));
    let sealed: Vec<u8> = sqlx::query_scalar("SELECT ciphertext FROM github_apps")
        .fetch_one(i.db.system())
        .await
        .unwrap();
    assert!(
        !String::from_utf8_lossy(&sealed).contains(gh::CLIENT_SECRET),
        "sealed"
    );
}

/// The person connects: returns the address GitHub would open after the sign-in.
async fn connect(i: &Instance, github: &Standin, w: &Who) -> String {
    let (s, v) = i.as_(w, "POST", "/api/v1/github/connect", Value::Null).await;
    assert_eq!(s, StatusCode::CREATED, "{v}");
    let (code, state) = github.authorize(v["url"].as_str().unwrap());
    let (s, location, _, _) = i
        .visit(w, &format!("/api/v1/github/callback?code={code}&state={state}"))
        .await;
    assert_eq!(s, StatusCode::SEE_OTHER);
    location
}

#[tokio::test]
async fn an_administrator_makes_the_app_and_people_connect_with_their_own_token() {
    let github = Standin::start().await;
    let i = instance(&github).await;

    // Before the app exists, connecting says so.
    let (s, v) = i.bob("POST", "/api/v1/github/connect", Value::Null).await;
    assert_eq!(s, StatusCode::SERVICE_UNAVAILABLE, "{v}");
    make_app(&i, &github).await;

    let (_, v) = i.bob("GET", "/api/v1/github", Value::Null).await;
    assert_eq!(
        v["app"]["slug"], "bragnan-standin",
        "members see the app to connect"
    );
    assert_eq!(v["account"], Value::Null);

    // A wrong state, or a code replayed, is refused.
    let (_, location, _, _) = i.visit(&i.ada, "/api/v1/github/callback?code=x&state=nope").await;
    assert_eq!(location, "http://localhost:3000/account/github#github=expired");
    let (_, location, _, _) = i
        .visit(&i.ada, "/api/v1/github/callback?error=access_denied")
        .await;
    assert_eq!(location, "http://localhost:3000/account/github#github=denied");

    assert_eq!(
        connect(&i, &github, &i.ada).await,
        "http://localhost:3000/account/github#github=connected"
    );
    let (_, v) = i.ada("GET", "/api/v1/github", Value::Null).await;
    assert_eq!(v["account"]["login"], gh::LOGIN);
    assert_eq!(v["account"]["status"], "active");
    let installations = v["installations"].as_array().unwrap();
    assert_eq!(installations.len(), 2, "{v}");
    let org = installations
        .iter()
        .find(|x| x["account_login"] == gh::ORG)
        .unwrap();
    assert_eq!(
        org["repositories"], 1,
        "only what Ada reaches in the organization"
    );
    assert_eq!(
        org["settings_url"],
        format!(
            "{}/organizations/{}/settings/installations/{}",
            github.url,
            gh::ORG,
            gh::ORG_INSTALLATION
        )
    );
    assert!(!v.to_string().contains("ghu_"), "tokens are never returned");
    let (_, v) = i.ada("GET", "/api/v1/github/repositories", Value::Null).await;
    let names: Vec<&str> = v
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r["full_name"].as_str().unwrap())
        .collect();
    assert_eq!(names, vec![gh::SITE.1, gh::EMPTY.1, gh::NOTES.1]);
    let branches = |repo: &str| format!("/api/v1/github/branches?repository={repo}");
    let (s, v) = i.ada("GET", &branches(gh::NOTES.1), Value::Null).await;
    assert_eq!((s, v), (StatusCode::OK, json!(["main"])));
    let (_, v) = i.ada("GET", &branches(gh::EMPTY.1), Value::Null).await;
    assert_eq!(v, json!([]));
    let (s, _) = i.ada("GET", &branches(gh::PLANS.1), Value::Null).await;
    assert_eq!(s, StatusCode::NOT_FOUND, "not a repository Ada reaches");

    // Bob sees none of it.
    let (_, v) = i.bob("GET", "/api/v1/github", Value::Null).await;
    assert_eq!(
        (v["account"].clone(), v["installations"].clone()),
        (Value::Null, json!([]))
    );
    let (s, _) = i.bob("GET", "/api/v1/github/repositories", Value::Null).await;
    assert_eq!(s, StatusCode::CONFLICT, "not connected");

    // The setup address is never trusted: a forged installation id changes nothing.
    let (_, location, _, _) = i
        .visit(
            &i.ada,
            "/api/v1/github/setup?installation_id=999999&setup_action=install",
        )
        .await;
    assert_eq!(location, "http://localhost:3000/account/github#github=installed");
    let (_, v) = i.ada("GET", "/api/v1/github", Value::Null).await;
    assert!(
        v["installations"]
            .as_array()
            .unwrap()
            .iter()
            .all(|x| x["installation_id"] != 999_999)
    );
    // Someone not connected is sent to sign in first.
    let (_, location, _, _) = i.visit(&i.bob, "/api/v1/github/setup?installation_id=72").await;
    assert!(
        location.starts_with(&format!("{}/login/oauth/authorize?", github.url)),
        "{location}"
    );

    // Tokens close to their end are renewed with the refresh token, which GitHub rotates (a
    // replayed one would be refused by the stand-in).
    github.token_lifetime(60);
    connect(&i, &github, &i.ada).await;
    let before = github
        .log()
        .iter()
        .filter(|l| *l == "POST /login/oauth/access_token")
        .count();
    let (s, v) = i.ada("POST", "/api/v1/github/refresh", Value::Null).await;
    assert_eq!(s, StatusCode::OK, "{v}");
    let after = github
        .log()
        .iter()
        .filter(|l| *l == "POST /login/oauth/access_token")
        .count();
    assert!(
        after > before,
        "renewed, each time with the rotated refresh token"
    );
    // A connection GitHub no longer accepts asks for a new one.
    github.forget_tokens();
    let (s, _) = i.ada("POST", "/api/v1/github/refresh", Value::Null).await;
    assert_eq!(s, StatusCode::CONFLICT);
    let (_, v) = i.ada("GET", "/api/v1/github", Value::Null).await;
    assert_eq!(v["account"]["status"], "needs_reconnect");

    // Connecting again works; disconnecting revokes the token at GitHub.
    github.token_lifetime(28_800);
    connect(&i, &github, &i.ada).await;
    let (s, _) = i.ada("DELETE", "/api/v1/github", Value::Null).await;
    assert_eq!(s, StatusCode::NO_CONTENT);
    assert_eq!(github.revoked(), 1);
    let (_, v) = i.ada("GET", "/api/v1/github", Value::Null).await;
    assert_eq!(v["account"], Value::Null);
    assert_eq!(v["installations"], json!([]));

    // Only administrators remove the app; removing it removes the connections.
    connect(&i, &github, &i.ada).await;
    let (s, _) = i.bob("DELETE", "/api/v1/admin/github", Value::Null).await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    let (s, _) = i.ada("DELETE", "/api/v1/admin/github", Value::Null).await;
    assert_eq!(s, StatusCode::NO_CONTENT);
    let left: i64 = sqlx::query_scalar("SELECT count(*) FROM github_accounts")
        .fetch_one(i.db.system())
        .await
        .unwrap();
    assert_eq!(left, 0);
}

/// Another domain became the main one: GitHub is told where to send its events (ADR-0265).
#[tokio::test]
async fn github_is_given_the_new_address() {
    let github = Standin::start().await;
    let i = instance(&github).await;
    make_app(&i, &github).await;
    let url = github.url.clone();
    let cfg = Config::from_lookup(move |k| match k {
        "BRAGNAN_MODE" => Some("test".into()),
        "BRAGNAN_FEATURE_GITHUB" => Some("on".into()),
        "BRAGNAN_PUBLIC_URL" => Some("https://new.example.test".into()),
        "DATABASE_URL" => Some("postgres://unused".into()),
        "BRAGNAN_GITHUB_URL" | "BRAGNAN_GITHUB_API_URL" => Some(url.clone()),
        _ => None,
    })
    .unwrap();
    let settings = bragnan_github::Settings::from_config(&cfg);
    let keep = || bragnan_github::app::keep_hook(i.db.system(), &i.envelope, &settings);
    // An app that receives no events has no address to change.
    keep().await.unwrap();
    assert_eq!(github.hook_url(), None);
    bragnan_db::sqlx::query("UPDATE github_apps SET webhooks = true")
        .execute(i.db.system())
        .await
        .unwrap();
    keep().await.unwrap();
    assert_eq!(
        github.hook_url().as_deref(),
        Some("https://new.example.test/api/v1/github/webhook")
    );
    let kept: Option<String> = bragnan_db::sqlx::query_scalar("SELECT hook_url FROM github_apps")
        .fetch_one(i.db.system())
        .await
        .unwrap();
    assert_eq!(kept, github.hook_url());
}

#[tokio::test]
async fn drafts_are_pushed_one_commit_per_revision() {
    let github = Standin::start().await;
    let i = instance(&github).await;
    make_app(&i, &github).await;
    connect(&i, &github, &i.ada).await;
    let ada = i.scope_of("ada@example.test").await;
    let files = |pairs: &[(&str, Option<&str>)]| -> BTreeMap<String, Option<String>> {
        pairs
            .iter()
            .map(|(p, t)| ((*p).to_owned(), t.map(str::to_owned)))
            .collect()
    };
    let draft = bragnan_apps::drafts::write(
        &i.db,
        ada,
        None,
        files(&[
            ("README.md", Some("# Habits\n")),
            ("src/lib.rs", Some("pub fn run() {}\n")),
        ]),
    )
    .await
    .unwrap();
    let uri = format!("/api/v1/apps/drafts/{}/github", draft.id);

    // Only a repository Ada can reach and push to.
    let (s, _) = i.ada("PUT", &uri, json!({ "repository": gh::PLANS.1 })).await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    let (s, _) = i.ada("PUT", &uri, json!({ "repository": "../etc" })).await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);
    // Nobody else's draft.
    let (s, _) = i.bob("PUT", &uri, json!({ "repository": gh::EMPTY.1 })).await;
    assert_eq!(s, StatusCode::NOT_FOUND);

    // An empty repository: the first file through the contents API, then the whole draft.
    let (s, v) = i.ada("PUT", &uri, json!({ "repository": gh::EMPTY.1 })).await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert_eq!(v["state"], "ok");
    assert_eq!(v["pushed_revision"], 1);
    assert_eq!(v["branch"], "main");
    let on_github = github.files(gh::EMPTY.1, "main");
    assert_eq!(
        on_github.keys().collect::<Vec<_>>(),
        vec!["README.md", "src/lib.rs"]
    );

    // A new revision becomes one commit whose tree is exactly the draft: a removed file goes.
    bragnan_apps::drafts::write(
        &i.db,
        ada,
        Some(draft.id),
        files(&[("README.md", None), ("index.html", Some("<h1>Habits</h1>"))]),
    )
    .await
    .unwrap();
    let pushed = bragnan_github::drafts::push_due(&i.db, &i.envelope, &i.settings, 10)
        .await
        .unwrap();
    assert_eq!(pushed, 1);
    assert_eq!(
        github.files(gh::EMPTY.1, "main").keys().collect::<Vec<_>>(),
        vec!["index.html", "src/lib.rs"]
    );
    assert_eq!(github.history(gh::EMPTY.1, "main")[0].1, "Revision 2");
    assert_eq!(
        bragnan_github::drafts::push_due(&i.db, &i.envelope, &i.settings, 10)
            .await
            .unwrap(),
        0,
        "nothing new"
    );

    // Someone edits the branch on GitHub: Bragnan does not push over it on its own.
    github.commit_elsewhere(gh::EMPTY.1, "main", "NOTES.md", "by hand");
    bragnan_apps::drafts::write(
        &i.db,
        ada,
        Some(draft.id),
        files(&[("index.html", Some("<h1>v3</h1>"))]),
    )
    .await
    .unwrap();
    bragnan_github::drafts::push_due(&i.db, &i.envelope, &i.settings, 10)
        .await
        .unwrap();
    let (_, v) = i.ada("GET", &uri, Value::Null).await;
    assert_eq!(v["link"]["state"], "diverged", "{v}");
    assert_eq!(v["link"]["pushed_revision"], 2);
    assert_eq!(github.history(gh::EMPTY.1, "main")[0].1, "Edited on GitHub");
    // The person chooses to push on top of it: history is kept.
    let (s, v) = i
        .ada("POST", &format!("{uri}/push"), json!({ "anyway": true }))
        .await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert_eq!(
        (v["state"].as_str(), v["pushed_revision"].as_i64()),
        (Some("ok"), Some(3))
    );
    let history = github.history(gh::EMPTY.1, "main");
    assert_eq!(history[0].1, "Revision 3");
    assert_eq!(history[1].1, "Edited on GitHub");

    // A secret never leaves for GitHub; the next revision without it goes at once.
    bragnan_apps::drafts::write(
        &i.db,
        ada,
        Some(draft.id),
        files(&[(
            "key.txt",
            Some("-----BEGIN RSA PRIVATE KEY-----\nMIIB\n-----END RSA PRIVATE KEY-----\n"),
        )]),
    )
    .await
    .unwrap();
    assert_eq!(
        bragnan_github::drafts::push_due(&i.db, &i.envelope, &i.settings, 10)
            .await
            .unwrap(),
        0
    );
    let (_, v) = i.ada("GET", &uri, Value::Null).await;
    assert_eq!(
        (v["link"]["state"].as_str(), v["link"]["error"].as_str()),
        (Some("failed"), Some("secrets"))
    );
    let (s, v) = i.ada("POST", &format!("{uri}/push"), json!({})).await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY, "{v}");
    assert_eq!(
        bragnan_github::drafts::push_due(&i.db, &i.envelope, &i.settings, 10)
            .await
            .unwrap(),
        0,
        "waits"
    );
    assert!(!github.files(gh::EMPTY.1, "main").contains_key("key.txt"));
    bragnan_apps::drafts::write(&i.db, ada, Some(draft.id), files(&[("key.txt", None)]))
        .await
        .unwrap();
    assert_eq!(
        bragnan_github::drafts::push_due(&i.db, &i.envelope, &i.settings, 10)
            .await
            .unwrap(),
        1
    );
    assert_eq!(github.history(gh::EMPTY.1, "main")[0].1, "Revision 5");

    let (s, _) = i.ada("DELETE", &uri, Value::Null).await;
    assert_eq!(s, StatusCode::NO_CONTENT);
    let (_, v) = i.ada("GET", &uri, Value::Null).await;
    assert_eq!(v["link"], Value::Null);
}

fn issue(repo: (i64, &str), sender: &str, body: &str) -> Value {
    json!({
        "action": "opened",
        "installation": { "id": if repo.1.starts_with(gh::ORG) { gh::ORG_INSTALLATION } else { gh::PERSONAL_INSTALLATION } },
        "repository": { "id": repo.0, "full_name": repo.1 },
        "issue": { "number": 7, "title": "Parser crashes", "body": body,
                   "html_url": format!("https://github.com/{}/issues/7", repo.1) },
        "sender": { "login": sender },
    })
}

#[tokio::test]
async fn deliveries_reach_only_people_who_see_the_repository() {
    let github = Standin::start().await;
    let i = instance(&github).await;
    make_app(&i, &github).await;
    connect(&i, &github, &i.ada).await;
    let ada = i.scope_of("ada@example.test").await;
    let count = |sql: &'static str| {
        let db = i.db.clone();
        async move {
            sqlx::query_scalar::<_, i64>(sql)
                .fetch_one(db.system())
                .await
                .unwrap()
        }
    };

    // An issue in Ada's notes mentioning her: an automation event and a notification.
    let p = issue(gh::NOTES, "bob-gh", "Could @ada-gh look?");
    assert_eq!(i.deliver("issues", "d-1", &p).await, StatusCode::ACCEPTED);
    let (kind, subject): (String, Value) = sqlx::query_as("SELECT kind, subject FROM app_events")
        .fetch_one(i.db.system())
        .await
        .unwrap();
    assert_eq!(kind, "github.issue");
    assert_eq!(subject["repository"], gh::NOTES.1);
    assert_eq!(subject["title"], "Parser crashes");
    let (kind, title): (String, String) =
        sqlx::query_as("SELECT kind, title FROM notifications WHERE user_id = $1")
            .bind(ada.user_id)
            .fetch_one(i.db.system())
            .await
            .unwrap();
    assert_eq!(kind, "github.mentioned");
    assert_eq!(
        title, "ada-gh/notes\u{a0}: vous êtes mentionné",
        "in Ada's language"
    );
    let theme: String =
        sqlx::query_scalar("SELECT s.key FROM notifications n JOIN subjects s ON s.id = n.subject_id")
            .fetch_one(i.db.system())
            .await
            .unwrap();
    assert_eq!(theme, "github", "a subject of their own in the inbox");

    // Delivered twice: handled once.
    let s = i.deliver("issues", "d-1", &p).await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(count("SELECT count(*) FROM app_events").await, 1);

    // A bad signature, or an unknown app, is refused.
    let body = p.to_string();
    let mut req = Request::builder().method("POST").uri("/api/v1/github/webhook");
    for (k, v) in Standin::delivery("issues", "d-2", b"something else") {
        req = req.header(k, v);
    }
    let (s, _, _) = call(&i.app, req.body(Body::from(body.clone())).unwrap()).await;
    assert_eq!(s, StatusCode::UNAUTHORIZED);
    let mut req = Request::builder().method("POST").uri("/api/v1/github/webhook");
    for (k, v) in Standin::delivery("issues", "d-3", body.as_bytes()) {
        req = if k == "x-github-hook-installation-target-id" {
            req.header(k, "1")
        } else {
            req.header(k, v)
        };
    }
    let (s, _, _) = call(&i.app, req.body(Body::from(body)).unwrap()).await;
    assert_eq!(s, StatusCode::NOT_FOUND);

    // The organization's secret plans: installed there, but not a repository Ada reaches.
    assert_eq!(
        i.deliver("issues", "d-4", &issue(gh::PLANS, "bob-gh", "@ada-gh"))
            .await,
        StatusCode::ACCEPTED
    );
    assert_eq!(
        count("SELECT count(*) FROM app_events").await,
        1,
        "nothing for Ada"
    );
    // Ada's own actions never start her automations.
    assert_eq!(
        i.deliver("issues", "d-5", &issue(gh::SITE, gh::LOGIN, "")).await,
        StatusCode::ACCEPTED
    );
    assert_eq!(count("SELECT count(*) FROM app_events").await, 1);
    // Someone else's issue in the organization's site, not mentioning her: an event, no notification.
    assert_eq!(
        i.deliver("issues", "d-6", &issue(gh::SITE, "bob-gh", "hello"))
            .await,
        StatusCode::ACCEPTED
    );
    assert_eq!(count("SELECT count(*) FROM app_events").await, 2);
    assert_eq!(
        count("SELECT count(*) FROM notifications WHERE kind LIKE 'github.%'").await,
        1
    );

    // The organization removes the app: Ada is told, and its repositories leave her list.
    let removed = json!({ "action": "deleted", "installation": { "id": gh::ORG_INSTALLATION },
                          "sender": { "login": "owner-gh" } });
    assert_eq!(
        i.deliver("installation", "d-7", &removed).await,
        StatusCode::ACCEPTED
    );
    let (_, v) = i.ada("GET", "/api/v1/github", Value::Null).await;
    assert_eq!(v["installations"].as_array().unwrap().len(), 1, "{v}");
    assert_eq!(
        count("SELECT count(*) FROM notifications WHERE kind = 'github.installation_removed'").await,
        1
    );
}
