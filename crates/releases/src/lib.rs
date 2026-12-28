//! The signed release list (H-003, ADR-0063): the worker reads it to tell administrators what is
//! new, and the manager reads it again before it updates anything, so that neither has to trust
//! what the other says.

use std::collections::BTreeMap;
use std::time::Duration;

use aws_lc_rs::signature::{ED25519, UnparsedPublicKey};
use base64::Engine as _;
use bragnan_core::config::{AutoMode, UpdateConfig};
use serde::{Deserialize, Serialize};

/// The list is small; anything larger is refused unread.
const MAX_BYTES: usize = 4 * 1024 * 1024;
const TIMEOUT: Duration = Duration::from_secs(20);

/// The signed release list.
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
    /// Release notes by language (`en`, `fr`, …), in Markdown.
    #[serde(default)]
    pub notes: BTreeMap<String, String>,
    /// Image digests (`sha256:…`) by image name (`server`, `web`), to pin what you pull.
    #[serde(default)]
    pub images: BTreeMap<String, String>,
    /// The deployment files of this version; without them, only an update by hand is possible.
    #[serde(default)]
    pub bundle: Option<Bundle>,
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

/// `bragnan-deploy-<version>.tar.gz`: the installer and the Compose files.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Bundle {
    /// HTTPS address.
    pub url: String,
    /// SHA-256, 64 lowercase hexadecimal digits.
    pub sha256: String,
}

fn stable() -> String {
    "stable".into()
}
fn restore() -> String {
    "restore".into()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CheckError {
    Unreachable,
    /// The site answers, without a list: a new version is being published, and its list comes last.
    NotPublished,
    BadSignature,
    InvalidManifest,
}

impl CheckError {
    pub fn code(&self) -> &'static str {
        match self {
            Self::Unreachable => "unreachable",
            Self::NotPublished => "not_published",
            Self::BadSignature => "bad_signature",
            Self::InvalidManifest => "invalid_manifest",
        }
    }
}

fn is_hex(s: &str, len: usize) -> bool {
    s.len() == len && s.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

/// Links are HTTPS; a digest ends up in an image reference and a checksum is compared, so both are
/// exactly what they claim to be.
fn valid(r: &Release) -> bool {
    let https = |u: &str| u.starts_with("https://");
    r.url.as_deref().is_none_or(https)
        && r.bundle
            .as_ref()
            .is_none_or(|b| https(&b.url) && is_hex(&b.sha256, 64))
        && r.images
            .values()
            .all(|d| d.strip_prefix("sha256:").is_some_and(|h| is_hex(h, 64)))
}

/// Reads a list whose origin is already trusted (a verified signature, or a list about to be
/// signed), with each release's parsed version.
pub fn parse(manifest: &[u8]) -> Result<Vec<(semver::Version, Release)>, CheckError> {
    let m: Manifest = serde_json::from_slice(manifest).map_err(|_| CheckError::InvalidManifest)?;
    if m.schema != 1 {
        return Err(CheckError::InvalidManifest);
    }
    m.releases
        .into_iter()
        .map(|r| {
            let v = semver::Version::parse(&r.version).map_err(|_| CheckError::InvalidManifest)?;
            if valid(&r) {
                Ok((v, r))
            } else {
                Err(CheckError::InvalidManifest)
            }
        })
        .collect()
}

/// The newest of `releases` that an instance on `current` installs by itself (ADR-0121). One without its
/// files for `through_manager` waits for someone. So does one with changes that need attention, with
/// every version after it: installing a later one makes the same changes.
pub fn by_itself<'a>(
    releases: &'a [Release],
    current: &str,
    mode: AutoMode,
    through_manager: bool,
) -> Option<&'a Release> {
    let now = semver::Version::parse(current).ok()?;
    let newer: Vec<_> = releases
        .iter()
        .filter_map(|r| Some((semver::Version::parse(&r.version).ok()?, r)))
        .filter(|(v, _)| *v > now)
        .collect();
    let waits = newer.iter().filter(|(_, r)| r.breaking).map(|(v, _)| v).min();
    newer
        .iter()
        .filter(|(v, r)| waits.is_none_or(|w| v < w) && (r.bundle.is_some() || !through_manager))
        .filter(|(v, _)| match mode {
            AutoMode::None => false,
            AutoMode::Patch => (v.major, v.minor) == (now.major, now.minor),
            AutoMode::Minor => v.major == now.major,
            AutoMode::All => true,
        })
        .max_by(|a, b| a.0.cmp(&b.0))
        .map(|(_, r)| *r)
}

/// What a verified list says to an instance, newest first.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Published {
    /// The versions after the one that runs, on its channel.
    pub newer: Vec<Release>,
    /// Every version of the channels this one knows, for reading what each changed.
    pub all: Vec<Release>,
}

