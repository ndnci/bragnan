//! Model profiles and routes (P-004, ADR-0010).
//!
//! A profile (economical, balanced, performance, local-private) is an ordered list of models: the
//! first is used, the next ones are explicit fallbacks tried only when the previous one fails before
//! answering. Fallbacks are never implicit: without routes the default provider is the only choice.
//! The local-private profile only ever uses local models (on this machine or the local network);
//! when none is available the request fails instead of leaving the user's infrastructure.
//!
//! Precedence: the user's profile, else the workspace's, else `balanced`. Routes: the user's own for
//! that profile, else the workspace's, else the default provider. When that provider is the one the
//! instance's host supplies (ADR-0050), it brings a model for each profile and a light model.

use bragnan_core::error::{Error, ErrorKind};
use bragnan_core::ids::new_id;
use bragnan_db::{Scope, Tx, db_err, sqlx};
use bragnan_providers::{ModelUse, ProviderKind};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::providers::{self, ProviderRow};

pub const MAX_ROUTE_MODELS: usize = 5;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Profile {
    Economical,
    Balanced,
    Performance,
    LocalPrivate,
}

impl Profile {
    pub const ALL: [Profile; 4] = [
        Profile::Economical,
        Profile::Balanced,
        Profile::Performance,
        Profile::LocalPrivate,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Profile::Economical => "economical",
            Profile::Balanced => "balanced",
            Profile::Performance => "performance",
            Profile::LocalPrivate => "local_private",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|p| p.as_str() == s)
    }
}

/// Runs on this machine or the local network: an Ollama-type provider, or a server an
/// administrator explicitly allowed on a private address.
pub fn is_local(row: &ProviderRow) -> bool {
    // The provider of the instance's host is somebody else's service, whatever its address.
    !row.managed && (ProviderKind::parse(&row.kind).is_some_and(ProviderKind::is_local) || row.allow_private)
}

#[derive(Debug, Clone, Serialize, sqlx::FromRow)]
pub struct Route {
    pub id: Uuid,
    pub user_id: Option<Uuid>,
    pub workspace_id: Option<Uuid>,
    pub profile: String,
    pub position: i16,
    pub provider_id: Uuid,
    pub model: String,
    /// The profile's optional light model (simple, read-only requests).
    pub light: bool,
}

const ROUTE_COLUMNS: &str =
    "id, user_id, workspace_id, profile::text AS profile, position, provider_id, model, light";

