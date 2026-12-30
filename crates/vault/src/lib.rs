//! Vault: envelope encryption and the encrypted secret store (ADR-0006).
//!
//! - [`keyring::Keyring`] holds the versioned instance master keys, loaded from a file outside the database.
//! - [`crypto::Envelope`] seals data with a random per-secret data key (DEK) under XChaCha20-Poly1305 and wraps
//!   the DEK with a per-tenant key-encryption key derived from the master key (HKDF-SHA256).
//! - [`store`] persists ciphertext only, under RLS (owner + explicit shares).
//! - [`rewrap::Rewrap`] is the background job that moves DEKs to the current master key version.
//! - [`sources`] connects password managers: items listed in Bragnan, values read at use (ADR-0048).
//! - [`issuers`] and [`issued`]: card issuers a person connects, and the virtual cards made there for
//!   one purchase, their numbers read from the issuer at use (ADR-0079).
//!
//! Bragnan is not zero-knowledge: the server can decrypt to act for its users. Plaintext is returned in
//! [`zeroize::Zeroizing`] buffers and must never reach logs, events, prompts, URLs or embeddings.

pub mod broker;
pub mod cards;
pub mod created;
pub mod crypto;
pub mod extra;
pub mod files;
pub mod generate;
pub mod issued;
pub mod issuers;
pub mod items;
pub mod keyring;
pub mod live;
pub mod rewrap;
pub mod rs256;
pub mod sources;
pub mod store;
pub mod totp;
pub mod transfer;

pub use crypto::{Envelope, Sealed};
pub use keyring::Keyring;
pub use store::{NewSecret, SecretKind, SecretMeta};

/// Clears every value of a JSON document before its memory is freed.
pub(crate) fn wipe(v: &mut serde_json::Value) {
    use serde_json::Value;
    use zeroize::Zeroize;
    match v {
        Value::String(s) => s.zeroize(),
        Value::Array(a) => a.iter_mut().for_each(wipe),
        Value::Object(m) => m.values_mut().for_each(wipe),
        _ => {}
    }
}
