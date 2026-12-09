//! Email accounts of a person (RLS: their own only). The password is sealed in the row.

use bragnan_core::error::{Error, ErrorKind};
use bragnan_db::{AuditEntry, Scope, Tx, audit, db_err, sqlx};
use bragnan_vault::{Envelope, Sealed};
use serde::Serialize;
use time::OffsetDateTime;
use uuid::Uuid;
use zeroize::Zeroizing;

use crate::imap::Folders;
use crate::{Credentials, Security, Server, valid_host};

/// AAD purpose of the sealed password (also listed for key rotation).
pub const PURPOSE: &str = "mail.password";
/// Accounts one person can add.
pub const MAX_ACCOUNTS: i64 = 10;

#[derive(Debug, Clone, Serialize, sqlx::FromRow)]
pub struct Account {
    pub id: Uuid,
    pub label: String,
    pub address: String,
    pub display_name: Option<String>,
    pub imap_host: String,
    pub imap_port: i32,
    pub imap_security: String,
    pub smtp_host: String,
    pub smtp_port: i32,
    pub smtp_security: String,
    pub username: String,
    pub drafts_folder: Option<String>,
    pub sent_folder: Option<String>,
    pub status: String,
    pub checked_at: Option<OffsetDateTime>,
    pub commands_enabled: bool,
    pub command_senders: Vec<String>,
    pub authserv_id: Option<String>,
    pub commands_checked_at: Option<OffsetDateTime>,
    pub created_at: OffsetDateTime,
}

const COLUMNS: &str = "id, label, address, display_name, imap_host, imap_port, imap_security, smtp_host, \
     smtp_port, smtp_security, username, drafts_folder, sent_folder, status, checked_at, commands_enabled, \
     command_senders, authserv_id, commands_checked_at, created_at";

impl Account {
    pub fn imap(&self) -> Server {
        Server {
            host: self.imap_host.clone(),
            port: u16::try_from(self.imap_port).unwrap_or(993),
            security: Security::parse(&self.imap_security).unwrap_or(Security::Tls),
        }
    }

    pub fn smtp(&self) -> Server {
        Server {
            host: self.smtp_host.clone(),
            port: u16::try_from(self.smtp_port).unwrap_or(465),
            security: Security::parse(&self.smtp_security).unwrap_or(Security::Tls),
        }
    }
}

/// A new account, already checked against the servers by the caller.
pub struct NewAccount {
    pub label: String,
    pub address: String,
    pub display_name: Option<String>,
    pub imap: Server,
    pub smtp: Server,
    pub username: String,
    pub password: Zeroizing<String>,
}

fn clean_address(field: &str, s: &str) -> Result<String, Error> {
    let s = s.trim().to_ascii_lowercase();
    s.parse::<lettre::Address>()
        .map(|_| s.clone())
        .map_err(|_| Error::field(field, "invalid"))
}

fn check_server(field: &str, s: &Server) -> Result<(), Error> {
    if !valid_host(&s.host) || s.port == 0 {
        return Err(Error::field(field, "invalid"));
    }
    Ok(())
}

/// Checks what a person typed; returns the cleaned label, address and display name.
pub fn validate(new: &NewAccount) -> Result<(String, String, Option<String>), Error> {
    let address = clean_address("address", &new.address)?;
    let label = new.label.trim();
    let label = if label.is_empty() {
        address.clone()
    } else {
        label.to_owned()
    };
    if label.chars().count() > 80 {
        return Err(Error::field("label", "too_long"));
    }
    let display_name = new
        .display_name
        .as_deref()
        .map(str::trim)
        .filter(|d| !d.is_empty())
        .map(str::to_owned);
    if display_name
        .as_ref()
        .is_some_and(|d| d.chars().count() > 120 || d.contains(['\r', '\n']))
    {
        return Err(Error::field("display_name", "invalid"));
    }
    check_server("imap_host", &new.imap)?;
    check_server("smtp_host", &new.smtp)?;
    let user = new.username.trim();
    if user.is_empty() || user.len() > 254 || user.contains(['\r', '\n']) {
        return Err(Error::field("username", "invalid"));
    }
    if new.password.is_empty() || new.password.len() > 1024 {
        return Err(Error::field("password", "invalid"));
    }
    Ok((label, address, display_name))
}

