//! Apps written in Python (ADR-0049).
//!
//! Their runtime is RustPython built for WebAssembly (`runtimes/python`), an ordinary app module
//! like the JavaScript one. It is about 21 MB, so the server does not carry it: when an
//! administrator turns Python apps on, the worker downloads it from this version's release and
//! keeps it in the apps folder, which the API and the worker share. Only the bytes whose SHA-256
//! is pinned here are ever used, wherever they come from: the build is reproducible
//! (`scripts/python-runtime.sh`), so the release's file and this pin agree. Turning Python apps
//! off deletes the file, and calls to Python apps then fail.
//!
//! The app API (`prelude.py`) is part of the server and goes with each call, so the runtime only
//! changes with the interpreter.

use std::path::{Path, PathBuf};
use std::time::Duration;

use crate::package::sha256_hex;

pub mod instance;

/// The SHA-256 of the only runtime the server runs.
const PINNED: &str = include_str!("../../../../runtimes/python/SHA256");
/// The app API, run before each app's script.
pub const PRELUDE: &str = include_str!("prelude.py");
/// Largest runtime file accepted (the runtime is about 21 MB).
pub const MAX_SIZE: usize = 64 * 1024 * 1024;
/// Where the release of this version is, given at build time (`BRAGNAN_REPOSITORY_URL`, set by
/// the image build to the repository that built it). Without it the server only takes a file
/// put in place by hand.
const REPOSITORY: Option<&str> = option_env!("BRAGNAN_REPOSITORY_URL");

/// The SHA-256 the runtime must have (hex).
pub fn pinned() -> &'static str {
    PINNED.trim()
}

/// The name of the runtime in a release.
pub fn asset_name() -> String {
    format!("bragnan-python-runtime-{}.wasm", &pinned()[..16])
}

/// Where the runtime is kept, under the apps folder.
pub fn path(apps_dir: &Path) -> PathBuf {
    apps_dir.join("runtimes").join(asset_name())
}

/// Whether these bytes are the pinned runtime.
pub fn check(bytes: &[u8]) -> Result<(), String> {
    if bytes.len() > MAX_SIZE {
        return Err("the file is too large to be the Python runtime".into());
    }
    let sum = sha256_hex(bytes);
    if sum == pinned() {
        Ok(())
    } else {
        Err(format!(
            "the file is not the Python runtime of this version (SHA-256 {sum}, expected {})",
            pinned()
        ))
    }
}

/// The address of the runtime in this version's release, when the build says where it is.
pub fn release_url() -> Option<String> {
    let repo = REPOSITORY?.trim().trim_end_matches('/');
    if !repo.starts_with("https://") {
        return None;
    }
    Some(format!(
        "{repo}/releases/download/v{}/{}",
        env!("CARGO_PKG_VERSION"),
        asset_name()
    ))
}

/// Reads the runtime kept in the apps folder, if it is there and is the pinned one.
pub fn read(apps_dir: &Path) -> Result<Option<Vec<u8>>, String> {
    let p = path(apps_dir);
    let bytes = match std::fs::read(&p) {
        Ok(b) => b,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(format!("{}: {e}", p.display())),
    };
    check(&bytes)?;
    Ok(Some(bytes))
}

/// Downloads the runtime from `url` (following up to five redirects, each through the egress
/// guard), checks it and keeps it in the apps folder.
pub async fn download(apps_dir: &Path, url: &str, policy: bragnan_net::Policy) -> Result<(), String> {
    let mut url = bragnan_net::validate_url(url).map_err(|e| e.to_string())?;
    let mut hops = 0;
    let bytes = loop {
        let client = bragnan_net::client_for(&url, policy, Duration::from_secs(300))
            .await
            .map_err(|e| format!("{}: {e}", url.host_str().unwrap_or_default()))?;
        let res = client
            .get(url.clone())
            .send()
            .await
            .map_err(|e| format!("the download failed: {e}"))?;
        if res.status().is_redirection() && hops < 5 {
            let next = res
                .headers()
                .get(reqwest::header::LOCATION)
                .and_then(|v| v.to_str().ok())
                .and_then(|l| url.join(l).ok())
                .ok_or("the download redirected nowhere")?;
            url = bragnan_net::validate_url(next.as_str()).map_err(|e| e.to_string())?;
            hops += 1;
            continue;
        }
        if !res.status().is_success() {
            return Err(format!("the release answered {}", res.status()));
        }
        if res.content_length().is_some_and(|n| n > MAX_SIZE as u64) {
            return Err("the file is too large to be the Python runtime".into());
        }
        let body = res
            .bytes()
            .await
            .map_err(|e| format!("the download failed: {e}"))?;
        break body;
    };
    check(&bytes)?;
    keep(apps_dir, &bytes)
}

/// Writes the runtime in place, atomically (a reader sees the whole file or none).
pub fn keep(apps_dir: &Path, bytes: &[u8]) -> Result<(), String> {
    check(bytes)?;
    let target = path(apps_dir);
    let dir = target.parent().ok_or("no runtimes folder")?;
    std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let partial = dir.join(format!(".{}.partial", asset_name()));
    std::fs::write(&partial, bytes).map_err(|e| format!("{}: {e}", partial.display()))?;
    std::fs::rename(&partial, &target).map_err(|e| format!("{}: {e}", target.display()))
}

/// Deletes the runtime, and any other version of it left in the folder.
pub fn remove(apps_dir: &Path) -> Result<(), String> {
    let dir = apps_dir.join("runtimes");
    let entries = match std::fs::read_dir(&dir) {
        Ok(e) => e,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(format!("{}: {e}", dir.display())),
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if name.contains("bragnan-python-runtime-") {
            std::fs::remove_file(entry.path()).map_err(|e| format!("{name}: {e}"))?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;

    #[test]
    fn only_the_pinned_bytes_are_kept() {
        assert_eq!(pinned().len(), 64);
        assert!(
            pinned()
                .chars()
                .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase())
        );
        let dir = std::env::temp_dir().join(format!("bragnan-python-{}", uuid::Uuid::now_v7()));
        let e = keep(&dir, b"\0asm not the runtime").unwrap_err();
        assert!(e.contains("not the Python runtime"), "{e}");
        assert!(read(&dir).unwrap().is_none());
        std::fs::create_dir_all(dir.join("runtimes")).unwrap();
        std::fs::write(path(&dir), b"tampered").unwrap();
        assert!(read(&dir).is_err());
        remove(&dir).unwrap();
        assert!(!path(&dir).exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_release_address_follows_the_version() {
        assert!(asset_name().starts_with("bragnan-python-runtime-"));
        if let Some(url) = release_url() {
            assert!(url.contains(concat!("/releases/download/v", env!("CARGO_PKG_VERSION"), "/")));
        }
    }
}
