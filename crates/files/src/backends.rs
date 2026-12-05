//! Storage backends (S-001): the local disk (always present) and S3-compatible stores configured
//! by instance administrators. One backend per tenant is active for new uploads; every version
//! remembers the backend that holds it.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use bragnan_core::error::{Error, ErrorKind};
use bragnan_db::{Tx, db_err, sqlx};
use bragnan_storage::{LocalStore, S3Config, S3Store, SharedStore, StoreError};
use bragnan_vault::{Envelope, Sealed};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::PgPool;
use time::OffsetDateTime;
use uuid::Uuid;
use zeroize::Zeroizing;

const PURPOSE: &str = "storage.credentials";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, sqlx::Type, utoipa::ToSchema)]
#[sqlx(type_name = "storage_backend_kind", rename_all = "snake_case")]
#[serde(rename_all = "snake_case")]
#[schema(as = StorageBackendKind)]
pub enum Kind {
    Local,
    S3,
}

/// A backend as administrators see it: never its credentials.
#[derive(Debug, Clone, Serialize, sqlx::FromRow, utoipa::ToSchema)]
#[schema(as = StorageBackend)]
pub struct Backend {
    pub id: Uuid,
    pub kind: Kind,
    pub label: String,
    #[schema(value_type = Object)]
    pub config: Value,
    pub allow_private: bool,
    /// Last characters of the access key.
    pub key_hint: Option<String>,
    pub is_active: bool,
    #[serde(with = "time::serde::rfc3339::option")]
    pub last_test_at: Option<OffsetDateTime>,
    pub last_test_ok: Option<bool>,
    pub last_test_error: Option<String>,
    /// File versions stored there, and their total size.
    pub objects: i64,
    pub bytes: i64,
    #[serde(with = "time::serde::rfc3339")]
    pub created_at: OffsetDateTime,
}

const COLUMNS: &str =
    "b.id, b.kind, b.label, b.config, b.allow_private, b.key_hint, b.is_active, b.last_test_at,
    b.last_test_ok, b.last_test_error,
    (SELECT count(*) FROM file_versions v WHERE v.backend_id = b.id) AS objects,
    (SELECT coalesce(sum(v.size), 0)::bigint FROM file_versions v WHERE v.backend_id = b.id) AS bytes,
    b.created_at";

#[derive(Debug, Clone, Deserialize, utoipa::ToSchema)]
#[schema(as = NewS3Backend)]
pub struct NewS3 {
    pub label: String,
    /// e.g. `https://s3.eu-west-3.amazonaws.com` or `https://<account>.r2.cloudflarestorage.com`.
    pub endpoint: String,
    pub region: String,
    pub bucket: String,
    #[serde(default)]
    pub prefix: String,
    #[serde(default)]
    pub path_style: bool,
    pub access_key: String,
    pub secret_key: String,
    /// Allow a private-network endpoint (e.g. MinIO on the LAN).
    #[serde(default)]
    pub allow_private: bool,
}

/// The tenant's local backend, created on first use; it becomes active when none is.
pub async fn ensure_local(pool: &PgPool, tenant: Uuid) -> Result<Uuid, Error> {
    let mut tx = pool.begin().await.map_err(db_err)?;
    sqlx::query(
        "INSERT INTO storage_backends (id, tenant_id, kind, label) VALUES ($1, $2, 'local', 'Local disk')
         ON CONFLICT (tenant_id) WHERE kind = 'local' DO NOTHING",
    )
    .bind(Uuid::now_v7())
    .bind(tenant)
    .execute(&mut *tx)
    .await
    .map_err(db_err)?;
    let id: Uuid =
        sqlx::query_scalar("SELECT id FROM storage_backends WHERE tenant_id = $1 AND kind = 'local'")
            .bind(tenant)
            .fetch_one(&mut *tx)
            .await
            .map_err(db_err)?;
    sqlx::query(
        "UPDATE storage_backends SET is_active = true WHERE id = $1
           AND NOT EXISTS (SELECT 1 FROM storage_backends WHERE tenant_id = $2 AND is_active)",
    )
    .bind(id)
    .bind(tenant)
    .execute(&mut *tx)
    .await
    .map_err(db_err)?;
    tx.commit().await.map_err(db_err)?;
    Ok(id)
}

/// Administrators only (RLS).
pub async fn list(tx: &mut Tx) -> Result<Vec<Backend>, Error> {
    sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {COLUMNS} FROM storage_backends b ORDER BY b.kind, b.created_at"
    )))
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)
}

pub async fn get(tx: &mut Tx, id: Uuid) -> Result<Backend, Error> {
    sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {COLUMNS} FROM storage_backends b WHERE b.id = $1"
    )))
    .bind(id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(db_err)?
    .ok_or_else(Error::not_found)
}

