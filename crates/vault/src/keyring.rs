//! Versioned master keys.
//!
//! File format (UTF-8, one key per line, `#` comments allowed):
//! - a bare base64 line is version 1 (what `make setup` generates);
//! - `v<N>:<base64>` declares version N, used for rotation (add a new line, run the re-wrap job,
//!   remove the old line only once no row uses it — `bragnan vault status` shows remaining rows).
//!
//! Each key is 32 random bytes. The highest version is used for new encryptions.

use std::collections::BTreeMap;
use std::path::Path;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use bragnan_core::error::{Error, ErrorKind};
use zeroize::Zeroizing;

pub const KEY_LEN: usize = 32;

pub struct Keyring {
    keys: BTreeMap<u32, Zeroizing<[u8; KEY_LEN]>>,
}

impl std::fmt::Debug for Keyring {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Keyring")
            .field("versions", &self.keys.keys().collect::<Vec<_>>())
            .finish()
    }
}

fn config_error(message: &str) -> Error {
    Error::new(ErrorKind::Unavailable, message.to_string())
}

impl Keyring {
    /// Loads the keyring from a file. Refuses group/world-readable files on Unix.
    pub fn load(path: &Path) -> Result<Self, Error> {
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let meta = std::fs::metadata(path).map_err(|e| {
                config_error("The vault master key file cannot be read (BRAGNAN_MASTER_KEY_FILE).")
                    .with_source(e)
            })?;
            if meta.permissions().mode() & 0o077 != 0 {
                return Err(config_error(
                    "The vault master key file must not be readable by group or others (chmod 600).",
                ));
            }
        }
        let text = Zeroizing::new(std::fs::read_to_string(path).map_err(|e| {
            config_error("The vault master key file cannot be read (BRAGNAN_MASTER_KEY_FILE).").with_source(e)
        })?);
        Self::parse(&text)
    }

    pub fn parse(text: &str) -> Result<Self, Error> {
        let mut keys = BTreeMap::new();
        for line in text.lines().map(str::trim) {
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let (version, b64) = match line.split_once(':') {
                Some((v, k)) => {
                    let n = v
                        .strip_prefix('v')
                        .and_then(|n| n.parse::<u32>().ok())
                        .filter(|n| *n > 0)
                        .ok_or_else(|| config_error("Invalid key version in the vault master key file."))?;
                    (n, k.trim())
                }
                None => (1, line),
            };
            let raw = Zeroizing::new(
                STANDARD
                    .decode(b64)
                    .map_err(|_| config_error("The vault master key file contains invalid base64."))?,
            );
            let key: [u8; KEY_LEN] = raw
                .as_slice()
                .try_into()
                .map_err(|_| config_error("Each vault master key must be exactly 32 bytes."))?;
            if keys.insert(version, Zeroizing::new(key)).is_some() {
                return Err(config_error(
                    "Duplicate key version in the vault master key file.",
                ));
            }
        }
        if keys.is_empty() {
            return Err(config_error("The vault master key file is empty."));
        }
        Ok(Self { keys })
    }

    /// Test/demo helper: a keyring with a single key.
    pub fn from_key(version: u32, key: [u8; KEY_LEN]) -> Self {
        let mut keys = BTreeMap::new();
        keys.insert(version, Zeroizing::new(key));
        Self { keys }
    }

    pub fn current_version(&self) -> u32 {
        self.keys.keys().next_back().copied().unwrap_or(1)
    }

    pub fn versions(&self) -> Vec<u32> {
        self.keys.keys().copied().collect()
    }

    pub(crate) fn key(&self, version: u32) -> Option<&[u8; KEY_LEN]> {
        self.keys.get(&version).map(|k| &**k)
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    #[test]
    fn parses_bare_and_versioned_lines() {
        let k1 = STANDARD.encode([1u8; 32]);
        let k3 = STANDARD.encode([3u8; 32]);
        let ring = Keyring::parse(&format!("# comment\n{k1}\nv3:{k3}\n")).unwrap();
        assert_eq!(ring.versions(), vec![1, 3]);
        assert_eq!(ring.current_version(), 3);
        assert_eq!(ring.key(3).unwrap(), &[3u8; 32]);
    }

    #[test]
    fn rejects_bad_files() {
        assert!(Keyring::parse("").is_err());
        assert!(Keyring::parse("not base64 !!").is_err());
        assert!(Keyring::parse(&STANDARD.encode([0u8; 16])).is_err());
        let k = STANDARD.encode([1u8; 32]);
        assert!(Keyring::parse(&format!("{k}\nv1:{k}")).is_err());
        assert!(Keyring::parse(&format!("v0:{k}")).is_err());
    }

    #[test]
    fn debug_never_prints_key_material() {
        let ring = Keyring::from_key(1, [7u8; 32]);
        let dbg = format!("{ring:?}");
        assert!(!dbg.contains('7'.to_string().repeat(3).as_str()));
        assert!(dbg.contains("versions"));
    }
}
