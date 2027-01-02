//! The caller's profile, agent and workspaces (RLS-scoped).

use bragnan_core::{Error, features};
use bragnan_db::{Db, Scope, Tx, db_err, sqlx};
use serde::Serialize;
use time::OffsetDateTime;
use uuid::Uuid;

use crate::avatar::Avatar;
use crate::home_layouts::{self, HomeLayout};
use crate::name::PersonName;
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
    /// The arrangements of the home screen they made.
    pub layouts: Vec<HomeLayout>,
}

#[derive(Debug, Clone, Serialize, sqlx::FromRow)]
pub struct UserProfile {
    pub id: Uuid,
    pub email: String,
    /// The whole name, kept in step by the database.
    pub display_name: String,
    pub first_name: String,
    /// Empty when they gave none.
    pub last_name: String,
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

/// Whether they can open this page: it is theirs, or shown to them.
async fn page_there(tx: &mut Tx, id: &str) -> Result<bool, Error> {
    let Ok(id) = Uuid::parse_str(id) else {
        return Ok(false);
    };
    sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM pages WHERE id = $1)")
        .bind(id)
        .fetch_one(&mut **tx)
        .await
        .map_err(db_err)
}

pub async fn me(db: &Db, scope: Scope) -> Result<Me, Error> {
    let mut tx = db.scoped(scope).await?;
    let mut user = sqlx::query_as::<_, UserProfile>(
        "SELECT id, email::text AS email, display_name, first_name, last_name, locale, theme, timezone,
                EXISTS (SELECT 1 FROM user_totp t WHERE t.id = users.id AND t.confirmed_at IS NOT NULL) AS mfa_enabled,
                password_hash IS NOT NULL AS has_password,
                onboarding_done_at IS NOT NULL AS onboarding_done, preferences, avatar_drawn,
                (SELECT p.updated_at FROM user_pictures p WHERE p.user_id = users.id) AS picture_at
         FROM users WHERE id = app_user()",
    )
    .fetch_one(&mut *tx)
    .await
    .map_err(db_err)?;
    user.preferences = std::mem::take(&mut user.preferences).settled();
    // The page that opened first is gone: the home screen is back by itself.
    let first = &mut user.preferences.first_page;
    if !first.is_empty() && !page_there(&mut tx, first).await? {
        first.clear();
    }
    let agent = sqlx::query_as::<_, AgentInfo>("SELECT id FROM agents WHERE owner_user_id = app_user()")
        .fetch_optional(&mut *tx)
        .await
        .map_err(db_err)?;
    let workspaces = workspaces(&mut tx, None, None).await?;
    let role = crate::roles::mine(&mut tx).await?;
    let layouts = home_layouts::list(&mut tx).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(Me {
        layouts,
        user,
        role,
        agent,
        workspaces,
    })
}

/// The workspaces of the caller, the personal one first: all of them, or the first `limit` with `q` in their name.
async fn workspaces(tx: &mut Tx, q: Option<&str>, limit: Option<i64>) -> Result<Vec<WorkspaceInfo>, Error> {
    sqlx::query_as::<_, WorkspaceInfo>(
        "SELECT w.id, w.kind::text AS kind, w.name, m.role::text AS role,
                (w.kind = 'personal' AND w.name = $1) AS default_name, w.icon, w.icon_color,
                p.updated_at AS picture_at
         FROM workspaces w JOIN memberships m ON m.workspace_id = w.id AND m.user_id = app_user()
         LEFT JOIN workspace_pictures p ON p.workspace_id = w.id
         WHERE $2::text IS NULL OR strpos(lower(w.name), lower($2)) > 0
         ORDER BY (w.kind = 'personal') DESC, w.name LIMIT $3",
    )
    .bind(PERSONAL_NAME)
    .bind(q)
    .bind(limit)
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)
}