fn check_new(n: &NewS3) -> Result<(), Error> {
    let mut fields = Vec::new();
    let mut need = |f: &str, ok: bool, code: &str| {
        if !ok {
            fields.push(bragnan_core::error::FieldError {
                field: f.into(),
                code: code.into(),
            });
        }
    };
    need(
        "label",
        (1..=80).contains(&n.label.trim().chars().count()),
        "length",
    );
    need(
        "endpoint",
        n.endpoint.starts_with("https://") || n.endpoint.starts_with("http://"),
        "invalid",
    );
    need("region", (1..=64).contains(&n.region.trim().len()), "required");
    need("bucket", (3..=63).contains(&n.bucket.trim().len()), "invalid");
    need(
        "access_key",
        (1..=256).contains(&n.access_key.trim().len()),
        "required",
    );
    need("secret_key", (1..=512).contains(&n.secret_key.len()), "required");
    need("prefix", n.prefix.len() <= 200, "too_long");
    if fields.is_empty() {
        Ok(())
    } else {
        Err(Error::validation(fields))
    }
}

/// Adds an S3-compatible backend (not active until tested and activated).
pub async fn create_s3(tx: &mut Tx, env: &Envelope, tenant: Uuid, n: &NewS3) -> Result<Backend, Error> {
    check_new(n)?;
    let id = Uuid::now_v7();
    let secret = Zeroizing::new(
        serde_json::to_vec(&json!({ "access_key": n.access_key.trim(), "secret_key": n.secret_key }))
            .map_err(|_| Error::new(ErrorKind::Internal, "encoding failed"))?,
    );
    let sealed = env.seal(tenant, id, PURPOSE, &secret)?;
    let hint: String = {
        let k = n.access_key.trim();
        k.chars().skip(k.chars().count().saturating_sub(4)).collect()
    };
    let config = json!({
        "endpoint": n.endpoint.trim().trim_end_matches('/'),
        "region": n.region.trim(),
        "bucket": n.bucket.trim(),
        "prefix": n.prefix.trim().trim_matches('/'),
        "path_style": n.path_style,
    });
    sqlx::query(
        "INSERT INTO storage_backends (id, tenant_id, kind, label, config, allow_private, key_version, wrapped_dek,
                                       ciphertext, key_hint, created_by)
         VALUES ($1, app_tenant(), 's3', $2, $3, $4, $5, $6, $7, $8, app_user())",
    )
    .bind(id)
    .bind(n.label.trim())
    .bind(&config)
    .bind(n.allow_private)
    .bind(sealed.key_version as i32)
    .bind(&sealed.wrapped_dek)
    .bind(&sealed.ciphertext)
    .bind(hint)
    .execute(&mut **tx)
    .await
    .map_err(db_err)?;
    get(tx, id).await
}

/// Makes a tested backend the one new uploads go to.
pub async fn activate(tx: &mut Tx, id: Uuid) -> Result<Backend, Error> {
    let b = get(tx, id).await?;
    if b.kind == Kind::S3 && b.last_test_ok != Some(true) {
        return Err(Error::new(
            ErrorKind::Conflict,
            "Test this storage successfully before using it.",
        ));
    }
    sqlx::query(
        "UPDATE storage_backends SET is_active = false, updated_at = now() WHERE is_active AND id <> $1",
    )
    .bind(id)
    .execute(&mut **tx)
    .await
    .map_err(db_err)?;
    sqlx::query("UPDATE storage_backends SET is_active = true, updated_at = now() WHERE id = $1")
        .bind(id)
        .execute(&mut **tx)
        .await
        .map_err(db_err)?;
    get(tx, id).await
}

/// Removes an unused S3 backend (never the local one, the active one or one holding files).
pub async fn delete(tx: &mut Tx, id: Uuid) -> Result<(), Error> {
    let b = get(tx, id).await?;
    let migrating: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM storage_migrations WHERE (source_id = $1 OR target_id = $1)
                          AND status IN ('copying', 'ready', 'switched', 'failed'))",
    )
    .bind(id)
    .fetch_one(&mut **tx)
    .await
    .map_err(db_err)?;
    if b.kind == Kind::Local || b.is_active || b.objects > 0 || migrating {
        return Err(Error::new(
            ErrorKind::Conflict,
            "Only an inactive storage that holds no files can be removed.",
        ));
    }
    sqlx::query("DELETE FROM storage_backends WHERE id = $1")
        .bind(id)
        .execute(&mut **tx)
        .await
        .map_err(db_err)?;
    Ok(())
}

/// Opens stores for backends, caching them for a while (a store holds a pinned HTTP client).
pub struct Stores {
    env: Envelope,
    root: PathBuf,
    cache: Mutex<HashMap<Uuid, (Instant, SharedStore)>>,
}

const CACHE_TTL: Duration = Duration::from_secs(30 * 60);

