//! Choosing a model per message (ADR-0076).
//!
//! A person may pick the model for their next message, or for every message until they change
//! it. Who may choose is set for the instance by its administrators (default: anyone, any model)
//! and for each shared space by its owners and administrators (default: nobody). The models a
//! person may pick are those both settings allow among the models they may use anyway: their own
//! providers and the shared ones, as row-level security shows them.
//!
//! Precedence in a run: the model chosen with the message, then the kept choice, then the
//! profile's routing. A chosen model is used as such: no light model, no fallback, no move to the
//! performance models. When it cannot be used, the run says so instead of using another one.

use bragnan_core::error::{Error, ErrorKind, FieldError};
use bragnan_db::{AuditEntry, Scope, Tx, audit, db_err, sqlx};
use bragnan_providers::CanThink;
use serde::Serialize;
use serde_json::json;
use uuid::Uuid;

use crate::providers::{self, ProviderRow};
use crate::routing::admin_only;

/// Models one list may name.
pub const MAX_LISTED: usize = 200;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Mode {
    /// Nobody chooses.
    Off,
    /// Any model the person may use.
    All,
    /// Only the models listed.
    List,
}

impl Mode {
    pub fn as_str(self) -> &'static str {
        match self {
            Mode::Off => "off",
            Mode::All => "all",
            Mode::List => "list",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        [Mode::Off, Mode::All, Mode::List]
            .into_iter()
            .find(|m| m.as_str() == s)
    }
}

/// Who may choose, at one level (the instance or a shared space).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Policy {
    pub mode: Mode,
    /// Model ids, whatever provider they are reached through (`list` only).
    pub models: Vec<String>,
}

impl Policy {
    pub fn new(mode: &str, models: Vec<String>) -> Result<Self, Error> {
        let mode = Mode::parse(mode).ok_or_else(|| Error::field("mode", "invalid"))?;
        let mut out: Vec<String> = Vec::new();
        for m in models {
            let m = m.trim();
            if m.is_empty() || m.chars().count() > 200 || m.chars().any(char::is_control) {
                return Err(Error::field("models", "invalid_model"));
            }
            if !out.iter().any(|o| o == m) {
                out.push(m.to_string());
            }
        }
        if out.len() > MAX_LISTED {
            return Err(Error::field("models", "too_many"));
        }
        if mode == Mode::List && out.is_empty() {
            return Err(Error::field("models", "required"));
        }
        if mode != Mode::List {
            out.clear();
        }
        Ok(Policy { mode, models: out })
    }

    fn allows(&self, model: &str) -> bool {
        match self.mode {
            Mode::Off => false,
            Mode::All => true,
            Mode::List => self.models.iter().any(|m| m == model),
        }
    }
}

/// Why a model cannot be chosen, as a stable code.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refusal {
    /// Choosing is off on the instance.
    InstanceOff,
    /// Choosing is off in the space the work is in.
    WorkspaceOff,
    /// The model is not in the instance's list.
    InstanceList,
    /// The model is not in the space's list.
    WorkspaceList,
    /// The provider is gone, turned off, or not one the person may use.
    Unavailable,
    /// The provider does not offer this model.
    Unknown,
}

impl Refusal {
    pub fn code(self) -> &'static str {
        match self {
            Refusal::InstanceOff | Refusal::WorkspaceOff => "model_choice_off",
            Refusal::InstanceList | Refusal::WorkspaceList => "model_not_allowed",
            Refusal::Unavailable => "model_unavailable",
            Refusal::Unknown => "model_unknown",
        }
    }

    /// Refused only by the space's setting: the choice still holds elsewhere.
    pub fn by_workspace(self) -> bool {
        matches!(self, Refusal::WorkspaceOff | Refusal::WorkspaceList)
    }

    pub fn message(self) -> &'static str {
        match self {
            Refusal::InstanceOff => "Choosing a model is turned off on this instance.",
            Refusal::WorkspaceOff => "Choosing a model is turned off in this space.",
            Refusal::InstanceList => "This model is not among those that can be chosen on this instance.",
            Refusal::WorkspaceList => "This model is not among those that can be chosen in this space.",
            Refusal::Unavailable => "This model's provider can no longer be used.",
            Refusal::Unknown => "This provider does not offer this model.",
        }
    }

    /// The API error, on `field` (`model` for a choice sent now).
    pub fn error(self, field: &str) -> Error {
        let kind = match self {
            Refusal::Unavailable | Refusal::Unknown => ErrorKind::Validation,
            _ => ErrorKind::Forbidden,
        };
        Error {
            fields: vec![FieldError {
                field: field.into(),
                code: self.code().into(),
            }],
            ..Error::new(kind, self.message())
        }
    }
}

