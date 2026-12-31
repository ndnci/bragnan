//! A stand-in GitHub for tests (feature `testing`), on one loopback port, built from the
//! documented requests and answers:
//!
//! - the manifest conversion (`POST /app-manifests/{code}/conversions`), which hands back an app
//!   with a freshly generated RSA key, and `GET /app`, which checks the app's RS256 token;
//! - the web flow (`/login/oauth/authorize` is visited by [`Standin::authorize`], the token
//!   endpoint checks the PKCE verifier, and refresh tokens rotate and work once);
//! - `GET /user`, `/user/installations`, `/user/installations/{id}/repositories`;
//! - repositories: contents (read, and the first file of an empty repository), the Git Data API
//!   (refs, commits, trees with `base_tree`, fast-forward only), code search, pull requests and
//!   issue comments;
//! - token revocation (`DELETE /applications/{client_id}/token`, basic authentication).
//!
//! Never use it outside tests.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use aws_lc_rs::encoding::AsDer;
use aws_lc_rs::signature::{KeyPair, RSA_PKCS1_2048_8192_SHA256, UnparsedPublicKey};
use axum::{
    Router,
    body::Bytes,
    extract::State,
    http::{HeaderMap, Method, StatusCode, Uri},
    response::{IntoResponse, Response},
};
use base64::Engine;
use base64::engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

pub const APP_ID: i64 = 4242;
pub const CLIENT_ID: &str = "Iv23liStandIn";
pub const CLIENT_SECRET: &str = "standin-client-secret";
pub const WEBHOOK_SECRET: &str = "standin-webhook-secret";
pub const MANIFEST_CODE: &str = "manifest-code-1";
pub const LOGIN: &str = "ada-gh";
pub const USER_ID: i64 = 501;
pub const ORG: &str = "acme";
/// Ada's own installation and the organization's.
pub const PERSONAL_INSTALLATION: i64 = 71;
pub const ORG_INSTALLATION: i64 = 72;
/// Repositories: Ada's notes (installed), the organization's site (installed, push allowed), its
/// secret plans (installed on the organization but not reachable by Ada), and an empty one.
pub const NOTES: (i64, &str) = (901, "ada-gh/notes");
pub const SITE: (i64, &str) = (902, "acme/site");
pub const PLANS: (i64, &str) = (903, "acme/plans");
pub const EMPTY: (i64, &str) = (904, "ada-gh/empty");

#[derive(Clone)]
struct Repo {
    id: i64,
    full_name: String,
    default_branch: String,
    push: bool,
    refs: BTreeMap<String, String>,
}

#[derive(Clone)]
struct Commit {
    tree: String,
    parents: Vec<String>,
    message: String,
}

#[derive(Default)]
struct Shared {
    seq: u64,
    /// PEM of the app's key, once the manifest is converted.
    pem: Option<String>,
    public_key: Vec<u8>,
    converted: bool,
    /// code → (challenge, redirect)
    codes: BTreeMap<String, (String, String)>,
    /// live access tokens
    access: Vec<String>,
    /// unused refresh tokens
    refresh: Vec<String>,
    /// access tokens last this many seconds
    expires_in: i64,
    revoked: Vec<String>,
    repos: Vec<Repo>,
    blobs: BTreeMap<String, String>,
    /// tree sha → path → blob sha
    trees: BTreeMap<String, BTreeMap<String, String>>,
    commits: BTreeMap<String, Commit>,
    pulls: Vec<Value>,
    comments: Vec<Value>,
    log: Vec<String>,
    /// Where the app sends its webhooks.
    hook_url: Option<String>,
}

#[derive(Clone)]
pub struct Standin {
    /// `http://127.0.0.1:<port>`: both the website and the API.
    pub url: String,
    shared: Arc<Mutex<Shared>>,
}

fn sha(data: &str) -> String {
    let d = Sha256::digest(data.as_bytes());
    d.iter().take(20).map(|b| format!("{b:02x}")).collect()
}

impl Standin {
    /// Where the app was last told to send its webhooks.
    pub fn hook_url(&self) -> Option<String> {
        self.shared.lock().unwrap().hook_url.clone()
    }

    pub async fn start() -> Standin {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let s = Standin {
            url,
            shared: Arc::new(Mutex::new(Shared {
                expires_in: 28_800,
                ..Shared::default()
            })),
        };
        s.seed();
        let app = Router::new().fallback(handle).with_state(s.clone());
        tokio::spawn(async move {
            axum::serve(listener, app).await.unwrap();
        });
        s
    }

