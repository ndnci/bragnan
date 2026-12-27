//! Using drives: opening one for the caller (their own, or one shared with a workspace they
//! belong to), and what can be done with it. Used by the API and by the agent's tools, always in
//! the caller's scope.
//!
//! A drive signed in with OAuth uses its owner's connection: the access token is taken in the
//! owner's scope, only after the caller's own access to the drive was checked (row-level security
//! on `drives`, `app_drive_access`). Its tokens never leave `bragnan-oauth` but as a bearer.

use std::path::PathBuf;
use std::sync::Arc;

use bragnan_core::config::{Config, DriveApis};
use bragnan_core::error::{Error, ErrorKind};
use bragnan_db::{AuditEntry, Db, Scope, audit, db_err};
use bragnan_files::{self as files, Limits, Stores, Upload};
use bragnan_oauth::Clients;
use bragnan_storage::Staged;
use bragnan_vault::Envelope;
use serde_json::{Value, json};
use uuid::Uuid;
use zeroize::Zeroizing;

use crate::store::{self, Drive, Opening};
use crate::{Download, DriveError, Entry, Kind, Listing, Remote, valid_item};

pub struct Service {
    pub env: Envelope,
    pub clients: Clients,
    pub apis: DriveApis,
    /// Where downloads and uploads are staged (the files' staging folder).
    pub staging: PathBuf,
    /// The largest file taken in (`BRAGNAN_MAX_UPLOAD_MB`).
    pub max_bytes: u64,
}

/// A drive opened for one operation.
pub struct Opened {
    pub id: Uuid,
    pub kind: Kind,
    /// `owner`, `write` or `read`.
    pub access: String,
    pub remote: Box<dyn Remote>,
}

/// What the caller may do with a drive they see.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Need {
    Read,
    Write,
}

impl Service {
    pub fn from_config(cfg: &Config, env: Envelope) -> Arc<Self> {
        Arc::new(Service {
            env,
            clients: Clients::from_config(cfg),
            apis: cfg.drive_apis.clone(),
            staging: cfg.storage_dir.join("tmp"),
            max_bytes: cfg.files.max_upload_bytes,
        })
    }

