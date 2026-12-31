// cspell:ignore WEBPVP
//! The app catalog client (ADR-0065): search the catalog, read an app's page, download a version,
//! fetch its pictures, publish a package and follow its review. The HTTP contract is
//! `docs/architecture/registry-api.md`; the server side is not part of this repository.
//!
//! Trust: every version the catalog lists carries an **attestation**, the catalog's Ed25519
//! signature over the app id, the version, the package checksum, its size and its publisher key.
//! A download is used only when the attestation verifies with the configured catalog key and the
//! bytes are exactly that package. Publishing and reading a publication's status are signed with
//! the instance's own key, so the catalog knows which instance speaks.
//!
//! Everything goes through the egress guard (public addresses only in production), with size
//! limits, no redirects and a time limit. The connection is kept for a few minutes and used again, a
//! read that did not get through is made a second time, and pictures are asked for a few at a time then
//! kept: a page of the store asks for dozens at once. Why a call failed is written in the logs.

use std::collections::{BTreeMap, HashMap};
use std::sync::{LazyLock, Mutex, PoisonError};
use std::time::{Duration, Instant};

use aws_lc_rs::signature::{ED25519, UnparsedPublicKey};
use base64::{
    Engine,
    engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD},
};
use bragnan_core::config::RegistrySource;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::{
    manifest::{self, Localized},
    package::{self, Package},
};

/// The contract version these requests follow.
pub const CONTRACT: &str = "v1";
/// What the instance's signature covers starts with this line.
pub const PUBLISH_DOMAIN: &str = "bragnan-publish/1";
/// What the catalog's attestation covers starts with this line.
pub const ATTESTATION_DOMAIN: &str = "bragnan-catalog/1";
/// Largest JSON answer read.
const MAX_JSON: usize = 2 * 1024 * 1024;
/// Largest picture read (icon, cover, screenshot).
pub const MAX_MEDIA: usize = 4 * 1024 * 1024;
/// Largest package read, the package limit itself.
const MAX_PACKAGE: usize = 50 * 1024 * 1024;
/// At most this many results per page.
pub const PER_PAGE: u32 = 24;
/// What a page or a picture may take; sending or downloading a package may take longer.
const READ_TIMEOUT: Duration = Duration::from_secs(20);
const PACKAGE_TIMEOUT: Duration = Duration::from_secs(60);
/// Before the second and last try of a read that did not get through.
const AGAIN_AFTER: Duration = Duration::from_millis(400);
/// How long a connection is used again before its address is looked up, and checked, anew.
const CONNECTION_KEPT: Duration = Duration::from_secs(300);
/// Pictures asked of the catalog at the same time.
const PICTURES_AT_ONCE: usize = 4;
/// Pictures kept in memory, all together.
const PICTURES_KEPT: usize = 24 * 1024 * 1024;

static PICTURES_TURN: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(PICTURES_AT_ONCE);
static PICTURES: LazyLock<Mutex<Pictures>> = LazyLock::new(Mutex::default);
/// The open connections, by scheme, host, port and policy: one catalog, so one or two of them.
static CONNECTIONS: LazyLock<Mutex<HashMap<String, (Instant, reqwest::Client)>>> =
    LazyLock::new(Mutex::default);

