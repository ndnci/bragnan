//! A local app catalog for tests and for looking at the interface on a development computer
//! (feature `fake-registry`, never in a release build). It follows the contract of
//! `docs/architecture/registry-api.md` with a few packages held in memory: search, app pages built
//! from the packages, downloads, pictures, signed publishing and a review decided by the test.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeMap;
use std::net::SocketAddr;
use std::sync::{Arc, Mutex};

use aws_lc_rs::signature::{ED25519, Ed25519KeyPair, KeyPair, UnparsedPublicKey};
use axum::{
    Json, Router,
    body::Bytes,
    extract::{Path, Query, State},
    http::{HeaderMap, StatusCode, Uri, header},
    response::{IntoResponse, Response},
    routing::{get, post},
};
use base64::{
    Engine,
    engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD},
};
use serde_json::{Value, json};

use crate::{manifest, package, remote};

/// Versions of one app: version → (bytes, package, publisher key).
type Versions = BTreeMap<String, (Vec<u8>, package::Package, String)>;

#[derive(Default)]
struct Inner {
    /// Packages by app id, then version.
    apps: BTreeMap<String, Versions>,
    /// Publications: id → (instance key, app id, version, status, reason).
    publications: BTreeMap<String, Publication>,
    /// Apps whose attestations are spoiled, to test that downloads check them.
    spoiled: Vec<String>,
    /// How many of the coming requests are answered 503.
    down_for: usize,
    /// Every request received, in order.
    seen: Vec<String>,
    /// Pictures being sent now, and the most there were at once.
    pictures: (usize, usize),
}

/// A publication the fake catalog received.
#[derive(Debug, Clone, PartialEq)]
pub struct Publication {
    pub instance_key: String,
    pub app_id: String,
    pub version: String,
    pub status: String,
    pub reason: Option<String>,
    pub notes: String,
    /// What the instance's security review found, for an app sent from a draft.
    pub review: Option<Value>,
}

struct Shared {
    key: Ed25519KeyPair,
    inner: Mutex<Inner>,
}

/// A running fake catalog.
#[derive(Clone)]
pub struct FakeRegistry {
    /// Base URL, ending with `/`.
    pub url: String,
    /// The catalog's public key (base64), to configure the instance with.
    pub public_key: String,
    shared: Arc<Shared>,
}

impl FakeRegistry {
    /// Starts on a free loopback port with these signed packages.
    pub async fn start(packages: Vec<Vec<u8>>) -> Self {
        Self::start_on("127.0.0.1:0".parse().unwrap(), packages).await
    }

    pub async fn start_on(addr: SocketAddr, packages: Vec<Vec<u8>>) -> Self {
        let (pkcs8, _) = package::generate_key().unwrap();
        let key = Ed25519KeyPair::from_pkcs8(&STANDARD.decode(pkcs8.as_str()).unwrap()).unwrap();
        let public_key = STANDARD.encode(key.public_key().as_ref());
        let shared = Arc::new(Shared {
            key,
            inner: Mutex::new(Inner::default()),
        });
        let listener = tokio::net::TcpListener::bind(addr).await.unwrap();
        let url = format!("http://{}/", listener.local_addr().unwrap());
        let app = Router::new()
            .route("/v1/apps", get(search))
            .route("/v1/apps/{id}", get(page))
            .route("/v1/apps/{id}/versions/{version}/package", get(download))
            .route("/v1/apps/{id}/media/{version}/{*path}", get(media))
            .route("/v1/publish", post(publish))
            .route("/v1/publish/{id}", get(status))
            .layer(axum::middleware::from_fn_with_state(shared.clone(), may_be_down))
            .with_state(shared.clone());
        tokio::spawn(async move {
            axum::serve(listener, app).await.unwrap();
        });
        let fake = Self {
            url,
            public_key,
            shared,
        };
        for p in packages {
            fake.add(p);
        }
        fake
    }

    /// Lists another signed package.
    pub fn add(&self, bytes: Vec<u8>) {
        let pkg = package::read(&bytes).expect("a valid package");
        let signer = pkg
            .signer
            .clone()
            .expect("the catalog lists signed packages only");
        let mut inner = self.shared.inner.lock().unwrap();
        inner
            .apps
            .entry(pkg.manifest.id.clone())
            .or_default()
            .insert(pkg.manifest.version.clone(), (bytes, pkg, signer));
    }