/// The settings that apply to work in one place: the instance's, and the space's when it is shared.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Gate {
    pub instance: Policy,
    pub workspace: Option<Policy>,
}

impl Gate {
    /// Why choosing is off here, if it is.
    pub fn off(&self) -> Option<Refusal> {
        if self.instance.mode == Mode::Off {
            return Some(Refusal::InstanceOff);
        }
        match &self.workspace {
            Some(w) if w.mode == Mode::Off => Some(Refusal::WorkspaceOff),
            _ => None,
        }
    }

    /// Why `model` cannot be chosen here by these settings, if it cannot.
    pub fn refuses(&self, model: &str) -> Option<Refusal> {
        if let Some(off) = self.off() {
            return Some(off);
        }
        if !self.instance.allows(model) {
            return Some(Refusal::InstanceList);
        }
        match &self.workspace {
            Some(w) if !w.allows(model) => Some(Refusal::WorkspaceList),
            _ => None,
        }
    }
}

fn read_policy(row: (String, Vec<String>)) -> Policy {
    Policy {
        mode: Mode::parse(&row.0).unwrap_or(Mode::Off),
        models: row.1,
    }
}

/// The instance's setting.
pub async fn instance_policy(tx: &mut Tx) -> Result<Policy, Error> {
    let row: (String, Vec<String>) =
        sqlx::query_as("SELECT model_choice, model_choice_models FROM instance_settings")
            .fetch_one(&mut **tx)
            .await
            .map_err(db_err)?;
    Ok(read_policy(row))
}

/// Changes the instance's setting, as an instance administrator (the database checks it).
pub async fn set_instance_policy(tx: &mut Tx, scope: Scope, policy: &Policy) -> Result<(), Error> {
    sqlx::query("SELECT set_model_choice($1, $2)")
        .bind(policy.mode.as_str())
        .bind(&policy.models)
        .execute(&mut **tx)
        .await
        .map_err(admin_only)?;
    let entry = AuditEntry {
        tenant_id: Some(scope.tenant_id),
        actor_type: "user",
        actor_id: Some(scope.user_id),
        target_type: Some("instance"),
        metadata: json!({ "mode": policy.mode.as_str(), "count": policy.models.len() }),
        ..AuditEntry::new("admin.models.choice", "success")
    };
    audit(tx, entry).await
}

/// A space's kind and setting (`None` for a personal space, which follows the instance).
/// Not found when the person is not a member.
pub async fn workspace_policy(tx: &mut Tx, workspace_id: Uuid) -> Result<Option<Policy>, Error> {
    let (kind, mode, models): (String, String, Vec<String>) =
        sqlx::query_as("SELECT kind::text, model_choice, model_choice_models FROM workspaces WHERE id = $1")
            .bind(workspace_id)
            .fetch_optional(&mut **tx)
            .await
            .map_err(db_err)?
            .ok_or_else(Error::not_found)?;
    Ok((kind != "personal").then(|| read_policy((mode, models))))
}

/// Changes a shared space's setting (its owners and administrators only).
pub async fn set_workspace_policy(
    tx: &mut Tx,
    scope: Scope,
    workspace_id: Uuid,
    policy: &Policy,
) -> Result<(), Error> {
    if workspace_policy(tx, workspace_id).await?.is_none() {
        return Err(Error::field("workspace_id", "personal"));
    }
    let role: Option<String> = sqlx::query_scalar("SELECT app_workspace_role($1)::text")
        .bind(workspace_id)
        .fetch_one(&mut **tx)
        .await
        .map_err(db_err)?;
    if !matches!(role.as_deref(), Some("owner" | "admin")) {
        return Err(Error::new(
            ErrorKind::Forbidden,
            "Only the space's owners and administrators can change this.",
        ));
    }
    sqlx::query("UPDATE workspaces SET model_choice = $2, model_choice_models = $3 WHERE id = $1")
        .bind(workspace_id)
        .bind(policy.mode.as_str())
        .bind(&policy.models)
        .execute(&mut **tx)
        .await
        .map_err(db_err)?;
    let entry = AuditEntry {
        tenant_id: Some(scope.tenant_id),
        actor_type: "user",
        actor_id: Some(scope.user_id),
        target_type: Some("workspace"),
        target_id: Some(workspace_id.to_string()),
        metadata: json!({ "mode": policy.mode.as_str(), "count": policy.models.len() }),
        ..AuditEntry::new("workspace.models.choice", "success")
    };
    audit(tx, entry).await
}