/// A picture kept in memory, or brought by `bring` and kept: a few at a time, `PICTURES_KEPT` in all, nothing
/// on disk. Whatever `key` names never changes. Pictures of the release notes are kept here too (ADR-0279).
pub async fn picture_kept<E>(
    key: &str,
    bring: impl AsyncFnOnce() -> Result<(Vec<u8>, &'static str), E>,
) -> Result<(Vec<u8>, &'static str), E> {
    let kept = || PICTURES.lock().unwrap_or_else(PoisonError::into_inner).get(key);
    if let Some(picture) = kept() {
        return Ok(picture);
    }
    // Never closed: without its turn, it would only be asked for at once.
    let _turn = PICTURES_TURN.acquire().await;
    // Another request brought it while this one waited.
    if let Some(picture) = kept() {
        return Ok(picture);
    }
    let (bytes, kind) = bring().await?;
    PICTURES
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .put(key.to_owned(), bytes.clone(), kind);
    Ok((bytes, kind))
}

/// Pictures the catalog sent. The path of one holds the version of its app, so it never changes.
#[derive(Default)]
struct Pictures {
    kept: HashMap<String, (u64, Vec<u8>, &'static str)>,
    size: usize,
    /// Counts the uses: the one used the longest ago leaves first.
    uses: u64,
}

impl Pictures {
    fn get(&mut self, url: &str) -> Option<(Vec<u8>, &'static str)> {
        self.uses += 1;
        let (used, bytes, kind) = self.kept.get_mut(url)?;
        *used = self.uses;
        Some((bytes.clone(), kind))
    }

    fn put(&mut self, url: String, bytes: Vec<u8>, kind: &'static str) {
        self.uses += 1;
        self.size += bytes.len();
        if let Some((_, old, _)) = self.kept.insert(url, (self.uses, bytes, kind)) {
            self.size -= old.len();
        }
        while self.size > PICTURES_KEPT {
            let Some(oldest) = self
                .kept
                .iter()
                .min_by_key(|(_, (used, _, _))| *used)
                .map(|(url, _)| url.clone())
            else {
                return;
            };
            if let Some((_, old, _)) = self.kept.remove(&oldest) {
                self.size -= old.len();
            }
        }
    }
}

/// An error and what caused it, on one line, without the address it was for (it holds search words).
fn chain(e: reqwest::Error) -> String {
    let e = e.without_url();
    let mut out = e.to_string();
    let mut cause = std::error::Error::source(&e);
    while let Some(c) = cause {
        out.push_str(": ");
        out.push_str(&c.to_string());
        cause = c.source();
    }
    out
}

/// Why a call to the catalog failed. The code is stable: the interface translates it.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum RemoteError {
    #[error("the catalog cannot be reached")]
    Unreachable,
    #[error("the catalog sent more than expected")]
    TooLarge,
    #[error("the catalog sent an answer this instance does not understand")]
    InvalidResponse,
    #[error("the catalog does not list this app or version")]
    NotFound,
    #[error("the catalog's signature does not match what it lists")]
    BadSignature,
    #[error("the downloaded package is not the one the catalog lists")]
    Mismatch,
    /// The catalog refused the request, with its reason.
    #[error("the catalog refused: {0}")]
    Refused(String),
}

impl RemoteError {
    pub fn code(&self) -> &'static str {
        match self {
            RemoteError::Unreachable => "unreachable",
            RemoteError::TooLarge => "too_large",
            RemoteError::InvalidResponse => "invalid_response",
            RemoteError::NotFound => "not_found",
            RemoteError::BadSignature => "bad_signature",
            RemoteError::Mismatch => "mismatch",
            RemoteError::Refused(_) => "refused",
        }
    }
}

/// One app in a list of results.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RemoteApp {
    pub id: String,
    #[serde(default)]
    pub kind: manifest::Kind,
    pub name: Localized,
    pub description: Localized,
    pub author: Author,
    #[serde(default)]
    pub categories: Vec<String>,
    /// Path of the icon under the catalog's base URL.
    #[serde(default)]
    pub icon: Option<String>,
    pub latest: Latest,
    /// The identifier it had before: a search by `ids` finds it under both.
    #[serde(default)]
    pub replaces: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Author {
    pub name: String,
    #[serde(default)]
    pub url: Option<String>,
}

/// The newest published version, in a list of results.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Latest {
    pub version: String,
    /// The Bragnan versions it works with.
    #[serde(default)]
    pub bragnan: Option<String>,
    pub published_at: String,
}

/// A page of results.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Listing {
    pub page: u32,
    pub per_page: u32,
    pub total: u64,
    pub items: Vec<RemoteApp>,
}

/// An app's page: everything the catalog shows about it, versions newest first.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AppPage {
    pub id: String,
    #[serde(default)]
    pub kind: manifest::Kind,
    pub name: Localized,
    pub description: Localized,
    pub author: Author,
    pub license: String,
    #[serde(default)]
    pub homepage: Option<String>,
    #[serde(default)]
    pub categories: Vec<String>,
    #[serde(default)]
    pub icon: Option<String>,
    #[serde(default)]
    pub cover: Option<String>,
    /// The README of the newest version, in Markdown.
    pub readme: String,
    /// Paths of up to ten screenshots under the catalog's base URL.
    #[serde(default)]
    pub screenshots: Vec<String>,
    pub versions: Vec<RemoteVersion>,
}

