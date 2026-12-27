//! The other machines where the sandbox runs (ADR-0209): the list an administrator sees, a machine added by the
//! code it made, a machine removed. The codes are one setting of the instance, sealed whole; nothing here gives a
//! token or a certificate back.

use axum::{
    Json,
    extract::{Path, State},
    http::StatusCode,
};
use bragnan_core::{
    Error,
    config::Config,
    error::ErrorKind,
    sandbox_machines::{self as machines, Machine},
};
use bragnan_identity::session::AuthContext;
use bragnan_sandbox::client::SandboxClient;
use futures_util::future::join_all;
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

use super::{instance_settings as settings, sandbox::BuildImage};
use crate::{
    auth::Authed,
    error::{ApiResult, Problem},
    state::AppState,
};

/// The setting of the instance that holds the codes, and its only field.
pub(super) const SETTING: &str = "sandbox_machines";
const CODES: &str = "codes";

/// Whether a machine takes programs now.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, ToSchema)]
#[serde(rename_all = "snake_case")]
#[schema(as = SandboxMachineState)]
pub enum MachineState {
    Ready,
    /// It answers, and starts nothing: its container engine does not answer, or it turned itself off.
    Off,
    /// It does not answer, or with another certificate than the one of its code.
    Unreachable,
    /// It does not take the token: a new code was made there.
    Refused,
}

/// Another machine that runs programs and browsers.
#[derive(Serialize, ToSchema)]
#[schema(as = SandboxMachine)]
pub struct MachineDto {
    pub name: String,
    /// The host and the port of its address.
    pub address: String,
    /// It does everything, workshops included: this server has no sandbox of its own.
    pub main: bool,
    pub state: MachineState,
    /// `gvisor` or `container`; absent when it does not answer.
    pub isolation: Option<String>,
    /// Programs it can start now.
    pub free_places: Option<u64>,
    /// Where its browser stands, once the browser is on.
    pub browser_image: Option<BuildImage>,
}

#[derive(Serialize, ToSchema)]
#[schema(as = SandboxMachines)]
pub struct Machines {
    /// This server has a sandbox of its own, used when no other machine can take a program.
    pub here: bool,
    /// Why the list cannot be changed here: `managed` (the server's environment sets it) or `by_host`.
    pub locked: Option<String>,
    /// Machines there may be.
    pub most: usize,
    /// Changing the list asks for the password: the sign-in is not recent.
    pub needs_password: bool,
    /// The account has one; without it, one signs in again.
    pub has_password: bool,
    pub machines: Vec<MachineDto>,
}

#[derive(Deserialize, ToSchema)]
#[schema(as = NewSandboxMachine)]
pub struct NewMachine {
    /// The code the machine printed.
    #[schema(value_type = String, format = Password)]
    pub code: String,
    /// Another name than the one in the code.
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub password: Option<String>,
}

#[derive(Deserialize, ToSchema)]
#[schema(as = SandboxMachineRemoval)]
pub struct Removal {
    pub password: Option<String>,
}

fn known(cfg: &Config) -> &[Machine] {
    cfg.sandbox.as_ref().map_or(&[], |s| s.machines.as_slice())
}

/// The clients of the other machines, the main one first when it is one of them.
fn clients(sandbox: &SandboxClient) -> impl Iterator<Item = &SandboxClient> {
    std::iter::once(sandbox)
        .chain(sandbox.others())
        .filter(|c| c.machine().is_some())
}

/// The names of those that take no program now, for Health.
pub(crate) async fn silent(sandbox: &SandboxClient) -> Vec<String> {
    let asked =
        clients(sandbox).filter(|c| c.machine().is_some_and(|m| Some(m.mark()) != main_mark(sandbox)));
    join_all(asked.map(async |c| {
        let name = c.machine().map(|m| m.name.clone())?;
        (state_of(&c.health().await) != MachineState::Ready).then_some(name)
    }))
    .await
    .into_iter()
    .flatten()
    .collect()
}

fn main_mark(sandbox: &SandboxClient) -> Option<String> {
    sandbox.machine().map(Machine::mark)
}

fn state_of(health: &Result<bragnan_sandbox::client::Health, Error>) -> MachineState {
    match health {
        Ok(h) if h.engine && h.off.is_none() && h.starts != Some(false) => MachineState::Ready,
        Ok(_) => MachineState::Off,
        Err(e) if e.kind == ErrorKind::Unauthenticated => MachineState::Refused,
        Err(_) => MachineState::Unreachable,
    }
}

async fn view(state: &AppState, ctx: &AuthContext) -> Result<Machines, Error> {
    let main = state.sandbox.as_ref().and_then(main_mark);
    let shown = state.sandbox.iter().flat_map(clients).map(async |c| {
        let machine = c.machine()?;
        let health = c.health().await;
        let state = state_of(&health);
        let health = health.ok();
        Some(MachineDto {
            name: machine.name.clone(),
            address: machine.place().to_owned(),
            main: main.as_deref() == Some(machine.mark().as_str()),
            state,
            isolation: health.as_ref().map(|h| h.isolation.clone()),
            free_places: health.as_ref().map(|h| h.free_slots),
            browser_image: health.and_then(|h| h.browser_image).map(BuildImage::from),
        })
    });
    let machines = join_all(shown).await.into_iter().flatten().collect();
    let unit = bragnan_settings::catalog::unit(SETTING).ok_or_else(Error::not_found)?;
    let locked = if state.environment.locks(unit.group) {
        Some("by_host")
    } else if state.environment.sets(unit).is_empty() {
        None
    } else {
        Some("managed")
    };
    let (recent, has_password) = super::server::sign_in(state, ctx).await?;
    Ok(Machines {
        here: state.sandbox.as_ref().is_some_and(|s| s.machine().is_none()),
        locked: locked.map(str::to_owned),
        most: machines::MOST,
        needs_password: !recent,
        has_password,
        machines,
    })
}