/// The settings for work in `workspace_id` (a space the person belongs to).
pub async fn gate(tx: &mut Tx, workspace_id: Uuid) -> Result<Gate, Error> {
    Ok(Gate {
        instance: instance_policy(tx).await?,
        workspace: workspace_policy(tx, workspace_id).await?,
    })
}

/// The models a provider is known to answer with: its default, those its test listed (not those
/// that create or embed) and, for the host's provider, the models it names per profile.
pub fn known_models(row: &ProviderRow) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut add = |m: &str| {
        let m = m.trim();
        if !m.is_empty() && !out.iter().any(|o| o == m) {
            out.push(m.to_string());
        }
    };
    if let Some(m) = &row.default_model {
        add(m);
    }
    for m in row.listed_for(bragnan_providers::ModelUse::Chat) {
        add(&m);
    }
    if row.managed
        && let Some(map) = row.profile_models.as_ref().and_then(|v| v.as_object())
    {
        for m in map.values().filter_map(|v| v.as_str()) {
            add(m);
        }
    }
    out
}

/// A model the person may choose here.
#[derive(Debug, Clone, Serialize)]
pub struct Choosable {
    pub provider_id: Uuid,
    pub provider_label: String,
    pub provider_kind: String,
    /// Lent to everyone by an administrator (not the person's own).
    pub shared: bool,
    pub model: String,
    /// Whether it sees pictures, when its provider says it.
    pub sees: Option<bool>,
    /// The day its service stops it, when it says it.
    pub ends: Option<String>,
    /// What can be asked of it about thinking, when it is known (ADR-0170).
    pub thinking: Option<CanThink>,
}

/// The models the person may choose under `gate`, by provider: none when choosing is off.
pub async fn choosable(tx: &mut Tx, gate: &Gate) -> Result<Vec<Choosable>, Error> {
    if gate.off().is_some() {
        return Ok(Vec::new());
    }
    let mut out = Vec::new();
    for row in providers::list(tx)
        .await?
        .into_iter()
        .filter(|p| p.enabled && p.thinks())
    {
        let mut listed: std::collections::HashMap<String, _> =
            row.listed().into_iter().map(|m| (m.id.clone(), m)).collect();
        for model in known_models(&row) {
            if gate.refuses(&model).is_none() {
                let about = listed.remove(&model).unwrap_or_default();
                out.push(Choosable {
                    provider_id: row.id,
                    provider_label: row.label.clone(),
                    provider_kind: row.kind.clone(),
                    shared: row.owner_user_id.is_none(),
                    sees: about.sees,
                    ends: about.ends,
                    thinking: row.can_think(&model),
                    model,
                });
            }
        }
    }
    Ok(out)
}

/// Checks that the person may choose `model` of `provider_id` under `gate`, and returns the
/// provider. Order: choosing is off, then the provider, then the model, then the lists.
pub async fn check(
    tx: &mut Tx,
    gate: &Gate,
    provider_id: Uuid,
    model: &str,
) -> Result<Result<ProviderRow, Refusal>, Error> {
    if let Some(off) = gate.off() {
        return Ok(Err(off));
    }
    let row = match providers::get(tx, provider_id).await {
        Ok(row) if row.enabled => row,
        Ok(_) => return Ok(Err(Refusal::Unavailable)),
        Err(e) if e.kind == ErrorKind::NotFound => return Ok(Err(Refusal::Unavailable)),
        Err(e) => return Err(e),
    };
    if !known_models(&row).iter().any(|m| m == model) {
        return Ok(Err(Refusal::Unknown));
    }
    Ok(match gate.refuses(model) {
        Some(r) => Err(r),
        None => Ok(row),
    })
}

/// The person's kept choice: (provider, model).
pub async fn kept(tx: &mut Tx) -> Result<Option<(Uuid, String)>, Error> {
    sqlx::query_as("SELECT provider_id, model FROM model_choices WHERE user_id = app_user()")
        .fetch_optional(&mut **tx)
        .await
        .map_err(db_err)
}