pub async fn list_routes(tx: &mut Tx) -> Result<Vec<Route>, Error> {
    sqlx::query_as::<_, Route>(sqlx::AssertSqlSafe(format!(
        "SELECT {ROUTE_COLUMNS} FROM model_routes ORDER BY workspace_id NULLS FIRST, profile, light, position"
    )))
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RouteOwner {
    User,
    Workspace(Uuid),
}

/// The rules of every ordered list of models: not too long, real names, none twice.
pub(crate) fn check_list(models: &[(Uuid, String)]) -> Result<(), Error> {
    if models.len() > MAX_ROUTE_MODELS {
        return Err(Error::field("models", "too_many"));
    }
    for (i, (provider_id, model)) in models.iter().enumerate() {
        let model = model.trim();
        if model.is_empty() || model.chars().count() > 200 {
            return Err(Error::field("models", "invalid_model"));
        }
        if models[..i]
            .iter()
            .any(|(p, m)| p == provider_id && m.trim() == model)
        {
            return Err(Error::field("models", "duplicate"));
        }
    }
    Ok(())
}

/// Everyone chooses their own models; a space's are chosen by its owners and admins.
pub(crate) async fn may_choose_for(tx: &mut Tx, owner: RouteOwner) -> Result<(), Error> {
    let RouteOwner::Workspace(ws) = owner else {
        return Ok(());
    };
    let role: Option<String> = sqlx::query_scalar("SELECT app_workspace_role($1)::text")
        .bind(ws)
        .fetch_one(&mut **tx)
        .await
        .map_err(db_err)?;
    if matches!(role.as_deref(), Some("owner" | "admin")) {
        return Ok(());
    }
    Err(Error::new(
        ErrorKind::Forbidden,
        "Only the workspace's owners and admins can choose its models.",
    ))
}

/// Replaces the ordered models of `profile`, and its optional light model, for the user or a
/// workspace (workspace owners and admins only, enforced by RLS).
pub async fn set_routes(
    tx: &mut Tx,
    scope: Scope,
    owner: RouteOwner,
    profile: Profile,
    models: &[(Uuid, String)],
    light: Option<&(Uuid, String)>,
) -> Result<Vec<Route>, Error> {
    if light.is_some() && models.is_empty() {
        // A light model only takes simple requests: the profile needs a main model too.
        return Err(Error::field("light", "required"));
    }
    if let Some((provider_id, model)) = light {
        let model = model.trim();
        if model.is_empty() || model.chars().count() > 200 {
            return Err(Error::field("light", "invalid_model"));
        }
        let row = providers::get(tx, *provider_id).await?;
        if !row.thinks() {
            return Err(Error::field("light", "only_creates"));
        }
        if profile == Profile::LocalPrivate && !is_local(&row) {
            return Err(Error::field("light", "not_local"));
        }
    }
    check_list(models)?;
    for (provider_id, _) in models {
        let row = providers::get(tx, *provider_id).await?;
        if !row.thinks() {
            return Err(Error::field("models", "only_creates"));
        }
        if profile == Profile::LocalPrivate && !is_local(&row) {
            return Err(Error::field("models", "not_local"));
        }
    }
    may_choose_for(tx, owner).await?;
    let (user_id, workspace_id) = match owner {
        RouteOwner::User => (Some(scope.user_id), None),
        RouteOwner::Workspace(ws) => (None, Some(ws)),
    };
    sqlx::query(
        "DELETE FROM model_routes WHERE profile = $1::model_profile
           AND user_id IS NOT DISTINCT FROM $2 AND workspace_id IS NOT DISTINCT FROM $3",
    )
    .bind(profile.as_str())
    .bind(user_id)
    .bind(workspace_id)
    .execute(&mut **tx)
    .await
    .map_err(db_err)?;
    let mut out = Vec::new();
    let rows = models
        .iter()
        .enumerate()
        .map(|(i, m)| (i, m, false))
        .chain(light.map(|m| (0, m, true)));
    for (i, (provider_id, model), is_light) in rows {
        out.push(
            sqlx::query_as::<_, Route>(sqlx::AssertSqlSafe(format!(
                "INSERT INTO model_routes (id, tenant_id, user_id, workspace_id, profile, position, provider_id, model, light)
                 VALUES ($1, $2, $3, $4, $5::model_profile, $6, $7, $8, $9) RETURNING {ROUTE_COLUMNS}"
            )))
            .bind(new_id())
            .bind(scope.tenant_id)
            .bind(user_id)
            .bind(workspace_id)
            .bind(profile.as_str())
            .bind(i as i16)
            .bind(provider_id)
            .bind(model.trim())
            .bind(is_light)
            .fetch_one(&mut **tx)
            .await
            .map_err(db_err)?,
        );
    }
    Ok(out)
}

/// The user's own profile choice (`None`: follow the workspace).
pub async fn user_profile(tx: &mut Tx, scope: Scope) -> Result<Option<Profile>, Error> {
    let p: Option<String> = sqlx::query_scalar("SELECT model_profile::text FROM users WHERE id = $1")
        .bind(scope.user_id)
        .fetch_one(&mut **tx)
        .await
        .map_err(db_err)?;
    Ok(p.as_deref().and_then(Profile::parse))
}

pub async fn set_user_profile(tx: &mut Tx, scope: Scope, profile: Option<Profile>) -> Result<(), Error> {
    sqlx::query("UPDATE users SET model_profile = $2::model_profile, updated_at = now() WHERE id = $1")
        .bind(scope.user_id)
        .bind(profile.map(Profile::as_str))
        .execute(&mut **tx)
        .await
        .map_err(db_err)?;
    Ok(())
}

/// The profile used for work in `workspace_id`.
pub async fn effective_profile(tx: &mut Tx, scope: Scope, workspace_id: Uuid) -> Result<Profile, Error> {
    if let Some(p) = user_profile(tx, scope).await? {
        return Ok(p);
    }
    workspace_profile(tx, workspace_id).await
}

/// The profile of `workspace_id`, for those who follow it.
pub async fn workspace_profile(tx: &mut Tx, workspace_id: Uuid) -> Result<Profile, Error> {
    let ws: Option<String> = sqlx::query_scalar("SELECT model_profile::text FROM workspaces WHERE id = $1")
        .bind(workspace_id)
        .fetch_optional(&mut **tx)
        .await
        .map_err(db_err)?
        .flatten();
    Ok(ws
        .as_deref()
        .and_then(Profile::parse)
        .unwrap_or(Profile::Balanced))
}

/// One model the run may use, in order.
#[derive(Debug, Clone)]
pub struct Choice {
    pub provider: ProviderRow,
    pub model: String,
}

/// Why no model can be used.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NoModel {
    pub code: &'static str,
    pub message: &'static str,
}

