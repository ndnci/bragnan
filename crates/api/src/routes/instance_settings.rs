//! The settings of the instance an administrator changes in the app (ADR-0083): services people
//! sign in to, single sign-on, chat apps, limits, network and trust. Each is checked like the
//! variable it stands for, and against the service itself when there is one, before it is saved.
//! Secrets are sealed and never returned. What the environment sets is shown, and cannot be
//! changed. A change applies at once, without a restart.

use std::collections::{BTreeMap, HashMap};

use axum::{
    Json,
    extract::{Path, State},
};
use bragnan_core::config::Config;
use bragnan_core::config::RequestLimits;
use bragnan_core::{Error, error::ErrorKind, layouts};
use bragnan_db::db_err;
use bragnan_identity::session::AuthContext;
use bragnan_settings::{Field, Group, Kind, Source, Stored, UNITS, Unit, Values};
use serde::{Deserialize, Serialize};
use time::OffsetDateTime;
use utoipa::ToSchema;

use crate::{
    auth::Authed,
    error::{ApiResult, Problem},
    state::AppState,
};

#[derive(Serialize, ToSchema)]
pub struct InstanceSettingWhen {
    pub field: String,
    pub is: Vec<String>,
}

#[derive(Serialize, ToSchema)]
pub struct InstanceSettingField {
    pub name: String,
    /// `text`, `secret`, `toggle`, `choice`, `number` or `list`.
    pub kind: String,
    /// The value in use, or its default. Never for a secret. A list has one entry per comma.
    pub value: Option<String>,
    pub default: Option<String>,
    /// For a secret: one is set.
    pub set: bool,
    pub required: bool,
    /// It is only about these values of another field: with any other, it is neither asked for nor kept.
    pub when: Option<InstanceSettingWhen>,
    /// What a `choice` accepts.
    pub choices: Vec<String>,
    /// The smallest and largest `number`.
    pub min: Option<f64>,
    pub max: Option<f64>,
    /// Zero is accepted too, and means "no limit".
    pub zero: bool,
    /// The number that suits this server, where its size matters: more is accepted.
    pub recommended: Option<f64>,
}

/// What is set together: a service, or one limit.
#[derive(Serialize, ToSchema)]
pub struct InstanceSetting {
    pub id: String,
    pub source: Source,
    /// The variables that set it, when the environment does.
    pub variables: Vec<String>,
    /// Changing it needs a recent sign-in or the password.
    pub sensitive: bool,
    pub fields: Vec<InstanceSettingField>,
    #[serde(with = "time::serde::rfc3339::option")]
    #[schema(value_type = Option<String>, format = DateTime)]
    pub updated_at: Option<OffsetDateTime>,
}

#[derive(Serialize, ToSchema)]
pub struct InstanceSettingsGroup {
    pub id: Group,
    /// These settings belong to the hosting service that runs this instance.
    pub by_host: bool,
    pub settings: Vec<InstanceSetting>,
}

#[derive(Serialize, ToSchema)]
pub struct InstanceSettings {
    pub groups: Vec<InstanceSettingsGroup>,
    /// The address to give Google, Microsoft and Dropbox for coming back after a sign-in.
    pub oauth_callback: String,
    /// The same, for the single sign-on provider.
    pub oidc_callback: String,
    /// What a SAML provider asks for: the name of this instance, which is also where its description is, and
    /// where answers go.
    pub saml_metadata: String,
    pub saml_answers: String,
    /// Where each chat app that is given an address calls this instance, by the setting that
    /// configures it (`whatsapp`, `teams`…).
    pub chat_webhooks: BTreeMap<String, String>,
    /// The session is not recent: sensitive settings ask for the password.
    pub needs_password: bool,
    pub has_password: bool,
}

#[derive(Deserialize, ToSchema)]
pub struct InstanceSettingInput {
    /// By field name. A field left out or empty goes back to its default; a secret left out is kept
    /// as long as it is for the same service, and one sent empty is removed.
    pub values: HashMap<String, Option<String>>,
    #[schema(value_type = Option<String>)]
    pub password: Option<String>,
}

pub(super) async fn stored(state: &AppState) -> Result<Stored, Error> {
    bragnan_settings::load(state.db.system(), &state.envelope).await
}

