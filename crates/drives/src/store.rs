//! Drives and their shares in the database (row-level security: a person sees their own drives
//! and those shared with a workspace they belong to; only the owner changes a drive; only an
//! instance administrator shares, and only their own).

use bragnan_core::error::{Error, ErrorKind, FieldError};
use bragnan_db::{AuditEntry, Scope, Tx, audit, db_err};
use bragnan_vault::{Envelope, Sealed};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use time::OffsetDateTime;
use uuid::Uuid;
use zeroize::Zeroizing;

use crate::{CREDENTIALS_PURPOSE, Kind};

/// A drive as its owner, or a member it is shared with, sees it: never its credentials.
#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
#[schema(as = Drive)]
pub struct Drive {
    pub id: Uuid,
    pub kind: Kind,
    pub label: String,
    /// Not secret: the address and user name (WebDAV), the bucket (S3), the account (others).
    /// Null for a drive shared with the caller.
    #[schema(value_type = Object)]
    pub config: Value,
    pub allow_private: bool,
    /// The last characters of the user name or access key.
    pub key_hint: Option<String>,
    /// `active`, `needs_sign_in`, `unreachable` or `refused`.
    pub status: String,
    pub last_error: Option<String>,
    #[serde(with = "time::serde::rfc3339::option")]
    pub checked_at: Option<OffsetDateTime>,
    /// `owner`, `write` (shared, may change it) or `read` (shared, read only).
    pub access: String,
    /// Who shared it, for a drive shared with the caller.
    pub owner_name: Option<String>,
    /// Workspaces it is shared with (owner only; 0 for others).
    pub shares: i64,
    #[serde(with = "time::serde::rfc3339")]
    pub created_at: OffsetDateTime,
}

#[derive(sqlx::FromRow)]
struct Row {
    id: Uuid,
    kind: String,
    label: String,
    config: Value,
    allow_private: bool,
    key_hint: Option<String>,
    status: String,
    last_error: Option<String>,
    checked_at: Option<OffsetDateTime>,
    access: Option<String>,
    owner_name: Option<String>,
    shares: i64,
    created_at: OffsetDateTime,
}

impl Row {
    fn into_drive(self) -> Option<Drive> {
        let access = self.access?;
        Some(Drive {
            id: self.id,
            kind: Kind::parse(&self.kind)?,
            label: self.label,
            // Where the drive lives and which account it uses are the owner's business.
            config: if access == "owner" {
                self.config
            } else {
                Value::Null
            },
            allow_private: self.allow_private,
            key_hint: self.key_hint.filter(|_| access == "owner"),
            status: self.status,
            last_error: self.last_error,
            checked_at: self.checked_at,
            access,
            owner_name: self.owner_name,
            shares: self.shares,
            created_at: self.created_at,
        })
    }
}

const SELECT: &str = "SELECT d.id, d.kind, d.label, d.config, d.allow_private, d.key_hint, d.status,
        d.last_error, d.checked_at, app_drive_access(d.id) AS access,
        CASE WHEN d.user_id <> app_user() THEN (SELECT u.display_name FROM users u WHERE u.id = d.user_id) END
            AS owner_name,
        (SELECT count(*) FROM drive_shares s WHERE s.drive_id = d.id AND s.owner_id = app_user()) AS shares,
        d.created_at
     FROM drives d";

/// The caller's drives, then those shared with them.
pub async fn list(tx: &mut Tx) -> Result<Vec<Drive>, Error> {
    let rows: Vec<Row> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "{SELECT} ORDER BY (d.user_id = app_user()) DESC, d.created_at"
    )))
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)?;
    Ok(rows.into_iter().filter_map(Row::into_drive).collect())
}

pub async fn get(tx: &mut Tx, id: Uuid) -> Result<Drive, Error> {
    let row: Option<Row> = sqlx::query_as(sqlx::AssertSqlSafe(format!("{SELECT} WHERE d.id = $1")))
        .bind(id)
        .fetch_optional(&mut **tx)
        .await
        .map_err(db_err)?;
    row.and_then(Row::into_drive).ok_or_else(Error::not_found)
}