    fn seed(&self) {
        let mut g = self.shared.lock().unwrap();
        let mut files = BTreeMap::new();
        for (path, text) in [
            ("README.md", "# Notes\n\nTodo: write the parser.\n"),
            ("src/parser.rs", "pub fn parse() {}\n"),
        ] {
            let b = sha(&format!("blob:{text}"));
            g.blobs.insert(b.clone(), text.to_owned());
            files.insert(path.to_owned(), b);
        }
        let tree = sha(&format!("tree:{files:?}"));
        g.trees.insert(tree.clone(), files);
        let c = sha("commit:root");
        g.commits.insert(
            c.clone(),
            Commit {
                tree: tree.clone(),
                parents: vec![],
                message: "First".into(),
            },
        );
        let repo = |(id, name): (i64, &str), push: bool, head: Option<&str>| Repo {
            id,
            full_name: name.to_owned(),
            default_branch: "main".into(),
            push,
            refs: head
                .map(|h| BTreeMap::from([("main".to_owned(), h.to_owned())]))
                .unwrap_or_default(),
        };
        g.repos = vec![
            repo(NOTES, true, Some(&c)),
            repo(SITE, true, Some(&c)),
            repo(PLANS, true, Some(&c)),
            repo(EMPTY, true, None),
        ];
    }

    /// Requests seen, as `METHOD /path` (no query, no credentials).
    pub fn log(&self) -> Vec<String> {
        self.shared.lock().unwrap().log.clone()
    }

    /// Access tokens issued from now on expire after `seconds`.
    pub fn token_lifetime(&self, seconds: i64) {
        self.shared.lock().unwrap().expires_in = seconds;
    }

    /// Every token issued so far stops working (as if revoked on GitHub).
    pub fn forget_tokens(&self) {
        let mut g = self.shared.lock().unwrap();
        g.access.clear();
        g.refresh.clear();
    }

    pub fn revoked(&self) -> usize {
        self.shared.lock().unwrap().revoked.len()
    }

    /// The person approves the app at the authorize address Bragnan sent them to; returns the code
    /// and the state to bring back to Bragnan's callback.
    pub fn authorize(&self, address: &str) -> (String, String) {
        let url = url::Url::parse(address).unwrap();
        assert!(url.path().ends_with("/login/oauth/authorize"), "{address}");
        let q: BTreeMap<String, String> = url.query_pairs().into_owned().collect();
        assert_eq!(q["client_id"], CLIENT_ID);
        assert_eq!(q["code_challenge_method"], "S256");
        let mut g = self.shared.lock().unwrap();
        g.seq += 1;
        let code = format!("code-{}", g.seq);
        g.codes.insert(
            code.clone(),
            (q["code_challenge"].clone(), q["redirect_uri"].clone()),
        );
        (code, q["state"].clone())
    }

    /// Files of a branch, path → text.
    pub fn files(&self, repo: &str, branch: &str) -> BTreeMap<String, String> {
        let g = self.shared.lock().unwrap();
        let r = g.repos.iter().find(|r| r.full_name == repo).unwrap();
        let Some(head) = r.refs.get(branch) else {
            return BTreeMap::new();
        };
        let tree = &g.trees[&g.commits[head].tree];
        tree.iter()
            .map(|(p, b)| (p.clone(), g.blobs[b].clone()))
            .collect()
    }

    /// Commits of a branch, newest first: (sha, message).
    pub fn history(&self, repo: &str, branch: &str) -> Vec<(String, String)> {
        let g = self.shared.lock().unwrap();
        let r = g.repos.iter().find(|r| r.full_name == repo).unwrap();
        let mut out = Vec::new();
        let mut at = r.refs.get(branch).cloned();
        while let Some(c) = at {
            let commit = &g.commits[&c];
            out.push((c.clone(), commit.message.clone()));
            at = commit.parents.first().cloned();
        }
        out
    }