fn field(state: &AppState, stored: &Stored, unit: &Unit, source: Source, f: &Field) -> InstanceSettingField {
    let env = &state.environment;
    let given = match source {
        Source::Environment => env.get(f.variable).or_else(|| f.file.and_then(|v| env.get(v))),
        Source::App => stored.value(unit.id, f.name).map(str::to_owned),
        Source::Default => None,
    };
    let (mut choices, mut min, mut max, mut zero) = (Vec::new(), None, None, false);
    let kind = match f.kind {
        Kind::Text => "text",
        Kind::Secret => "secret",
        Kind::Toggle => "toggle",
        Kind::List => "list",
        Kind::Long => "long",
        Kind::Choice(of) => {
            choices = of.iter().map(|c| (*c).to_owned()).collect();
            "choice"
        }
        Kind::Layout => {
            choices = layouts::LAYOUTS.iter().map(|c| (*c).to_owned()).collect();
            "choice"
        }
        Kind::Number {
            min: from,
            max: to,
            zero: none,
        } => {
            (min, max, zero) = (Some(from as f64), Some(to as f64), none);
            "number"
        }
        Kind::Decimal { min: from, max: to } => {
            (min, max) = (Some(from as f64 / 10.0), Some(to as f64 / 10.0));
            "decimal"
        }
    };
    InstanceSettingField {
        name: f.name.into(),
        kind: kind.into(),
        set: given.is_some(),
        value: (f.kind != Kind::Secret)
            .then(|| given.or_else(|| env.default_of(f).map(str::to_owned)))
            .flatten(),
        default: env.default_of(f).map(str::to_owned),
        required: f.required,
        when: f.when.map(|w| InstanceSettingWhen {
            field: w.field.into(),
            is: w.is.iter().map(|v| (*v).to_owned()).collect(),
        }),
        choices,
        min,
        max,
        zero,
        recommended: None,
    }
}

async fn view(state: &AppState, ctx: &AuthContext) -> Result<InstanceSettings, Error> {
    let stored = stored(state).await?;
    let base = state.cfg.public_url.trim_end_matches('/');
    let (recent, has_password) = super::server::sign_in(state, ctx).await?;
    let (memory, threads) = super::setup::machine().await;
    let suits = |unit: &Unit, f: &Field| {
        ((unit.id, f.name) == ("research", "at_once"))
            .then(|| f64::from(RequestLimits::helpers_for(memory, threads)))
    };
    let setting = |unit: &'static Unit| {
        let source = state.environment.source(unit, &stored);
        InstanceSetting {
            id: unit.id.into(),
            source,
            variables: state
                .environment
                .sets(unit)
                .into_iter()
                .map(str::to_owned)
                .collect(),
            sensitive: unit.sensitive,
            fields: unit
                .fields
                .iter()
                .map(|f| InstanceSettingField {
                    recommended: suits(unit, f),
                    ..field(state, &stored, unit, source, f)
                })
                .collect(),
            updated_at: (source == Source::App)
                .then(|| stored.updated_at(unit.id))
                .flatten(),
        }
    };
    Ok(InstanceSettings {
        groups: Group::ALL
            .into_iter()
            .map(|id| InstanceSettingsGroup {
                id,
                by_host: state.environment.locks(id),
                settings: UNITS
                    .iter()
                    .filter(|u| u.group == id && ctx.can(u.capability()))
                    .map(setting)
                    .collect(),
            })
            .filter(|g| !g.settings.is_empty())
            .collect(),
        oauth_callback: state.oauth.redirect_uri.clone(),
        oidc_callback: format!("{base}/api/v1/auth/oidc/callback"),
        saml_metadata: format!("{base}{}", bragnan_identity::saml::METADATA_PATH),
        saml_answers: format!("{base}{}", bragnan_identity::saml::ANSWER_PATH),
        chat_webhooks: bragnan_channels::ALL
            .iter()
            .map(|c| c.about())
            .filter(|a| a.callback)
            .map(|a| (a.setting.to_owned(), bragnan_channels::webhook_url(base, a.id)))
            .collect(),
        needs_password: !recent,
        has_password,
    })
}

#[utoipa::path(get, operation_id = "getInstanceSettings", path = "/api/v1/admin/settings", tag = "settings",
    responses((status = 200, body = InstanceSettings), (status = 403, body = Problem)))]
pub async fn get_all(
    State(state): State<AppState>,
    Authed(ctx): Authed,
) -> ApiResult<Json<InstanceSettings>> {
    Ok(Json(view(&state, &ctx).await?))
}