/// The workspaces of the caller whose name holds `q`, for a list that is searched as they type: `limit` at most.
pub async fn find_workspaces(
    db: &Db,
    scope: Scope,
    q: &str,
    limit: i64,
) -> Result<Vec<WorkspaceInfo>, Error> {
    let mut tx = db.scoped(scope).await?;
    let q = q.trim();
    let found = workspaces(&mut tx, (!q.is_empty()).then_some(q), Some(limit)).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(found)
}

#[derive(Debug, Clone, Default)]
pub struct ProfileUpdate {
    pub first_name: Option<String>,
    pub last_name: Option<String>,
    /// The whole name, from a client that does not know the two others.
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
    Ok(kept.0.settled())
}

/// Puts the screens of a feature back in the person's own menus (ADR-0238).
pub async fn show_feature(tx: &mut Tx, id: &str) -> Result<(), Error> {
    sqlx::query(
        "UPDATE users SET preferences = preferences || jsonb_build_object(
                'hidden_features', coalesce(preferences->'hidden_features', '[]') - $1::text,
                'shown_features', (coalesce(preferences->'shown_features', '[]') - $1::text) || to_jsonb($1::text))
          WHERE id = app_user()",
    )
    .bind(id)
    .execute(&mut **tx)
    .await
    .map_err(db_err)?;
    Ok(())
}

pub async fn update(db: &Db, scope: Scope, mut u: ProfileUpdate) -> Result<Me, Error> {
    let whole = u.display_name.as_deref().map(PersonName::split).transpose()?;
    let given = |one: Option<&str>, check: fn(&str) -> Result<String, Error>, of: fn(&PersonName) -> &str| {
        Ok::<_, Error>(match one {
            Some(one) => Some(check(one)?),
            None => whole.as_ref().map(|w| of(w).to_owned()),
        })
    };
    let first_name = given(u.first_name.as_deref(), validate::first_name, PersonName::first)?;
    let last_name = given(u.last_name.as_deref(), validate::last_name, PersonName::last)?;
    let locale = u.locale.as_deref().map(validate::locale).transpose()?;
    let theme = u.theme.as_deref().map(validate::theme).transpose()?;
    let timezone = u.timezone.as_deref().map(validate::timezone).transpose()?;
    u.preferences.as_ref().map(PreferencesUpdate::check).transpose()?;

    if let Some(p) = &mut u.preferences {
        p.shown_features = p.hidden_features.as_deref().map(features::shown);
    }
    let mut tx = db.scoped(scope).await?;
    if let Some(p) = &u.preferences {
        home_layouts::chosen(&mut tx, "layout", p.layout.as_deref()).await?;
        home_layouts::chosen(&mut tx, "layout_phone", p.layout_phone.as_deref()).await?;
        if let Some(page) = p.first_page.as_deref().filter(|page| !page.is_empty())
            && !page_there(&mut tx, page).await?
        {
            return Err(Error::field("first_page", "invalid"));
        }
    }
    sqlx::query(
        r#"UPDATE users SET first_name = coalesce($1, first_name), last_name = coalesce($7, last_name),
                locale = coalesce($2, locale),
                theme = coalesce($3, theme), timezone = coalesce($4::text, timezone),
                onboarding_done_at = CASE WHEN $5::bool IS NULL THEN onboarding_done_at
                                          WHEN $5 THEN coalesce(onboarding_done_at, now()) ELSE NULL END,
                preferences = preferences || coalesce($6, '{}'::jsonb)
                    || CASE WHEN $4::text IS NULL THEN '{}'::jsonb ELSE '{"timezone_guessed": false}'::jsonb END,
                updated_at = now()
         WHERE id = app_user()"#,
    )
    .bind(first_name)
    .bind(locale)
    .bind(theme)
    .bind(timezone)
    .bind(u.onboarding_done)
    .bind(u.preferences.map(sqlx::types::Json))
    .bind(last_name)
    .execute(&mut *tx)
    .await
    .map_err(db_err)?;
    tx.commit().await.map_err(db_err)?;
    me(db, scope).await
}
