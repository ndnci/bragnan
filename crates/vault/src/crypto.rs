//! Envelope encryption.
//!
//! `seal`: random 256-bit DEK → XChaCha20-Poly1305(DEK, nonce, plaintext, aad = context|"data")
//! then the DEK is wrapped with KEK_v(tenant) = HKDF-SHA256(master_v, salt, info = tenant|v),
//! aad = context|"dek". `context` binds ciphertext to (tenant, record id, purpose, key version) so
//! ciphertexts cannot be moved between rows, tenants or fields.

use std::sync::Arc;

use bragnan_core::error::{Error, ErrorKind};
use bragnan_core::token::random_bytes;
use chacha20poly1305::aead::{Aead, KeyInit, Payload};
use chacha20poly1305::{XChaCha20Poly1305, XNonce};
use hkdf::Hkdf;
use sha2::Sha256;
use uuid::Uuid;
use zeroize::Zeroizing;

use crate::keyring::{KEY_LEN, Keyring};

const NONCE_LEN: usize = 24;
const KEK_SALT: &[u8] = b"bragnan-vault-kek-v1";

/// Stored form of an encrypted value. Both blobs are `nonce || ciphertext+tag`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Sealed {
    pub key_version: u32,
    pub wrapped_dek: Vec<u8>,
    pub ciphertext: Vec<u8>,
}

#[derive(Clone)]
pub struct Envelope {
    keyring: Arc<Keyring>,
}

fn crypto_error() -> Error {
    // Deliberately vague: never reveal which step failed to a caller.
    Error::new(ErrorKind::Internal, "The secret could not be decrypted.")
}

fn aad(tenant: Uuid, record: Uuid, purpose: &str, version: u32, part: &str) -> Vec<u8> {
    let mut v = Vec::with_capacity(16 + 16 + purpose.len() + 4 + part.len() + 2);
    v.extend_from_slice(tenant.as_bytes());
    v.extend_from_slice(record.as_bytes());
    v.extend_from_slice(purpose.as_bytes());
    v.push(0);
    v.extend_from_slice(&version.to_be_bytes());
    v.extend_from_slice(part.as_bytes());
    v
}

pub(crate) fn seal_raw(key: &[u8; KEY_LEN], msg: &[u8], aad: &[u8]) -> Result<Vec<u8>, Error> {
    let cipher = XChaCha20Poly1305::new(key.into());
    let nonce_bytes: [u8; NONCE_LEN] = random_bytes();
    let nonce = XNonce::from(nonce_bytes);
    let ct = cipher
        .encrypt(&nonce, Payload { msg, aad })
        .map_err(|_| Error::new(ErrorKind::Internal, "Encryption failed."))?;
    let mut out = Vec::with_capacity(NONCE_LEN + ct.len());
    out.extend_from_slice(&nonce_bytes);
    out.extend_from_slice(&ct);
    Ok(out)
}

pub(crate) fn open_raw(key: &[u8; KEY_LEN], blob: &[u8], aad: &[u8]) -> Result<Zeroizing<Vec<u8>>, Error> {
    if blob.len() < NONCE_LEN + 16 {
        return Err(crypto_error());
    }
    let (nonce_bytes, ct) = blob.split_at(NONCE_LEN);
    let nonce_arr: [u8; NONCE_LEN] = nonce_bytes.try_into().map_err(|_| crypto_error())?;
    let cipher = XChaCha20Poly1305::new(key.into());
    cipher
        .decrypt(&XNonce::from(nonce_arr), Payload { msg: ct, aad })
        .map(Zeroizing::new)
        .map_err(|_| crypto_error())
}

impl Envelope {
    pub fn new(keyring: Arc<Keyring>) -> Self {
        Self { keyring }
    }

    pub fn keyring(&self) -> &Keyring {
        &self.keyring
    }

    fn kek(&self, tenant: Uuid, version: u32) -> Result<Zeroizing<[u8; KEY_LEN]>, Error> {
        let master = self.keyring.key(version).ok_or_else(|| {
            Error::new(
                ErrorKind::Unavailable,
                "The vault key version needed for this secret is not loaded.",
            )
        })?;
        let hk = Hkdf::<Sha256>::new(Some(KEK_SALT), master);
        let mut info = Vec::with_capacity(20);
        info.extend_from_slice(tenant.as_bytes());
        info.extend_from_slice(&version.to_be_bytes());
        let mut out = Zeroizing::new([0u8; KEY_LEN]);
        hk.expand(&info, out.as_mut())
            .map_err(|_| Error::new(ErrorKind::Internal, "Key derivation failed."))?;
        Ok(out)
    }

    /// Encrypts `plaintext` for (tenant, record, purpose) with the current key version.
    pub fn seal(&self, tenant: Uuid, record: Uuid, purpose: &str, plaintext: &[u8]) -> Result<Sealed, Error> {
        let version = self.keyring.current_version();
        let dek = Zeroizing::new(random_bytes::<KEY_LEN>());
        let ciphertext = seal_raw(&dek, plaintext, &aad(tenant, record, purpose, version, "data"))?;
        let kek = self.kek(tenant, version)?;
        let wrapped_dek = seal_raw(&kek, dek.as_ref(), &aad(tenant, record, purpose, version, "dek"))?;
        Ok(Sealed {
            key_version: version,
            wrapped_dek,
            ciphertext,
        })
    }

