//! The caller's profile, agent and workspaces (RLS-scoped).

use bragnan_core::Error;
use bragnan_db::{Db, Scope, db_err};
use serde::Serialize;
use uuid::Uuid;

use crate::validate;

#[derive(Debug, Clone, Serialize)]
pub struct Me {
    pub user: UserProfile,
    pub agent: Option<AgentInfo>,
    pub workspaces: Vec<WorkspaceInfo>,
}

#[derive(Debug, Clone, Serialize, sqlx::FromRow)]
pub struct UserProfile {
    pub id: Uuid,
    pub email: String,
    pub display_name: String,
    pub locale: String,
    pub theme: String,
    pub timezone: String,
    pub is_instance_admin: bool,
    pub mfa_enabled: bool,
    pub onboarding_done: bool,
}

#[derive(Debug, Clone, Serialize, sqlx::FromRow)]
pub struct AgentInfo {
    pub id: Uuid,
    pub name: String,
}

#[derive(Debug, Clone, Serialize, sqlx::FromRow)]
pub struct WorkspaceInfo {
    pub id: Uuid,
    pub kind: String,
    pub name: String,
    pub role: String,
}

pub async fn me(db: &Db, scope: Scope) -> Result<Me, Error> {
    let mut tx = db.scoped(scope).await?;
    let user = sqlx::query_as::<_, UserProfile>(
        "SELECT id, email::text AS email, display_name, locale, theme, timezone, is_instance_admin,
                EXISTS (SELECT 1 FROM user_totp t WHERE t.id = users.id AND t.confirmed_at IS NOT NULL) AS mfa_enabled,
                onboarding_done_at IS NOT NULL AS onboarding_done
         FROM users WHERE id = app_user()",
    )
    .fetch_one(&mut *tx)
    .await
    .map_err(db_err)?;
    let agent =
        sqlx::query_as::<_, AgentInfo>("SELECT id, name FROM agents WHERE owner_user_id = app_user()")
            .fetch_optional(&mut *tx)
            .await
            .map_err(db_err)?;
    let workspaces = sqlx::query_as::<_, WorkspaceInfo>(
        "SELECT w.id, w.kind::text AS kind, w.name, m.role::text AS role
         FROM workspaces w JOIN memberships m ON m.workspace_id = w.id AND m.user_id = app_user()
         ORDER BY (w.kind = 'personal') DESC, w.name",
    )
    .fetch_all(&mut *tx)
    .await
    .map_err(db_err)?;
    tx.commit().await.map_err(db_err)?;
    Ok(Me {
        user,
        agent,
        workspaces,
    })
}

#[derive(Debug, Clone, Default)]
pub struct ProfileUpdate {
    pub display_name: Option<String>,
    pub locale: Option<String>,
    pub theme: Option<String>,
    pub timezone: Option<String>,
    pub agent_name: Option<String>,
    pub onboarding_done: Option<bool>,
}

pub async fn update(db: &Db, scope: Scope, u: ProfileUpdate) -> Result<Me, Error> {
    let display_name = u
        .display_name
        .as_deref()
        .map(validate::display_name)
        .transpose()?;
    let locale = u.locale.as_deref().map(validate::locale).transpose()?;
    let theme = u.theme.as_deref().map(validate::theme).transpose()?;
    let timezone = u.timezone.as_deref().map(validate::timezone).transpose()?;
    let agent_name = u.agent_name.as_deref().map(validate::agent_name).transpose()?;

    let mut tx = db.scoped(scope).await?;
    sqlx::query(
        "UPDATE users SET display_name = coalesce($1, display_name), locale = coalesce($2, locale),
                theme = coalesce($3, theme), timezone = coalesce($4, timezone),
                onboarding_done_at = CASE WHEN $5::bool IS NULL THEN onboarding_done_at
                                          WHEN $5 THEN coalesce(onboarding_done_at, now()) ELSE NULL END,
                updated_at = now()
         WHERE id = app_user()",
    )
    .bind(display_name)
    .bind(locale)
    .bind(theme)
    .bind(timezone)
    .bind(u.onboarding_done)
    .execute(&mut *tx)
    .await
    .map_err(db_err)?;
    if let Some(name) = agent_name {
        sqlx::query("UPDATE agents SET name = $1, updated_at = now() WHERE owner_user_id = app_user()")
            .bind(name)
            .execute(&mut *tx)
            .await
            .map_err(db_err)?;
    }
    tx.commit().await.map_err(db_err)?;
    me(db, scope).await
}