/// What opening a drive needs (system side, after the caller's access was checked).
#[derive(sqlx::FromRow)]
pub(crate) struct Opening {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub user_id: Uuid,
    pub kind: String,
    pub config: Value,
    pub allow_private: bool,
    pub key_version: Option<i32>,
    pub wrapped_dek: Option<Vec<u8>>,
    pub ciphertext: Option<Vec<u8>>,
    pub oauth_connection_id: Option<Uuid>,
    pub access: Option<String>,
}

/// A drive the caller may use, with what opening it needs; `None` when they may not see it.
pub(crate) async fn opening(tx: &mut Tx, id: Uuid) -> Result<Option<Opening>, Error> {
    sqlx::query_as(
        "SELECT id, tenant_id, user_id, kind, config, allow_private, key_version, wrapped_dek, ciphertext,
                oauth_connection_id, app_drive_access(id) AS access
         FROM drives WHERE id = $1",
    )
    .bind(id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(db_err)
}

/// Opens a drive's sealed credentials.
pub(crate) fn credentials(env: &Envelope, o: &Opening) -> Result<Value, Error> {
    let (Some(v), Some(dek), Some(ct)) = (o.key_version, &o.wrapped_dek, &o.ciphertext) else {
        return Err(Error::new(ErrorKind::Internal, "the drive has no credentials"));
    };
    let plain = env.open(
        o.tenant_id,
        o.id,
        CREDENTIALS_PURPOSE,
        &Sealed {
            key_version: v as u32,
            wrapped_dek: dek.clone(),
            ciphertext: ct.clone(),
        },
    )?;
    serde_json::from_slice(&plain)
        .map_err(|_| Error::new(ErrorKind::Internal, "the drive's credentials are unreadable"))
}

#[derive(Debug, Clone, Deserialize, utoipa::ToSchema)]
#[schema(as = NewWebDavDrive)]
pub struct NewWebDav {
    pub label: String,
    /// The root of the drive, e.g. `https://cloud.example.org/remote.php/dav/files/ada/`.
    pub url: String,
    pub username: String,
    pub password: String,
    /// A private-network address (instance administrators only).
    #[serde(default)]
    pub allow_private: bool,
}

#[derive(Debug, Clone, Deserialize, utoipa::ToSchema)]
#[schema(as = NewS3Drive)]
pub struct NewS3 {
    pub label: String,
    /// e.g. `https://s3.eu-west-3.amazonaws.com`.
    pub endpoint: String,
    pub region: String,
    pub bucket: String,
    /// Only keys below this prefix are shown.
    #[serde(default)]
    pub prefix: String,
    #[serde(default)]
    pub path_style: bool,
    pub access_key: String,
    pub secret_key: String,
    /// A private-network endpoint (instance administrators only).
    #[serde(default)]
    pub allow_private: bool,
}

fn check(fields: &mut Vec<FieldError>, field: &str, ok: bool, code: &str) {
    if !ok {
        fields.push(FieldError {
            field: field.into(),
            code: code.into(),
        });
    }
}

fn label_ok(l: &str) -> bool {
    (1..=80).contains(&l.trim().chars().count())
}

fn hint(s: &str) -> String {
    s.chars().skip(s.chars().count().saturating_sub(4)).collect()
}

/// Checks a new WebDAV drive; returns its normalised root URL.
pub fn check_webdav(n: &NewWebDav, is_admin: bool) -> Result<String, Error> {
    let mut f = Vec::new();
    check(&mut f, "label", label_ok(&n.label), "length");
    let url = crate::webdav::normalise_url(&n.url);
    check(&mut f, "url", url.is_some() && n.url.len() <= 500, "invalid");
    check(
        &mut f,
        "username",
        (1..=200).contains(&n.username.trim().len()),
        "required",
    );
    check(
        &mut f,
        "password",
        (1..=500).contains(&n.password.len()),
        "required",
    );
    check(
        &mut f,
        "allow_private",
        !n.allow_private || is_admin,
        "admin_only",
    );
    if !f.is_empty() {
        return Err(Error::validation(f));
    }
    url.ok_or_else(|| Error::field("url", "invalid"))
}

pub fn check_s3(n: &NewS3, is_admin: bool) -> Result<(), Error> {
    let mut f = Vec::new();
    check(&mut f, "label", label_ok(&n.label), "length");
    check(
        &mut f,
        "endpoint",
        bragnan_net::validate_url(&n.endpoint).is_ok_and(|u| u.path() == "/" && u.query().is_none()),
        "invalid",
    );
    check(
        &mut f,
        "region",
        (1..=64).contains(&n.region.trim().len()),
        "required",
    );
    check(
        &mut f,
        "bucket",
        crate::s3::valid_bucket(n.bucket.trim()),
        "invalid",
    );
    check(
        &mut f,
        "prefix",
        n.prefix.len() <= 200 && crate::valid_item(Kind::S3, n.prefix.trim().trim_matches('/')),
        "invalid",
    );
    check(
        &mut f,
        "access_key",
        (1..=256).contains(&n.access_key.trim().len()),
        "required",
    );
    check(
        &mut f,
        "secret_key",
        (1..=512).contains(&n.secret_key.len()),
        "required",
    );
    check(
        &mut f,
        "allow_private",
        !n.allow_private || is_admin,
        "admin_only",
    );
    if f.is_empty() {
        Ok(())
    } else {
        Err(Error::validation(f))
    }
}

#[allow(clippy::too_many_arguments)]
async fn insert(
    tx: &mut Tx,
    env: &Envelope,
    scope: Scope,
    id: Uuid,
    kind: Kind,
    label: &str,
    config: Value,
    allow_private: bool,
    secret: Option<(&Value, String)>,
    connection: Option<Uuid>,
) -> Result<Drive, Error> {
    let sealed = match &secret {
        Some((s, _)) => {
            let plain = Zeroizing::new(serde_json::to_vec(s).map_err(Error::internal)?);
            Some(env.seal(scope.tenant_id, id, CREDENTIALS_PURPOSE, &plain)?)
        }
        None => None,
    };
    sqlx::query(
        "INSERT INTO drives (id, tenant_id, user_id, kind, label, config, allow_private, key_version, wrapped_dek,
                             ciphertext, key_hint, oauth_connection_id)
         VALUES ($1, app_tenant(), app_user(), $2, $3, $4, $5, $6, $7, $8, $9, $10)",
    )
    .bind(id)
    .bind(kind.as_str())
    .bind(label.trim())
    .bind(&config)
    .bind(allow_private)
    .bind(sealed.as_ref().map(|s| s.key_version as i32))
    .bind(sealed.as_ref().map(|s| s.wrapped_dek.clone()))
    .bind(sealed.as_ref().map(|s| s.ciphertext.clone()))
    .bind(secret.map(|(_, h)| h))
    .bind(connection)
    .execute(&mut **tx)
    .await
    .map_err(db_err)?;
    audit(
        tx,
        AuditEntry {
            tenant_id: Some(scope.tenant_id),
            actor_type: "user",
            actor_id: Some(scope.user_id),
            target_type: Some("drive"),
            target_id: Some(id.to_string()),
            metadata: json!({ "kind": kind.as_str() }),
            ..AuditEntry::new("drive.added", "success")
        },
    )
    .await?;
    get(tx, id).await
}