/// One published version.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RemoteVersion {
    pub version: String,
    pub published_at: String,
    #[serde(default)]
    pub bragnan: Option<String>,
    /// What the version may do, as people review it (`network:<host>`, `storage:<MB>`...).
    #[serde(default)]
    pub permissions: Vec<String>,
    /// The tools the version adds, to name them in its permissions.
    #[serde(default)]
    pub tools: Vec<RemoteTool>,
    /// What changed in this version, in Markdown.
    #[serde(default)]
    pub changelog: String,
    pub checksum: String,
    pub size: u64,
    /// The publisher key that signed the package (base64).
    pub signer: String,
    /// The catalog's signature of [`attestation_message`], base64.
    pub attestation: String,
}

/// A tool of a version, as its permissions name it.
#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
pub struct RemoteTool {
    pub name: String,
    pub title: BTreeMap<String, String>,
}

impl AppPage {
    pub fn version(&self, version: &str) -> Option<&RemoteVersion> {
        self.versions.iter().find(|v| v.version == version)
    }

    /// The newest version this Bragnan may install.
    pub fn newest_compatible(&self) -> Option<&RemoteVersion> {
        self.versions
            .iter()
            .filter(|v| compatible(v.bragnan.as_deref()))
            .max_by_key(|v| semver::Version::parse(&v.version).ok())
    }
}

/// Whether a `bragnan` range admits this Bragnan (no range: any).
pub fn compatible(range: Option<&str>) -> bool {
    let Some(range) = range else { return true };
    let Ok(req) = semver::VersionReq::parse(range) else {
        return false;
    };
    let mut v = manifest::bragnan_version();
    v.pre = semver::Prerelease::EMPTY;
    req.matches(&v)
}

/// The state of a publication on the catalog.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Publication {
    pub id: String,
    pub app_id: String,
    pub version: String,
    /// `pending`, `accepted` or `refused`.
    pub status: String,
    /// Why it was refused.
    #[serde(default)]
    pub reason: Option<String>,
}

/// What the catalog's attestation of a version signs.
pub fn attestation_message(app_id: &str, version: &str, checksum: &str, size: u64, signer: &str) -> String {
    format!("{ATTESTATION_DOMAIN}\n{app_id}\n{version}\n{checksum}\n{size}\n{signer}")
}

/// What the instance signs on a publish or status request.
pub fn request_message(method: &str, path: &str, timestamp: i64, nonce: &str, body: &[u8]) -> String {
    format!(
        "{PUBLISH_DOMAIN}\n{method}\n{path}\n{timestamp}\n{nonce}\n{}",
        package::sha256_hex(body)
    )
}

/// The instance's key, to sign publish and status requests.
pub struct InstanceSigner<'a> {
    /// Raw Ed25519 public key.
    pub public_key: &'a [u8],
    pub sign: &'a (dyn Fn(&[u8]) -> Vec<u8> + Send + Sync),
}

/// A configured catalog.
#[derive(Debug, Clone, Copy)]
pub struct Catalog<'a> {
    pub source: &'a RegistrySource,
    /// Public addresses only (production).
    pub production: bool,
}

/// What a search asks for.
#[derive(Debug, Clone, Default)]
pub struct Search {
    /// Apps, unless said otherwise.
    pub kind: manifest::Kind,
    pub query: String,
    pub category: Option<String>,
    /// Only these apps (to learn the newest version of apps the instance has).
    pub ids: Vec<String>,
    pub page: u32,
}

fn checksum_like(s: &str) -> bool {
    s.len() == 64
        && s.chars()
            .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase())
}

/// A media path the catalog gave: relative, under its own base URL, nothing that climbs out.
pub fn valid_media_path(p: &str) -> bool {
    p.starts_with("v1/")
        && p.len() <= 300
        && !p.contains(['?', '#', '\\', ':'])
        && p.split('/').all(|s| !s.is_empty() && s != "." && s != "..")
}