    /// Makes the attestations of an app wrong.
    pub fn spoil(&self, app_id: &str) {
        self.shared.inner.lock().unwrap().spoiled.push(app_id.into());
    }

    /// The coming `requests` are answered 503, as by a catalog that restarts.
    pub fn down_for(&self, requests: usize) {
        self.shared.inner.lock().unwrap().down_for = requests;
    }

    /// The paths asked for since the last look.
    pub fn take_seen(&self) -> Vec<String> {
        std::mem::take(&mut self.shared.inner.lock().unwrap().seen)
    }

    /// The most pictures asked for at the same time.
    pub fn pictures_at_once(&self) -> usize {
        self.shared.inner.lock().unwrap().pictures.1
    }

    /// Every publication received, by id.
    pub fn publications(&self) -> BTreeMap<String, Publication> {
        self.shared.inner.lock().unwrap().publications.clone()
    }

    /// The review: accepts a publication or refuses it with a reason.
    pub fn decide(&self, id: &str, accept: bool, reason: Option<&str>) {
        let mut inner = self.shared.inner.lock().unwrap();
        let p = inner.publications.get_mut(id).expect("a publication");
        p.status = if accept { "accepted" } else { "refused" }.into();
        p.reason = reason.map(str::to_owned);
    }
}

fn error(status: StatusCode, code: &str, message: &str) -> Response {
    (status, Json(json!({"error": {"code": code, "message": message}}))).into_response()
}

fn media_path(id: &str, version: &str, path: &str) -> String {
    format!("v1/apps/{id}/media/{version}/{path}")
}

fn changelog_of(pkg: &package::Package, version: &str) -> String {
    pkg.manifest
        .changelog
        .as_deref()
        .and_then(|p| pkg.file(p))
        .map(|b| package::changelog_entry(&String::from_utf8_lossy(b), version))
        .unwrap_or_default()
}

fn summary(id: &str, versions: &Versions) -> Value {
    let (_, (_, pkg, _)) = newest(versions);
    let m = &pkg.manifest;
    json!({
        "id": id,
        "kind": m.kind.as_str(),
        "name": m.name,
        "description": m.description,
        "author": {"name": m.author.name, "url": m.author.url},
        "categories": m.categories,
        "icon": m.icon.as_ref().map(|p| media_path(id, &m.version, p)),
        "latest": {"version": m.version, "bragnan": m.bragnan, "published_at": "2026-12-01T10:00:00Z"},
        "replaces": m.replaces,
    })
}

fn newest(versions: &Versions) -> (&String, &(Vec<u8>, package::Package, String)) {
    versions
        .iter()
        .max_by_key(|(v, _)| semver::Version::parse(v).unwrap())
        .unwrap()
}

async fn search(State(s): State<Arc<Shared>>, Query(q): Query<BTreeMap<String, String>>) -> Response {
    let inner = s.inner.lock().unwrap();
    let text = q.get("q").map(|t| t.to_lowercase()).unwrap_or_default();
    let page: usize = q.get("page").and_then(|p| p.parse().ok()).unwrap_or(1).max(1);
    let per_page: usize = q
        .get("per_page")
        .and_then(|p| p.parse().ok())
        .unwrap_or(24)
        .clamp(1, 100);
    let found: Vec<Value> = inner
        .apps
        .iter()
        .filter(|(id, versions)| {
            let m = &newest(versions).1.1.manifest;
            let words = format!(
                "{id} {} {}",
                manifest::localized(&m.name, "en"),
                manifest::localized(&m.description, "en")
            )
            .to_lowercase();
            (text.is_empty() || words.contains(&text))
                && q.get("kind").is_none_or(|k| m.kind.as_str() == k)
                && q.get("category").is_none_or(|c| m.categories.contains(c))
                && q.get("ids").is_none_or(|ids| {
                    ids.split(',')
                        .any(|i| i == id.as_str() || m.replaces.as_deref() == Some(i))
                })
        })
        .map(|(id, versions)| summary(id, versions))
        .collect();
    let total = found.len();
    let items: Vec<Value> = found
        .into_iter()
        .skip((page - 1) * per_page)
        .take(per_page)
        .collect();
    Json(json!({"page": page, "per_page": per_page, "total": total, "items": items})).into_response()
}