fn default_model(row: &ProviderRow) -> Option<String> {
    row.default_model
        .clone()
        .or_else(|| row.listed_for(ModelUse::Chat).into_iter().next())
}

/// The models a run may use: the profile's ordered models, and its light model if any.
pub struct Choices {
    pub profile: Profile,
    /// `Ok(None)` when no provider is configured at all (the caller may use the offline model in
    /// test/demo mode).
    pub main: Result<Option<Vec<Choice>>, NoModel>,
    pub light: Option<Choice>,
}

/// The models for work in `workspace_id`.
pub async fn choices(tx: &mut Tx, scope: Scope, workspace_id: Uuid) -> Result<Choices, Error> {
    let (profile, main, light) = resolve(tx, scope, workspace_id).await?;
    Ok(Choices { profile, main, light })
}

/// The performance profile's main models for work in `workspace_id`, resolved as [`choices`]
/// resolves any profile (the person's routes, else the space's, else the default provider's model
/// for that profile). `None` when there is none.
pub async fn performance(
    tx: &mut Tx,
    scope: Scope,
    workspace_id: Uuid,
) -> Result<Option<Vec<Choice>>, Error> {
    let (_, main, _) = resolve_profile(tx, scope, workspace_id, Profile::Performance).await?;
    Ok(main.ok().flatten().filter(|m| !m.is_empty()))
}

/// How many models of other providers a request may go on with.
const MAX_OTHERS: usize = 4;

/// What a request goes on with once its models are exhausted (ADR-0085): for a model the person
/// chose, their profile's models; then the other providers they may use, each with the model set
/// as its default. Whatever was chosen, nothing leaves the person's infrastructure in the local
/// and private profile.
pub async fn others(
    tx: &mut Tx,
    scope: Scope,
    workspace_id: Uuid,
    main: &[Choice],
    chosen: bool,
) -> Result<Vec<Choice>, Error> {
    let (profile, own, _) = resolve(tx, scope, workspace_id).await?;
    let mut out: Vec<Choice> = Vec::new();
    if chosen {
        let own = own.ok().flatten().unwrap_or_default();
        out.extend(own.into_iter().filter(|o| {
            !main
                .iter()
                .any(|m| m.provider.id == o.provider.id && m.model == o.model)
        }));
    }
    for row in providers::list(tx).await? {
        let tried = |c: &Choice| c.provider.id == row.id;
        if !row.enabled
            || !row.thinks()
            || main.iter().chain(&out).any(tried)
            || (profile == Profile::LocalPrivate && !is_local(&row))
        {
            continue;
        }
        let hosted = row.managed.then(|| row.profile_model(profile.as_str())).flatten();
        if let Some(model) = hosted.or_else(|| row.default_model.clone()) {
            out.push(Choice { provider: row, model });
        }
    }
    out.truncate(MAX_OTHERS);
    Ok(out)
}

/// Whether the instance moves runs that write code to the performance models (ADR-0076).
pub async fn code_on_performance(tx: &mut Tx) -> Result<bool, Error> {
    sqlx::query_scalar("SELECT code_on_performance FROM instance_settings")
        .fetch_one(&mut **tx)
        .await
        .map_err(db_err)
}

/// Turns it on or off, as an instance administrator (the database checks it).
pub async fn set_code_on_performance(tx: &mut Tx, scope: Scope, on: bool) -> Result<(), Error> {
    sqlx::query("SELECT set_code_on_performance($1)")
        .bind(on)
        .execute(&mut **tx)
        .await
        .map_err(admin_only)?;
    let entry = bragnan_db::AuditEntry {
        tenant_id: Some(scope.tenant_id),
        actor_type: "user",
        actor_id: Some(scope.user_id),
        target_type: Some("instance"),
        metadata: serde_json::json!({ "code_on_performance": on }),
        ..bragnan_db::AuditEntry::new("admin.models.code_on_performance", "success")
    };
    bragnan_db::audit(tx, entry).await
}

