//! Where the settings are kept: one row per value, secrets sealed. Read through the system path;
//! written by a function of the database that refuses anyone but administrators.

use std::collections::HashMap;

use bragnan_core::error::Error;
use bragnan_db::{AuditEntry, Scope, Tx, audit, db_err};
use bragnan_vault::{Envelope, crypto::Sealed};
use sqlx::PgPool;
use time::OffsetDateTime;
use uuid::Uuid;
use zeroize::Zeroizing;

use crate::catalog::{Kind, Unit, unit};

/// Envelope-encryption purpose of the sealed values.
pub const PURPOSE: &str = "instance.option";

/// The values of a unit, by field name.
pub type Values = HashMap<&'static str, Zeroizing<String>>;

/// What was saved, opened. Secrets in it never leave the process.
#[derive(Default, Clone)]
pub struct Stored {
    units: HashMap<&'static str, (Values, OffsetDateTime)>,
}

impl std::fmt::Debug for Stored {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_list().entries(self.units.keys()).finish()
    }
}

impl Stored {
    pub fn has(&self, unit: &str) -> bool {
        self.units.contains_key(unit)
    }

    pub fn value(&self, unit: &str, field: &str) -> Option<&str> {
        self.units.get(unit)?.0.get(field).map(|v| v.as_str())
    }

    pub fn updated_at(&self, unit: &str) -> Option<OffsetDateTime> {
        self.units.get(unit).map(|u| u.1)
    }

    /// The same settings with another value for one unit (`None`: not set any more), to check a
    /// change before it is saved.
    pub fn with(&self, unit: &'static Unit, values: Option<Values>) -> Stored {
        let mut next = self.clone();
        match values.filter(|v| !v.is_empty()) {
            Some(v) => next.units.insert(unit.id, (v, OffsetDateTime::now_utc())),
            None => next.units.remove(unit.id),
        };
        next
    }
}

#[derive(sqlx::FromRow)]
struct Row {
    id: Uuid,
    tenant_id: Uuid,
    unit: String,
    name: String,
    value: Option<String>,
    key_version: Option<i32>,
    wrapped_dek: Option<Vec<u8>>,
    ciphertext: Option<Vec<u8>>,
    updated_at: OffsetDateTime,
}

/// Reads every saved setting. One this version does not know (after going back to an older one) is
/// left alone, and one that cannot be opened is left out with its unit, and said in the log.
pub async fn load(pool: &PgPool, env: &Envelope) -> Result<Stored, Error> {
    let rows: Vec<Row> = sqlx::query_as(
        "SELECT id, tenant_id, unit, name, value, key_version, wrapped_dek, ciphertext, updated_at
           FROM instance_options ORDER BY unit, name",
    )
    .fetch_all(pool)
    .await
    .map_err(db_err)?;
    let mut stored = Stored::default();
    let mut broken = Vec::new();
    for r in rows {
        let Some((u, f)) = unit(&r.unit).and_then(|u| Some((u, u.field(&r.name)?))) else {
            continue;
        };
        let value = match (r.value, r.key_version, r.wrapped_dek, r.ciphertext) {
            (Some(v), ..) => Zeroizing::new(v),
            (None, Some(version), Some(wrapped_dek), Some(ciphertext)) => {
                let sealed = Sealed {
                    key_version: version as u32,
                    wrapped_dek,
                    ciphertext,
                };
                let opened = env
                    .open(r.tenant_id, r.id, PURPOSE, &sealed)
                    .ok()
                    .and_then(|b| String::from_utf8(b.to_vec()).ok());
                match opened {
                    Some(v) => Zeroizing::new(v),
                    None => {
                        tracing::error!(setting = u.id, "a saved setting cannot be opened and is left out");
                        broken.push(u.id);
                        continue;
                    }
                }
            }
            _ => continue,
        };
        let unit = stored
            .units
            .entry(u.id)
            .or_insert_with(|| (Values::new(), r.updated_at));
        unit.0.insert(f.name, value);
    }
    for id in broken {
        stored.units.remove(id);
    }
    Ok(stored)
}

/// Replaces the values of a unit, its secrets sealed. The database refuses anyone but
/// administrators, and tells the other processes once the transaction commits.
pub async fn save(
    tx: &mut Tx,
    env: &Envelope,
    scope: Scope,
    unit: &'static Unit,
    values: &Values,
) -> Result<(), Error> {
    let (mut ids, mut names, mut plain) = (Vec::new(), Vec::new(), Vec::new());
    let (mut versions, mut wrapped, mut sealed) = (Vec::new(), Vec::new(), Vec::new());
    for f in unit.fields {
        let Some(value) = values.get(f.name) else {
            continue;
        };
        let id = Uuid::now_v7();
        ids.push(id);
        names.push(f.name);
        if f.kind == Kind::Secret {
            let s = env.seal(Uuid::nil(), id, PURPOSE, value.as_bytes())?;
            plain.push(None);
            versions.push(Some(s.key_version as i32));
            wrapped.push(Some(s.wrapped_dek));
            sealed.push(Some(s.ciphertext));
        } else {
            plain.push(Some(value.as_str()));
            versions.push(None);
            wrapped.push(None);
            sealed.push(None);
        }
    }
    sqlx::query("SELECT set_instance_options($1, $2, $3, $4, $5, $6, $7)")
        .bind(unit.id)
        .bind(&ids)
        .bind(&names)
        .bind(&plain)
        .bind(&versions)
        .bind(&wrapped)
        .bind(&sealed)
        .execute(&mut **tx)
        .await
        .map_err(db_err)?;
    // Names only: an address of the local network or a client ID is nobody else's business.
    let about = serde_json::json!({ "setting": unit.id, "fields": names });
    record(tx, scope, "instance.settings.set", about).await
}

/// Forgets a unit: its default applies again.
pub async fn clear(tx: &mut Tx, scope: Scope, unit: &'static Unit) -> Result<(), Error> {
    sqlx::query("SELECT set_instance_options($1, '{}', '{}', '{}', '{}', '{}', '{}')")
        .bind(unit.id)
        .execute(&mut **tx)
        .await
        .map_err(db_err)?;
    let about = serde_json::json!({ "setting": unit.id });
    record(tx, scope, "instance.settings.cleared", about).await
}

async fn record(
    tx: &mut Tx,
    scope: Scope,
    action: &'static str,
    metadata: serde_json::Value,
) -> Result<(), Error> {
    audit(
        tx,
        AuditEntry {
            tenant_id: Some(scope.tenant_id),
            actor_type: "user",
            actor_id: Some(scope.user_id),
            target_type: Some("instance_options"),
            metadata,
            ..AuditEntry::new(action, "success")
        },
    )
    .await
}