    /// Someone else commits on GitHub.
    pub fn commit_elsewhere(&self, repo: &str, branch: &str, path: &str, text: &str) {
        let mut g = self.shared.lock().unwrap();
        let head = g.repos.iter().find(|r| r.full_name == repo).unwrap().refs[branch].clone();
        let mut files = g.trees[&g.commits[&head].tree].clone();
        let b = sha(&format!("blob:{text}"));
        g.blobs.insert(b.clone(), text.to_owned());
        files.insert(path.to_owned(), b);
        let tree = sha(&format!("tree:{files:?}"));
        g.trees.insert(tree.clone(), files);
        let c = sha(&format!("commit:{tree}:{head}:elsewhere"));
        g.commits.insert(
            c.clone(),
            Commit {
                tree,
                parents: vec![head],
                message: "Edited on GitHub".into(),
            },
        );
        let r = g.repos.iter_mut().find(|r| r.full_name == repo).unwrap();
        r.refs.insert(branch.to_owned(), c);
    }

    pub fn pulls(&self) -> Vec<Value> {
        self.shared.lock().unwrap().pulls.clone()
    }

    pub fn comments(&self) -> Vec<Value> {
        self.shared.lock().unwrap().comments.clone()
    }

    /// The headers GitHub sends with a delivery, signed with the app's webhook secret.
    pub fn delivery(event: &str, id: &str, body: &[u8]) -> Vec<(&'static str, String)> {
        let key = aws_lc_rs::hmac::Key::new(aws_lc_rs::hmac::HMAC_SHA256, WEBHOOK_SECRET.as_bytes());
        let tag = aws_lc_rs::hmac::sign(&key, body);
        let hex: String = tag.as_ref().iter().map(|b| format!("{b:02x}")).collect();
        vec![
            ("x-github-event", event.to_owned()),
            ("x-github-delivery", id.to_owned()),
            ("x-hub-signature-256", format!("sha256={hex}")),
            ("x-github-hook-installation-target-type", "integration".to_owned()),
            ("x-github-hook-installation-target-id", APP_ID.to_string()),
        ]
    }
}

fn reply(status: StatusCode, body: Value) -> Response {
    (status, axum::Json(body)).into_response()
}

fn not_found() -> Response {
    reply(StatusCode::NOT_FOUND, json!({ "message": "Not Found" }))
}

fn bearer(h: &HeaderMap) -> Option<String> {
    h.get("authorization")?
        .to_str()
        .ok()?
        .strip_prefix("Bearer ")
        .map(str::to_owned)
}

fn jwt_ok(g: &Shared, token: &str) -> bool {
    let parts: Vec<&str> = token.split('.').collect();
    if parts.len() != 3 || g.public_key.is_empty() {
        return false;
    }
    let Ok(sig) = URL_SAFE_NO_PAD.decode(parts[2]) else {
        return false;
    };
    let signed = UnparsedPublicKey::new(&RSA_PKCS1_2048_8192_SHA256, &g.public_key)
        .verify(format!("{}.{}", parts[0], parts[1]).as_bytes(), &sig)
        .is_ok();
    let claims: Value = URL_SAFE_NO_PAD
        .decode(parts[1])
        .ok()
        .and_then(|c| serde_json::from_slice(&c).ok())
        .unwrap_or(Value::Null);
    signed && claims["iss"] == CLIENT_ID
}

fn new_key() -> (String, Vec<u8>) {
    let kp = aws_lc_rs::rsa::KeyPair::generate(aws_lc_rs::rsa::KeySize::Rsa2048).unwrap();
    let der = AsDer::<aws_lc_rs::encoding::Pkcs8V1Der>::as_der(&kp).unwrap();
    let b64 = STANDARD.encode(der.as_ref());
    let lines: Vec<&str> = b64
        .as_bytes()
        .chunks(64)
        .map(|c| std::str::from_utf8(c).unwrap())
        .collect();
    (
        format!(
            "-----BEGIN PRIVATE KEY-----\n{}\n-----END PRIVATE KEY-----\n",
            lines.join("\n")
        ),
        kp.public_key().as_ref().to_vec(),
    )
}

fn repo_json(r: &Repo) -> Value {
    json!({ "id": r.id, "full_name": r.full_name, "private": true, "default_branch": r.default_branch,
            "html_url": format!("https://github.com/{}", r.full_name), "permissions": { "push": r.push } })
}

fn installation_repos(id: i64) -> Vec<(i64, &'static str)> {
    match id {
        PERSONAL_INSTALLATION => vec![NOTES, EMPTY],
        // The organization's installation has three repositories; Ada reaches two.
        ORG_INSTALLATION => vec![SITE],
        _ => vec![],
    }
}