/// Whether anyone here has performance models (administrators only): a yes or no.
pub async fn performance_configured(tx: &mut Tx) -> Result<bool, Error> {
    sqlx::query_scalar("SELECT performance_models_configured()")
        .fetch_one(&mut **tx)
        .await
        .map_err(admin_only)
}

/// A refusal of a `SECURITY DEFINER` function for administrators becomes `Forbidden`.
pub(crate) fn admin_only(e: sqlx::Error) -> Error {
    match e.as_database_error().and_then(|d| d.code()) {
        Some(code) if code == "42501" => {
            Error::new(ErrorKind::Forbidden, "Only instance administrators can do this.")
        }
        _ => db_err(e),
    }
}

/// The models a run is given, by tier: the light model, the main models in order, then the
/// performance models it moves to when it writes code.
#[derive(Debug, Clone)]
pub struct Plan {
    pub light: Option<Choice>,
    pub main: Vec<Choice>,
    pub performance: Vec<Choice>,
}

/// What the run gets (ADR-0076). A model the person chose is used as such: no light model, no
/// fallback, no move to other models. Otherwise the profile's models, and the performance ones
/// for code when the instance allows it, the profile is neither performance (already there) nor
/// local-private (they may leave the person's infrastructure), and they differ from the main ones.
pub fn plan(
    chosen: Option<Choice>,
    profile: Profile,
    main: Vec<Choice>,
    light: Option<Choice>,
    performance: Option<Vec<Choice>>,
    code_on_performance: bool,
) -> Plan {
    if let Some(c) = chosen {
        return Plan {
            light: None,
            main: vec![c],
            performance: Vec::new(),
        };
    }
    let same = |a: &Choice, b: &Choice| a.provider.id == b.provider.id && a.model == b.model;
    let performance = performance
        .filter(|_| code_on_performance)
        .filter(|_| !matches!(profile, Profile::Performance | Profile::LocalPrivate))
        .filter(|p| match (p.first(), main.first()) {
            (Some(p), Some(m)) => !same(p, m),
            (Some(_), None) => true,
            (None, _) => false,
        })
        .unwrap_or_default();
    Plan {
        light,
        main,
        performance,
    }
}

type Resolved = (Profile, Result<Option<Vec<Choice>>, NoModel>, Option<Choice>);

async fn resolve(tx: &mut Tx, scope: Scope, workspace_id: Uuid) -> Result<Resolved, Error> {
    let profile = effective_profile(tx, scope, workspace_id).await?;
    resolve_profile(tx, scope, workspace_id, profile).await
}

/// The models of `profile` for work in `workspace_id`, as [`choices`] resolves them.
async fn resolve_profile(
    tx: &mut Tx,
    scope: Scope,
    workspace_id: Uuid,
    profile: Profile,
) -> Result<Resolved, Error> {
    let all: Vec<Route> = sqlx::query_as::<_, Route>(sqlx::AssertSqlSafe(format!(
        "SELECT {ROUTE_COLUMNS} FROM model_routes
         WHERE profile = $1::model_profile AND (user_id = $2 OR workspace_id = $3)
         ORDER BY user_id IS NULL, position"
    )))
    .bind(profile.as_str())
    .bind(scope.user_id)
    .bind(workspace_id)
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)?;
    // The user's own routes replace the workspace's entirely (no mixing).
    let own = all.iter().any(|r| r.user_id.is_some());
    let routes: Vec<&Route> = all.iter().filter(|r| r.user_id.is_some() == own).collect();

    let mut out = Vec::new();
    let mut light = None;
    for r in routes {
        let Ok(row) = providers::get(tx, r.provider_id).await else {
            continue; // removed or no longer shared
        };
        if !row.enabled || (profile == Profile::LocalPrivate && !is_local(&row)) {
            continue;
        }
        let choice = Choice {
            provider: row,
            model: r.model.clone(),
        };
        if r.light {
            light = Some(choice);
        } else {
            out.push(choice);
        }
    }
    if !out.is_empty() {
        return Ok((profile, Ok(Some(out)), light));
    }
    // Without main models the light one is ignored: it never answers alone.
    let Some(row) = providers::resolve(tx).await? else {
        if profile == Profile::LocalPrivate {
            return Ok((profile, Err(NO_LOCAL), None));
        }
        return Ok((profile, Ok(None), None));
    };
    if profile == Profile::LocalPrivate && !is_local(&row) {
        return Ok((profile, Err(NO_LOCAL), None));
    }
    // The host's provider names a model for each profile, and a light one (ADR-0050); a profile
    // it left out uses the provider's default model.
    let hosted = row.managed.then(|| row.profile_model(profile.as_str())).flatten();
    let Some(model) = hosted.or_else(|| default_model(&row)) else {
        return Ok((
            profile,
            Err(NoModel {
                code: "no_model_selected",
                message: "Choose a model for your provider in My Bragnan → Models.",
            }),
            None,
        ));
    };
    let light = row
        .managed
        .then(|| row.profile_model("light"))
        .flatten()
        .map(|model| Choice {
            provider: row.clone(),
            model,
        });
    Ok((profile, Ok(Some(vec![Choice { provider: row, model }])), light))
}