/// Adds a WebDAV drive (checked by the caller first: [`check_webdav`]).
pub async fn create_webdav(
    tx: &mut Tx,
    env: &Envelope,
    scope: Scope,
    id: Uuid,
    n: &NewWebDav,
    url: &str,
) -> Result<Drive, Error> {
    let secret = json!({ "password": n.password });
    insert(
        tx,
        env,
        scope,
        id,
        Kind::Webdav,
        &n.label,
        json!({ "url": url, "username": n.username.trim() }),
        n.allow_private,
        Some((&secret, hint(n.username.trim()))),
        None,
    )
    .await
}

/// Adds an S3 drive (checked by the caller first: [`check_s3`]).
pub async fn create_s3(
    tx: &mut Tx,
    env: &Envelope,
    scope: Scope,
    id: Uuid,
    n: &NewS3,
) -> Result<Drive, Error> {
    let secret = json!({ "access_key": n.access_key.trim(), "secret_key": n.secret_key });
    insert(
        tx,
        env,
        scope,
        id,
        Kind::S3,
        &n.label,
        json!({
            "endpoint": n.endpoint.trim().trim_end_matches('/'),
            "region": n.region.trim(),
            "bucket": n.bucket.trim(),
            "prefix": n.prefix.trim().trim_matches('/'),
            "path_style": n.path_style,
        }),
        n.allow_private,
        Some((&secret, hint(n.access_key.trim()))),
        None,
    )
    .await
}

