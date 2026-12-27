//! The accounts of the instance and its audit log (ADR-0073), for those whose role has the `people`
//! and `audit` capabilities (ADR-0096).
//!
//! They see who has an account, its role and whether it can sign in, deactivate and reactivate it,
//! and read what happened; never what a person keeps (memory, files, vault, mail, chats). Both go
//! through `SECURITY DEFINER` functions and a policy that ask `app_can()` in the database.

use bragnan_core::Error;
use bragnan_core::access::Capability;
use bragnan_db::{AuditEntry, Scope, Tx, audit, db_err, sqlx};
use serde::Serialize;
use serde_json::{Map, Value};
use time::OffsetDateTime;
use uuid::Uuid;

#[derive(Debug, Clone, Serialize, sqlx::FromRow, utoipa::ToSchema)]
pub struct Account {
    pub id: Uuid,
    pub email: String,
    pub display_name: String,
    /// One of `listRoles`.
    pub role_id: Uuid,
    /// When it was deactivated; none while it can sign in.
    #[serde(with = "time::serde::rfc3339::option")]
    pub disabled_at: Option<OffsetDateTime>,
    #[serde(with = "time::serde::rfc3339")]
    pub created_at: OffsetDateTime,
    #[serde(with = "time::serde::rfc3339::option")]
    pub last_seen_at: Option<OffsetDateTime>,
    /// The person asking may change it: not their own account, nor one that may do more than them.
    pub changeable: bool,
}

pub async fn list(tx: &mut Tx) -> Result<Vec<Account>, Error> {
    sqlx::query_as::<_, Account>("SELECT * FROM admin_list_users()")
        .fetch_all(&mut **tx)
        .await
        .map_err(db_err)
}

/// Deactivates an account (sign-in refused, sessions, API tokens and share links revoked, data
/// kept) or reactivates it. Returns the account as it is now. `via` says in the audit log what did it for the person whose
/// scope this is: a company directory.
pub async fn set_active(
    tx: &mut Tx,
    scope: Scope,
    user: Uuid,
    active: bool,
    via: Option<&'static str>,
) -> Result<Account, Error> {
    let revoked: i32 = sqlx::query_scalar("SELECT admin_set_user_active($1, $2)")
        .bind(user)
        .bind(active)
        .fetch_one(&mut **tx)
        .await
        .map_err(crate::roles::refused)?;
    audit(
        tx,
        AuditEntry {
            tenant_id: Some(scope.tenant_id),
            actor_type: "user",
            actor_id: Some(scope.user_id),
            target_type: Some("user"),
            target_id: Some(user.to_string()),
            metadata: match via {
                Some(via) => serde_json::json!({ "revoked": revoked, "via": via }),
                None => serde_json::json!({ "revoked": revoked }),
            },
            ..AuditEntry::new(
                if active {
                    "admin.user.reactivated"
                } else {
                    "admin.user.deactivated"
                },
                "success",
            )
        },
    )
    .await?;
    get(tx, user).await
}

/// One account, as [`list`] shows it.
pub async fn get(tx: &mut Tx, user: Uuid) -> Result<Account, Error> {
    list(tx)
        .await?
        .into_iter()
        .find(|a| a.id == user)
        .ok_or_else(Error::not_found)
}

// ── Audit log ───────────────────────────────────────────────────────────────

#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
pub struct AuditRecord {
    pub id: i64,
    #[serde(with = "time::serde::rfc3339")]
    pub at: OffsetDateTime,
    /// `user`, `agent`, `system`, `anonymous` or `plugin`.
    pub actor_type: String,
    pub actor_id: Option<Uuid>,
    pub actor_name: Option<String>,
    pub action: String,
    pub target_type: Option<String>,
    pub target_id: Option<String>,
    /// What the entry is about, by name, when that name is not private: an account, a shared
    /// space, a knowledge base document, the space of an invitation.
    pub target_name: Option<String>,
    /// The account an entry concerns besides its target (a member whose role changed).
    pub subject_name: Option<String>,
    /// `success`, `failure` or `denied`.
    pub outcome: String,
    pub ip: Option<String>,
    /// Details that say how, never what a person wrote or keeps (see [`DETAIL_KEYS`]).
    #[schema(value_type = Object)]
    pub details: Value,
}

#[derive(sqlx::FromRow)]
struct Row {
    id: i64,
    created_at: OffsetDateTime,
    actor_type: String,
    actor_id: Option<Uuid>,
    actor_name: Option<String>,
    action: String,
    target_type: Option<String>,
    target_id: Option<String>,
    target_name: Option<String>,
    subject_name: Option<String>,
    outcome: String,
    ip: Option<String>,
    metadata: Value,
}

/// The details of an entry an administrator may read: how something was done (a kind, a channel,
/// a count, a version), never a summary, a name or text a person wrote. Anything else is left out.
pub const DETAIL_KEYS: &[&str] = &[
    "access",
    "algorithm",
    "app_builds",
    "app_id",
    "auth",
    "browser",
    "channel",
    "code_on_performance",
    "count",
    "days",
    "format",
    "from",
    "gained",
    "internet",
    "kind",
    "lost",
    "mode",
    "outcome",
    "provider",
    "python_apps",
    "reason",
    "retention_days",
    "revocation",
    "revoked",
    "role",
    "signed",
    "status",
    "synced",
    "trusted",
    "version",
    "via",
    "workshop",
];