impl Catalog<'_> {
    fn url(&self, path: &str) -> String {
        format!("{}{path}", self.source.url)
    }

    fn connection_key(&self, url: &url::Url) -> String {
        format!(
            "{}://{}:{} {}",
            url.scheme(),
            url.host_str().unwrap_or_default(),
            url.port_or_known_default().unwrap_or_default(),
            self.production
        )
    }

    async fn client(&self, url: &url::Url) -> Result<reqwest::Client, String> {
        let key = self.connection_key(url);
        {
            let kept = CONNECTIONS.lock().unwrap_or_else(PoisonError::into_inner);
            if let Some((since, client)) = kept.get(&key)
                && since.elapsed() < CONNECTION_KEPT
            {
                return Ok(client.clone());
            }
        }
        let policy = if self.production {
            bragnan_net::Policy::PublicOnly
        } else {
            bragnan_net::Policy::AllowPrivate
        };
        let client = bragnan_net::client_for(url, policy, PACKAGE_TIMEOUT)
            .await
            .map_err(|e| e.to_string())?;
        let mut kept = CONNECTIONS.lock().unwrap_or_else(PoisonError::into_inner);
        kept.retain(|_, (since, _)| since.elapsed() < CONNECTION_KEPT);
        kept.insert(key, (Instant::now(), client.clone()));
        Ok(client)
    }

    /// Sends a request. A read that did not get through, or that the catalog could not answer just
    /// then, is made once more on a new connection; what changes something there is sent only once.
    async fn send(
        &self,
        method: reqwest::Method,
        path: &str,
        body: Option<Vec<u8>>,
        signer: Option<&InstanceSigner<'_>>,
        max: usize,
        timeout: Duration,
    ) -> Result<(reqwest::StatusCode, Vec<u8>), RemoteError> {
        let url = bragnan_net::validate_url(&self.url(path)).map_err(|_| RemoteError::Unreachable)?;
        let body = body.unwrap_or_default();
        let mut left = if method == reqwest::Method::GET { 2 } else { 1 };
        loop {
            left -= 1;
            let why = match self.send_once(&method, &url, &body, signer, max, timeout).await {
                Ok(Ok((status, _))) if status.is_server_error() => format!("it answered {status}"),
                Ok(done) => return done,
                Err(why) => why,
            };
            CONNECTIONS
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .remove(&self.connection_key(&url));
            if left == 0 {
                tracing::warn!(path = url.path(), %why, "the app catalog cannot be reached");
                return Err(RemoteError::Unreachable);
            }
            tokio::time::sleep(AGAIN_AFTER).await;
        }
    }

    /// One try. `Err`: it did not get through, and why.
    async fn send_once(
        &self,
        method: &reqwest::Method,
        url: &url::Url,
        body: &[u8],
        signer: Option<&InstanceSigner<'_>>,
        max: usize,
        timeout: Duration,
    ) -> Result<Result<(reqwest::StatusCode, Vec<u8>), RemoteError>, String> {
        let client = self.client(url).await?;
        let mut req = client.request(method.clone(), url.clone()).timeout(timeout);
        if let Some(s) = signer {
            let timestamp = time::OffsetDateTime::now_utc().unix_timestamp();
            let mut nonce = [0u8; 16];
            aws_lc_rs::rand::fill(&mut nonce).map_err(|_| "no random number".to_owned())?;
            let nonce = URL_SAFE_NO_PAD.encode(nonce);
            let message = request_message(method.as_str(), url.path(), timestamp, &nonce, body);
            req = req
                .header("Bragnan-Instance-Key", URL_SAFE_NO_PAD.encode(s.public_key))
                .header("Bragnan-Timestamp", timestamp.to_string())
                .header("Bragnan-Nonce", nonce)
                .header(
                    "Bragnan-Signature",
                    URL_SAFE_NO_PAD.encode((s.sign)(message.as_bytes())),
                );
        }
        if !body.is_empty() {
            req = req
                .header(reqwest::header::CONTENT_TYPE, "application/json")
                .body(body.to_vec());
        }
        let mut res = req.send().await.map_err(chain)?;
        let status = res.status();
        if res.content_length().is_some_and(|n| n > max as u64) {
            return Ok(Err(RemoteError::TooLarge));
        }
        let mut out = Vec::new();
        while let Some(chunk) = res.chunk().await.map_err(chain)? {
            if out.len() + chunk.len() > max {
                return Ok(Err(RemoteError::TooLarge));
            }
            out.extend_from_slice(&chunk);
        }
        Ok(Ok((status, out)))
    }

    async fn json<T: serde::de::DeserializeOwned>(
        &self,
        method: reqwest::Method,
        path: &str,
        body: Option<Vec<u8>>,
        signer: Option<&InstanceSigner<'_>>,
    ) -> Result<T, RemoteError> {
        let timeout = if body.is_some() {
            PACKAGE_TIMEOUT
        } else {
            READ_TIMEOUT
        };
        let (status, bytes) = self.send(method, path, body, signer, MAX_JSON, timeout).await?;
        match status.as_u16() {
            200..=299 => serde_json::from_slice(&bytes).map_err(|_| RemoteError::InvalidResponse),
            404 => Err(RemoteError::NotFound),
            400..=499 => Err(RemoteError::Refused(refusal(&bytes))),
            _ => Err(RemoteError::Unreachable),
        }
    }

    /// One page of the catalog (packages of one kind this Bragnan can use; newest first, or by relevance).
    pub async fn search(&self, s: &Search) -> Result<Listing, RemoteError> {
        // Built apart: the serializer cannot be held across an await (it is not Send).
        let query = {
            let mut query = url::form_urlencoded::Serializer::new(String::new());
            query.append_pair("kind", s.kind.as_str());
            query.append_pair("bragnan", manifest::BRAGNAN_VERSION);
            query.append_pair("page", &s.page.max(1).to_string());
            query.append_pair("per_page", &PER_PAGE.to_string());
            if !s.query.trim().is_empty() {
                query.append_pair("q", s.query.trim());
            }
            if let Some(c) = &s.category {
                query.append_pair("category", c);
            }
            if !s.ids.is_empty() {
                query.append_pair("ids", &s.ids.join(","));
            }
            query.finish()
        };
        let listing: Listing = self
            .json(
                reqwest::Method::GET,
                &format!("{CONTRACT}/apps?{query}"),
                None,
                None,
            )
            .await?;
        if listing.items.len() > 100
            || listing
                .items
                .iter()
                .any(|a| !manifest::valid_id(&a.id) || a.kind != s.kind)
        {
            return Err(RemoteError::InvalidResponse);
        }
        Ok(listing)
    }

    /// The newest version of these apps or skills, and of those that took their place under another
    /// identifier (`replaces`).
    pub async fn newest(&self, kind: manifest::Kind, ids: &[String]) -> Result<Vec<RemoteApp>, RemoteError> {
        let mut out = Vec::new();
        // Each one may come with the app that replaces it: together they fit on a page.
        for some in ids.chunks(PER_PAGE as usize / 2) {
            let found = self
                .search(&Search {
                    kind,
                    ids: some.to_vec(),
                    ..Search::default()
                })
                .await?;
            out.extend(found.items);
        }
        Ok(out)
    }

    /// An app's page, with every published version.
    pub async fn app(&self, app_id: &str) -> Result<AppPage, RemoteError> {
        if !manifest::valid_id(app_id) {
            return Err(RemoteError::NotFound);
        }
        let page: AppPage = self
            .json(
                reqwest::Method::GET,
                &format!("{CONTRACT}/apps/{app_id}"),
                None,
                None,
            )
            .await?;
        let shape_ok = page.id == app_id
            && page.screenshots.len() <= manifest::MAX_SCREENSHOTS
            && page.readme.len() <= package::MAX_README_BYTES
            && page.versions.iter().all(|v| {
                checksum_like(&v.checksum)
                    && semver::Version::parse(&v.version).is_ok()
                    && v.size > 0
                    && v.size <= MAX_PACKAGE as u64
            })
            && page
                .icon
                .iter()
                .chain(page.cover.iter())
                .chain(page.screenshots.iter())
                .all(|p| valid_media_path(p));
        if !shape_ok {
            return Err(RemoteError::InvalidResponse);
        }
        Ok(page)
    }

    /// Checks a version's attestation with the catalog key.
    pub fn verify(&self, app_id: &str, v: &RemoteVersion) -> Result<(), RemoteError> {
        let key = STANDARD
            .decode(&self.source.public_key)
            .map_err(|_| RemoteError::BadSignature)?;
        let sig = STANDARD
            .decode(v.attestation.trim())
            .map_err(|_| RemoteError::BadSignature)?;
        let message = attestation_message(app_id, &v.version, &v.checksum, v.size, &v.signer);
        UnparsedPublicKey::new(&ED25519, key)
            .verify(message.as_bytes(), &sig)
            .map_err(|_| RemoteError::BadSignature)
    }

    /// Downloads one version and checks it is exactly the package the catalog attests.
    pub async fn download(&self, page: &AppPage, version: &str) -> Result<(Vec<u8>, Package), RemoteError> {
        let v = page.version(version).ok_or(RemoteError::NotFound)?;
        self.verify(&page.id, v)?;
        let (status, bytes) = self
            .send(
                reqwest::Method::GET,
                &format!("{CONTRACT}/apps/{}/versions/{version}/package", page.id),
                None,
                None,
                usize::try_from(v.size).unwrap_or(MAX_PACKAGE).min(MAX_PACKAGE),
                PACKAGE_TIMEOUT,
            )
            .await?;
        match status.as_u16() {
            200 => {}
            404 => return Err(RemoteError::NotFound),
            other => return Err(RemoteError::Refused(format!("it answered {other}"))),
        }
        if bytes.len() as u64 != v.size {
            return Err(RemoteError::Mismatch);
        }
        let pkg = package::read(&bytes).map_err(|_| RemoteError::Mismatch)?;
        if pkg.checksum != v.checksum
            || pkg.signer.as_deref() != Some(v.signer.as_str())
            || pkg.manifest.id != page.id
            || pkg.manifest.version != v.version
        {
            return Err(RemoteError::Mismatch);
        }
        Ok((bytes, pkg))
    }

    /// A picture the catalog lists (icon, cover, screenshot), with its type read from its bytes.
    pub async fn media(&self, path: &str) -> Result<(Vec<u8>, &'static str), RemoteError> {
        if !valid_media_path(path) {
            return Err(RemoteError::NotFound);
        }
        picture_kept(&self.url(path), async || {
            let (status, bytes) = self
                .send(reqwest::Method::GET, path, None, None, MAX_MEDIA, READ_TIMEOUT)
                .await?;
            match status.as_u16() {
                200 => {}
                404 => return Err(RemoteError::NotFound),
                other => return Err(RemoteError::Refused(format!("it answered {other}"))),
            }
            let kind = image_type(&bytes).ok_or(RemoteError::InvalidResponse)?;
            Ok((bytes, kind))
        })
        .await
    }

    /// Sends a signed package for review. The catalog's automatic checks may refuse it at once.
    pub async fn publish(
        &self,
        signer: &InstanceSigner<'_>,
        package: &[u8],
        notes: &str,
        review: Option<&serde_json::Value>,
    ) -> Result<Publication, RemoteError> {
        let mut body = serde_json::json!({
            "package": STANDARD.encode(package),
            "notes": notes,
        });
        if let Some(review) = review {
            body["review"] = review.clone();
        }
        let body = serde_json::to_vec(&body).map_err(|_| RemoteError::InvalidResponse)?;
        let p: Publication = self
            .json(
                reqwest::Method::POST,
                &format!("{CONTRACT}/publish"),
                Some(body),
                Some(signer),
            )
            .await?;
        check_publication(p)
    }

    /// Where a publication stands.
    pub async fn publication(
        &self,
        signer: &InstanceSigner<'_>,
        id: &str,
    ) -> Result<Publication, RemoteError> {
        if id.is_empty()
            || id.len() > 100
            || !id
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
        {
            return Err(RemoteError::NotFound);
        }
        let p: Publication = self
            .json(
                reqwest::Method::GET,
                &format!("{CONTRACT}/publish/{id}"),
                None,
                Some(signer),
            )
            .await?;
        check_publication(p)
    }
}

