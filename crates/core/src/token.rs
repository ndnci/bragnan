//! Opaque random tokens (sessions, bootstrap, pairing). Only SHA-256 hashes are stored server-side.

use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use sha2::{Digest, Sha256};
use subtle::ConstantTimeEq;

use crate::redact::Secret;

/// Fills a buffer with cryptographically secure random bytes.
pub fn random_bytes<const N: usize>() -> [u8; N] {
    let mut buf = [0u8; N];
    // The OS RNG failing is unrecoverable for a security product; abort loudly.
    #[allow(clippy::expect_used)]
    getrandom::fill(&mut buf).expect("operating system random number generator unavailable");
    buf
}

/// A freshly generated opaque token: the plaintext goes to the client once, the hash to the DB.
pub struct IssuedToken {
    pub plaintext: Secret<String>,
    pub hash: Vec<u8>,
}

/// Generates a token with 256 bits of entropy, optionally prefixed (e.g. `bgs_` for sessions).
pub fn issue(prefix: &str) -> IssuedToken {
    let raw = random_bytes::<32>();
    let plaintext = format!("{prefix}{}", URL_SAFE_NO_PAD.encode(raw));
    let hash = hash_token(&plaintext);
    IssuedToken {
        plaintext: Secret::new(plaintext),
        hash,
    }
}

pub fn hash_token(plaintext: &str) -> Vec<u8> {
    Sha256::digest(plaintext.as_bytes()).to_vec()
}

/// Constant-time comparison of two byte strings.
pub fn ct_eq(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && bool::from(a.ct_eq(b))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tokens_are_unique_prefixed_and_hash_matches() {
        let a = issue("bgs_");
        let b = issue("bgs_");
        assert!(a.plaintext.expose().starts_with("bgs_"));
        assert_ne!(a.plaintext.expose(), b.plaintext.expose());
        assert_eq!(a.hash, hash_token(a.plaintext.expose()));
        assert!(ct_eq(&a.hash, &hash_token(a.plaintext.expose())));
        assert!(!ct_eq(&a.hash, &b.hash));
        assert!(a.plaintext.expose().len() >= 4 + 43);
    }
}
