//! Update checks (H-003): read the release manifest, verify its Ed25519 signature, keep the
//! releases newer than the running version, and tell administrators once per new version.
//!
//! Nothing is downloaded or installed: administrators update with their own tools (Compose, the
//! installer) after reading the notes and making a backup.

use std::time::Duration;

use aws_lc_rs::signature::{ED25519, UnparsedPublicKey};
use base64::Engine as _;
use bragnan_core::config::{Config, Mode, UpdateConfig};
use bragnan_db::sqlx;
use bragnan_notify::{New, Priority, notify_system, text};
use bragnan_queue::{ClaimedJob, Handler, HandlerFuture, JobContext, JobError};
use serde::{Deserialize, Serialize};
use serde_json::Value;

pub const CHECK_KIND: &str = "updates.check";
/// A manifest is small; anything larger is refused unread.
const MAX_BYTES: usize = 1024 * 1024;

/// The signed release manifest.
#[derive(Debug, Deserialize)]
pub struct Manifest {
    pub schema: u32,
    pub releases: Vec<Release>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Release {
    pub version: String,
    /// `stable` or `beta`.
    #[serde(default = "stable")]
    pub channel: String,
    /// Release date, `YYYY-MM-DD`.
    pub date: String,
    /// Release notes by language (`en`, `fr`, …), plain text.
    #[serde(default)]
    pub notes: std::collections::BTreeMap<String, String>,
    /// Image digests (`sha256:…`) by image name (`server`, `web`), to pin what you pull.
    #[serde(default)]
    pub images: std::collections::BTreeMap<String, String>,
    /// A page with the full notes (HTTPS).
    #[serde(default)]
    pub url: Option<String>,
    /// Whether going back to the previous version is safe (`safe`), or needs restoring the backup
    /// made before updating (`restore`), because the database changes are one-way.
    #[serde(default = "restore")]
    pub rollback: String,
    /// Changes that need attention before updating (settings, removed features).
    #[serde(default)]
    pub breaking: bool,
}

fn stable() -> String {
    "stable".into()
}
fn restore() -> String {
    "restore".into()
}

#[derive(Debug, PartialEq, Eq)]
pub enum CheckError {
    Unreachable,
    BadSignature,
    InvalidManifest,
}

impl CheckError {
    pub fn code(&self) -> &'static str {
        match self {
            Self::Unreachable => "unreachable",
            Self::BadSignature => "bad_signature",
            Self::InvalidManifest => "invalid_manifest",
        }
    }
}

/// Verifies `signature` (base64 text) over `manifest` with `public_key`, then returns the releases
/// newer than `current` on `channel`, newest first. Unverified bytes are never parsed.
pub fn verify_and_select(
    manifest: &[u8],
    signature: &[u8],
    public_key: &[u8; 32],
    current: &str,
    channel: &str,
) -> Result<Vec<Release>, CheckError> {
    let sig = base64::engine::general_purpose::STANDARD
        .decode(String::from_utf8_lossy(signature).trim())
        .map_err(|_| CheckError::BadSignature)?;
    UnparsedPublicKey::new(&ED25519, public_key)
        .verify(manifest, &sig)
        .map_err(|_| CheckError::BadSignature)?;
    let m: Manifest = serde_json::from_slice(manifest).map_err(|_| CheckError::InvalidManifest)?;
    if m.schema != 1 {
        return Err(CheckError::InvalidManifest);
    }
    let current = semver::Version::parse(current).map_err(|_| CheckError::InvalidManifest)?;
    let mut newer: Vec<(semver::Version, Release)> = Vec::new();
    for r in m.releases {
        let v = semver::Version::parse(&r.version).map_err(|_| CheckError::InvalidManifest)?;
        if r.url.as_deref().is_some_and(|u| !u.starts_with("https://")) {
            return Err(CheckError::InvalidManifest);
        }
        let offered = match channel {
            "beta" => true,
            _ => r.channel == "stable" && v.pre.is_empty(),
        };
        if offered && v > current {
            newer.push((v, r));
        }
    }
    newer.sort_by(|a, b| b.0.cmp(&a.0));
    Ok(newer.into_iter().map(|(_, r)| r).collect())
}