    /// Whether a kind can be added on this instance, and if not, why (`not_configured`).
    pub fn available(&self, kind: Kind) -> Result<(), &'static str> {
        match kind.provider() {
            Some(p) if self.clients.app(p).is_none() => Err("not_configured"),
            _ => Ok(()),
        }
    }

    /// Opens a drive the caller sees, for reading or writing.
    pub async fn open(&self, db: &Db, scope: Scope, id: Uuid, need: Need) -> Result<Opened, Error> {
        let mut tx = db.scoped(scope).await?;
        let o = store::opening(&mut tx, id).await?;
        tx.commit().await.map_err(db_err)?;
        let o = o.ok_or_else(Error::not_found)?;
        let access = o.access.clone().ok_or_else(Error::not_found)?;
        if need == Need::Write && access == "read" {
            return Err(Error::new(
                ErrorKind::Forbidden,
                "This drive is shared with you for reading only.",
            ));
        }
        let kind =
            Kind::parse(&o.kind).ok_or_else(|| Error::new(ErrorKind::Internal, "unknown drive kind"))?;
        let remote = self.remote(db, kind, &o).await?;
        Ok(Opened {
            id,
            kind,
            access,
            remote,
        })
    }

    async fn token(&self, db: &Db, o: &Opening) -> Result<Zeroizing<String>, Error> {
        let Some(connection) = o.oauth_connection_id else {
            store::set_status(db.system(), o.id, "needs_sign_in", None).await?;
            return Err(DriveError::NeedsSignIn.into());
        };
        // The owner's connection, in the owner's scope: the caller's access was checked above.
        let owner = Scope {
            tenant_id: o.tenant_id,
            user_id: o.user_id,
        };
        match bragnan_oauth::connections::access_token(db, &self.env, &self.clients, owner, connection).await
        {
            Ok(t) => Ok(t),
            Err(e) if e.kind == ErrorKind::Conflict => {
                store::set_status(db.system(), o.id, "needs_sign_in", None).await?;
                Err(DriveError::NeedsSignIn.into())
            }
            Err(e) => Err(e),
        }
    }

    async fn remote(&self, db: &Db, kind: Kind, o: &Opening) -> Result<Box<dyn Remote>, Error> {
        let s = |k: &str| o.config[k].as_str().unwrap_or_default().to_owned();
        let remote: Box<dyn Remote> = match kind {
            Kind::Webdav => {
                let c = store::credentials(&self.env, o)?;
                let password = Zeroizing::new(c["password"].as_str().unwrap_or_default().to_owned());
                Box::new(
                    crate::webdav::WebDav::connect(&s("url"), &s("username"), &password, o.allow_private)
                        .await?,
                )
            }
            Kind::S3 => {
                let c = store::credentials(&self.env, o)?;
                Box::new(
                    crate::s3::S3::connect(
                        crate::s3::Config {
                            endpoint: s("endpoint"),
                            region: s("region"),
                            bucket: s("bucket"),
                            prefix: s("prefix"),
                            path_style: o.config["path_style"].as_bool().unwrap_or(false),
                            access_key: c["access_key"].as_str().unwrap_or_default().to_owned(),
                            secret_key: Zeroizing::new(
                                c["secret_key"].as_str().unwrap_or_default().to_owned(),
                            ),
                        },
                        o.allow_private,
                    )
                    .await?,
                )
            }
            Kind::GoogleDrive => Box::new(
                crate::google::GoogleDrive::connect(&self.apis.google, self.token(db, o).await?).await?,
            ),
            Kind::Onedrive => Box::new(
                crate::onedrive::OneDrive::connect(&self.apis.microsoft, self.token(db, o).await?).await?,
            ),
            Kind::Dropbox => Box::new(
                crate::dropbox::Dropbox::connect(
                    &self.apis.dropbox,
                    &self.apis.dropbox_content,
                    self.token(db, o).await?,
                )
                .await?,
            ),
        };
        Ok(remote)
    }

    /// Turns a drive's error into the API's, recording on the drive what needs its owner.
    async fn failed(&self, db: &Db, id: Uuid, e: DriveError) -> Error {
        let status = match &e {
            DriveError::NeedsSignIn => Some("needs_sign_in"),
            DriveError::Refused(_) => Some("refused"),
            DriveError::Unavailable(_) => Some("unreachable"),
            _ => None,
        };
        if let Some(status) = status
            && let Err(err) = store::set_status(db.system(), id, status, Some(&e.detail())).await
        {
            tracing::warn!(error = %err.message, "could not record a drive's status");
        }
        e.into()
    }

    fn item(kind: Kind, item: &str) -> Result<(), Error> {
        if valid_item(kind, item) {
            Ok(())
        } else {
            Err(Error::field("item", "invalid"))
        }
    }

    fn name(name: &str) -> Result<String, Error> {
        files::names::clean(name).ok_or_else(|| Error::field("name", "invalid"))
    }

    pub async fn list(&self, db: &Db, scope: Scope, id: Uuid, folder: &str) -> Result<Listing, Error> {
        let d = self.open(db, scope, id, Need::Read).await?;
        Self::item(d.kind, folder)?;
        match d.remote.list(folder).await {
            Ok(l) => Ok(l),
            Err(e) => Err(self.failed(db, id, e).await),
        }
    }

    pub async fn search(&self, db: &Db, scope: Scope, id: Uuid, query: &str) -> Result<Listing, Error> {
        let query = query.trim();
        if !(1..=200).contains(&query.chars().count()) {
            return Err(Error::field("q", "length"));
        }
        let d = self.open(db, scope, id, Need::Read).await?;
        match d.remote.search(query).await {
            Ok(l) => Ok(l),
            Err(e) => Err(self.failed(db, id, e).await),
        }
    }

    /// The name of an item; its path where that is what the drive knows it by.
    pub async fn item_name(&self, db: &Db, scope: Scope, id: Uuid, item: &str) -> Result<String, Error> {
        let d = self.open(db, scope, id, Need::Read).await?;
        Self::item(d.kind, item)?;
        match d.remote.name(item).await {
            Ok(name) => Ok(name),
            Err(e) => Err(self.failed(db, id, e).await),
        }
    }

    /// An item by its name and its drive's, for someone who is asked about it.
    pub async fn named(&self, db: &Db, scope: Scope, id: Uuid, item: &str) -> Result<String, Error> {
        let name = self.item_name(db, scope, id, item).await?;
        let mut tx = db.scoped(scope).await?;
        let drive = store::get(&mut tx, id).await?;
        tx.commit().await.map_err(db_err)?;
        Ok(format!("{name} ({})", drive.label))
    }

    pub async fn download(&self, db: &Db, scope: Scope, id: Uuid, item: &str) -> Result<Download, Error> {
        let d = self.open(db, scope, id, Need::Read).await?;
        Self::item(d.kind, item)?;
        match d.remote.download(item).await {
            Ok(dl) => Ok(dl),
            Err(e) => Err(self.failed(db, id, e).await),
        }
    }

    /// Puts a staged file in a folder of the drive (the caller discards the staged file).
    pub async fn upload(
        &self,
        db: &Db,
        scope: Scope,
        id: Uuid,
        folder: &str,
        name: &str,
        staged: &Staged,
    ) -> Result<Entry, Error> {
        let name = Self::name(name)?;
        let d = self.open(db, scope, id, Need::Write).await?;
        Self::item(d.kind, folder)?;
        let e = match d.remote.upload(folder, &name, staged).await {
            Ok(e) => e,
            Err(e) => return Err(self.failed(db, id, e).await),
        };
        self.audit(
            db,
            scope,
            "drive.item.uploaded",
            id,
            json!({ "size": staged.size }),
        )
        .await?;
        Ok(e)
    }

    pub async fn rename(
        &self,
        db: &Db,
        scope: Scope,
        id: Uuid,
        item: &str,
        name: &str,
    ) -> Result<Entry, Error> {
        let name = Self::name(name)?;
        let d = self.open(db, scope, id, Need::Write).await?;
        Self::item(d.kind, item)?;
        let e = match d.remote.rename(item, &name).await {
            Ok(e) => e,
            Err(e) => return Err(self.failed(db, id, e).await),
        };
        self.audit(db, scope, "drive.item.renamed", id, Value::Null)
            .await?;
        Ok(e)
    }

    pub async fn delete(&self, db: &Db, scope: Scope, id: Uuid, item: &str) -> Result<(), Error> {
        let d = self.open(db, scope, id, Need::Write).await?;
        Self::item(d.kind, item)?;
        if let Err(e) = d.remote.delete(item).await {
            return Err(self.failed(db, id, e).await);
        }
        self.audit(db, scope, "drive.item.deleted", id, Value::Null).await
    }

    /// Lists the root to check that the drive answers; records the outcome on the drive.
    pub async fn test(&self, db: &Db, scope: Scope, id: Uuid) -> Result<Drive, Error> {
        let outcome = match self.open(db, scope, id, Need::Read).await {
            Ok(d) => d
                .remote
                .list("")
                .await
                .map(drop)
                .map_err(|e| (e.code(), e.detail())),
            Err(e) => Err(("unreachable", e.message)),
        };
        let (status, detail) = match &outcome {
            Ok(()) => ("active", None),
            Err(("needs_sign_in", d)) => ("needs_sign_in", Some(d.as_str())),
            Err(("refused" | "not_allowed", d)) => ("refused", Some(d.as_str())),
            Err((_, d)) => ("unreachable", Some(d.as_str())),
        };
        store::set_status(db.system(), id, status, detail).await?;
        let mut tx = db.scoped(scope).await?;
        let d = store::get(&mut tx, id).await?;
        tx.commit().await.map_err(db_err)?;
        Ok(d)
    }

    /// Copies a drive's file into Bragnan's files: staged, counted against the caller's quota and
    /// scanned like any upload.
    #[allow(clippy::too_many_arguments)]
    pub async fn import(
        &self,
        db: &Db,
        stores: &Stores,
        scope: Scope,
        id: Uuid,
        item: &str,
        workspace_id: Option<Uuid>,
        folder_id: Option<Uuid>,
        limits: Limits,
    ) -> Result<files::File, Error> {
        let dl = self.download(db, scope, id, item).await?;
        let staged = bragnan_storage::stage(&stores.staging_dir(), dl.body, self.max_bytes)
            .await
            .map_err(files::backends::store_err)?;
        let up = Upload {
            workspace_id,
            folder_id,
            name: dl.entry.name.clone(),
            replace: None,
            base: None,
            provenance: Some(json!({ "source": "drive", "drive_id": id, "name": dl.entry.name })),
        };
        let r = files::store_upload(db, stores, scope, &up, &staged, limits).await;
        staged.discard().await;
        let f = r?;
        self.audit(db, scope, "drive.item.imported", id, json!({ "file_id": f.id }))
            .await?;
        Ok(f)
    }

    /// Copies one of Bragnan's files into a folder of the drive. Quarantined files are refused.
    pub async fn export(
        &self,
        db: &Db,
        stores: &Stores,
        scope: Scope,
        id: Uuid,
        file_id: Uuid,
        folder: &str,
    ) -> Result<Entry, Error> {
        let mut tx = db.scoped(scope).await?;
        let file = files::get(&mut tx, file_id).await?;
        if file.deleted_at.is_some() {
            return Err(Error::not_found());
        }
        let d = files::download(&mut tx, file_id, None).await?;
        tx.commit().await.map_err(db_err)?;
        let stream = files::open(stores, db.system(), &d).await?;
        let staged = bragnan_storage::stage(&stores.staging_dir(), stream, u64::MAX)
            .await
            .map_err(files::backends::store_err)?;
        let r = self.upload(db, scope, id, folder, &d.name, &staged).await;
        staged.discard().await;
        let e = r?;
        self.audit(
            db,
            scope,
            "drive.item.exported",
            id,
            json!({ "file_id": file_id }),
        )
        .await?;
        Ok(e)
    }

    /// Removes the caller's drive, and the sign-in it used (revoked at the service when it can
    /// be: Google by RFC 7009, Dropbox with its own call; Microsoft offers none).
    pub async fn remove(&self, db: &Db, scope: Scope, id: Uuid) -> Result<bool, Error> {
        let mut tx = db.scoped(scope).await?;
        let d = store::get(&mut tx, id).await?;
        tx.commit().await.map_err(db_err)?;
        if d.access != "owner" {
            return Err(Error::forbidden());
        }
        let mut revoked = false;
        if d.kind == Kind::Dropbox {
            // Dropbox revokes with the access token itself.
            let mut tx = db.scoped(scope).await?;
            let o = store::opening(&mut tx, id).await?;
            tx.commit().await.map_err(db_err)?;
            if let Some(o) = o
                && let Ok(token) = self.token(db, &o).await
                && let Ok(dbx) =
                    crate::dropbox::Dropbox::connect(&self.apis.dropbox, &self.apis.dropbox_content, token)
                        .await
            {
                revoked = dbx.revoke().await.is_ok();
            }
        }
        let mut tx = db.scoped(scope).await?;
        let (_, connection) = store::delete(&mut tx, scope, id).await?;
        tx.commit().await.map_err(db_err)?;
        if let Some(c) = connection {
            match bragnan_oauth::connections::remove(db, &self.env, &self.clients, scope, c).await {
                Ok(r) => revoked |= r,
                Err(e) => tracing::warn!(error = %e.message, "could not remove a drive's sign-in"),
            }
        }
        Ok(revoked)
    }

    async fn audit(
        &self,
        db: &Db,
        scope: Scope,
        action: &str,
        drive: Uuid,
        metadata: Value,
    ) -> Result<(), Error> {
        let mut tx = db.scoped(scope).await?;
        audit(
            &mut tx,
            AuditEntry {
                tenant_id: Some(scope.tenant_id),
                actor_type: "user",
                actor_id: Some(scope.user_id),
                target_type: Some("drive"),
                target_id: Some(drive.to_string()),
                metadata,
                ..AuditEntry::new(action, "success")
            },
        )
        .await?;
        tx.commit().await.map_err(db_err)
    }
}