/// The unit, when it can be changed here.
pub(super) fn editable(state: &AppState, ctx: &AuthContext, id: &str) -> Result<&'static Unit, Error> {
    let unit = bragnan_settings::catalog::unit(id).ok_or_else(Error::not_found)?;
    ctx.require(unit.capability())?;
    state.environment.editable(unit)?;
    Ok(unit)
}

/// Settings whose service is asked before they are saved (`answers`).
fn has_service(unit: &Unit) -> bool {
    matches!(
        unit.id,
        "google" | "microsoft" | "dropbox" | "oidc" | "saml" | "ldap" | "own_browser"
    ) || bragnan_channels::Channel::of_setting(unit.id).is_some()
}

/// Each check sends a secret to another service: limited like sign-in attempts, apart from the
/// other checks of this person.
pub(super) fn limit(state: &AppState, ctx: &AuthContext) -> Result<(), Error> {
    if !state
        .auth_limiter
        .check(&format!("instance-setting|{}", ctx.user_id))
    {
        return Err(Error::new(
            ErrorKind::RateLimited,
            "Too many attempts. Try again in a few minutes.",
        ));
    }
    Ok(())
}

/// Where somebody's own browser is (ADR-0154): over the internet, nobody on the way may read what it shows, nor
/// the key in its address.
async fn own_browser(cfg: &Config) -> Result<(), Error> {
    use bragnan_core::browser_engines::Address;
    let address = cfg
        .sandbox
        .as_ref()
        .and_then(|s| Address::parse(s.own_browser.as_ref()?.expose()))
        .ok_or_else(|| Error::field("address", "invalid"))?;
    let found = tokio::net::lookup_host((address.host.as_str(), address.port))
        .await
        .map_err(|_| Error::field("setting", "unreachable"))?;
    let public = found.into_iter().any(|a| !bragnan_net::is_non_public(a.ip()));
    if public && !address.tls {
        return Err(Error::field("address", "needs_tls"));
    }
    Ok(())
}

/// Asks the service itself, with the new values, before they are saved.
async fn answers(cfg: &Config, unit: &Unit) -> Result<(), Error> {
    use bragnan_oauth::{Clients, Failure, Provider};
    let app = async |provider| match Clients::from_config(cfg).check_app(provider).await {
        Err(Failure::Refused(_)) => Err(Error::field("client_id", "refused")),
        Err(e) => Err(Error::field("setting", e.code())),
        Ok(()) => Ok(()),
    };
    let chat = |r: Result<(), Error>, field: &str| {
        r.map_err(|e| match e.kind {
            ErrorKind::Unavailable | ErrorKind::RateLimited => Error::field("setting", "unreachable"),
            _ => Error::field(field, "refused"),
        })
    };
    match unit.id {
        "own_browser" => own_browser(cfg).await,
        "google" => app(Provider::Google).await,
        "microsoft" => app(Provider::Microsoft).await,
        "dropbox" => app(Provider::Dropbox).await,
        "oidc" => match &cfg.oidc {
            Some(o) => {
                let production = cfg.mode == bragnan_core::config::Mode::Production;
                bragnan_identity::oidc::Provider::new(o.clone(), &cfg.public_url, production)
                    .check()
                    .await
            }
            None => Ok(()),
        },
        "saml" => match &cfg.saml {
            Some(s) => {
                let production = cfg.mode == bragnan_core::config::Mode::Production;
                bragnan_identity::saml::Provider::new(s.clone(), &cfg.public_url, production)
                    .check()
                    .await
            }
            // Its other fields say nothing without it.
            None => Err(Error::field("metadata_url", "required")),
        },
        "ldap" => match &cfg.ldap {
            Some(l) => bragnan_identity::ldap::Directory::new(l.clone()).check().await,
            None => Ok(()),
        },
        id => match bragnan_channels::Channel::of_setting(id) {
            Some(channel) => match (channel.about().build)(cfg)? {
                Some(app) => chat(app.check().await, channel.about().secret_field),
                None => Ok(()),
            },
            None => Ok(()),
        },
    }
}