    fn unwrap_dek(
        &self,
        tenant: Uuid,
        record: Uuid,
        purpose: &str,
        sealed: &Sealed,
    ) -> Result<Zeroizing<[u8; KEY_LEN]>, Error> {
        let kek = self.kek(tenant, sealed.key_version)?;
        let dek = open_raw(
            &kek,
            &sealed.wrapped_dek,
            &aad(tenant, record, purpose, sealed.key_version, "dek"),
        )?;
        let arr: [u8; KEY_LEN] = dek.as_slice().try_into().map_err(|_| crypto_error())?;
        Ok(Zeroizing::new(arr))
    }

    pub fn open(
        &self,
        tenant: Uuid,
        record: Uuid,
        purpose: &str,
        sealed: &Sealed,
    ) -> Result<Zeroizing<Vec<u8>>, Error> {
        let dek = self.unwrap_dek(tenant, record, purpose, sealed)?;
        open_raw(
            &dek,
            &sealed.ciphertext,
            &aad(tenant, record, purpose, sealed.key_version, "data"),
        )
    }

    /// Moves a sealed value to the current key version. The data is re-encrypted because the key
    /// version is part of its associated data; plaintext only lives in zeroized buffers.
    pub fn rewrap(
        &self,
        tenant: Uuid,
        record: Uuid,
        purpose: &str,
        sealed: &Sealed,
    ) -> Result<Sealed, Error> {
        if sealed.key_version == self.keyring.current_version() {
            return Ok(sealed.clone());
        }
        let plain = self.open(tenant, record, purpose, sealed)?;
        self.seal(tenant, record, purpose, &plain)
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use base64::Engine;
    use base64::engine::general_purpose::STANDARD;

    fn env() -> Envelope {
        Envelope::new(Arc::new(Keyring::from_key(1, [9u8; 32])))
    }

    #[test]
    fn round_trip() {
        let e = env();
        let (t, r) = (Uuid::new_v4(), Uuid::new_v4());
        let s = e.seal(t, r, "secret", b"hunter2-but-longer").unwrap();
        assert_eq!(s.key_version, 1);
        assert!(!s.ciphertext.windows(6).any(|w| w == b"hunter"));
        assert_eq!(&**e.open(t, r, "secret", &s).unwrap(), b"hunter2-but-longer");
    }

    #[test]
    fn bound_to_tenant_record_and_purpose() {
        let e = env();
        let (t, r) = (Uuid::new_v4(), Uuid::new_v4());
        let s = e.seal(t, r, "secret", b"value").unwrap();
        assert!(e.open(Uuid::new_v4(), r, "secret", &s).is_err());
        assert!(e.open(t, Uuid::new_v4(), "secret", &s).is_err());
        assert!(e.open(t, r, "other", &s).is_err());
        let mut forged = s.clone();
        forged.key_version = 2;
        assert!(e.open(t, r, "secret", &forged).is_err());
    }

    #[test]
    fn tamper_is_detected() {
        let e = env();
        let (t, r) = (Uuid::new_v4(), Uuid::new_v4());
        let mut s = e.seal(t, r, "secret", b"value").unwrap();
        let last = s.ciphertext.len() - 1;
        s.ciphertext[last] ^= 1;
        assert!(e.open(t, r, "secret", &s).is_err());
    }

    #[test]
    fn nonces_are_unique() {
        let e = env();
        let (t, r) = (Uuid::new_v4(), Uuid::new_v4());
        let a = e.seal(t, r, "secret", b"same").unwrap();
        let b = e.seal(t, r, "secret", b"same").unwrap();
        assert_ne!(a.ciphertext, b.ciphertext);
        assert_ne!(a.wrapped_dek, b.wrapped_dek);
    }

    #[test]
    fn rewrap_moves_to_current_version_and_old_key_still_opens() {
        let (t, r) = (Uuid::new_v4(), Uuid::new_v4());
        let old = env().seal(t, r, "secret", b"rotating").unwrap();
        let text = format!(
            "v1:{}\nv2:{}",
            STANDARD.encode([9u8; 32]),
            STANDARD.encode([5u8; 32])
        );
        let e2 = Envelope::new(Arc::new(Keyring::parse(&text).unwrap()));
        assert_eq!(&**e2.open(t, r, "secret", &old).unwrap(), b"rotating");
        let new = e2.rewrap(t, r, "secret", &old).unwrap();
        assert_eq!(new.key_version, 2);
        assert_eq!(&**e2.open(t, r, "secret", &new).unwrap(), b"rotating");
        // A keyring without v1 can no longer open the old value, but opens the re-wrapped one.
        let e3 = Envelope::new(Arc::new(Keyring::from_key(2, [5u8; 32])));
        assert!(e3.open(t, r, "secret", &old).is_err());
        assert_eq!(&**e3.open(t, r, "secret", &new).unwrap(), b"rotating");
    }
}
