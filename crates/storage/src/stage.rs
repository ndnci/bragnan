//! Staging: an upload is written to a private local file while it is hashed and size-checked,
//! before it reaches the store. A staged file is deleted when it is stored or discarded.

use std::path::{Path, PathBuf};

use bytes::Bytes;
use futures_util::{Stream, StreamExt};
use sha2::{Digest, Sha256};
use tokio::io::AsyncWriteExt;

use crate::StoreError;

#[derive(Debug)]
pub struct Staged {
    pub path: PathBuf,
    pub size: u64,
    /// Lowercase hex SHA-256 of the content.
    pub sha256: String,
    /// The first bytes, for type sniffing.
    pub head: Vec<u8>,
}

impl Staged {
    pub async fn discard(&self) {
        let _ = tokio::fs::remove_file(&self.path).await;
    }
}

const HEAD: usize = 4096;

/// Writes `body` to a new file in `dir` (created if needed), refusing more than `limit` bytes.
pub async fn stage<S, E>(dir: &Path, mut body: S, limit: u64) -> Result<Staged, StoreError>
where
    S: Stream<Item = Result<Bytes, E>> + Unpin,
    E: std::fmt::Display,
{
    tokio::fs::create_dir_all(dir)
        .await
        .map_err(|e| StoreError::Unavailable(format!("staging directory: {e}")))?;
    let path = dir.join(format!("{}.part", uuid::Uuid::now_v7()));
    let mut file = open_private(&path).await?;
    let mut hasher = Sha256::new();
    let mut size: u64 = 0;
    let mut head = Vec::new();
    let result: Result<(), StoreError> = async {
        while let Some(chunk) = body.next().await {
            let chunk = chunk.map_err(|e| StoreError::Unavailable(format!("upload interrupted: {e}")))?;
            size += chunk.len() as u64;
            if size > limit {
                return Err(StoreError::TooLarge);
            }
            if head.len() < HEAD {
                head.extend_from_slice(&chunk[..chunk.len().min(HEAD - head.len())]);
            }
            hasher.update(&chunk);
            file.write_all(&chunk)
                .await
                .map_err(|e| StoreError::Unavailable(format!("staging write: {e}")))?;
        }
        file.sync_all()
            .await
            .map_err(|e| StoreError::Unavailable(format!("staging sync: {e}")))?;
        Ok(())
    }
    .await;
    drop(file);
    if let Err(e) = result {
        let _ = tokio::fs::remove_file(&path).await;
        return Err(e);
    }
    Ok(Staged {
        path,
        size,
        sha256: crate::sigv4::hex(&hasher.finalize()),
        head,
    })
}

/// Stages bytes already in memory.
pub async fn stage_bytes(dir: &Path, bytes: &[u8]) -> Result<Staged, StoreError> {
    let chunk = Bytes::copy_from_slice(bytes);
    stage(
        dir,
        futures_util::stream::iter([Ok::<_, std::io::Error>(chunk)]),
        bytes.len() as u64,
    )
    .await
}

async fn open_private(path: &Path) -> Result<tokio::fs::File, StoreError> {
    let mut opts = tokio::fs::OpenOptions::new();
    opts.write(true).create_new(true);
    #[cfg(unix)]
    opts.mode(0o600);
    opts.open(path)
        .await
        .map_err(|e| StoreError::Unavailable(format!("staging file: {e}")))
}