/// Saves the change (`None`: forgets the setting), takes it up, and returns what is now in use.
pub(super) async fn change(
    state: &AppState,
    ctx: &AuthContext,
    unit: &'static Unit,
    values: Option<Values>,
) -> Result<InstanceSettings, Error> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    match values.filter(|v| !v.is_empty()) {
        Some(v) => bragnan_settings::save(&mut tx, &state.envelope, ctx.scope(), unit, &v).await?,
        None => bragnan_settings::clear(&mut tx, ctx.scope(), unit).await?,
    }
    tx.commit().await.map_err(db_err)?;
    // Here at once, so that the answer already tells the truth; the other processes hear about it
    // from the database.
    let now = match state.live.upgrade() {
        Some(live) => {
            live.reload().await?;
            live.state()
        }
        None => state.clone(),
    };
    if unit.id == "update_channel" {
        super::updates::check_soon(&now).await?;
    }
    if matches!(unit.id, "browser_engine" | "helpers_browser" | "sandbox_machines") {
        super::sandbox::follow_browser(&now, ctx.scope()).await?;
    }
    // At once for the screen; the worker brings them again every minute.
    if unit.id.starts_with("sandbox_")
        && let Some(sandbox) = &now.sandbox
        && let Err(e) = sandbox.bring_limits().await
    {
        tracing::warn!(error = %e.message, "the sandbox was not given its limits yet");
    }
    view(&now, ctx).await
}

/// The setting of what the assistant does with what it learns (ADR-0095).
pub(super) const LEARNING: &str = "learning";

/// Sets it for a mode (ADR-0097), and returns the state of the instance with it. Left alone when the
/// server sets it, or when the role of the person does not cover it.
pub(super) async fn set_learning(state: &AppState, ctx: &AuthContext, to: &str) -> Result<AppState, Error> {
    let Ok(unit) = editable(state, ctx, LEARNING) else {
        return Ok(state.clone());
    };
    if state.cfg.learning.as_str() != to {
        let typed = [("value".to_owned(), Some(to.to_owned()))].into_iter().collect();
        let values = bragnan_settings::read(&state.environment, unit, &typed, &stored(state).await?)?;
        change(state, ctx, unit, Some(values)).await?;
    }
    Ok(state
        .live
        .upgrade()
        .map_or_else(|| state.clone(), |live| live.state()))
}

/// Saves a setting once it is valid and the service it names accepted it. Errors name the field
/// (`required`, `invalid`, `out_of_range`, `refused`), or `setting` when the service did not answer
/// (`unreachable`) or the setting is not the administrator's to change (`managed`, `by_host`).
#[utoipa::path(put, operation_id = "putInstanceSetting", path = "/api/v1/admin/settings/{unit}", tag = "settings",
    params(("unit" = String, Path)), request_body = InstanceSettingInput,
    responses((status = 200, body = InstanceSettings), (status = 403, body = Problem), (status = 404, body = Problem),
              (status = 422, body = Problem), (status = 429, body = Problem)))]
pub async fn put_unit(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(unit): Path<String>,
    Json(body): Json<InstanceSettingInput>,
) -> ApiResult<Json<InstanceSettings>> {
    let unit = editable(&state, &ctx, &unit)?;
    Ok(Json(save(&state, &ctx, unit, &body.values, body.password).await?))
}

/// Checks and saves what was typed, or proposed by the assistant and accepted (ADR-0140): the same checks,
/// the same password, the same line in the audit log.
pub(super) async fn save(
    state: &AppState,
    ctx: &AuthContext,
    unit: &'static Unit,
    typed: &HashMap<String, Option<String>>,
    password: Option<String>,
) -> Result<InstanceSettings, Error> {
    let stored = stored(state).await?;
    let values = bragnan_settings::read(&state.environment, unit, typed, &stored)?;
    let cfg = state
        .environment
        .checked(&stored.with(unit, Some(values.clone())), unit)?;
    if unit.sensitive {
        super::server::confirm(state, ctx, password).await?;
    }
    if !values.is_empty() && has_service(unit) {
        limit(state, ctx)?;
        answers(&cfg, unit).await?;
    }
    if unit.id == super::sandbox_machines::SETTING {
        limit(state, ctx)?;
        super::sandbox_machines::new_ones_answer(&state.cfg, &cfg).await?;
    }
    let now = change(state, ctx, unit, Some(values)).await?;
    // Whoever had asked for it hears about it, wherever it was saved.
    bragnan_agent::proposals::settled(&state.db, ctx.scope(), unit).await?;
    Ok(now)
}

