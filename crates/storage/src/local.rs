//! The local store (default): objects are files under a root directory.
//!
//! Writes are atomic: the staged file is moved (or copied when it is on another filesystem) to a
//! temporary name next to its destination, synced, then renamed into place.

use std::path::{Path, PathBuf};

use futures_util::TryStreamExt;
use tokio::io::{AsyncReadExt, AsyncSeekExt};
use tokio_util::io::ReaderStream;

use crate::{BoxFuture, ByteStream, ObjectStore, Staged, StoreError, valid_key};

pub struct LocalStore {
    root: PathBuf,
}

impl LocalStore {
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into() }
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    fn path(&self, key: &str) -> Result<PathBuf, StoreError> {
        if !valid_key(key) {
            return Err(StoreError::InvalidKey);
        }
        Ok(self.root.join(key))
    }
}

fn io_err(what: &str, e: std::io::Error) -> StoreError {
    if e.kind() == std::io::ErrorKind::NotFound {
        StoreError::NotFound
    } else {
        StoreError::Unavailable(format!("{what}: {e}"))
    }
}

impl ObjectStore for LocalStore {
    fn kind(&self) -> &'static str {
        "local"
    }

    fn put<'a>(&'a self, key: &'a str, staged: &'a Staged) -> BoxFuture<'a, Result<(), StoreError>> {
        Box::pin(async move {
            let dest = self.path(key)?;
            let dir = dest.parent().ok_or(StoreError::InvalidKey)?;
            tokio::fs::create_dir_all(dir)
                .await
                .map_err(|e| io_err("create directory", e))?;
            let tmp = dir.join(format!(".{}.tmp", uuid::Uuid::now_v7()));
            // Copy rather than move: the staged file belongs to the caller (it may retry).
            tokio::fs::copy(&staged.path, &tmp)
                .await
                .map_err(|e| io_err("copy", e))?;
            let file = tokio::fs::OpenOptions::new()
                .write(true)
                .open(&tmp)
                .await
                .map_err(|e| io_err("open", e))?;
            let size = file.metadata().await.map_err(|e| io_err("stat", e))?.len();
            if size != staged.size {
                let _ = tokio::fs::remove_file(&tmp).await;
                return Err(StoreError::Integrity);
            }
            file.sync_all().await.map_err(|e| io_err("sync", e))?;
            drop(file);
            tokio::fs::rename(&tmp, &dest)
                .await
                .map_err(|e| io_err("rename", e))?;
            // Make the rename durable.
            if let Ok(d) = tokio::fs::File::open(dir).await {
                let _ = d.sync_all().await;
            }
            Ok(())
        })
    }

    fn get<'a>(&'a self, key: &'a str) -> BoxFuture<'a, Result<ByteStream, StoreError>> {
        Box::pin(async move {
            let file = tokio::fs::File::open(self.path(key)?)
                .await
                .map_err(|e| io_err("open", e))?;
            let stream: ByteStream =
                Box::pin(ReaderStream::with_capacity(file, 64 * 1024).map_err(std::io::Error::other));
            Ok(stream)
        })
    }

    fn get_range<'a>(
        &'a self,
        key: &'a str,
        from: u64,
        to: u64,
    ) -> BoxFuture<'a, Result<ByteStream, StoreError>> {
        Box::pin(async move {
            let mut file = tokio::fs::File::open(self.path(key)?)
                .await
                .map_err(|e| io_err("open", e))?;
            file.seek(std::io::SeekFrom::Start(from))
                .await
                .map_err(|e| io_err("seek", e))?;
            let part = file.take(to.saturating_sub(from) + 1);
            let stream: ByteStream =
                Box::pin(ReaderStream::with_capacity(part, 64 * 1024).map_err(std::io::Error::other));
            Ok(stream)
        })
    }

    fn head<'a>(&'a self, key: &'a str) -> BoxFuture<'a, Result<Option<u64>, StoreError>> {
        Box::pin(async move {
            match tokio::fs::metadata(self.path(key)?).await {
                Ok(m) if m.is_file() => Ok(Some(m.len())),
                Ok(_) => Ok(None),
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
                Err(e) => Err(io_err("stat", e)),
            }
        })
    }

    fn delete<'a>(&'a self, key: &'a str) -> BoxFuture<'a, Result<(), StoreError>> {
        Box::pin(async move {
            match tokio::fs::remove_file(self.path(key)?).await {
                Ok(()) => Ok(()),
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
                Err(e) => Err(io_err("delete", e)),
            }
        })
    }
}
