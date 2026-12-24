//! File storage (S-001): one interface over the local disk and S3-compatible object stores
//! (AWS S3, Cloudflare R2, MinIO, Garage, …).
//!
//! Uploads are first **staged** on local disk ([`stage`]): size-limited, hashed (SHA-256) and
//! checked there, then handed to the store with a known length and checksum. Stores only see
//! opaque keys chosen by Bragnan (never user file names), so a key can never escape the store.

pub mod local;
pub mod s3;
pub mod sigv4;
pub mod stage;

use std::io;
use std::path::Path;
use std::pin::Pin;
use std::sync::Arc;

use bytes::Bytes;
use futures_util::Stream;

pub use local::LocalStore;
pub use s3::{S3Config, S3Store};
pub use stage::{Staged, stage};

pub type ByteStream = Pin<Box<dyn Stream<Item = io::Result<Bytes>> + Send>>;
pub type BoxFuture<'a, T> = Pin<Box<dyn std::future::Future<Output = T> + Send + 'a>>;

#[derive(Debug, thiserror::Error)]
pub enum StoreError {
    #[error("object not found")]
    NotFound,
    /// Wrong configuration or credentials: not worth retrying.
    #[error("storage refused the request: {0}")]
    Refused(String),
    /// Network trouble, timeouts, 5xx: worth retrying.
    #[error("storage unavailable: {0}")]
    Unavailable(String),
    #[error("stored data does not match its checksum")]
    Integrity,
    #[error("invalid object key")]
    InvalidKey,
    #[error("the file is larger than allowed")]
    TooLarge,
}

impl From<StoreError> for bragnan_core::Error {
    fn from(e: StoreError) -> Self {
        use bragnan_core::blocks::{Blocked, Kind};
        use bragnan_core::error::ErrorKind;
        let kind = match &e {
            StoreError::NotFound => ErrorKind::NotFound,
            StoreError::TooLarge => ErrorKind::PayloadTooLarge,
            StoreError::InvalidKey => ErrorKind::BadRequest,
            StoreError::Refused(_) | StoreError::Integrity => ErrorKind::Internal,
            StoreError::Unavailable(_) => ErrorKind::Unavailable,
        };
        let message = match &e {
            StoreError::NotFound => "The file does not exist.".to_owned(),
            StoreError::TooLarge => "The file is larger than allowed.".to_owned(),
            _ => "File storage is not available right now.".to_owned(),
        };
        let full = matches!(e, StoreError::TooLarge);
        let error = bragnan_core::Error::new(kind, message).with_source(e);
        if full {
            error.blocked(Blocked::new(Kind::FileSize))
        } else {
            error
        }
    }
}

/// An object store. Keys are `[A-Za-z0-9._-]` segments separated by `/` (see [`valid_key`]).
pub trait ObjectStore: Send + Sync {
    /// `local` or `s3`.
    fn kind(&self) -> &'static str;

    /// Stores a staged file under `key`, replacing any object with that key.
    fn put<'a>(&'a self, key: &'a str, staged: &'a Staged) -> BoxFuture<'a, Result<(), StoreError>>;

    /// Streams an object.
    fn get<'a>(&'a self, key: &'a str) -> BoxFuture<'a, Result<ByteStream, StoreError>>;

    /// Streams the bytes `from..=to` of an object. Both are inside it: whoever asks knows its size.
    fn get_range<'a>(
        &'a self,
        key: &'a str,
        from: u64,
        to: u64,
    ) -> BoxFuture<'a, Result<ByteStream, StoreError>>;

    /// Size of an object, or `None` when it does not exist.
    fn head<'a>(&'a self, key: &'a str) -> BoxFuture<'a, Result<Option<u64>, StoreError>>;

    /// Deletes an object; deleting a missing object succeeds.
    fn delete<'a>(&'a self, key: &'a str) -> BoxFuture<'a, Result<(), StoreError>>;
}

pub type SharedStore = Arc<dyn ObjectStore>;

/// Whether `key` is a safe object key: 1–512 bytes, `/`-separated segments of
/// `[A-Za-z0-9._-]`, none empty, none starting with a dot.
pub fn valid_key(key: &str) -> bool {
    !key.is_empty()
        && key.len() <= 512
        && key.split('/').all(|seg| {
            !seg.is_empty()
                && !seg.starts_with('.')
                && seg
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
        })
}

/// Reads a whole object (small objects only: probes, tests).
pub async fn read_all(store: &dyn ObjectStore, key: &str, limit: usize) -> Result<Vec<u8>, StoreError> {
    use futures_util::StreamExt;
    let mut stream = store.get(key).await?;
    let mut out = Vec::new();
    while let Some(chunk) = stream.next().await {
        let chunk = chunk.map_err(|e| StoreError::Unavailable(e.to_string()))?;
        if out.len() + chunk.len() > limit {
            return Err(StoreError::TooLarge);
        }
        out.extend_from_slice(&chunk);
    }
    Ok(out)
}

/// Checks that a store works end to end: writes, reads back, verifies and deletes a small probe
/// object under `_probe/`. Used by "Test" in the storage settings.
pub async fn probe(store: &dyn ObjectStore, scratch: &Path) -> Result<(), StoreError> {
    let body = format!("bragnan storage probe {}", uuid::Uuid::now_v7());
    let staged = stage::stage_bytes(scratch, body.as_bytes()).await?;
    let key = format!("_probe/{}", uuid::Uuid::now_v7());
    let result = async {
        store.put(&key, &staged).await?;
        if store.head(&key).await? != Some(staged.size) {
            return Err(StoreError::Integrity);
        }
        if read_all(store, &key, 4096).await? != body.as_bytes() {
            return Err(StoreError::Integrity);
        }
        Ok(())
    }
    .await;
    let cleanup = store.delete(&key).await;
    staged.discard().await;
    result.and(cleanup)
}

#[cfg(test)]
mod tests {
    use super::valid_key;

    #[test]
    fn keys_cannot_escape() {
        assert!(valid_key("t/0192/abc-def.bin"));
        assert!(valid_key("_probe/x"));
        for bad in [
            "", "/a", "a/", "a//b", "../a", "a/../b", ".hidden", "a\\b", "a b", "é", "a/./b",
        ] {
            assert!(!valid_key(bad), "{bad}");
        }
        assert!(!valid_key(&"a".repeat(513)));
    }
}