/// Adds a drive signed in with OAuth (Google Drive, OneDrive, Dropbox), or renews the sign-in
/// of an existing one (`existing`).
#[allow(clippy::too_many_arguments)]
pub async fn create_or_renew_oauth(
    tx: &mut Tx,
    env: &Envelope,
    scope: Scope,
    kind: Kind,
    label: &str,
    account: &str,
    connection: Uuid,
    existing: Option<Uuid>,
) -> Result<Drive, Error> {
    if let Some(id) = existing {
        let updated = sqlx::query(
            "UPDATE drives SET oauth_connection_id = $2, config = jsonb_build_object('account', $3::text),
                    status = 'active', last_error = NULL, updated_at = now()
             WHERE id = $1 AND kind = $4",
        )
        .bind(id)
        .bind(connection)
        .bind(account)
        .bind(kind.as_str())
        .execute(&mut **tx)
        .await
        .map_err(db_err)?
        .rows_affected();
        if updated == 1 {
            return get(tx, id).await;
        }
    }
    let label = if label_ok(label) { label.trim() } else { account };
    let label: String = label.chars().take(80).collect();
    insert(
        tx,
        env,
        scope,
        Uuid::now_v7(),
        kind,
        &label,
        json!({ "account": account }),
        false,
        None,
        Some(connection),
    )
    .await
}

pub async fn rename(tx: &mut Tx, id: Uuid, label: &str) -> Result<Drive, Error> {
    if !label_ok(label) {
        return Err(Error::field("label", "length"));
    }
    let n = sqlx::query("UPDATE drives SET label = $2, updated_at = now() WHERE id = $1")
        .bind(id)
        .bind(label.trim())
        .execute(&mut **tx)
        .await
        .map_err(db_err)?
        .rows_affected();
    if n == 0 {
        // Shared with the caller but not theirs, or not visible at all.
        return Err(match get(tx, id).await {
            Ok(_) => Error::forbidden(),
            Err(e) => e,
        });
    }
    get(tx, id).await
}

/// Deletes the caller's drive; returns its kind and OAuth connection, for revocation.
pub async fn delete(tx: &mut Tx, scope: Scope, id: Uuid) -> Result<(Kind, Option<Uuid>), Error> {
    let row: Option<(String, Option<Uuid>)> =
        sqlx::query_as("DELETE FROM drives WHERE id = $1 RETURNING kind, oauth_connection_id")
            .bind(id)
            .fetch_optional(&mut **tx)
            .await
            .map_err(db_err)?;
    let Some((kind, connection)) = row else {
        return Err(match get(tx, id).await {
            Ok(_) => Error::forbidden(),
            Err(e) => e,
        });
    };
    audit(
        tx,
        AuditEntry {
            tenant_id: Some(scope.tenant_id),
            actor_type: "user",
            actor_id: Some(scope.user_id),
            target_type: Some("drive"),
            target_id: Some(id.to_string()),
            metadata: json!({ "kind": kind }),
            ..AuditEntry::new("drive.removed", "success")
        },
    )
    .await?;
    Ok((Kind::parse(&kind).unwrap_or(Kind::Webdav), connection))
}