async fn handle(
    State(s): State<Standin>,
    method: Method,
    uri: Uri,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let path = uri.path().to_owned();
    let query: BTreeMap<String, String> = uri
        .query()
        .map(|q| url::form_urlencoded::parse(q.as_bytes()).into_owned().collect())
        .unwrap_or_default();
    let mut g = s.shared.lock().unwrap();
    g.log.push(format!("{method} {path}"));
    let json_body: Value = serde_json::from_slice(&body).unwrap_or(Value::Null);

    // ── The manifest flow and the app ──
    if method == Method::POST && path == format!("/app-manifests/{MANIFEST_CODE}/conversions") {
        if g.converted {
            return not_found();
        }
        g.converted = true;
        let (pem, public) = new_key();
        g.pem = Some(pem.clone());
        g.public_key = public;
        return reply(
            StatusCode::CREATED,
            json!({ "id": APP_ID, "slug": "bragnan-standin", "name": "Bragnan stand-in", "client_id": CLIENT_ID,
                    "client_secret": CLIENT_SECRET, "webhook_secret": WEBHOOK_SECRET, "pem": pem,
                    "owner": { "login": ORG, "type": "Organization" },
                    "html_url": "https://github.com/apps/bragnan-standin" }),
        );
    }
    if path.starts_with("/app-manifests/") {
        return not_found();
    }
    if method == Method::GET && path == "/app" {
        let ok = bearer(&headers).is_some_and(|t| jwt_ok(&g, &t));
        return if ok {
            reply(StatusCode::OK, json!({ "id": APP_ID, "slug": "bragnan-standin" }))
        } else {
            reply(
                StatusCode::UNAUTHORIZED,
                json!({ "message": "A JSON web token could not be decoded" }),
            )
        };
    }

    if method == Method::PATCH && path == "/app/hook/config" {
        if !bearer(&headers).is_some_and(|t| jwt_ok(&g, &t)) {
            return reply(
                StatusCode::UNAUTHORIZED,
                json!({ "message": "A JSON web token could not be decoded" }),
            );
        }
        g.hook_url = json_body["url"].as_str().map(str::to_owned);
        return reply(
            StatusCode::OK,
            json!({ "url": json_body["url"], "content_type": "json" }),
        );
    }

    // ── The web flow ──
    if method == Method::POST && path == "/login/oauth/access_token" {
        let form: BTreeMap<String, String> = url::form_urlencoded::parse(&body).into_owned().collect();
        if form.get("client_id").map(String::as_str) != Some(CLIENT_ID)
            || form.get("client_secret").map(String::as_str) != Some(CLIENT_SECRET)
        {
            return reply(StatusCode::OK, json!({ "error": "incorrect_client_credentials" }));
        }
        if form.get("grant_type").map(String::as_str) == Some("refresh_token") {
            let given = form.get("refresh_token").cloned().unwrap_or_default();
            let Some(i) = g.refresh.iter().position(|r| *r == given) else {
                return reply(StatusCode::OK, json!({ "error": "bad_refresh_token" }));
            };
            g.refresh.remove(i);
            // The old access token stops working too.
            g.access.clear();
        } else {
            let code = form.get("code").cloned().unwrap_or_default();
            let Some((challenge, redirect)) = g.codes.remove(&code) else {
                return reply(StatusCode::OK, json!({ "error": "bad_verification_code" }));
            };
            let verifier = form.get("code_verifier").cloned().unwrap_or_default();
            let expected = URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()));
            if expected != challenge || form.get("redirect_uri") != Some(&redirect) {
                return reply(StatusCode::OK, json!({ "error": "bad_verification_code" }));
            }
        }
        g.seq += 1;
        let access = format!("ghu_standin{}", g.seq);
        let refresh = format!("ghr_standin{}", g.seq);
        g.access.push(access.clone());
        g.refresh.push(refresh.clone());
        return reply(
            StatusCode::OK,
            json!({ "access_token": access, "expires_in": g.expires_in, "refresh_token": refresh,
                    "refresh_token_expires_in": 15_897_600, "token_type": "bearer", "scope": "" }),
        );
    }
    if method == Method::DELETE && path == format!("/applications/{CLIENT_ID}/token") {
        let expected = format!(
            "Basic {}",
            STANDARD.encode(format!("{CLIENT_ID}:{CLIENT_SECRET}"))
        );
        if headers.get("authorization").and_then(|v| v.to_str().ok()) != Some(expected.as_str()) {
            return reply(
                StatusCode::UNAUTHORIZED,
                json!({ "message": "Requires authentication" }),
            );
        }
        let t = json_body["access_token"].as_str().unwrap_or_default().to_owned();
        g.access.retain(|a| *a != t);
        g.revoked.push(t);
        return StatusCode::NO_CONTENT.into_response();
    }

    // ── Everything else needs a live user token ──
    if !bearer(&headers).is_some_and(|t| g.access.contains(&t)) {
        return reply(StatusCode::UNAUTHORIZED, json!({ "message": "Bad credentials" }));
    }
    if method == Method::GET && path == "/user" {
        return reply(
            StatusCode::OK,
            json!({ "login": LOGIN, "id": USER_ID, "type": "User" }),
        );
    }
    if method == Method::GET && path == "/user/installations" {
        return reply(
            StatusCode::OK,
            json!({ "total_count": 2, "installations": [
                { "id": PERSONAL_INSTALLATION, "account": { "login": LOGIN, "id": USER_ID, "type": "User" },
                  "repository_selection": "selected", "app_id": APP_ID, "suspended_at": null },
                { "id": ORG_INSTALLATION, "account": { "login": ORG, "id": 600, "type": "Organization" },
                  "repository_selection": "all", "app_id": APP_ID, "suspended_at": null },
            ]}),
        );
    }
    if let Some(rest) = path.strip_prefix("/user/installations/")
        && let Some(id) = rest.strip_suffix("/repositories")
    {
        let id: i64 = id.parse().unwrap_or(0);
        let page: usize = query.get("page").and_then(|p| p.parse().ok()).unwrap_or(1);
        let repos: Vec<Value> = if page == 1 {
            installation_repos(id)
                .iter()
                .filter_map(|(rid, _)| g.repos.iter().find(|r| r.id == *rid).map(repo_json))
                .collect()
        } else {
            vec![]
        };
        return reply(
            StatusCode::OK,
            json!({ "total_count": repos.len(), "repository_selection": "selected", "repositories": repos }),
        );
    }
    if method == Method::GET && path == "/search/code" {
        let q = query.get("q").cloned().unwrap_or_default();
        let Some((terms, repo)) = q.rsplit_once(" repo:") else {
            return reply(
                StatusCode::UNPROCESSABLE_ENTITY,
                json!({ "message": "Validation Failed" }),
            );
        };
        let Some(r) = g.repos.iter().find(|r| r.full_name == repo) else {
            return reply(
                StatusCode::UNPROCESSABLE_ENTITY,
                json!({ "message": "Validation Failed" }),
            );
        };
        let mut items = Vec::new();
        if let Some(head) = r.refs.get(&r.default_branch) {
            for (p, b) in &g.trees[&g.commits[head].tree] {
                if g.blobs[b].contains(terms) {
                    items.push(
                        json!({ "path": p, "html_url": format!("https://github.com/{repo}/blob/main/{p}") }),
                    );
                }
            }
        }
        return reply(
            StatusCode::OK,
            json!({ "total_count": items.len(), "incomplete_results": false, "items": items }),
        );
    }

    // ── Repositories ──
    let Some(rest) = path.strip_prefix("/repos/") else {
        return not_found();
    };
    let mut parts = rest.splitn(3, '/');
    let (owner, name, tail) = (
        parts.next().unwrap_or_default(),
        parts.next().unwrap_or_default(),
        parts.next().unwrap_or_default().to_owned(),
    );
    let full = format!("{owner}/{name}");
    // Ada reaches only what her installations hold.
    let reachable: Vec<i64> = [PERSONAL_INSTALLATION, ORG_INSTALLATION]
        .iter()
        .flat_map(|i| installation_repos(*i))
        .map(|(id, _)| id)
        .collect();
    let Some(ri) = g
        .repos
        .iter()
        .position(|r| r.full_name == full && reachable.contains(&r.id))
    else {
        return not_found();
    };
    let repo = g.repos[ri].clone();
    let tail = tail.as_str();
    match (method.clone(), tail) {
        (Method::GET, "") => reply(StatusCode::OK, repo_json(&repo)),
        (Method::GET, t) if t.starts_with("contents") => {
            let p = t.trim_start_matches("contents").trim_start_matches('/');
            let p = url::form_urlencoded::parse(p.as_bytes())
                .map(|(k, v)| format!("{k}{v}"))
                .collect::<String>();
            let branch = query.get("ref").cloned().unwrap_or(repo.default_branch.clone());
            let Some(head) = repo.refs.get(&branch) else {
                return not_found();
            };
            let tree = &g.trees[&g.commits[head].tree];
            if let Some(b) = tree.get(&p) {
                let text = &g.blobs[b];
                return reply(
                    StatusCode::OK,
                    json!({ "type": "file", "encoding": "base64", "size": text.len(), "name": p.rsplit('/').next(),
                            "path": p, "content": STANDARD.encode(text), "sha": b,
                            "html_url": format!("https://github.com/{full}/blob/{branch}/{p}") }),
                );
            }
            let prefix = if p.is_empty() {
                String::new()
            } else {
                format!("{p}/")
            };
            let mut entries: BTreeMap<String, Value> = BTreeMap::new();
            for (path, b) in tree {
                if let Some(rest) = path.strip_prefix(&prefix) {
                    let (first, is_dir) = match rest.split_once('/') {
                        Some((d, _)) => (d, true),
                        None => (rest, false),
                    };
                    entries.insert(
                        first.to_owned(),
                        json!({ "name": first, "path": format!("{prefix}{first}"),
                                "type": if is_dir { "dir" } else { "file" },
                                "size": if is_dir { 0 } else { g.blobs[b].len() } }),
                    );
                }
            }
            if entries.is_empty() {
                return not_found();
            }
            reply(StatusCode::OK, Value::Array(entries.into_values().collect()))
        }
        (Method::PUT, t) if t.starts_with("contents/") => {
            // Only used for the first file of an empty repository here.
            let p = t.trim_start_matches("contents/").to_owned();
            let branch = json_body["branch"].as_str().unwrap_or("main").to_owned();
            if repo.refs.contains_key(&branch) {
                return reply(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    json!({ "message": "sha wasn't supplied" }),
                );
            }
            let text = String::from_utf8(
                STANDARD
                    .decode(json_body["content"].as_str().unwrap_or_default())
                    .unwrap(),
            )
            .unwrap();
            let b = sha(&format!("blob:{text}"));
            g.blobs.insert(b.clone(), text);
            let files = BTreeMap::from([(p, b)]);
            let tree = sha(&format!("tree:{files:?}"));
            g.trees.insert(tree.clone(), files);
            let c = sha(&format!("commit:{tree}:first"));
            g.commits.insert(
                c.clone(),
                Commit {
                    tree,
                    parents: vec![],
                    message: json_body["message"].as_str().unwrap_or_default().to_owned(),
                },
            );
            g.repos[ri].refs.insert(branch, c.clone());
            reply(StatusCode::CREATED, json!({ "commit": { "sha": c } }))
        }
        (Method::GET, "branches") => reply(
            StatusCode::OK,
            Value::Array(repo.refs.keys().map(|n| json!({ "name": n })).collect()),
        ),
        (Method::GET, t) if t.starts_with("git/ref/heads/") => {
            if repo.refs.is_empty() {
                return reply(
                    StatusCode::CONFLICT,
                    json!({ "message": "Git Repository is empty." }),
                );
            }
            let branch = t.trim_start_matches("git/ref/heads/");
            match repo.refs.get(branch) {
                Some(c) => reply(
                    StatusCode::OK,
                    json!({ "ref": format!("refs/heads/{branch}"), "object": { "type": "commit", "sha": c } }),
                ),
                None => not_found(),
            }
        }
        (Method::GET, t) if t.starts_with("git/commits/") => {
            let c = t.trim_start_matches("git/commits/");
            match g.commits.get(c) {
                Some(commit) => reply(
                    StatusCode::OK,
                    json!({ "sha": c, "tree": { "sha": commit.tree } }),
                ),
                None => not_found(),
            }
        }
        (Method::POST, "git/trees") => {
            if !repo.push {
                return not_found();
            }
            let mut files = match json_body["base_tree"].as_str() {
                Some(t) => match g.trees.get(t) {
                    Some(f) => f.clone(),
                    None => {
                        return reply(
                            StatusCode::UNPROCESSABLE_ENTITY,
                            json!({ "message": "Invalid tree info" }),
                        );
                    }
                },
                None => BTreeMap::new(),
            };
            for item in json_body["tree"].as_array().cloned().unwrap_or_default() {
                let p = item["path"].as_str().unwrap_or_default().to_owned();
                match item["content"].as_str() {
                    Some(text) => {
                        let b = sha(&format!("blob:{text}"));
                        g.blobs.insert(b.clone(), text.to_owned());
                        files.insert(p, b);
                    }
                    None => {
                        files.remove(&p);
                    }
                }
            }
            let tree = sha(&format!("tree:{files:?}"));
            g.trees.insert(tree.clone(), files);
            reply(StatusCode::CREATED, json!({ "sha": tree, "truncated": false }))
        }
        (Method::POST, "git/commits") => {
            let tree = json_body["tree"].as_str().unwrap_or_default().to_owned();
            let parents: Vec<String> = json_body["parents"]
                .as_array()
                .map(|p| p.iter().filter_map(|x| x.as_str().map(str::to_owned)).collect())
                .unwrap_or_default();
            if !g.trees.contains_key(&tree) || parents.iter().any(|p| !g.commits.contains_key(p)) {
                return reply(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    json!({ "message": "Tree SHA does not exist" }),
                );
            }
            g.seq += 1;
            let c = sha(&format!("commit:{tree}:{parents:?}:{}", g.seq));
            g.commits.insert(
                c.clone(),
                Commit {
                    tree,
                    parents,
                    message: json_body["message"].as_str().unwrap_or_default().to_owned(),
                },
            );
            reply(StatusCode::CREATED, json!({ "sha": c }))
        }
        (Method::POST, "git/refs") => {
            let r = json_body["ref"].as_str().unwrap_or_default();
            let Some(branch) = r.strip_prefix("refs/heads/") else {
                return reply(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    json!({ "message": "Reference name is invalid" }),
                );
            };
            if repo.refs.contains_key(branch) {
                return reply(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    json!({ "message": "Reference already exists" }),
                );
            }
            let c = json_body["sha"].as_str().unwrap_or_default().to_owned();
            g.repos[ri].refs.insert(branch.to_owned(), c.clone());
            reply(StatusCode::CREATED, json!({ "ref": r, "object": { "sha": c } }))
        }
        (Method::PATCH, t) if t.starts_with("git/refs/heads/") => {
            let branch = t.trim_start_matches("git/refs/heads/").to_owned();
            let Some(current) = repo.refs.get(&branch).cloned() else {
                return reply(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    json!({ "message": "Reference does not exist" }),
                );
            };
            let new = json_body["sha"].as_str().unwrap_or_default().to_owned();
            let force = json_body["force"].as_bool().unwrap_or(false);
            // Fast-forward: the current head must be an ancestor of the new commit.
            let mut at = Some(new.clone());
            let mut fast_forward = false;
            while let Some(c) = at {
                if c == current {
                    fast_forward = true;
                    break;
                }
                at = g.commits.get(&c).and_then(|x| x.parents.first().cloned());
            }
            if !fast_forward && !force {
                return reply(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    json!({ "message": "Update is not a fast forward" }),
                );
            }
            g.repos[ri].refs.insert(branch.clone(), new.clone());
            reply(
                StatusCode::OK,
                json!({ "ref": format!("refs/heads/{branch}"), "object": { "sha": new } }),
            )
        }
        (Method::POST, "pulls") => {
            let head = json_body["head"].as_str().unwrap_or_default();
            if !repo.refs.contains_key(head) {
                return reply(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    json!({ "message": "Validation Failed",
                    "errors": [{ "message": format!("No commits between main and {head}") }] }),
                );
            }
            let number = g.pulls.len() as i64 + 1;
            let pr = json!({ "number": number, "html_url": format!("https://github.com/{full}/pull/{number}"),
                             "title": json_body["title"], "head": head, "base": json_body["base"], "draft": json_body["draft"] });
            g.pulls.push(pr.clone());
            reply(StatusCode::CREATED, pr)
        }
        (Method::POST, t) if t.starts_with("issues/") && t.ends_with("/comments") => {
            let n = t.trim_start_matches("issues/").trim_end_matches("/comments");
            let id = g.comments.len() + 1;
            let c = json!({ "id": id, "body": json_body["body"], "issue": n,
                            "html_url": format!("https://github.com/{full}/issues/{n}#issuecomment-{id}") });
            g.comments.push(c.clone());
            reply(StatusCode::CREATED, c)
        }
        _ => not_found(),
    }
}