/// Keeps a choice for every message, after checking it under `gate`.
pub async fn set_kept(
    tx: &mut Tx,
    scope: Scope,
    gate: &Gate,
    provider_id: Uuid,
    model: &str,
) -> Result<(), Error> {
    let model = model.trim();
    if let Err(r) = check(tx, gate, provider_id, model).await? {
        return Err(r.error("model"));
    }
    sqlx::query(
        "INSERT INTO model_choices (user_id, tenant_id, provider_id, model) VALUES ($1, $2, $3, $4)
         ON CONFLICT (user_id) DO UPDATE SET provider_id = EXCLUDED.provider_id, model = EXCLUDED.model,
                                             updated_at = now()",
    )
    .bind(scope.user_id)
    .bind(scope.tenant_id)
    .bind(provider_id)
    .bind(model)
    .execute(&mut **tx)
    .await
    .map_err(db_err)?;
    Ok(())
}

/// Clears the kept choice; with `only`, only while it is still that one.
pub async fn clear_kept(tx: &mut Tx, only: Option<(Uuid, &str)>) -> Result<(), Error> {
    sqlx::query(
        "DELETE FROM model_choices WHERE user_id = app_user()
           AND ($1::uuid IS NULL OR (provider_id = $1 AND model = $2))",
    )
    .bind(only.map(|o| o.0))
    .bind(only.map(|o| o.1))
    .execute(&mut **tx)
    .await
    .map_err(db_err)?;
    Ok(())
}

/// Who chose the model of a run.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ChosenBy {
    /// With the message, for it only.
    Message,
    /// The person's choice for every message.
    Kept,
}

impl ChosenBy {
    pub fn as_str(self) -> &'static str {
        match self {
            ChosenBy::Message => "message",
            ChosenBy::Kept => "kept",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "message" => Some(ChosenBy::Message),
            "kept" => Some(ChosenBy::Kept),
            _ => None,
        }
    }
}

/// Precedence: the model sent with the message, then the kept choice; `None`: the profile decides.
pub fn pick<T>(message: Option<T>, kept: Option<T>) -> Option<(T, ChosenBy)> {
    message
        .map(|m| (m, ChosenBy::Message))
        .or_else(|| kept.map(|k| (k, ChosenBy::Kept)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn policy(mode: &str, models: &[&str]) -> Policy {
        Policy::new(mode, models.iter().map(|m| (*m).to_string()).collect()).expect("a valid policy")
    }

    #[test]
    fn the_message_wins_then_the_kept_choice_then_the_profile() {
        assert_eq!(pick(Some("a"), Some("b")), Some(("a", ChosenBy::Message)));
        assert_eq!(pick(None, Some("b")), Some(("b", ChosenBy::Kept)));
        assert_eq!(pick::<&str>(None, None), None);
    }

    #[test]
    fn both_levels_must_allow_a_model() {
        let gate = |i: Policy, w: Option<Policy>| Gate {
            instance: i,
            workspace: w,
        };
        let all = || policy("all", &[]);
        assert_eq!(gate(all(), None).refuses("x"), None);
        assert_eq!(
            gate(policy("off", &[]), None).refuses("x"),
            Some(Refusal::InstanceOff)
        );
        assert_eq!(
            gate(all(), Some(policy("off", &[]))).refuses("x"),
            Some(Refusal::WorkspaceOff)
        );
        let listed = gate(policy("list", &["a", "b"]), Some(policy("list", &["b", "c"])));
        assert_eq!(listed.refuses("a"), Some(Refusal::WorkspaceList));
        assert_eq!(listed.refuses("c"), Some(Refusal::InstanceList));
        assert_eq!(listed.refuses("b"), None);
        assert!(Refusal::WorkspaceOff.by_workspace() && !Refusal::InstanceList.by_workspace());
    }

    #[test]
    fn policies_are_checked() {
        assert_eq!(
            policy("list", &[" a ", "a", "b"]).models,
            ["a".to_string(), "b".to_string()]
        );
        assert!(policy("all", &["a"]).models.is_empty());
        assert!(Policy::new("list", vec![]).is_err());
        assert!(Policy::new("some", vec![]).is_err());
        assert!(Policy::new("list", vec![" ".into()]).is_err());
    }

    #[test]
    fn refusals_have_stable_codes() {
        assert_eq!(Refusal::InstanceOff.error("model").kind, ErrorKind::Forbidden);
        assert_eq!(Refusal::Unknown.error("model").kind, ErrorKind::Validation);
        assert_eq!(
            Refusal::WorkspaceList.error("model").fields[0].code,
            "model_not_allowed"
        );
    }
}