fn check_publication(p: Publication) -> Result<Publication, RemoteError> {
    if !matches!(p.status.as_str(), "pending" | "accepted" | "refused") || p.id.is_empty() || p.id.len() > 100
    {
        return Err(RemoteError::InvalidResponse);
    }
    Ok(Publication {
        reason: p.reason.map(|r| r.chars().take(1000).collect()),
        ..p
    })
}

/// The catalog's message in an error answer, trimmed.
fn refusal(body: &[u8]) -> String {
    let v: Value = serde_json::from_slice(body).unwrap_or(Value::Null);
    v.pointer("/error/message")
        .and_then(Value::as_str)
        .unwrap_or("no reason given")
        .chars()
        .take(500)
        .collect()
}

/// PNG, JPEG, WebP or SVG, from the first bytes; anything else is refused.
pub fn image_type(bytes: &[u8]) -> Option<&'static str> {
    if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        Some("image/png")
    } else if bytes.starts_with(&[0xff, 0xd8, 0xff]) {
        Some("image/jpeg")
    } else if bytes.len() > 12 && &bytes[..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        Some("image/webp")
    } else {
        let head = String::from_utf8_lossy(&bytes[..bytes.len().min(512)]).to_ascii_lowercase();
        let head = head.trim_start_matches('\u{feff}').trim_start();
        (head.starts_with("<svg") || (head.starts_with("<?xml") && head.contains("<svg")))
            .then_some("image/svg+xml")
    }
}