/// Tries the machines `new` has and `old` does not, each with its own token and certificate, before they are saved.
pub(super) async fn new_ones_answer(old: &Config, new: &Config) -> Result<(), Error> {
    let before: Vec<String> = known(old).iter().map(Machine::mark).collect();
    let added = known(new).iter().filter(|m| !before.contains(&m.mark()));
    join_all(added.map(async |m| match SandboxClient::on(m)?.health().await {
        Ok(_) => Ok(()),
        Err(e) if e.kind == ErrorKind::Unauthenticated => Err(Error::field(CODES, "machine_refused")),
        Err(_) => Err(Error::field(CODES, "machine_silent")),
    }))
    .await
    .into_iter()
    .collect()
}

/// The state of the instance once a setting was changed.
fn now(state: &AppState) -> AppState {
    state
        .live
        .upgrade()
        .map_or_else(|| state.clone(), |live| live.state())
}

/// The other machines that run programs and browsers, and whether each one answers.
#[utoipa::path(get, operation_id = "listSandboxMachines", path = "/api/v1/admin/sandbox/machines", tag = "agent",
    responses((status = 200, body = Machines), (status = 403, body = Problem)))]
pub async fn list(State(state): State<AppState>, Authed(ctx): Authed) -> ApiResult<Json<Machines>> {
    Ok(Json(view(&state, &ctx).await?))
}

/// Adds a machine by the code it made, once it answered with it. Errors name the field: `code` (`not_a_machine`,
/// `machine_known`, `machine_refused`, `machine_silent`, `too_many`), `name` (`invalid`, `taken`), or `setting`
/// when the list is not the administrator's to change (`managed`, `by_host`).
#[utoipa::path(post, operation_id = "addSandboxMachine", path = "/api/v1/admin/sandbox/machines", tag = "agent",
    request_body = NewMachine,
    responses((status = 201, body = Machines), (status = 403, body = Problem), (status = 422, body = Problem),
              (status = 429, body = Problem)))]
pub async fn add(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Json(req): Json<NewMachine>,
) -> ApiResult<(StatusCode, Json<Machines>)> {
    let unit = settings::editable(&state, &ctx, SETTING)?;
    let mut machine = Machine::read(&req.code).ok_or_else(|| Error::field("code", "not_a_machine"))?;
    if let Some(name) = req.name.as_deref().map(str::trim).filter(|n| !n.is_empty()) {
        if !machines::valid_name(name) {
            return Err(Error::field("name", "invalid").into());
        }
        name.clone_into(&mut machine.name);
    }
    let mut all = known(&state.cfg).to_vec();
    if all.len() >= machines::MOST {
        return Err(Error::field("code", "too_many").into());
    }
    if all
        .iter()
        .any(|m| m.mark() == machine.mark() || m.url == machine.url)
    {
        return Err(Error::field("code", "machine_known").into());
    }
    let same = |m: &Machine| m.name.to_lowercase() == machine.name.to_lowercase();
    if all.iter().any(same) {
        return Err(Error::field("name", "taken").into());
    }
    all.push(machine);
    let typed = [(CODES.to_owned(), Some(machines::written(&all).expose().clone()))]
        .into_iter()
        .collect();
    settings::save(&state, &ctx, unit, &typed, req.password)
        .await
        .map_err(|mut e| {
            // What is wrong is in the code that was just pasted.
            for f in e.fields.iter_mut().filter(|f| f.field == CODES) {
                "code".clone_into(&mut f.field);
            }
            e
        })?;
    Ok((StatusCode::CREATED, Json(view(&now(&state), &ctx).await?)))
}

/// Forgets a machine. Browsers that are open there close by themselves a little later.
#[utoipa::path(delete, operation_id = "removeSandboxMachine", path = "/api/v1/admin/sandbox/machines/{name}",
    tag = "agent", params(("name" = String, Path)), request_body = Removal,
    responses((status = 200, body = Machines), (status = 403, body = Problem), (status = 404, body = Problem),
              (status = 422, body = Problem), (status = 429, body = Problem)))]
pub async fn remove(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(name): Path<String>,
    Json(req): Json<Removal>,
) -> ApiResult<Json<Machines>> {
    let unit = settings::editable(&state, &ctx, SETTING)?;
    let mut all = known(&state.cfg).to_vec();
    let before = all.len();
    all.retain(|m| m.name != name);
    if all.len() == before {
        return Err(Error::not_found().into());
    }
    super::server::confirm(&state, &ctx, req.password).await?;
    let values = if all.is_empty() {
        None
    } else {
        let codes = machines::written(&all).expose().clone();
        Some([(CODES, zeroize::Zeroizing::new(codes))].into_iter().collect())
    };
    settings::change(&state, &ctx, unit, values).await?;
    Ok(Json(view(&now(&state), &ctx).await?))
}