async fn page(State(s): State<Arc<Shared>>, Path(id): Path<String>) -> Response {
    let inner = s.inner.lock().unwrap();
    let Some(versions) = inner.apps.get(&id) else {
        return error(StatusCode::NOT_FOUND, "not_found", "no such app");
    };
    let (_, (_, pkg, _)) = newest(versions);
    let m = &pkg.manifest;
    let readme = pkg
        .file(manifest::README)
        .map(|b| String::from_utf8_lossy(b).into_owned())
        .unwrap_or_else(|| manifest::localized(&m.description, "en").to_owned());
    let mut list: Vec<Value> = versions
        .iter()
        .map(|(v, (bytes, p, signer))| {
            let checksum = &p.checksum;
            let size = bytes.len() as u64;
            let message = remote::attestation_message(&id, v, checksum, size, signer);
            let mut sig = s.key.sign(message.as_bytes()).as_ref().to_vec();
            if inner.spoiled.contains(&id) {
                sig[0] ^= 1;
            }
            json!({
                "version": v,
                "published_at": "2026-12-01T10:00:00Z",
                "bragnan": p.manifest.bragnan,
                "permissions": p.manifest.permission_list(),
                "tools": p.manifest.tools.iter()
                    .map(|t| json!({"name": t.name, "title": t.title}))
                    .collect::<Vec<_>>(),
                "changelog": changelog_of(p, v),
                "checksum": checksum,
                "size": size,
                "signer": signer,
                "attestation": STANDARD.encode(sig),
            })
        })
        .collect();
    list.sort_by_key(|v| std::cmp::Reverse(semver::Version::parse(v["version"].as_str().unwrap()).unwrap()));
    Json(json!({
        "id": id,
        "kind": m.kind.as_str(),
        "name": m.name,
        "description": m.description,
        "author": {"name": m.author.name, "url": m.author.url},
        "license": m.license,
        "homepage": m.homepage,
        "categories": m.categories,
        "icon": m.icon.as_ref().map(|p| media_path(&id, &m.version, p)),
        "cover": m.cover.as_ref().map(|p| media_path(&id, &m.version, p)),
        "readme": readme,
        "screenshots": m.screenshots.iter().map(|p| media_path(&id, &m.version, p)).collect::<Vec<_>>(),
        "versions": list,
    }))
    .into_response()
}

async fn download(State(s): State<Arc<Shared>>, Path((id, version)): Path<(String, String)>) -> Response {
    let inner = s.inner.lock().unwrap();
    match inner.apps.get(&id).and_then(|v| v.get(&version)) {
        Some((bytes, _, _)) => (
            [(header::CONTENT_TYPE, "application/vnd.bragnan.package")],
            bytes.clone(),
        )
            .into_response(),
        None => error(StatusCode::NOT_FOUND, "not_found", "no such version"),
    }
}

async fn media(
    State(s): State<Arc<Shared>>,
    Path((id, version, path)): Path<(String, String, String)>,
) -> Response {
    {
        let now = &mut s.inner.lock().unwrap().pictures;
        now.0 += 1;
        now.1 = now.1.max(now.0);
    }
    // Long enough for those asked for together to meet here.
    tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    let mut inner = s.inner.lock().unwrap();
    inner.pictures.0 -= 1;
    let file = inner
        .apps
        .get(&id)
        .and_then(|v| v.get(&version))
        .and_then(|(_, p, _)| p.file(&path).map(<[u8]>::to_vec));
    match file {
        Some(bytes) => {
            let kind = remote::image_type(&bytes).unwrap_or("application/octet-stream");
            ([(header::CONTENT_TYPE, kind)], bytes).into_response()
        }
        None => error(StatusCode::NOT_FOUND, "not_found", "no such file"),
    }
}

