//! Shared workspaces (family, team). Personal workspaces are created with the user.

use bragnan_core::Error;
use bragnan_db::{AuditEntry, Db, Scope, audit, db_err};
use uuid::Uuid;

use crate::validate;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SharedKind {
    Family,
    Team,
}

pub async fn create_shared(db: &Db, scope: Scope, kind: SharedKind, name: &str) -> Result<Uuid, Error> {
    let name = validate::workspace_name(name)?;
    let id = bragnan_core::ids::new_id();
    let kind_str = match kind {
        SharedKind::Family => "family",
        SharedKind::Team => "team",
    };
    let mut tx = db.scoped(scope).await?;
    sqlx::query("SELECT create_shared_workspace($1, $2::workspace_kind, $3)")
        .bind(id)
        .bind(kind_str)
        .bind(&name)
        .execute(&mut *tx)
        .await
        .map_err(db_err)?;
    audit(
        &mut tx,
        AuditEntry {
            tenant_id: Some(scope.tenant_id),
            actor_type: "user",
            actor_id: Some(scope.user_id),
            target_type: Some("workspace"),
            target_id: Some(id.to_string()),
            metadata: serde_json::json!({ "kind": kind_str }),
            ..AuditEntry::new("workspace.create", "success")
        },
    )
    .await?;
    tx.commit().await.map_err(db_err)?;
    Ok(id)
}