/// Verifies `signature` (base64 text) over `manifest` with `public_key`, then returns the releases
/// newer than `current` on `channel`, and all of them. Unverified bytes are never parsed.
pub fn verify_and_select(
    manifest: &[u8],
    signature: &[u8],
    public_key: &[u8; 32],
    current: &str,
    channel: &str,
) -> Result<Published, CheckError> {
    let sig = base64::engine::general_purpose::STANDARD
        .decode(String::from_utf8_lossy(signature).trim())
        .map_err(|_| CheckError::BadSignature)?;
    UnparsedPublicKey::new(&ED25519, public_key)
        .verify(manifest, &sig)
        .map_err(|_| CheckError::BadSignature)?;
    let current = semver::Version::parse(current).map_err(|_| CheckError::InvalidManifest)?;
    // A channel this version does not know is not offered.
    let offered = |v: &semver::Version, r: &Release| match r.channel.as_str() {
        "stable" => channel == "beta" || v.pre.is_empty(),
        "beta" => channel == "beta",
        _ => false,
    };
    let mut all = parse(manifest)?;
    all.retain(|(_, r)| matches!(r.channel.as_str(), "stable" | "beta"));
    all.sort_by(|a, b| b.0.cmp(&a.0));
    Ok(Published {
        newer: all
            .iter()
            .filter(|(v, r)| *v > current && offered(v, r))
            .map(|(_, r)| r.clone())
            .collect(),
        all: all.into_iter().map(|(_, r)| r).collect(),
    })
}

/// Whether `version` comes after `current`. What was found by an earlier check may be what runs now.
pub fn is_newer(version: &str, current: &str) -> bool {
    match (semver::Version::parse(version), semver::Version::parse(current)) {
        (Ok(v), Ok(c)) => v > c,
        _ => false,
    }
}

/// How long to wait before asking for the list again: a site may be away for a moment.
const AGAIN: [Duration; 2] = [Duration::from_secs(2), Duration::from_secs(8)];
/// The same on a test instance, whose list is on the same computer.
const AGAIN_LOCAL: [Duration; 2] = [Duration::from_millis(20), Duration::from_millis(80)];

/// The releases newer than `current`, of the list as it is now.
pub async fn newer(cfg: &UpdateConfig, production: bool, current: &str) -> Result<Vec<Release>, CheckError> {
    Ok(read(cfg, production, current).await?.newer)
}