const NO_LOCAL: NoModel = NoModel {
    code: "no_local_model",
    message: "Private mode only uses local models, and none is available. Add a local model \
              (for example Ollama) in My Bragnan → Models, or choose another profile.",
};

#[cfg(test)]
mod tests {
    use super::*;

    fn row(id: u128, model: &str) -> ProviderRow {
        ProviderRow {
            id: Uuid::from_u128(id),
            owner_user_id: None,
            kind: "openai".into(),
            label: format!("P{id}"),
            base_url: None,
            allow_private: false,
            key_hint: None,
            has_key: true,
            default_model: Some(model.into()),
            enabled: true,
            is_default: false,
            managed: false,
            profile_models: None,
            models: None,
            models_fetched_at: None,
            created_at: time::OffsetDateTime::UNIX_EPOCH,
            oauth_connection_id: None,
            mask_personal: false,
            names_app: true,
        }
    }

    fn choice(id: u128, model: &str) -> Choice {
        Choice {
            provider: row(id, model),
            model: model.into(),
        }
    }

    fn models(p: &[Choice]) -> Vec<&str> {
        p.iter().map(|c| c.model.as_str()).collect()
    }

    #[test]
    fn a_chosen_model_is_used_alone() {
        let p = plan(
            Some(choice(9, "picked")),
            Profile::Balanced,
            vec![choice(1, "main"), choice(2, "backup")],
            Some(choice(3, "light")),
            Some(vec![choice(4, "big")]),
            true,
        );
        // No light model, no fallback, no move to the performance models.
        assert!(p.light.is_none());
        assert_eq!(models(&p.main), ["picked"]);
        assert!(p.performance.is_empty());
    }

    #[test]
    fn without_a_choice_the_profile_decides() {
        let p = plan(
            None,
            Profile::Balanced,
            vec![choice(1, "main"), choice(2, "backup")],
            Some(choice(3, "light")),
            Some(vec![choice(4, "big")]),
            true,
        );
        assert_eq!(p.light.map(|c| c.model).as_deref(), Some("light"));
        assert_eq!(models(&p.main), ["main", "backup"]);
        assert_eq!(models(&p.performance), ["big"]);
    }

    #[test]
    fn performance_models_for_code_only_when_they_add_something() {
        let main = || vec![choice(1, "main")];
        let big = || Some(vec![choice(4, "big")]);
        let perf = |profile, performance, on| plan(None, profile, main(), None, performance, on).performance;
        assert!(perf(Profile::Balanced, big(), false).is_empty(), "turned off");
        assert!(
            perf(Profile::Performance, big(), true).is_empty(),
            "already there"
        );
        assert!(
            perf(Profile::LocalPrivate, big(), true).is_empty(),
            "never leaves"
        );
        assert!(perf(Profile::Balanced, None, true).is_empty(), "none available");
        assert!(
            perf(Profile::Balanced, Some(main()), true).is_empty(),
            "the same model"
        );
        assert_eq!(models(&perf(Profile::Economical, big(), true)), ["big"]);
    }

    #[test]
    fn profiles_round_trip() {
        for p in Profile::ALL {
            assert_eq!(Profile::parse(p.as_str()), Some(p));
        }
        assert_eq!(Profile::parse("cheap"), None);
    }
}
