//! App registries (ADR-0020): a signed index of reviewed packages that instances can browse and
//! add to their catalogue.
//!
//! A registry is a base URL serving three kinds of files, so a plain static web server can host
//! one:
//!
//! - `index.json`: the [`Index`] (schema 1), with a `serial` that only ever grows;
//! - `index.json.sig`: the Ed25519 signature of the exact `index.json` bytes, in base64;
//! - `packages/<checksum>.bragnan`: the packages the index lists.
//!
//! Readers verify the signature before parsing anything, refuse an index whose serial is lower
//! than the last one they accepted (so an old index cannot be replayed to hide a removal), and
//! check every downloaded package against the checksum, size and publisher key in the index.
//! A registry vouches that it reviewed a package; it never makes an app safe by itself, and the
//! instance's own blocks still apply.

use std::collections::BTreeMap;

use aws_lc_rs::signature::{ED25519, Ed25519KeyPair, KeyPair, UnparsedPublicKey};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use serde::{Deserialize, Serialize};

use crate::{
    AppError,
    manifest::{self, Localized},
    package::{self, Package},
};

pub const INDEX_FILE: &str = "index.json";
pub const SIGNATURE_FILE: &str = "index.json.sig";
/// An index is small; anything larger is refused unread.
pub const MAX_INDEX_BYTES: usize = 4 * 1024 * 1024;
const MAX_APPS: usize = 2000;
const MAX_VERSIONS: usize = 50;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Index {
    pub schema: u32,
    /// The registry's name, shown to administrators browsing it.
    pub name: String,
    /// Grows with every change; readers refuse to go back to a lower one.
    pub serial: u64,
    /// RFC 3339.
    pub generated_at: String,
    pub apps: Vec<IndexApp>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct IndexApp {
    pub id: String,
    pub name: Localized,
    pub description: Localized,
    pub author: String,
    pub license: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub homepage: Option<String>,
    /// Newest first.
    pub versions: Vec<IndexVersion>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct IndexVersion {
    pub version: String,
    /// The package checksum (SHA-256 of its index), lowercase hex.
    pub checksum: String,
    /// Size of the `.bragnan` file in bytes.
    pub size: u64,
    /// The publisher key that signed the package (base64).
    pub signer: String,
    /// Host API requirement from the manifest.
    pub api: String,
    /// What the app may do, as people will be asked to accept it.
    pub permissions: Vec<String>,
    /// Tool names.
    pub tools: Vec<String>,
    pub has_ui: bool,
    /// RFC 3339.
    pub published_at: String,
    /// Path of the package relative to the registry's base URL.
    pub path: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum RegistryError {
    #[error("the registry index signature does not verify")]
    BadSignature,
    #[error("the registry index is invalid")]
    InvalidIndex,
    #[error("the registry index is older than the one already read")]
    Stale,
    #[error("the downloaded package does not match the registry index")]
    Mismatch,
}

impl RegistryError {
    pub fn code(self) -> &'static str {
        match self {
            Self::BadSignature => "bad_signature",
            Self::InvalidIndex => "invalid_index",
            Self::Stale => "stale_index",
            Self::Mismatch => "package_mismatch",
        }
    }
}

/// Where a version's package lives, relative to the registry base URL.
pub fn package_path(checksum: &str) -> String {
    format!("packages/{checksum}.bragnan")
}

fn is_checksum(s: &str) -> bool {
    s.len() == 64 && s.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

fn is_key(s: &str) -> bool {
    STANDARD.decode(s).is_ok_and(|b| b.len() == 32)
}

/// The public key (base64) of a PKCS#8 private key in base64.
pub fn public_key(signing_key: &str) -> Result<String, AppError> {
    Ok(STANDARD.encode(key_pair(signing_key)?.public_key().as_ref()))
}

fn key_pair(signing_key: &str) -> Result<Ed25519KeyPair, AppError> {
    let pkcs8 = STANDARD
        .decode(signing_key.trim())
        .map_err(|_| AppError::Package("the registry key is not base64".into()))?;
    Ed25519KeyPair::from_pkcs8(&pkcs8)
        .map_err(|_| AppError::Package("the registry key is not an Ed25519 key".into()))
}

/// Serializes and signs an index: (index bytes, signature in base64).
pub fn sign(index: &Index, signing_key: &str) -> Result<(Vec<u8>, String), AppError> {
    let bytes = serde_json::to_vec_pretty(index).map_err(|e| AppError::Package(e.to_string()))?;
    let sig = key_pair(signing_key)?.sign(&bytes);
    Ok((bytes, STANDARD.encode(sig.as_ref())))
}

/// Verifies `signature` (base64 text) over `bytes` with `public_key` (base64), then parses and
/// checks the index. Unverified bytes are never parsed. `last_serial` is the serial of the last
/// index accepted from this registry.
pub fn verify(
    bytes: &[u8],
    signature: &[u8],
    public_key: &str,
    last_serial: Option<u64>,
) -> Result<Index, RegistryError> {
    if bytes.len() > MAX_INDEX_BYTES {
        return Err(RegistryError::InvalidIndex);
    }
    let key = STANDARD
        .decode(public_key)
        .map_err(|_| RegistryError::BadSignature)?;
    let sig = STANDARD
        .decode(String::from_utf8_lossy(signature).trim())
        .map_err(|_| RegistryError::BadSignature)?;
    UnparsedPublicKey::new(&ED25519, &key)
        .verify(bytes, &sig)
        .map_err(|_| RegistryError::BadSignature)?;
    let index: Index = serde_json::from_slice(bytes).map_err(|_| RegistryError::InvalidIndex)?;
    check(&index)?;
    if last_serial.is_some_and(|last| index.serial < last) {
        return Err(RegistryError::Stale);
    }
    Ok(index)
}

fn check(index: &Index) -> Result<(), RegistryError> {
    let bad = RegistryError::InvalidIndex;
    if index.schema != 1
        || index.name.trim().is_empty()
        || index.name.chars().count() > 80
        || index.apps.len() > MAX_APPS
        || time::OffsetDateTime::parse(
            &index.generated_at,
            &time::format_description::well_known::Rfc3339,
        )
        .is_err()
    {
        return Err(bad);
    }
    let mut ids = std::collections::BTreeSet::new();
    for app in &index.apps {
        if !manifest::valid_id(&app.id)
            || !ids.insert(app.id.as_str())
            || !app.name.contains_key("en")
            || app.versions.is_empty()
            || app.versions.len() > MAX_VERSIONS
            || app
                .homepage
                .as_deref()
                .is_some_and(|h| !h.starts_with("https://"))
        {
            return Err(bad);
        }
        let mut versions = std::collections::BTreeSet::new();
        for v in &app.versions {
            let parsed = semver::Version::parse(&v.version).map_err(|_| bad)?;
            if !versions.insert(parsed)
                || !is_checksum(&v.checksum)
                || !is_key(&v.signer)
                || v.path != package_path(&v.checksum)
                || v.size == 0
                || v.size > package::MAX_PACKAGE_BYTES as u64
                || time::OffsetDateTime::parse(
                    &v.published_at,
                    &time::format_description::well_known::Rfc3339,
                )
                .is_err()
            {
                return Err(bad);
            }
        }
    }
    Ok(())
}

/// The index entry describing a published package.
pub fn version_entry(
    m: &manifest::Manifest,
    checksum: &str,
    signer: &str,
    size: u64,
    published_at: &str,
) -> IndexVersion {
    IndexVersion {
        version: m.version.clone(),
        checksum: checksum.to_owned(),
        size,
        signer: signer.to_owned(),
        api: m.api.clone(),
        permissions: m.permission_list(),
        tools: m.tools.iter().map(|t| t.name.clone()).collect(),
        has_ui: m.ui.is_some(),
        published_at: published_at.to_owned(),
        path: package_path(checksum),
    }
}

/// A published package, as the index builder needs it.
pub struct Published<'a> {
    pub manifest: &'a manifest::Manifest,
    pub entry: IndexVersion,
}

/// Builds an index from published packages: one entry per app (named after its newest version),
/// versions newest first.
pub fn build_index(name: &str, serial: u64, generated_at: &str, published: Vec<Published<'_>>) -> Index {
    let mut by_app: BTreeMap<String, Vec<Published<'_>>> = BTreeMap::new();
    for p in published {
        by_app.entry(p.manifest.id.clone()).or_default().push(p);
    }
    let apps = by_app
        .into_values()
        .map(|mut versions| {
            versions.sort_by_key(|v| std::cmp::Reverse(v.manifest.semver()));
            versions.truncate(MAX_VERSIONS);
            let m = versions[0].manifest;
            IndexApp {
                id: m.id.clone(),
                name: m.name.clone(),
                description: m.description.clone(),
                author: m.author.name.clone(),
                license: m.license.clone(),
                homepage: m.homepage.clone(),
                versions: versions.into_iter().map(|v| v.entry).collect(),
            }
        })
        .collect();
    Index {
        schema: 1,
        name: name.to_owned(),
        serial,
        generated_at: generated_at.to_owned(),
        apps,
    }
}

/// Checks a downloaded package against its index entry: size, content, checksum and publisher.
pub fn check_package(entry: &IndexVersion, bytes: &[u8]) -> Result<Package, RegistryError> {
    if bytes.len() as u64 != entry.size {
        return Err(RegistryError::Mismatch);
    }
    let pkg = package::read(bytes).map_err(|_| RegistryError::Mismatch)?;
    if pkg.checksum != entry.checksum
        || pkg.signer.as_deref() != Some(entry.signer.as_str())
        || pkg.manifest.version != entry.version
    {
        return Err(RegistryError::Mismatch);
    }
    Ok(pkg)
}

/// Finds a version in an index by checksum.
pub fn find<'a>(index: &'a Index, checksum: &str) -> Option<(&'a IndexApp, &'a IndexVersion)> {
    index
        .apps
        .iter()
        .find_map(|a| a.versions.iter().find(|v| v.checksum == checksum).map(|v| (a, v)))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use super::*;
    use crate::package::tests::{key, sample_dir};

    const NOW: &str = "2026-12-09T10:00:00Z";

    fn published(tag: &str) -> (Vec<u8>, Package, String) {
        let dir = sample_dir(tag);
        let k = key();
        let (bytes, pkg) = package::build(&dir, Some(&k)).unwrap();
        std::fs::remove_dir_all(dir).unwrap();
        (bytes, pkg, k)
    }

    fn index_for(pkg: &Package, size: u64, serial: u64) -> Index {
        let signer = pkg.signer.as_deref().unwrap();
        build_index(
            "Test registry",
            serial,
            NOW,
            vec![Published {
                manifest: &pkg.manifest,
                entry: version_entry(&pkg.manifest, &pkg.checksum, signer, size, NOW),
            }],
        )
    }

    #[test]
    fn signed_index_round_trips() {
        let (bytes, pkg, _) = published("reg-roundtrip");
        let registry_key = key();
        let index = index_for(&pkg, bytes.len() as u64, 3);
        let (raw, sig) = sign(&index, &registry_key).unwrap();
        let public = public_key(&registry_key).unwrap();
        let read = verify(&raw, sig.as_bytes(), &public, Some(3)).unwrap();
        assert_eq!(read, index);
        let entry = &read.apps[0].versions[0];
        assert_eq!(entry.path, format!("packages/{}.bragnan", pkg.checksum));
        assert!(entry.permissions.iter().any(|p| p.starts_with("network:")));
        assert_eq!(find(&read, &pkg.checksum).unwrap().0.id, "org.example.weather");
        let downloaded = check_package(entry, &bytes).unwrap();
        assert_eq!(downloaded.checksum, pkg.checksum);
    }

    #[test]
    fn tampering_replay_and_mismatches_are_refused() {
        let (bytes, pkg, _) = published("reg-tamper");
        let registry_key = key();
        let public = public_key(&registry_key).unwrap();
        let index = index_for(&pkg, bytes.len() as u64, 5);
        let (raw, sig) = sign(&index, &registry_key).unwrap();

        // Another key, an edited index, garbage signatures.
        let other = public_key(&key()).unwrap();
        assert_eq!(
            verify(&raw, sig.as_bytes(), &other, None),
            Err(RegistryError::BadSignature)
        );
        let mut edited = raw.clone();
        let pos = edited.iter().position(|b| *b == b'5').unwrap();
        edited[pos] = b'9';
        assert_eq!(
            verify(&edited, sig.as_bytes(), &public, None),
            Err(RegistryError::BadSignature)
        );
        assert_eq!(
            verify(&raw, b"!!", &public, None),
            Err(RegistryError::BadSignature)
        );

        // An older index cannot be replayed.
        assert_eq!(
            verify(&raw, sig.as_bytes(), &public, Some(6)),
            Err(RegistryError::Stale)
        );

        // A signed but malformed index (bad path) is still refused.
        let mut bad = index.clone();
        bad.apps[0].versions[0].path = "../../etc/passwd".into();
        let (raw_bad, sig_bad) = sign(&bad, &registry_key).unwrap();
        assert_eq!(
            verify(&raw_bad, sig_bad.as_bytes(), &public, None),
            Err(RegistryError::InvalidIndex)
        );

        // The package must be exactly the one listed.
        let entry = &index.apps[0].versions[0];
        let mut wrong_size = entry.clone();
        wrong_size.size += 1;
        assert_eq!(
            check_package(&wrong_size, &bytes).err(),
            Some(RegistryError::Mismatch)
        );
        let mut wrong_signer = entry.clone();
        wrong_signer.signer = other;
        assert_eq!(
            check_package(&wrong_signer, &bytes).err(),
            Some(RegistryError::Mismatch)
        );
        let (other_bytes, _, _) = published("reg-tamper-other");
        let mut same_size = entry.clone();
        same_size.size = other_bytes.len() as u64;
        assert_eq!(
            check_package(&same_size, &other_bytes).err(),
            Some(RegistryError::Mismatch)
        );
    }
}