async fn fetch(url: &str, production: bool) -> Result<Vec<u8>, CheckError> {
    let url = bragnan_net::validate_url(url).map_err(|_| CheckError::Unreachable)?;
    // Production only reaches public HTTPS hosts; a test instance may read a local manifest.
    let policy = if production {
        bragnan_net::Policy::PublicOnly
    } else {
        bragnan_net::Policy::AllowPrivate
    };
    let client = bragnan_net::client_for(&url, policy, Duration::from_secs(20))
        .await
        .map_err(|_| CheckError::Unreachable)?;
    let res = client
        .get(url)
        .send()
        .await
        .map_err(|_| CheckError::Unreachable)?;
    if !res.status().is_success() {
        return Err(CheckError::Unreachable);
    }
    if res.content_length().is_some_and(|n| n > MAX_BYTES as u64) {
        return Err(CheckError::InvalidManifest);
    }
    let body = res.bytes().await.map_err(|_| CheckError::Unreachable)?;
    if body.len() > MAX_BYTES {
        return Err(CheckError::InvalidManifest);
    }
    Ok(body.to_vec())
}

/// Checks once and records the outcome. Returns the newest version offered, if any.
pub async fn check(
    db: &bragnan_db::Db,
    cfg: &UpdateConfig,
    production: bool,
) -> Result<Option<String>, String> {
    let current = env!("CARGO_PKG_VERSION");
    let outcome = async {
        let manifest = fetch(&cfg.manifest_url, production).await?;
        let signature = fetch(&format!("{}.sig", cfg.manifest_url), production).await?;
        verify_and_select(&manifest, &signature, &cfg.public_key, current, &cfg.channel)
    }
    .await;
    let pool = db.system();
    match outcome {
        Err(e) => {
            // Keep what the last good check found; only record the failure.
            sqlx::query("UPDATE update_status SET checked_at = now(), error = $1")
                .bind(e.code())
                .execute(pool)
                .await
                .map_err(|e| e.to_string())?;
            tracing::warn!(error = e.code(), "update check failed");
            Ok(None)
        }
        Ok(releases) => {
            let latest = releases.first().map(|r| r.version.clone());
            let json = serde_json::to_value(&releases).unwrap_or(Value::Array(vec![]));
            let notified: Option<String> = sqlx::query_scalar(
                "UPDATE update_status SET checked_at = now(), error = NULL, releases = $1
                 RETURNING notified_version",
            )
            .bind(json)
            .fetch_one(pool)
            .await
            .map_err(|e| e.to_string())?;
            if let Some(v) = &latest
                && notified.as_deref() != Some(v.as_str())
            {
                announce(db, v).await?;
                sqlx::query("UPDATE update_status SET notified_version = $1")
                    .bind(v)
                    .execute(pool)
                    .await
                    .map_err(|e| e.to_string())?;
            }
            Ok(latest)
        }
    }
}

/// One notification per administrator and version, in their language.
async fn announce(db: &bragnan_db::Db, version: &str) -> Result<(), String> {
    let admins: Vec<(uuid::Uuid, String)> =
        sqlx::query_as("SELECT id, locale FROM users WHERE is_instance_admin AND disabled_at IS NULL")
            .fetch_all(db.system())
            .await
            .map_err(|e| e.to_string())?;
    for (id, locale) in admins {
        let t = text::texts(&locale);
        notify_system(
            db.system(),
            New {
                user_id: id,
                kind: "instance.update",
                title: text::fill(t.update_title, &[("version", version)]),
                body: Some(t.update_body.to_owned()),
                // Opens Administration, Updates.
                subject: serde_json::json!({ "kind": "settings", "id": "updates", "version": version }),
                priority: Priority::Normal,
                group_key: None,
                dedup_key: Some(format!("update:{version}")),
            },
        )
        .await
        .map_err(|e| e.message)?;
    }
    Ok(())
}

/// The `updates.check` job (scheduled every six hours, or queued by an administrator).
pub struct Check {
    pub cfg: Option<UpdateConfig>,
    pub production: bool,
}

