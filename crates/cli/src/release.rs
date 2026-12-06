//! Release signing (H-003): the key pair and the manifest signature instances verify before
//! trusting a release list. Run by maintainers when publishing, never on an instance.

use std::path::Path;

use anyhow::{Context, bail};
use aws_lc_rs::{
    rand::SystemRandom,
    signature::{Ed25519KeyPair, KeyPair},
};
use base64::{Engine as _, engine::general_purpose::STANDARD};

/// Writes a new private key (PKCS#8, base64) to `out`, readable by its owner only, and returns
/// the public key to publish as `BRAGNAN_UPDATE_PUBLIC_KEY`. Never overwrites a file.
pub fn keygen(out: &Path) -> anyhow::Result<String> {
    if out.exists() {
        bail!(
            "{} already exists; refusing to overwrite a signing key",
            out.display()
        );
    }
    let pkcs8 = Ed25519KeyPair::generate_pkcs8(&SystemRandom::new())
        .map_err(|_| anyhow::anyhow!("key generation failed"))?;
    let key =
        Ed25519KeyPair::from_pkcs8(pkcs8.as_ref()).map_err(|_| anyhow::anyhow!("key generation failed"))?;
    write_private(out, STANDARD.encode(pkcs8.as_ref()).as_bytes())?;
    Ok(STANDARD.encode(key.public_key().as_ref()))
}

#[cfg(unix)]
pub(crate) fn write_private(path: &Path, bytes: &[u8]) -> anyhow::Result<()> {
    use std::io::Write as _;
    use std::os::unix::fs::OpenOptionsExt as _;
    let mut f = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(path)
        .with_context(|| format!("cannot create {}", path.display()))?;
    f.write_all(bytes)?;
    Ok(())
}

#[cfg(not(unix))]
pub(crate) fn write_private(path: &Path, bytes: &[u8]) -> anyhow::Result<()> {
    std::fs::write(path, bytes).with_context(|| format!("cannot create {}", path.display()))
}

/// Checks that `manifest` is a valid release list, then returns its signature (base64).
pub fn sign(manifest: &[u8], private_key: &str) -> anyhow::Result<String> {
    check_manifest(manifest)?;
    let pkcs8 = STANDARD
        .decode(private_key.trim())
        .context("the key file is not base64")?;
    let key = Ed25519KeyPair::from_pkcs8(&pkcs8)
        .map_err(|_| anyhow::anyhow!("the key file is not an Ed25519 key"))?;
    Ok(STANDARD.encode(key.sign(manifest).as_ref()))
}

/// The same rules instances apply: schema 1, semantic versions, HTTPS links, known channels.
fn check_manifest(manifest: &[u8]) -> anyhow::Result<()> {
    let v: serde_json::Value = serde_json::from_slice(manifest).context("the manifest is not JSON")?;
    if v["schema"] != 1 {
        bail!("the manifest needs \"schema\": 1");
    }
    let releases = v["releases"]
        .as_array()
        .context("the manifest needs a \"releases\" list")?;
    for r in releases {
        let version = r["version"]
            .as_str()
            .context("every release needs a \"version\"")?;
        semver::Version::parse(version).with_context(|| format!("{version} is not a semantic version"))?;
        if !r["date"].is_string() {
            bail!("release {version} needs a \"date\"");
        }
        if let Some(url) = r["url"].as_str()
            && !url.starts_with("https://")
        {
            bail!("release {version}: the url must use HTTPS");
        }
        if let Some(c) = r["channel"].as_str()
            && !matches!(c, "stable" | "beta")
        {
            bail!("release {version}: channel must be stable or beta");
        }
        if let Some(rb) = r["rollback"].as_str()
            && !matches!(rb, "safe" | "restore")
        {
            bail!("release {version}: rollback must be safe or restore");
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use aws_lc_rs::signature::{ED25519, UnparsedPublicKey};

    use super::*;

    #[test]
    fn keygen_then_sign_verifies_with_the_published_key() {
        let dir = std::env::temp_dir().join(format!("bragnan-release-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("release.key");
        let _ = std::fs::remove_file(&path);
        let public = keygen(&path).unwrap();
        assert!(keygen(&path).is_err(), "never overwrites");
        let manifest =
            br#"{"schema":1,"releases":[{"version":"1.2.0","date":"2027-01-01","rollback":"safe"}]}"#;
        let sig = sign(manifest, &std::fs::read_to_string(&path).unwrap()).unwrap();
        let pk = STANDARD.decode(public).unwrap();
        UnparsedPublicKey::new(&ED25519, &pk)
            .verify(manifest, &STANDARD.decode(sig).unwrap())
            .unwrap();
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn invalid_manifests_are_not_signed() {
        for bad in [
            &br#"{"schema":2,"releases":[]}"#[..],
            br#"{"schema":1,"releases":[{"version":"v1","date":"x"}]}"#,
            br#"{"schema":1,"releases":[{"version":"1.0.0","date":"x","url":"http://x"}]}"#,
            br#"{"schema":1,"releases":[{"version":"1.0.0","date":"x","rollback":"maybe"}]}"#,
        ] {
            assert!(check_manifest(bad).is_err(), "{}", String::from_utf8_lossy(bad));
        }
    }
}
