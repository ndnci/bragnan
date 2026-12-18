//! The instance's outgoing email (ADR-0061): the one SMTP account Bragnan sends its own messages
//! from (notifications, the daily digest). [`load`] is the only place that decides where it comes
//! from, read again at each use so that a change needs no restart:
//!
//! 1. the environment (`BRAGNAN_SMTP_*`), which always wins;
//! 2. the account an administrator set in Administration → Outgoing email, its password sealed.
//!
//! A further source (a mail server run by Bragnan itself) is one more [`Source`] and one more
//! branch there. Connections follow the same egress rules as people's email accounts
//! (`bragnan_mail`): public servers with TLS, private ones only when the operator listed them.

use bragnan_core::config::{Config, SmtpConfig, SmtpSecurity};
use bragnan_core::error::{Error, ErrorKind};
use bragnan_db::{AuditEntry, Scope, Tx, audit, db_err, sqlx};
use bragnan_mail::{Credentials, Security, Server};
use bragnan_vault::{Envelope, crypto::Sealed};
use lettre::message::Mailbox;
use serde::Serialize;
use sqlx::PgPool;
use time::OffsetDateTime;
use uuid::Uuid;
use zeroize::Zeroizing;

/// Envelope-encryption purpose of the sealed password.
pub const PURPOSE: &str = "instance.mail";

/// Where the account in use comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
#[schema(as = OutgoingEmailSource)]
pub enum Source {
    /// `BRAGNAN_SMTP_*`, set by whoever runs the server.
    Environment,
    /// Set by an administrator in the app.
    App,
}

/// What the process knows about outgoing email without the database.
#[derive(Debug, Clone, Default)]
pub struct Outgoing {
    environment: Option<SmtpConfig>,
    private_hosts: Vec<String>,
}

/// An account ready to send from.
pub struct Account {
    pub source: Source,
    pub server: Server,
    /// `None`: a relay that asks for no sign-in.
    pub creds: Option<Credentials>,
    pub from: Mailbox,
    /// The egress rules that apply to it.
    pub egress: bragnan_mail::Settings,
}

/// The account in use, without its password.
#[derive(Debug, Clone)]
pub struct Public {
    pub source: Source,
    pub server: Server,
    pub username: Option<String>,
    pub from_address: String,
    pub from_name: Option<String>,
    pub updated_at: Option<OffsetDateTime>,
}

/// What an administrator typed.
pub struct New {
    pub server: Server,
    pub username: Option<String>,
    /// `None` keeps the sealed one, for the same server name and user name only.
    pub password: Option<Zeroizing<String>>,
    pub from_address: String,
    pub from_name: Option<String>,
}

#[derive(sqlx::FromRow)]
struct Row {
    id: Uuid,
    tenant_id: Uuid,
    host: String,
    port: i32,
    security: String,
    username: Option<String>,
    from_address: String,
    from_name: Option<String>,
    key_version: Option<i32>,
    wrapped_dek: Option<Vec<u8>>,
    ciphertext: Option<Vec<u8>>,
    updated_at: OffsetDateTime,
}

impl Row {
    fn server(&self) -> Server {
        Server {
            host: self.host.clone(),
            port: u16::try_from(self.port).unwrap_or(587),
            security: Security::parse(&self.security).unwrap_or(Security::StartTls),
        }
    }

    fn creds(&self, env: &Envelope) -> Result<Option<Credentials>, Error> {
        let (Some(username), Some(version), Some(wrapped_dek), Some(ciphertext)) = (
            &self.username,
            self.key_version,
            &self.wrapped_dek,
            &self.ciphertext,
        ) else {
            return Ok(None);
        };
        let sealed = Sealed {
            key_version: version as u32,
            wrapped_dek: wrapped_dek.clone(),
            ciphertext: ciphertext.clone(),
        };
        let password = env.open(self.tenant_id, self.id, PURPOSE, &sealed)?;
        let password = std::str::from_utf8(&password).map_err(Error::internal)?;
        Ok(Some(Credentials {
            username: username.clone(),
            password: Zeroizing::new(password.to_owned()),
            xoauth2: false,
        }))
    }
}