impl Check {
    pub fn from_config(cfg: &Config) -> Self {
        Self {
            cfg: cfg.updates.clone(),
            production: cfg.mode == Mode::Production,
        }
    }
}

impl Handler for Check {
    fn kind(&self) -> &'static str {
        CHECK_KIND
    }

    fn handle(&self, _job: ClaimedJob, ctx: JobContext) -> HandlerFuture {
        let cfg = self.cfg.clone();
        let production = self.production;
        Box::pin(async move {
            let Some(cfg) = cfg else {
                return Ok(());
            };
            check(ctx.db(), &cfg, production)
                .await
                .map(|_| ())
                .map_err(JobError::Retryable)
        })
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use aws_lc_rs::{
        rand::SystemRandom,
        signature::{Ed25519KeyPair, KeyPair},
    };

    use super::*;

    pub(crate) fn keypair() -> Ed25519KeyPair {
        let pkcs8 = Ed25519KeyPair::generate_pkcs8(&SystemRandom::new()).unwrap();
        Ed25519KeyPair::from_pkcs8(pkcs8.as_ref()).unwrap()
    }

    fn sign(key: &Ed25519KeyPair, body: &[u8]) -> Vec<u8> {
        base64::engine::general_purpose::STANDARD
            .encode(key.sign(body).as_ref())
            .into_bytes()
    }

    const MANIFEST: &str = r#"{"schema":1,"releases":[
        {"version":"0.1.0","date":"2026-12-01"},
        {"version":"0.3.0-beta.1","channel":"beta","date":"2027-02-01"},
        {"version":"0.2.0","date":"2027-01-10","notes":{"en":"Faster search."},
         "images":{"server":"sha256:aa"},"url":"https://example.test/0.2.0","rollback":"safe"},
        {"version":"0.1.5","date":"2026-12-20"}
    ]}"#;

    #[test]
    fn verified_newer_releases_newest_first_per_channel() {
        let key = keypair();
        let pk: [u8; 32] = key.public_key().as_ref().try_into().unwrap();
        let sig = sign(&key, MANIFEST.as_bytes());
        let stable = verify_and_select(MANIFEST.as_bytes(), &sig, &pk, "0.1.0", "stable").unwrap();
        let versions: Vec<&str> = stable.iter().map(|r| r.version.as_str()).collect();
        assert_eq!(versions, ["0.2.0", "0.1.5"]);
        assert_eq!(stable[0].rollback, "safe");
        assert_eq!(stable[1].rollback, "restore", "one-way by default");
        let beta = verify_and_select(MANIFEST.as_bytes(), &sig, &pk, "0.1.0", "beta").unwrap();
        assert_eq!(beta[0].version, "0.3.0-beta.1");
        let none = verify_and_select(MANIFEST.as_bytes(), &sig, &pk, "0.2.0", "stable").unwrap();
        assert!(none.is_empty());
    }

    #[test]
    fn tampering_or_another_key_is_refused_before_parsing() {
        let key = keypair();
        let pk: [u8; 32] = key.public_key().as_ref().try_into().unwrap();
        let sig = sign(&key, MANIFEST.as_bytes());
        let tampered = MANIFEST.replace("0.2.0", "9.9.9");
        assert_eq!(
            verify_and_select(tampered.as_bytes(), &sig, &pk, "0.1.0", "stable"),
            Err(CheckError::BadSignature)
        );
        let other: [u8; 32] = keypair().public_key().as_ref().try_into().unwrap();
        assert_eq!(
            verify_and_select(MANIFEST.as_bytes(), &sig, &other, "0.1.0", "stable"),
            Err(CheckError::BadSignature)
        );
        assert_eq!(
            verify_and_select(MANIFEST.as_bytes(), b"not base64!", &pk, "0.1.0", "stable"),
            Err(CheckError::BadSignature)
        );
        let insecure = r#"{"schema":1,"releases":[{"version":"0.2.0","date":"x","url":"http://x"}]}"#;
        let sig = sign(&key, insecure.as_bytes());
        assert_eq!(
            verify_and_select(insecure.as_bytes(), &sig, &pk, "0.1.0", "stable"),
            Err(CheckError::InvalidManifest)
        );
    }
}
