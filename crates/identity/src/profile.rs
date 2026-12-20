//! The caller's profile, agent and workspaces (RLS-scoped).

use bragnan_core::Error;
use bragnan_db::{Db, Scope, Tx, db_err, sqlx};
use serde::Serialize;
use time::OffsetDateTime;
use uuid::Uuid;

use crate::avatar::Avatar;
use crate::preferences::{Preferences, PreferencesUpdate};
use crate::roles::MyRole;
use crate::validate;
use crate::workspace::{Icon, PERSONAL_NAME};

#[derive(Debug, Clone, Serialize)]
pub struct Me {
    pub user: UserProfile,
    pub role: MyRole,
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
    pub mfa_enabled: bool,
    /// `false` for an account made by the sign-in provider that has not chosen a password yet.
    pub has_password: bool,
    pub onboarding_done: bool,
    #[sqlx(json)]
    pub preferences: Preferences,
    #[serde(skip)]
    pub avatar_drawn: Option<String>,
    #[serde(skip)]
    pub picture_at: Option<OffsetDateTime>,
}

impl UserProfile {
    pub fn avatar(&self) -> Avatar {
        Avatar::new(self.id, self.avatar_drawn.clone(), self.picture_at)
    }
}

#[derive(Debug, Clone, Serialize, sqlx::FromRow)]
pub struct AgentInfo {
    pub id: Uuid,
}

#[derive(Debug, Clone, Serialize, sqlx::FromRow)]
pub struct WorkspaceInfo {
    pub id: Uuid,
    pub kind: String,
    pub name: String,
    pub role: String,
    /// A personal workspace that still has the name it was created with.
    pub default_name: bool,
    #[serde(skip)]
    pub icon: Option<String>,
    #[serde(skip)]
    pub icon_color: Option<String>,
    #[serde(skip)]
    pub picture_at: Option<OffsetDateTime>,
}

impl WorkspaceInfo {
    pub fn icon(&self) -> Icon {
        Icon::new(
            self.id,
            self.icon.clone(),
            self.icon_color.clone(),
            self.picture_at,
        )
    }
}

pub async fn me(db: &Db, scope: Scope) -> Result<Me, Error> {
    let mut tx = db.scoped(scope).await?;
    let user = sqlx::query_as::<_, UserProfile>(
        "SELECT id, email::text AS email, display_name, locale, theme, timezone,
                EXISTS (SELECT 1 FROM user_totp t WHERE t.id = users.id AND t.confirmed_at IS NOT NULL) AS mfa_enabled,
                password_hash IS NOT NULL AS has_password,
                onboarding_done_at IS NOT NULL AS onboarding_done, preferences, avatar_drawn,
                (SELECT p.updated_at FROM user_pictures p WHERE p.user_id = users.id) AS picture_at
         FROM users WHERE id = app_user()",
    )
    .fetch_one(&mut *tx)
    .await
    .map_err(db_err)?;
    let agent = sqlx::query_as::<_, AgentInfo>("SELECT id FROM agents WHERE owner_user_id = app_user()")
        .fetch_optional(&mut *tx)
        .await
        .map_err(db_err)?;
    let workspaces = sqlx::query_as::<_, WorkspaceInfo>(
        "SELECT w.id, w.kind::text AS kind, w.name, m.role::text AS role,
                (w.kind = 'personal' AND w.name = $1) AS default_name, w.icon, w.icon_color,
                p.updated_at AS picture_at
         FROM workspaces w JOIN memberships m ON m.workspace_id = w.id AND m.user_id = app_user()
         LEFT JOIN workspace_pictures p ON p.workspace_id = w.id
         ORDER BY (w.kind = 'personal') DESC, w.name",
    )
    .bind(PERSONAL_NAME)
    .fetch_all(&mut *tx)
    .await
    .map_err(db_err)?;
    let role = crate::roles::mine(&mut tx).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(Me {
        user,
        role,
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
    pub onboarding_done: Option<bool>,
    pub preferences: Option<PreferencesUpdate>,
}

/// How the signed-in person likes the app to show things.
pub async fn preferences(tx: &mut Tx) -> Result<Preferences, Error> {
    let kept: sqlx::types::Json<Preferences> =
        sqlx::query_scalar("SELECT preferences FROM users WHERE id = app_user()")
            .fetch_one(&mut **tx)
            .await
            .map_err(db_err)?;
    Ok(kept.0)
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
    u.preferences.as_ref().map(PreferencesUpdate::check).transpose()?;

    let mut tx = db.scoped(scope).await?;
    sqlx::query(
        "UPDATE users SET display_name = coalesce($1, display_name), locale = coalesce($2, locale),
                theme = coalesce($3, theme), timezone = coalesce($4, timezone),
                onboarding_done_at = CASE WHEN $5::bool IS NULL THEN onboarding_done_at
                                          WHEN $5 THEN coalesce(onboarding_done_at, now()) ELSE NULL END,
                preferences = preferences || coalesce($6, '{}'::jsonb),
                updated_at = now()
         WHERE id = app_user()",
    )
    .bind(display_name)
    .bind(locale)
    .bind(theme)
    .bind(timezone)
    .bind(u.onboarding_done)
    .bind(u.preferences.map(sqlx::types::Json))
    .execute(&mut *tx)
    .await
    .map_err(db_err)?;
    tx.commit().await.map_err(db_err)?;
    me(db, scope).await
}