impl Stores {
    /// `storage_dir` holds the local store (`files/`) and staged uploads (`tmp/`).
    pub fn new(env: Envelope, storage_dir: PathBuf) -> Arc<Self> {
        Arc::new(Self {
            env,
            root: storage_dir,
            cache: Mutex::new(HashMap::new()),
        })
    }

    pub fn staging_dir(&self) -> PathBuf {
        self.root.join("tmp")
    }

    pub fn local_root(&self) -> PathBuf {
        self.root.join("files")
    }

    /// Forgets a cached store (after its configuration changed).
    pub fn forget(&self, id: Uuid) {
        if let Ok(mut c) = self.cache.lock() {
            c.remove(&id);
        }
    }

    /// The store of a backend, through the system path.
    pub async fn open(&self, pool: &PgPool, id: Uuid) -> Result<SharedStore, Error> {
        if let Ok(c) = self.cache.lock()
            && let Some((at, s)) = c.get(&id)
            && at.elapsed() < CACHE_TTL
        {
            return Ok(s.clone());
        }
        type Row = (
            Uuid,
            Kind,
            Value,
            bool,
            Option<i32>,
            Option<Vec<u8>>,
            Option<Vec<u8>>,
        );
        let row: Row = sqlx::query_as(
            "SELECT tenant_id, kind, config, allow_private, key_version, wrapped_dek, ciphertext
             FROM storage_backends WHERE id = $1",
        )
        .bind(id)
        .fetch_optional(pool)
        .await
        .map_err(db_err)?
        .ok_or_else(Error::not_found)?;
        let store: SharedStore = match row {
            (_, Kind::Local, ..) => Arc::new(LocalStore::new(self.local_root())),
            (tenant, Kind::S3, cfg, allow_private, Some(v), Some(dek), Some(ct)) => {
                let plain = self.env.open(
                    tenant,
                    id,
                    PURPOSE,
                    &Sealed {
                        key_version: v as u32,
                        wrapped_dek: dek,
                        ciphertext: ct,
                    },
                )?;
                let creds: Value = serde_json::from_slice(&plain)
                    .map_err(|_| Error::new(ErrorKind::Internal, "storage credentials are unreadable"))?;
                let s = |k: &str| cfg[k].as_str().unwrap_or_default().to_owned();
                let store = S3Store::connect(S3Config {
                    endpoint: s("endpoint"),
                    region: s("region"),
                    bucket: s("bucket"),
                    prefix: s("prefix"),
                    path_style: cfg["path_style"].as_bool().unwrap_or(false),
                    access_key: creds["access_key"].as_str().unwrap_or_default().to_owned(),
                    secret_key: Zeroizing::new(creds["secret_key"].as_str().unwrap_or_default().to_owned()),
                    allow_private,
                })
                .await
                .map_err(store_err)?;
                Arc::new(store)
            }
            _ => return Err(Error::new(ErrorKind::Internal, "storage backend is incomplete")),
        };
        if let Ok(mut c) = self.cache.lock() {
            c.insert(id, (Instant::now(), store.clone()));
        }
        Ok(store)
    }

    /// The tenant's active backend (the local disk until an administrator chooses another).
    pub async fn active(&self, pool: &PgPool, tenant: Uuid) -> Result<(Uuid, SharedStore), Error> {
        let id: Option<Uuid> =
            sqlx::query_scalar("SELECT id FROM storage_backends WHERE tenant_id = $1 AND is_active")
                .bind(tenant)
                .fetch_optional(pool)
                .await
                .map_err(db_err)?;
        let id = match id {
            Some(id) => id,
            None => ensure_local(pool, tenant).await?,
        };
        Ok((id, self.open(pool, id).await?))
    }

    /// Writes, reads back and deletes a probe object; records the outcome on the backend.
    pub async fn test(&self, pool: &PgPool, id: Uuid) -> Result<Result<(), String>, Error> {
        self.forget(id);
        let outcome = match self.open(pool, id).await {
            Ok(store) => bragnan_storage::probe(store.as_ref(), &self.staging_dir())
                .await
                .map_err(|e| short(&e)),
            Err(e) => Err(e.message),
        };
        sqlx::query(
            "UPDATE storage_backends SET last_test_at = now(), last_test_ok = $2, last_test_error = $3 WHERE id = $1",
        )
        .bind(id)
        .bind(outcome.is_ok())
        .bind(outcome.as_ref().err().map(|e| e.chars().take(200).collect::<String>()))
        .execute(pool)
        .await
        .map_err(db_err)?;
        Ok(outcome)
    }
}

/// A short, secret-free explanation of a store error, for administrators.
pub fn short(e: &StoreError) -> String {
    match e {
        StoreError::Refused(code) => format!("refused: {code}"),
        StoreError::Unavailable(why) => format!("unavailable: {why}"),
        other => other.to_string(),
    }
}

pub fn store_err(e: StoreError) -> Error {
    Error::from(e)
}