pub async fn create(
    tx: &mut Tx,
    env: &Envelope,
    scope: Scope,
    new: NewAccount,
    folders: &Folders,
) -> Result<Account, Error> {
    let (label, address, display_name) = validate(&new)?;
    let count: i64 = sqlx::query_scalar("SELECT count(*) FROM mail_accounts")
        .fetch_one(&mut **tx)
        .await
        .map_err(db_err)?;
    if count >= MAX_ACCOUNTS {
        return Err(Error::field("address", "too_many"));
    }
    let id = Uuid::now_v7();
    let sealed = env.seal(scope.tenant_id, id, PURPOSE, new.password.as_bytes())?;
    let row: Account = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "INSERT INTO mail_accounts (id, tenant_id, user_id, label, address, display_name, imap_host, imap_port,
             imap_security, smtp_host, smtp_port, smtp_security, username, key_version, wrapped_dek, ciphertext,
             drafts_folder, sent_folder, status, checked_at)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $15, $16, $17, $18, 'ok', now())
         RETURNING {COLUMNS}"
    )))
    .bind(id)
    .bind(scope.tenant_id)
    .bind(scope.user_id)
    .bind(&label)
    .bind(&address)
    .bind(&display_name)
    .bind(new.imap.host.trim().to_ascii_lowercase())
    .bind(i32::from(new.imap.port))
    .bind(new.imap.security.as_str())
    .bind(new.smtp.host.trim().to_ascii_lowercase())
    .bind(i32::from(new.smtp.port))
    .bind(new.smtp.security.as_str())
    .bind(new.username.trim())
    .bind(sealed.key_version as i32)
    .bind(&sealed.wrapped_dek)
    .bind(&sealed.ciphertext)
    .bind(&folders.drafts)
    .bind(&folders.sent)
    .fetch_one(&mut **tx)
    .await
    .map_err(db_err)?;
    audit(
        tx,
        AuditEntry {
            tenant_id: Some(scope.tenant_id),
            actor_type: "user",
            actor_id: Some(scope.user_id),
            target_type: Some("mail_account"),
            target_id: Some(id.to_string()),
            metadata: serde_json::json!({ "imap_host": row.imap_host, "smtp_host": row.smtp_host }),
            ..AuditEntry::new("mail.account.created", "success")
        },
    )
    .await?;
    Ok(row)
}

pub async fn list(tx: &mut Tx) -> Result<Vec<Account>, Error> {
    sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {COLUMNS} FROM mail_accounts ORDER BY created_at"
    )))
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)
}

pub async fn get(tx: &mut Tx, id: Uuid) -> Result<Account, Error> {
    sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {COLUMNS} FROM mail_accounts WHERE id = $1"
    )))
    .bind(id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(db_err)?
    .ok_or_else(Error::not_found)
}

/// The account a tool should use: the one named (id, address or label), or the first one.
pub async fn pick(tx: &mut Tx, which: Option<&str>) -> Result<Account, Error> {
    let all = list(tx).await?;
    let found = match which.map(str::trim).filter(|w| !w.is_empty()) {
        None => all.into_iter().next(),
        Some(w) => all.into_iter().find(|a| {
            a.id.to_string() == w || a.address.eq_ignore_ascii_case(w) || a.label.eq_ignore_ascii_case(w)
        }),
    };
    found.ok_or_else(|| {
        Error::new(
            ErrorKind::NotFound,
            "No email account is set up for this. The person can add one in Settings → Email.",
        )
    })
}

/// Opens the password for a connection (never returned to the model or the interface).
pub async fn credentials(
    tx: &mut Tx,
    env: &Envelope,
    scope: Scope,
    account: &Account,
) -> Result<Credentials, Error> {
    let (v, dek, ct): (i32, Vec<u8>, Vec<u8>) =
        sqlx::query_as("SELECT key_version, wrapped_dek, ciphertext FROM mail_accounts WHERE id = $1")
            .bind(account.id)
            .fetch_optional(&mut **tx)
            .await
            .map_err(db_err)?
            .ok_or_else(Error::not_found)?;
    let plain = env.open(
        scope.tenant_id,
        account.id,
        PURPOSE,
        &Sealed {
            key_version: v as u32,
            wrapped_dek: dek,
            ciphertext: ct,
        },
    )?;
    let password = Zeroizing::new(
        String::from_utf8(plain.to_vec())
            .map_err(|_| Error::new(ErrorKind::Internal, "The password could not be decrypted."))?,
    );
    Ok(Credentials {
        username: account.username.clone(),
        password,
    })
}

/// What a person can change; `None` keeps the current value.
#[derive(Default)]
pub struct Update {
    pub label: Option<String>,
    pub display_name: Option<Option<String>>,
    pub password: Option<Zeroizing<String>>,
    pub commands_enabled: Option<bool>,
    pub command_senders: Option<Vec<String>>,
    pub authserv_id: Option<Option<String>>,
}