async fn row(pool: &PgPool) -> Result<Option<Row>, Error> {
    sqlx::query_as(
        "SELECT id, tenant_id, host, port, security, username, from_address, from_name,
                key_version, wrapped_dek, ciphertext, updated_at FROM instance_mail",
    )
    .fetch_optional(pool)
    .await
    .map_err(db_err)
}

fn mailbox(address: &str, name: Option<&str>) -> Result<Mailbox, Error> {
    let email = address
        .parse::<lettre::Address>()
        .map_err(|_| Error::field("from_address", "invalid"))?;
    Ok(Mailbox::new(name.map(str::to_owned), email))
}

fn environment_server(cfg: &SmtpConfig) -> Server {
    Server {
        host: cfg.host.clone(),
        port: cfg.port,
        security: match cfg.security {
            SmtpSecurity::StartTls => Security::StartTls,
            SmtpSecurity::Tls => Security::Tls,
            SmtpSecurity::None => Security::None,
        },
    }
}

fn environment_from(cfg: &SmtpConfig) -> Result<Mailbox, Error> {
    cfg.from.parse().map_err(|_| {
        Error::new(
            ErrorKind::Internal,
            "invalid SMTP configuration: BRAGNAN_SMTP_FROM",
        )
    })
}

impl Outgoing {
    /// Fails when the environment sets an account that cannot work.
    pub fn from_config(cfg: &Config) -> Result<Self, Error> {
        if let Some(smtp) = &cfg.smtp {
            environment_from(smtp)?;
        }
        Ok(Self {
            environment: cfg.smtp.clone(),
            private_hosts: cfg.mail_private_hosts.clone(),
        })
    }

    /// The account in use, ready to send from; `None` when the instance has none.
    pub async fn load(&self, pool: &PgPool, env: &Envelope) -> Result<Option<Account>, Error> {
        if let Some(cfg) = &self.environment {
            let server = environment_server(cfg);
            let mut egress = self.egress();
            // Whoever sets the environment runs the server: their relay may be on its network.
            egress
                .private_hosts
                .push(format!("{}:{}", server.host.to_ascii_lowercase(), server.port));
            return Ok(Some(Account {
                source: Source::Environment,
                creds: match (&cfg.username, &cfg.password) {
                    (Some(u), Some(p)) => Some(Credentials {
                        username: u.clone(),
                        password: Zeroizing::new(p.expose().clone()),
                        xoauth2: false,
                    }),
                    _ => None,
                },
                from: environment_from(cfg)?,
                server,
                egress,
            }));
        }
        let Some(row) = row(pool).await? else {
            return Ok(None);
        };
        Ok(Some(Account {
            source: Source::App,
            server: row.server(),
            creds: row.creds(env)?,
            from: mailbox(&row.from_address, row.from_name.as_deref())?,
            egress: self.egress(),
        }))
    }

    /// The account in use as screens show it.
    pub async fn describe(&self, pool: &PgPool) -> Result<Option<Public>, Error> {
        if let Some(cfg) = &self.environment {
            let from = environment_from(cfg)?;
            return Ok(Some(Public {
                source: Source::Environment,
                server: environment_server(cfg),
                username: cfg.username.clone(),
                from_address: from.email.to_string(),
                from_name: from.name,
                updated_at: None,
            }));
        }
        Ok(row(pool).await?.map(|r| Public {
            source: Source::App,
            server: r.server(),
            username: r.username,
            from_address: r.from_address,
            from_name: r.from_name,
            updated_at: Some(r.updated_at),
        }))
    }