async fn may_be_down(
    State(s): State<Arc<Shared>>,
    req: axum::extract::Request,
    then: axum::middleware::Next,
) -> Response {
    let down = {
        let mut inner = s.inner.lock().unwrap();
        inner.seen.push(req.uri().path().to_owned());
        let down = inner.down_for > 0;
        inner.down_for = inner.down_for.saturating_sub(1);
        down
    };
    if down {
        return error(StatusCode::SERVICE_UNAVAILABLE, "down", "back in a moment");
    }
    then.run(req).await
}

/// Checks the instance's signature; returns its key.
fn signed_by(method: &str, uri: &Uri, headers: &HeaderMap, body: &[u8]) -> Result<String, Response> {
    let h = |n: &str| {
        headers
            .get(n)
            .and_then(|v| v.to_str().ok())
            .unwrap_or_default()
            .to_owned()
    };
    let key = h("bragnan-instance-key");
    let timestamp: i64 = h("bragnan-timestamp").parse().unwrap_or(0);
    let now = time::OffsetDateTime::now_utc().unix_timestamp();
    if (now - timestamp).abs() > 300 {
        return Err(error(StatusCode::UNAUTHORIZED, "stale", "the request is too old"));
    }
    let message = remote::request_message(method, uri.path(), timestamp, &h("bragnan-nonce"), body);
    let ok = URL_SAFE_NO_PAD
        .decode(&key)
        .ok()
        .zip(URL_SAFE_NO_PAD.decode(h("bragnan-signature")).ok())
        .is_some_and(|(k, sig)| {
            UnparsedPublicKey::new(&ED25519, k)
                .verify(message.as_bytes(), &sig)
                .is_ok()
        });
    if ok {
        Ok(key)
    } else {
        Err(error(
            StatusCode::UNAUTHORIZED,
            "bad_signature",
            "the request is not signed by this instance",
        ))
    }
}

async fn publish(State(s): State<Arc<Shared>>, uri: Uri, headers: HeaderMap, body: Bytes) -> Response {
    let key = match signed_by("POST", &uri, &headers, &body) {
        Ok(k) => k,
        Err(r) => return r,
    };
    let v: Value = serde_json::from_slice(&body).unwrap_or(Value::Null);
    let bytes = STANDARD
        .decode(v["package"].as_str().unwrap_or_default())
        .unwrap_or_default();
    let pkg = match package::read(&bytes) {
        Ok(p) => p,
        Err(e) => {
            return error(
                StatusCode::UNPROCESSABLE_ENTITY,
                "invalid_package",
                &e.to_string(),
            );
        }
    };
    if pkg.signer.is_none() {
        return error(
            StatusCode::UNPROCESSABLE_ENTITY,
            "unsigned",
            "the package must be signed by its publisher",
        );
    }
    if let Err(e) = pkg.manifest.check_catalog() {
        return error(
            StatusCode::UNPROCESSABLE_ENTITY,
            "not_publishable",
            &e.to_string(),
        );
    }
    let id = uuid::Uuid::new_v4().to_string();
    s.inner.lock().unwrap().publications.insert(
        id.clone(),
        Publication {
            instance_key: key,
            app_id: pkg.manifest.id.clone(),
            version: pkg.manifest.version.clone(),
            status: "pending".into(),
            reason: None,
            notes: v["notes"].as_str().unwrap_or_default().to_owned(),
            review: v.get("review").cloned(),
        },
    );
    (
        StatusCode::ACCEPTED,
        Json(json!({"id": id, "app_id": pkg.manifest.id, "version": pkg.manifest.version, "status": "pending"})),
    )
        .into_response()
}

async fn status(
    State(s): State<Arc<Shared>>,
    Path(id): Path<String>,
    uri: Uri,
    headers: HeaderMap,
) -> Response {
    let key = match signed_by("GET", &uri, &headers, b"") {
        Ok(k) => k,
        Err(r) => return r,
    };
    let inner = s.inner.lock().unwrap();
    match inner.publications.get(&id).filter(|p| p.instance_key == key) {
        Some(p) => Json(json!({
            "id": id, "app_id": p.app_id, "version": p.version, "status": p.status, "reason": p.reason,
        }))
        .into_response(),
        None => error(StatusCode::NOT_FOUND, "not_found", "no such publication"),
    }
}