/// Keeps the allowed details, and only plain values (no nested objects or lists).
pub fn details(metadata: &Value) -> Value {
    let mut out = Map::new();
    if let Value::Object(m) = metadata {
        for (k, v) in m {
            if DETAIL_KEYS.contains(&k.as_str())
                && matches!(v, Value::String(_) | Value::Number(_) | Value::Bool(_))
            {
                out.insert(k.clone(), v.clone());
            }
        }
    }
    Value::Object(out)
}

#[derive(Debug, Clone, Default)]
pub struct AuditFilter {
    /// The whole action, or its start up to a dot (`auth` matches `auth.login`).
    pub action: Option<String>,
    pub actor_id: Option<Uuid>,
    pub outcome: Option<String>,
    pub since: Option<OffsetDateTime>,
    pub until: Option<OffsetDateTime>,
    /// Entries older than this id (the previous page's `next`).
    pub before: Option<i64>,
    pub limit: i64,
}

#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
pub struct AuditPage {
    pub entries: Vec<AuditRecord>,
    /// Pass as `before` for the next page; none at the end.
    pub next: Option<i64>,
}

/// A page of the tenant's audit log, newest first (`audit` capability).
pub async fn audit_page(tx: &mut Tx, f: &AuditFilter) -> Result<AuditPage, Error> {
    if !bragnan_db::can(tx, Capability::Audit).await? {
        return Err(Capability::Audit.refusal());
    }
    if let Some(o) = &f.outcome
        && !matches!(o.as_str(), "success" | "failure" | "denied")
    {
        return Err(Error::field("outcome", "invalid"));
    }
    let action = f
        .action
        .as_deref()
        .map(str::trim)
        .filter(|a| !a.is_empty())
        .map(|a| a.chars().take(100).collect::<String>());
    if action.as_deref().is_some_and(|a| {
        !a.chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_'))
    }) {
        return Err(Error::field("action", "invalid"));
    }
    let limit = f.limit.clamp(1, 200);
    let rows: Vec<Row> = sqlx::query_as(
        "SELECT a.id, a.created_at, a.actor_type, a.actor_id,
                (SELECT u.display_name FROM users u WHERE u.id = a.actor_id) AS actor_name,
                a.action, a.target_type, a.target_id,
                admin_audit_target_name(a.target_type, a.target_id) AS target_name,
                admin_audit_target_name('user', a.metadata->>'user_id') AS subject_name,
                a.outcome, host(a.ip) AS ip, a.metadata
         FROM audit_log a
         WHERE a.tenant_id = app_tenant()
           AND ($1::text IS NULL OR a.action = $1 OR a.action LIKE $1 || '.%')
           AND ($2::uuid IS NULL OR a.actor_id = $2)
           AND ($3::text IS NULL OR a.outcome = $3)
           AND ($4::timestamptz IS NULL OR a.created_at >= $4)
           AND ($5::timestamptz IS NULL OR a.created_at < $5)
           AND ($6::bigint IS NULL OR a.id < $6)
         ORDER BY a.id DESC LIMIT $7",
    )
    .bind(&action)
    .bind(f.actor_id)
    .bind(&f.outcome)
    .bind(f.since)
    .bind(f.until)
    .bind(f.before)
    .bind(limit + 1)
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)?;
    let more = rows.len() as i64 > limit;
    let entries: Vec<AuditRecord> = rows
        .into_iter()
        .take(limit as usize)
        .map(|r| AuditRecord {
            id: r.id,
            at: r.created_at,
            actor_type: r.actor_type,
            actor_id: r.actor_id,
            actor_name: r.actor_name,
            action: r.action,
            target_type: r.target_type,
            target_id: r.target_id,
            target_name: r.target_name,
            subject_name: r.subject_name,
            outcome: r.outcome,
            ip: r.ip,
            details: details(&r.metadata),
        })
        .collect();
    let next = if more { entries.last().map(|e| e.id) } else { None };
    Ok(AuditPage { entries, next })
}

/// The actions present in the log, for the filter (`audit` capability).
pub async fn audit_actions(tx: &mut Tx) -> Result<Vec<String>, Error> {
    sqlx::query_scalar(
        "SELECT DISTINCT action FROM audit_log WHERE tenant_id = app_tenant() AND app_can('audit')
         ORDER BY action LIMIT 500",
    )
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn details_keep_how_never_what() {
        let m = serde_json::json!({
            "kind": "web", "count": 3, "summary": "Booked a table at Chez Anna",
            "name": "my secret skill", "sites": ["a.example"], "via": { "nested": true }
        });
        assert_eq!(details(&m), serde_json::json!({ "kind": "web", "count": 3 }));
        assert_eq!(details(&Value::Null), serde_json::json!({}));
    }
}