pub async fn update(
    tx: &mut Tx,
    env: &Envelope,
    scope: Scope,
    id: Uuid,
    up: Update,
) -> Result<Account, Error> {
    let current = get(tx, id).await?;
    let label = match up.label.as_deref().map(str::trim) {
        Some("") => return Err(Error::field("label", "required")),
        Some(l) if l.chars().count() > 80 => return Err(Error::field("label", "too_long")),
        Some(l) => l.to_owned(),
        None => current.label.clone(),
    };
    let display_name = match up.display_name {
        Some(d) => d.map(|d| d.trim().to_owned()).filter(|d| !d.is_empty()),
        None => current.display_name.clone(),
    };
    if display_name
        .as_ref()
        .is_some_and(|d| d.chars().count() > 120 || d.contains(['\r', '\n']))
    {
        return Err(Error::field("display_name", "invalid"));
    }
    let senders = match up.command_senders {
        Some(list) => {
            let mut out: Vec<String> = Vec::new();
            for s in list.iter().map(|s| s.trim()).filter(|s| !s.is_empty()) {
                let s = clean_address("command_senders", s)?;
                if !out.contains(&s) {
                    out.push(s);
                }
            }
            if out.len() > 10 {
                return Err(Error::field("command_senders", "too_many"));
            }
            out
        }
        None => current.command_senders.clone(),
    };
    let authserv = match up.authserv_id {
        Some(a) => a.map(|a| a.trim().to_ascii_lowercase()).filter(|a| !a.is_empty()),
        None => current.authserv_id.clone(),
    };
    if authserv.as_deref().is_some_and(|a| !valid_host(a)) {
        return Err(Error::field("authserv_id", "invalid"));
    }
    let enabled = up.commands_enabled.unwrap_or(current.commands_enabled);
    if enabled && (senders.is_empty() || authserv.is_none()) {
        return Err(Error::field(
            if senders.is_empty() {
                "command_senders"
            } else {
                "authserv_id"
            },
            "required",
        ));
    }
    if let Some(p) = &up.password {
        if p.is_empty() || p.len() > 1024 {
            return Err(Error::field("password", "invalid"));
        }
        let sealed = env.seal(scope.tenant_id, id, PURPOSE, p.as_bytes())?;
        sqlx::query(
            "UPDATE mail_accounts SET key_version = $2, wrapped_dek = $3, ciphertext = $4, status = 'unknown'
             WHERE id = $1",
        )
        .bind(id)
        .bind(sealed.key_version as i32)
        .bind(&sealed.wrapped_dek)
        .bind(&sealed.ciphertext)
        .execute(&mut **tx)
        .await
        .map_err(db_err)?;
    }
    let row: Account = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "UPDATE mail_accounts SET label = $2, display_name = $3, commands_enabled = $4, command_senders = $5,
             authserv_id = $6, updated_at = now()
         WHERE id = $1 RETURNING {COLUMNS}"
    )))
    .bind(id)
    .bind(&label)
    .bind(&display_name)
    .bind(enabled)
    .bind(&senders)
    .bind(&authserv)
    .fetch_one(&mut **tx)
    .await
    .map_err(db_err)?;
    if enabled != current.commands_enabled || up.password.is_some() {
        audit(
            tx,
            AuditEntry {
                tenant_id: Some(scope.tenant_id),
                actor_type: "user",
                actor_id: Some(scope.user_id),
                target_type: Some("mail_account"),
                target_id: Some(id.to_string()),
                metadata: serde_json::json!({
                    "commands_enabled": enabled,
                    "password_changed": up.password.is_some(),
                }),
                ..AuditEntry::new("mail.account.updated", "success")
            },
        )
        .await?;
    }
    Ok(row)
}

/// Records the result of a connection check (and the folders found when it worked).
pub async fn set_status(tx: &mut Tx, id: Uuid, status: &str, folders: Option<&Folders>) -> Result<(), Error> {
    sqlx::query(
        "UPDATE mail_accounts SET status = $2, checked_at = now(),
             drafts_folder = COALESCE($3, drafts_folder), sent_folder = COALESCE($4, sent_folder)
         WHERE id = $1",
    )
    .bind(id)
    .bind(status)
    .bind(folders.and_then(|f| f.drafts.clone()))
    .bind(folders.and_then(|f| f.sent.clone()))
    .execute(&mut **tx)
    .await
    .map_err(db_err)?;
    Ok(())
}

pub async fn delete(tx: &mut Tx, scope: Scope, id: Uuid) -> Result<(), Error> {
    let n = sqlx::query("DELETE FROM mail_accounts WHERE id = $1")
        .bind(id)
        .execute(&mut **tx)
        .await
        .map_err(db_err)?
        .rows_affected();
    if n == 0 {
        return Err(Error::not_found());
    }
    audit(
        tx,
        AuditEntry {
            tenant_id: Some(scope.tenant_id),
            actor_type: "user",
            actor_id: Some(scope.user_id),
            target_type: Some("mail_account"),
            target_id: Some(id.to_string()),
            ..AuditEntry::new("mail.account.deleted", "success")
        },
    )
    .await
}