/// Downloads the list and its signature, and returns what it says to an instance on `current`.
pub async fn read(cfg: &UpdateConfig, production: bool, current: &str) -> Result<Published, CheckError> {
    // Production only reaches public HTTPS hosts; a test instance may read a local list.
    let policy = if production {
        bragnan_net::Policy::PublicOnly
    } else {
        bragnan_net::Policy::AllowPrivate
    };
    let get = async |url: &str| {
        bragnan_net::download(url, policy, TIMEOUT, MAX_BYTES)
            .await
            .map_err(|e| {
                tracing::warn!(error = %e, url, "the release list could not be read");
                match e {
                    bragnan_net::DownloadError::TooLarge => CheckError::InvalidManifest,
                    bragnan_net::DownloadError::Status(s) if s.as_u16() == 404 => CheckError::NotPublished,
                    _ => CheckError::Unreachable,
                }
            })
    };
    let once = async || {
        let manifest = get(&cfg.manifest_url).await?;
        let signature = get(&format!("{}.sig", cfg.manifest_url)).await?;
        verify_and_select(&manifest, &signature, &cfg.public_key, current, &cfg.channel)
    };
    let mut found = once().await;
    for wait in if production { AGAIN } else { AGAIN_LOCAL } {
        // The list and its signature are two files: between them, a new release may come out.
        if !matches!(found, Err(CheckError::Unreachable | CheckError::BadSignature)) {
            break;
        }
        tokio::time::sleep(wait).await;
        found = once().await;
    }
    found
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use aws_lc_rs::{
        rand::SystemRandom,
        signature::{Ed25519KeyPair, KeyPair},
    };

    use super::*;

    fn keypair() -> Ed25519KeyPair {
        let pkcs8 = Ed25519KeyPair::generate_pkcs8(&SystemRandom::new()).unwrap();
        Ed25519KeyPair::from_pkcs8(pkcs8.as_ref()).unwrap()
    }

    fn public(key: &Ed25519KeyPair) -> [u8; 32] {
        key.public_key().as_ref().try_into().unwrap()
    }

    fn sign(key: &Ed25519KeyPair, body: &[u8]) -> Vec<u8> {
        base64::engine::general_purpose::STANDARD
            .encode(key.sign(body).as_ref())
            .into_bytes()
    }

    fn list() -> String {
        format!(
            r#"{{"schema":1,"releases":[
        {{"version":"0.1.0","date":"2026-12-01"}},
        {{"version":"0.3.0-beta.1","channel":"beta","date":"2027-02-01"}},
        {{"version":"0.2.0","date":"2027-01-10","notes":{{"en":"Faster search."}},
         "images":{{"server":"sha256:{0}"}},"url":"https://example.test/0.2.0","rollback":"safe",
         "bundle":{{"url":"https://example.test/b.tar.gz","sha256":"{0}"}}}},
        {{"version":"0.1.5","date":"2026-12-20"}},
        {{"version":"0.9.0","channel":"nightly","date":"2027-03-01"}}
    ]}}"#,
            "ab".repeat(32)
        )
    }

    #[test]
    fn verified_newer_releases_newest_first_per_channel() {
        let key = keypair();
        let pk = public(&key);
        let list = list();
        let sig = sign(&key, list.as_bytes());
        let read = |current: &str, channel: &str| {
            verify_and_select(list.as_bytes(), &sig, &pk, current, channel).unwrap()
        };
        let stable = read("0.1.0", "stable").newer;
        let versions: Vec<&str> = stable.iter().map(|r| r.version.as_str()).collect();
        assert_eq!(versions, ["0.2.0", "0.1.5"]);
        assert_eq!(stable[0].rollback, "safe");
        assert!(stable[0].bundle.is_some());
        assert_eq!(stable[1].rollback, "restore", "one-way by default");
        assert!(stable[1].bundle.is_none());
        assert_eq!(read("0.1.0", "beta").newer[0].version, "0.3.0-beta.1");
        // Up to date: nothing to install, and every version can still be read.
        let up_to_date = read("0.2.0", "stable");
        assert!(up_to_date.newer.is_empty());
        let versions: Vec<&str> = up_to_date.all.iter().map(|r| r.version.as_str()).collect();
        assert_eq!(versions, ["0.3.0-beta.1", "0.2.0", "0.1.5", "0.1.0"]);
    }

    #[test]
    fn what_runs_is_not_newer_than_itself() {
        assert!(
            is_newer("0.8.1", "0.8.0") && is_newer("0.10.0", "0.9.9") && is_newer("1.0.0", "1.0.0-beta.2")
        );
        assert!(!is_newer("0.8.0", "0.8.0") && !is_newer("0.7.0", "0.8.0") && !is_newer("latest", "0.8.0"));
    }

    #[test]
    fn tampering_or_another_key_is_refused_before_parsing() {
        let key = keypair();
        let pk = public(&key);
        let list = list();
        let sig = sign(&key, list.as_bytes());
        let check = |body: &str, sig: &[u8], pk: &[u8; 32]| {
            verify_and_select(body.as_bytes(), sig, pk, "0.1.0", "stable").unwrap_err()
        };
        assert_eq!(
            check(&list.replace("0.2.0", "9.9.9"), &sig, &pk),
            CheckError::BadSignature
        );
        assert_eq!(check(&list, &sig, &public(&keypair())), CheckError::BadSignature);
        assert_eq!(check(&list, b"not base64!", &pk), CheckError::BadSignature);
    }

    #[test]
    fn nothing_installs_itself_past_changes_that_need_attention() {
        let releases = |list: &[(&str, bool)]| -> Vec<Release> {
            list.iter()
                .map(|(version, breaking)| {
                    serde_json::from_value(serde_json::json!({
                        "version": version, "date": "2027-01-10", "breaking": breaking }))
                    .unwrap()
                })
                .collect()
        };
        let chosen = |list: &[(&str, bool)], mode| {
            by_itself(&releases(list), "1.0.0", mode, false).map(|r| r.version.clone())
        };
        let list = [
            ("1.3.0", false),
            ("1.2.0", true),
            ("1.1.0", false),
            ("1.0.1", false),
        ];
        assert_eq!(chosen(&list, AutoMode::Minor).as_deref(), Some("1.1.0"));
        assert_eq!(chosen(&list, AutoMode::All).as_deref(), Some("1.1.0"));
        assert_eq!(chosen(&list, AutoMode::Patch).as_deref(), Some("1.0.1"));
        // The next one is the one to read: everything waits.
        assert_eq!(chosen(&list[..2], AutoMode::All), None);
        // Already past it, it holds nothing back.
        let past = [("1.1.0", false), ("0.9.0", true)];
        assert_eq!(chosen(&past, AutoMode::Minor).as_deref(), Some("1.1.0"));
        // Without its files it cannot be installed from here, and what comes after it waits all the same.
        assert!(by_itself(&releases(&list[..2]), "1.0.0", AutoMode::All, true).is_none());
    }

    #[test]
    fn a_signed_list_with_unusable_values_is_refused() {
        let hex = "ab".repeat(32);
        for extra in [
            r#""url":"http://x""#.to_owned(),
            format!(r#""bundle":{{"url":"http://x/b.tar.gz","sha256":"{hex}"}}"#),
            r#""bundle":{"url":"https://x/b.tar.gz","sha256":"; rm"}"#.to_owned(),
            r#""images":{"server":"latest"}"#.to_owned(),
        ] {
            let list = format!(r#"{{"schema":1,"releases":[{{"version":"0.2.0","date":"x",{extra}}}]}}"#);
            assert_eq!(
                parse(list.as_bytes()).unwrap_err(),
                CheckError::InvalidManifest,
                "{extra}"
            );
        }
    }
}
