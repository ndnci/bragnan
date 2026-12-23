//! Whole files kept for a member outside of their files (`kept_files`), encrypted on their way to the
//! storage: what they hold is never written in clear, not even for a moment.

use std::io::{BufReader, BufWriter, Read, Write};
use std::path::PathBuf;

use bragnan_core::error::{Error, ErrorKind};
use bragnan_db::{Scope, db_err, sqlx};
use bragnan_storage::Staged;
use bragnan_vault::crypto::Sealed;
use bragnan_vault::files::FileKey;
use futures_util::StreamExt;
use sha2::{Digest, Sha256};
use uuid::Uuid;

use crate::Backups;

const KEPT: &str = "kept.file";
const KIND: &str = "member_backup";

/// Counts what goes through, and sums it.
struct Measured<W> {
    to: W,
    size: u64,
    sum: Sha256,
    head: Vec<u8>,
}

impl<W: Write> Write for Measured<W> {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        let n = self.to.write(buf)?;
        self.size += n as u64;
        self.sum.update(&buf[..n]);
        if self.head.len() < 512 {
            self.head.extend_from_slice(&buf[..n.min(512 - self.head.len())]);
        }
        Ok(n)
    }

    fn flush(&mut self) -> std::io::Result<()> {
        self.to.flush()
    }
}

/// An encrypted file on its way: its key, and where it waits.
pub(crate) struct Closed {
    pub path: PathBuf,
    staged: Staged,
    sealed: Sealed,
    plain: u64,
}

/// What a file is written to; it is encrypted as it goes, in a thread of its own.
pub(crate) struct Closing {
    pub to: std::io::PipeWriter,
    work: tokio::task::JoinHandle<std::io::Result<(Staged, u64)>>,
    pub path: PathBuf,
    sealed: Sealed,
}

pub(crate) fn close(x: &Backups, scope: Scope, id: Uuid) -> Result<Closing, Error> {
    let (key, sealed) = FileKey::new(&x.env, scope.tenant_id, id, KEPT)?;
    let path = x.stores.staging_dir().join(format!("backup-{id}.sealed"));
    let (from, to) = std::io::pipe().map_err(Error::internal)?;
    let target = path.clone();
    let work = tokio::task::spawn_blocking(move || {
        struct Counted<R>(R, u64);
        impl<R: Read> Read for Counted<R> {
            fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
                let n = self.0.read(buf)?;
                self.1 += n as u64;
                Ok(n)
            }
        }
        if let Some(dir) = target.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let mut out = Measured {
            to: BufWriter::new(std::fs::File::create(&target)?),
            size: 0,
            sum: Sha256::new(),
            head: Vec::new(),
        };
        let mut from = Counted(from, 0);
        key.encrypt(&mut from, &mut out)?;
        let staged = Staged {
            path: target,
            size: out.size,
            sha256: out.sum.finalize().iter().map(|b| format!("{b:02x}")).collect(),
            head: out.head,
        };
        Ok((staged, from.1))
    });
    Ok(Closing {
        to,
        work,
        path,
        sealed,
    })
}

impl Closing {
    /// Waits for the end of what was written. The writer must be gone, or this would wait for ever: it is
    /// dropped here.
    pub async fn done(self) -> Result<Closed, Error> {
        drop(self.to);
        let (staged, plain) = self
            .work
            .await
            .map_err(Error::internal)?
            .map_err(Error::internal)?;
        Ok(Closed {
            path: self.path,
            staged,
            sealed: self.sealed,
            plain,
        })
    }
}

/// Puts the file in the storage, and writes down where it is.
pub(crate) async fn keep(x: &Backups, scope: Scope, id: Uuid, closed: &Closed) -> Result<(), Error> {
    let (backend, store) = x.stores.active(x.db.system(), scope.tenant_id).await?;
    let object = format!("{}/kept/{id}", scope.tenant_id);
    store
        .put(&object, &closed.staged)
        .await
        .map_err(bragnan_files::backends::store_err)?;
    let mut tx = x.db.scoped(scope).await?;
    sqlx::query(
        "INSERT INTO kept_files (id, tenant_id, user_id, kind, backend_id, object_key, size, sha256,
                                 plain_size, key_version, wrapped_dek, ciphertext)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12)",
    )
    .bind(id)
    .bind(scope.tenant_id)
    .bind(scope.user_id)
    .bind(KIND)
    .bind(backend)
    .bind(&object)
    .bind(i64::try_from(closed.staged.size).unwrap_or(i64::MAX))
    .bind(&closed.staged.sha256)
    .bind(i64::try_from(closed.plain).unwrap_or(i64::MAX))
    .bind(closed.sealed.key_version as i32)
    .bind(&closed.sealed.wrapped_dek)
    .bind(&closed.sealed.ciphertext)
    .execute(&mut *tx)
    .await
    .map_err(db_err)?;
    tx.commit().await.map_err(db_err)
}

/// The file as it was, read as it is decrypted. What was read before an error is worth nothing: `opened`
/// says at the end whether all of it was right.
pub(crate) struct Opened {
    pub from: std::io::PipeReader,
    work: tokio::task::JoinHandle<std::io::Result<()>>,
    path: PathBuf,
}

pub(crate) async fn open(x: &Backups, scope: Scope, id: Uuid) -> Result<Opened, Error> {
    type Kept = (Uuid, String, i32, Vec<u8>, Vec<u8>);
    let kept: Option<Kept> = {
        let mut tx = x.db.scoped(scope).await?;
        sqlx::query_as(
            "SELECT backend_id, object_key, key_version, wrapped_dek, ciphertext
             FROM kept_files WHERE id = $1 AND kind = $2",
        )
        .bind(id)
        .bind(KIND)
        .fetch_optional(&mut *tx)
        .await
        .map_err(db_err)?
    };
    let (backend, object, version, wrapped_dek, ciphertext) =
        kept.ok_or_else(|| Error::new(ErrorKind::Conflict, "The file of this backup is gone."))?;
    let sealed = Sealed {
        key_version: version as u32,
        wrapped_dek,
        ciphertext,
    };
    let key = FileKey::open(&x.env, scope.tenant_id, id, KEPT, &sealed)?;
    let store = x.stores.open(x.db.system(), backend).await?;
    let path = x
        .stores
        .staging_dir()
        .join(format!("backup-{id}-{}.sealed", Uuid::now_v7()));
    let mut body = store
        .get(&object)
        .await
        .map_err(bragnan_files::backends::store_err)?;
    let mut file = tokio::fs::File::create(&path).await.map_err(Error::internal)?;
    let brought = async {
        while let Some(part) = body.next().await {
            tokio::io::AsyncWriteExt::write_all(&mut file, &part.map_err(Error::internal)?)
                .await
                .map_err(Error::internal)?;
        }
        tokio::io::AsyncWriteExt::flush(&mut file)
            .await
            .map_err(Error::internal)
    }
    .await;
    if let Err(e) = brought {
        let _ = tokio::fs::remove_file(&path).await;
        return Err(e);
    }
    let (from, mut to) = std::io::pipe().map_err(Error::internal)?;
    let sealed = path.clone();
    let work = tokio::task::spawn_blocking(move || {
        let mut read = BufReader::new(std::fs::File::open(sealed)?);
        key.decrypt(&mut read, &mut to)
    });
    Ok(Opened { from, work, path })
}

impl Opened {
    pub async fn done(self) -> Result<(), Error> {
        drop(self.from);
        let outcome = self.work.await.map_err(Error::internal)?;
        let _ = tokio::fs::remove_file(&self.path).await;
        outcome.map_err(Error::internal)
    }
}