/// Records the outcome of using a drive (system path: shared users may cause it too).
pub async fn set_status<'e, E>(exec: E, id: Uuid, status: &str, error: Option<&str>) -> Result<(), Error>
where
    E: sqlx::Executor<'e, Database = sqlx::Postgres>,
{
    sqlx::query("UPDATE drives SET status = $2, last_error = $3, checked_at = now() WHERE id = $1")
        .bind(id)
        .bind(status)
        .bind(error.map(|e| e.chars().take(200).collect::<String>()))
        .execute(exec)
        .await
        .map_err(db_err)?;
    Ok(())
}

// ── Shares ──────────────────────────────────────────────────────────────────

#[derive(Debug, Clone, Serialize, Deserialize, sqlx::FromRow, utoipa::ToSchema)]
#[schema(as = DriveShare)]
pub struct Share {
    pub workspace_id: Uuid,
    /// The workspace's name (in answers only).
    #[serde(default)]
    pub workspace_name: String,
    /// Members may upload, rename and delete too.
    #[serde(default)]
    pub can_write: bool,
}

/// The workspaces a drive of the caller's is shared with.
pub async fn shares(tx: &mut Tx, drive: Uuid) -> Result<Vec<Share>, Error> {
    let d = get(tx, drive).await?;
    if d.access != "owner" {
        return Err(Error::forbidden());
    }
    sqlx::query_as(
        "SELECT s.workspace_id, coalesce(w.name, '') AS workspace_name, s.can_write
         FROM drive_shares s LEFT JOIN workspaces w ON w.id = s.workspace_id
         WHERE s.drive_id = $1 AND s.owner_id = app_user() ORDER BY w.name",
    )
    .bind(drive)
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)
}

/// Replaces the workspaces a drive is shared with. Instance administrators only, their own
/// drive, shared workspaces they belong to (row-level security says the same).
pub async fn set_shares(
    tx: &mut Tx,
    scope: Scope,
    is_admin: bool,
    drive: Uuid,
    wanted: &[Share],
) -> Result<Vec<Share>, Error> {
    let d = get(tx, drive).await?;
    if d.access != "owner" || (!is_admin && !wanted.is_empty()) {
        return Err(Error::forbidden());
    }
    if wanted.len() > 100 {
        return Err(Error::field("workspaces", "too_many"));
    }
    for s in wanted {
        let ok: bool = sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM workspaces w WHERE w.id = $1 AND w.kind <> 'personal'
                              AND w.id = ANY (app_workspaces()))",
        )
        .bind(s.workspace_id)
        .fetch_one(&mut **tx)
        .await
        .map_err(db_err)?;
        if !ok {
            return Err(Error::field("workspaces", "invalid"));
        }
    }
    sqlx::query("DELETE FROM drive_shares WHERE drive_id = $1")
        .bind(drive)
        .execute(&mut **tx)
        .await
        .map_err(db_err)?;
    for s in wanted {
        sqlx::query(
            "INSERT INTO drive_shares (drive_id, workspace_id, tenant_id, owner_id, can_write)
             VALUES ($1, $2, app_tenant(), app_user(), $3) ON CONFLICT DO NOTHING",
        )
        .bind(drive)
        .bind(s.workspace_id)
        .bind(s.can_write)
        .execute(&mut **tx)
        .await
        .map_err(db_err)?;
    }
    audit(
        tx,
        AuditEntry {
            tenant_id: Some(scope.tenant_id),
            actor_type: "user",
            actor_id: Some(scope.user_id),
            target_type: Some("drive"),
            target_id: Some(drive.to_string()),
            metadata: json!({
                "workspaces": wanted.iter().map(|s| json!({ "id": s.workspace_id, "write": s.can_write })).collect::<Vec<_>>(),
            }),
            ..AuditEntry::new("drive.shared", "success")
        },
    )
    .await?;
    shares(tx, drive).await
}