/// Names of the categories, for checks on what the catalog sends.
pub fn known_categories(list: &[String]) -> Vec<String> {
    let mut seen = BTreeMap::new();
    for c in list {
        if manifest::CATEGORIES.contains(&c.as_str()) {
            seen.insert(c.clone(), ());
        }
    }
    seen.into_keys().take(manifest::MAX_CATEGORIES).collect()
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use super::*;

    #[test]
    fn media_paths_stay_under_the_catalog() {
        assert!(valid_media_path(
            "v1/apps/org.example.weather/media/1.0.0/icon.svg"
        ));
        for bad in [
            "https://elsewhere.example/x.png",
            "/v1/x.png",
            "v1/../admin",
            "v1/a//b",
            "v1/x.png?y=1",
            "icon.png",
        ] {
            assert!(!valid_media_path(bad), "{bad}");
        }
    }

    #[test]
    fn kept_pictures_stay_under_their_limit() {
        let mut p = Pictures::default();
        let big = PICTURES_KEPT / 3;
        for name in ["a", "b", "c"] {
            p.put(name.into(), vec![0; big], "image/png");
        }
        assert!(p.get("a").is_some());
        p.put("d".into(), vec![0; big], "image/png");
        assert!(p.size <= PICTURES_KEPT);
        assert!(p.get("b").is_none(), "the one used the longest ago leaves");
        assert!(p.get("a").is_some() && p.get("c").is_some() && p.get("d").is_some());
        p.put("d".into(), vec![0; 10], "image/png");
        assert_eq!(p.size, 2 * big + 10);
    }

    #[test]
    fn pictures_are_recognized_by_their_bytes() {
        assert_eq!(image_type(b"\x89PNG\r\n\x1a\n...."), Some("image/png"));
        assert_eq!(image_type(&[0xff, 0xd8, 0xff, 0xe0]), Some("image/jpeg"));
        assert_eq!(image_type(b"RIFF\0\0\0\0WEBPVP8 "), Some("image/webp"));
        assert_eq!(
            image_type(b"<svg xmlns='http://www.w3.org/2000/svg'/>"),
            Some("image/svg+xml")
        );
        assert_eq!(image_type(b"<html><script>"), None);
    }

    #[test]
    fn ranges_decide_what_fits_this_bragnan() {
        assert!(compatible(None));
        assert!(compatible(Some(">=0.1")));
        assert!(!compatible(Some(">=99")));
        assert!(!compatible(Some("not a range")));
    }

    #[test]
    fn unknown_categories_are_dropped() {
        let got = known_categories(&["games".into(), "data".into(), "travel".into(), "data".into()]);
        assert_eq!(got, ["data", "travel"]);
    }
}