#[derive(Deserialize, ToSchema)]
pub struct InstanceSettingRemoval {
    #[schema(value_type = Option<String>)]
    pub password: Option<String>,
}

/// Forgets a setting: its default applies again.
#[utoipa::path(delete, operation_id = "deleteInstanceSetting", path = "/api/v1/admin/settings/{unit}", tag = "settings",
    params(("unit" = String, Path)), request_body = InstanceSettingRemoval,
    responses((status = 200, body = InstanceSettings), (status = 403, body = Problem), (status = 404, body = Problem),
              (status = 422, body = Problem), (status = 429, body = Problem)))]
pub async fn delete_unit(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(unit): Path<String>,
    Json(body): Json<InstanceSettingRemoval>,
) -> ApiResult<Json<InstanceSettings>> {
    let unit = editable(&state, &ctx, &unit)?;
    if unit.sensitive {
        super::server::confirm(&state, &ctx, body.password).await?;
    }
    Ok(Json(change(&state, &ctx, unit, None).await?))
}

#[derive(Serialize, ToSchema)]
pub struct SignalLinkStart {
    /// `sgnl://linkdevice?…`, shown as a QR code for Signal on the phone to scan.
    pub uri: String,
}

#[derive(Deserialize, ToSchema)]
pub struct SignalLinkFinishInput {
    pub uri: String,
}

#[derive(Serialize, ToSchema)]
pub struct SignalLinked {
    /// The number of the phone the service is now linked to.
    pub number: String,
    /// Whether it is the number set as the assistant's account.
    pub matches: bool,
}

/// The Signal service of this server, for an administrator who may set chat apps.
fn signal_service<'a>(
    state: &'a AppState,
    ctx: &AuthContext,
) -> Result<&'a bragnan_core::config::SignalConfig, Error> {
    let unit = bragnan_settings::catalog::unit("signal").ok_or_else(Error::not_found)?;
    ctx.require(unit.capability())?;
    state.cfg.signal.as_ref().ok_or_else(|| {
        Error::new(
            ErrorKind::Conflict,
            "Signal is not set up on this server: save its setting first.",
        )
    })
}

/// Starts linking the Signal service to a phone, as one of its devices (ADR-0104).
#[utoipa::path(post, operation_id = "startSignalLink", path = "/api/v1/admin/settings/signal/link", tag = "settings",
    responses((status = 200, body = SignalLinkStart), (status = 403, body = Problem), (status = 409, body = Problem),
              (status = 429, body = Problem), (status = 503, body = Problem)))]
pub async fn start_signal_link(
    State(state): State<AppState>,
    Authed(ctx): Authed,
) -> ApiResult<Json<SignalLinkStart>> {
    let cfg = signal_service(&state, &ctx)?;
    limit(&state, &ctx)?;
    let uri = bragnan_channels::signal::start_link(cfg).await?;
    Ok(Json(SignalLinkStart { uri }))
}

/// Waits, a minute and a half at most, for the phone to scan the code; then the service speaks as
/// that phone's account. Written in the audit log.
#[utoipa::path(post, operation_id = "finishSignalLink", path = "/api/v1/admin/settings/signal/link/finish", tag = "settings",
    request_body = SignalLinkFinishInput,
    responses((status = 200, body = SignalLinked), (status = 403, body = Problem), (status = 409, body = Problem),
              (status = 422, body = Problem), (status = 503, body = Problem)))]
pub async fn finish_signal_link(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Json(body): Json<SignalLinkFinishInput>,
) -> ApiResult<Json<SignalLinked>> {
    let cfg = signal_service(&state, &ctx)?;
    let number = bragnan_channels::signal::finish_link(cfg, &body.uri).await?;
    let matches = number == cfg.account;
    let mut tx = state.db.scoped(ctx.scope()).await?;
    bragnan_db::audit(
        &mut tx,
        bragnan_db::AuditEntry {
            tenant_id: Some(ctx.tenant_id),
            actor_type: "user",
            actor_id: Some(ctx.user_id),
            target_type: Some("chat_app"),
            target_id: Some("signal".to_owned()),
            ..bragnan_db::AuditEntry::new("chat_app.signal_linked", "success")
        },
    )
    .await?;
    tx.commit().await.map_err(db_err)?;
    Ok(Json(SignalLinked { number, matches }))
}