    /// Whether the instance can send email at all.
    pub async fn is_set(&self, pool: &PgPool) -> Result<bool, Error> {
        if self.environment.is_some() {
            return Ok(true);
        }
        sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM instance_mail)")
            .fetch_one(pool)
            .await
            .map_err(db_err)
    }

    fn egress(&self) -> bragnan_mail::Settings {
        bragnan_mail::Settings {
            private_hosts: self.private_hosts.clone(),
            ..bragnan_mail::Settings::default()
        }
    }

    /// Nothing set in the app is used while the environment sets an account: refused, so that
    /// nobody believes a change took effect.
    pub fn editable(&self) -> Result<(), Error> {
        match self.environment {
            Some(_) => Err(Error::field("server", "managed")),
            None => Ok(()),
        }
    }

    /// Checks what an administrator typed against the server itself: it answers and takes the
    /// sign-in. Nothing is saved.
    pub async fn check(&self, pool: &PgPool, env: &Envelope, new: New) -> Result<Checked, Error> {
        self.editable()?;
        let server = Server {
            host: new.server.host.trim().to_ascii_lowercase(),
            ..new.server
        };
        if !bragnan_mail::valid_host(&server.host) || server.port == 0 {
            return Err(Error::field("host", "invalid"));
        }
        let from_address = new.from_address.trim().to_owned();
        let from_name = new
            .from_name
            .map(|n| n.trim().to_owned())
            .filter(|n| !n.is_empty());
        if from_address.len() > 254 {
            return Err(Error::field("from_address", "invalid"));
        }
        mailbox(&from_address, from_name.as_deref())?;
        if from_name
            .as_ref()
            .is_some_and(|n| n.chars().count() > 120 || n.contains(['\r', '\n']))
        {
            return Err(Error::field("from_name", "invalid"));
        }
        let username = new
            .username
            .map(|u| u.trim().to_owned())
            .filter(|u| !u.is_empty());
        let creds = match username {
            None => None,
            Some(u) if u.len() > 254 || u.contains(['\r', '\n']) => {
                return Err(Error::field("username", "invalid"));
            }
            Some(u) => {
                let password = match new.password.filter(|p| !p.is_empty()) {
                    Some(p) if p.len() > 1024 => return Err(Error::field("password", "invalid")),
                    Some(p) => p,
                    // The sealed password only ever goes back to the server it was given for.
                    None => row(pool)
                        .await?
                        .filter(|r| r.host == server.host && r.username.as_deref() == Some(u.as_str()))
                        .map(|r| r.creds(env))
                        .transpose()?
                        .flatten()
                        .map(|c| c.password)
                        .ok_or_else(|| Error::field("password", "required"))?,
                };
                Some(Credentials {
                    username: u,
                    password,
                    xoauth2: false,
                })
            }
        };
        bragnan_mail::smtp::test(&server, creds.as_ref(), &self.egress()).await?;
        Ok(Checked {
            server,
            creds,
            from_address,
            from_name,
        })
    }
}

/// An account whose server answered and took the sign-in.
pub struct Checked {
    server: Server,
    creds: Option<Credentials>,
    from_address: String,
    from_name: Option<String>,
}

fn audit_entry(scope: Scope, action: &'static str, metadata: serde_json::Value) -> AuditEntry<'static> {
    AuditEntry {
        tenant_id: Some(scope.tenant_id),
        actor_type: "user",
        actor_id: Some(scope.user_id),
        target_type: Some("instance_mail"),
        metadata,
        ..AuditEntry::new(action, "success")
    }
}

/// Saves a checked account, its password sealed. The database refuses anyone but administrators.
pub async fn save(tx: &mut Tx, env: &Envelope, scope: Scope, new: &Checked) -> Result<(), Error> {
    let id = Uuid::now_v7();
    let sealed = new
        .creds
        .as_ref()
        .map(|c| env.seal(Uuid::nil(), id, PURPOSE, c.password.as_bytes()))
        .transpose()?;
    sqlx::query("SELECT set_instance_mail($1, $2, $3, $4, $5, $6, $7, $8, $9, $10)")
        .bind(id)
        .bind(&new.server.host)
        .bind(i32::from(new.server.port))
        .bind(new.server.security.as_str())
        .bind(new.creds.as_ref().map(|c| c.username.as_str()))
        .bind(&new.from_address)
        .bind(&new.from_name)
        .bind(sealed.as_ref().map(|s| s.key_version as i32))
        .bind(sealed.as_ref().map(|s| s.wrapped_dek.as_slice()))
        .bind(sealed.as_ref().map(|s| s.ciphertext.as_slice()))
        .execute(&mut **tx)
        .await
        .map_err(db_err)?;
    let about = serde_json::json!({ "host": new.server.host, "port": new.server.port });
    audit(tx, audit_entry(scope, "instance.mail.set", about)).await
}

/// Forgets the account set in the app.
pub async fn clear(tx: &mut Tx, scope: Scope) -> Result<(), Error> {
    sqlx::query("SELECT clear_instance_mail()")
        .execute(&mut **tx)
        .await
        .map_err(db_err)?;
    audit(
        tx,
        audit_entry(scope, "instance.mail.removed", serde_json::json!({})),
    )
    .await
}
