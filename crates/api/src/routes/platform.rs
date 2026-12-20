//! The self-hosting platform this instance runs on (ADR-0064): an administrator connects Bragnan
//! to its API, then updates Bragnan or turns its optional services on and off from
//! Administration. Administrators only; the assistant has no tool that reaches this.

use axum::{Json, extract::State, http::StatusCode};
use bragnan_core::error::{ErrorKind, FieldError};
use bragnan_core::{Error, redact::Secret};
use bragnan_db::db_err;
use bragnan_identity::{password, session::AuthContext};
use bragnan_platforms::store::{self, Change, ChangeState, Connection};
use bragnan_platforms::{Error as PlatformError, Installation, Platform, Service, Variable, Version};
use serde::{Deserialize, Serialize};
use time::OffsetDateTime;
use utoipa::ToSchema;

use crate::{
    auth::Authed,
    error::{ApiResult, Problem},
    state::AppState,
};

const CURRENT: &str = env!("CARGO_PKG_VERSION");

/// Which optional services run, or should run.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, ToSchema)]
#[schema(as = PlatformServices)]
pub struct Services {
    /// ClamAV, which checks every file added.
    pub antivirus: bool,
    /// Speech on this server.
    pub voice: bool,
    /// Models that run on this server (ADR-0087).
    #[serde(default)]
    pub models: bool,
}

/// The platform this instance runs on, what Bragnan can do through it, and the connection.
#[derive(Serialize, ToSchema)]
#[schema(as = PlatformSettings)]
pub struct PlatformDto {
    /// `coolify`, `dokploy` or `openship`; absent on every other kind of install, where nothing
    /// else here applies.
    #[schema(value_type = Option<String>)]
    pub platform: Option<Platform>,
    pub current_version: &'static str,
    /// Why the platform cannot update Bragnan for you: `old_template` (deployed with a template
    /// without `BRAGNAN_VERSION`, or with the all-in-one image). Absent when it can.
    pub update_blocked: Option<&'static str>,
    /// Why optional services cannot be changed here: `old_template`, `custom_profiles` (somebody
    /// added profiles to `COMPOSE_PROFILES`) or `not_supported` (OpenShip). Absent when they can.
    pub services_blocked: Option<&'static str>,
    /// The optional services that are on now.
    pub services: Services,
    /// Whether turning a service off also stops its container. Dokploy leaves it running, unused,
    /// until somebody stops the deployment there.
    pub stops_services: bool,
    /// The template has the service that runs models on this server; older ones do not.
    pub offers_models: bool,
    /// This deployment's id when the platform gave it: no need to ask for it.
    pub known_resource_id: Option<String>,
    /// Absent until an administrator connects the platform.
    pub connection: Option<Connection>,
    /// The last change asked for through the platform.
    pub change: Option<Change>,
}

#[derive(Deserialize, ToSchema)]
#[schema(as = ConnectPlatformRequest)]
pub struct ConnectRequest {
    /// The address of the platform's dashboard. Any page of it works: only the scheme, the host
    /// and the port are kept.
    pub address: String,
    /// May be left out to keep the saved token, when the address stays the same.
    #[serde(default)]
    pub token: Option<String>,
    /// This deployment's id on the platform, when Bragnan cannot find it by itself.
    #[serde(default)]
    pub resource_id: Option<String>,
    /// The account password: the token acts on the platform.
    pub password: String,
}

#[derive(Deserialize, ToSchema)]
#[schema(as = PlatformUpdateRequest)]
pub struct UpdateRequest {
    /// One of the releases of `getUpdates`.
    pub version: String,
}

fn admin_only(ctx: &AuthContext) -> Result<(), Error> {
    if ctx.is_instance_admin {
        Ok(())
    } else {
        Err(Error::forbidden())
    }
}

/// A refusal with a stable field code, for what is not a mistake in a form.
pub(crate) fn conflict(field: &str, code: &str, message: &str) -> Error {
    let mut e = Error::new(ErrorKind::Conflict, message);
    e.fields = vec![FieldError {
        field: field.into(),
        code: code.into(),
    }];
    e
}

/// The installation, for administrators of an instance that runs on a platform.
fn installed<'a>(state: &'a AppState, ctx: &AuthContext) -> Result<&'a Installation, Error> {
    admin_only(ctx)?;
    state.cfg.platform.as_ref().ok_or_else(|| {
        conflict(
            "platform",
            "not_on_platform",
            "This instance does not run on Coolify, Dokploy or OpenShip.",
        )
    })
}

fn update_blocked(i: &Installation) -> Option<&'static str> {
    (!i.can_update()).then_some("old_template")
}

fn services_blocked(i: &Installation) -> Option<&'static str> {
    if i.can_change_services() {
        None
    } else if i.platform == Platform::Openship {
        Some("not_supported")
    } else if i.version.is_none() || i.profiles.is_none() {
        Some("old_template")
    } else {
        Some("custom_profiles")
    }
}

/// The message of a platform's error, under the field an administrator can correct.
pub(crate) fn field_code(e: PlatformError) -> &'static str {
    match e {
        PlatformError::Unauthorized => "platform_unauthorized",
        PlatformError::Forbidden => "platform_forbidden",
        PlatformError::ApiDisabled => "platform_api_disabled",
        PlatformError::Unreachable => "platform_unreachable",
        PlatformError::HttpsRequired => "platform_https_required",
        PlatformError::Redirected => "platform_redirected",
        PlatformError::NotFound => "platform_not_found",
        PlatformError::Refused => "platform_refused",
        PlatformError::Unexpected => "platform_unexpected",
    }
}

fn in_form(e: PlatformError) -> Error {
    let field = match e {
        PlatformError::Unauthorized | PlatformError::Forbidden => "token",
        PlatformError::NotFound | PlatformError::Refused => "resource_id",
        _ => "address",
    };
    Error::field(field, field_code(e))
}

async fn view(state: &AppState, ctx: &AuthContext) -> Result<PlatformDto, Error> {
    let Some(i) = &state.cfg.platform else {
        return Ok(PlatformDto {
            platform: None,
            current_version: CURRENT,
            update_blocked: None,
            services_blocked: None,
            services: Services {
                antivirus: false,
                voice: false,
                models: false,
            },
            offers_models: false,
            stops_services: false,
            known_resource_id: None,
            connection: None,
            change: None,
        });
    };
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let mut connection = connection(&mut tx, i).await?;
    let mut change = connection.as_mut().and_then(|c| c.change.take());
    // This server may be the new one: the change is over, whatever the platform says.
    if let Some(c) = &mut change
        && c.state == ChangeState::Running
        && c.reached(i, CURRENT)
    {
        store::finish(&mut tx, ChangeState::Succeeded, None).await?;
        c.state = ChangeState::Succeeded;
        c.finished_at = Some(OffsetDateTime::now_utc());
    }
    tx.commit().await.map_err(db_err)?;
    Ok(PlatformDto {
        platform: Some(i.platform),
        current_version: CURRENT,
        update_blocked: update_blocked(i),
        services_blocked: services_blocked(i),
        services: Services {
            antivirus: i.has(Service::Antivirus),
            voice: i.has(Service::Voice),
            models: i.has(Service::Models),
        },
        offers_models: i.offers_models,
        stops_services: i.platform == Platform::Coolify,
        known_resource_id: i.resource_id.clone(),
        connection,
        change,
    })
}

/// The saved connection, unless it is of another platform: the data was moved to this one.
async fn connection(tx: &mut bragnan_db::Tx, i: &Installation) -> Result<Option<Connection>, Error> {
    Ok(store::read(tx)
        .await?
        .filter(|c| c.platform == i.platform.as_str()))
}

pub(crate) async fn open(
    state: &AppState,
    ctx: &AuthContext,
    i: &Installation,
) -> Result<Option<(Connection, Secret<String>)>, Error> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let open = store::open(&mut tx, &state.envelope).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(open.filter(|(c, _)| c.platform == i.platform.as_str()))
}

fn not_connected() -> Error {
    conflict(
        "platform",
        "platform_not_connected",
        "Connect Bragnan to the platform first.",
    )
}

#[utoipa::path(get, operation_id = "getPlatform", path = "/api/v1/admin/platform", tag = "health",
    responses((status = 200, body = PlatformDto), (status = 403, body = Problem)))]
pub async fn get_platform(
    State(state): State<AppState>,
    Authed(ctx): Authed,
) -> ApiResult<Json<PlatformDto>> {
    admin_only(&ctx)?;
    Ok(Json(view(&state, &ctx).await?))
}

#[utoipa::path(put, operation_id = "connectPlatform", path = "/api/v1/admin/platform", tag = "health",
    request_body = ConnectRequest,
    description = "Tests the address and the token, then saves them. Nothing is saved when the test fails.",
    responses((status = 200, body = PlatformDto), (status = 403, body = Problem), (status = 409, body = Problem),
              (status = 422, body = Problem), (status = 429, body = Problem)))]
pub async fn connect(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Json(req): Json<ConnectRequest>,
) -> ApiResult<Json<PlatformDto>> {
    let i = installed(&state, &ctx)?;
    if !state.auth_limiter.check(&format!("reauth|{}", ctx.user_id)) {
        return Err(Error::new(ErrorKind::RateLimited, "Too many attempts. Try again later.").into());
    }
    if !password::verify_user(&state.db, ctx.user_id, req.password).await? {
        return Err(Error::field("password", "incorrect").into());
    }
    let address =
        bragnan_platforms::check_address(&req.address).ok_or_else(|| Error::field("address", "invalid"))?;
    let token = match req.token.as_deref().map(str::trim).filter(|t| !t.is_empty()) {
        Some(t) => Secret::new(store::clean_token(t).ok_or_else(|| Error::field("token", "invalid"))?),
        // The saved token never goes to another address than the one it was typed for.
        None => match open(&state, &ctx, i).await? {
            Some((saved, token)) if saved.address == address => token,
            _ => return Err(Error::field("token", "required").into()),
        },
    };
    let typed = req
        .resource_id
        .as_deref()
        .map(str::trim)
        .filter(|id| !id.is_empty());
    let resource = match typed {
        Some(id) if !bragnan_platforms::valid_resource(id) => {
            return Err(Error::field("resource_id", "invalid").into());
        }
        Some(id) => id.to_owned(),
        None => {
            let found = bragnan_platforms::find(i, &address, Secret::new(token.expose().clone()))
                .await
                .map_err(in_form)?;
            match found.as_slice() {
                [one] => one.id.clone(),
                _ => return Err(Error::field("resource_id", "required").into()),
            }
        }
    };
    let found = bragnan_platforms::connect(
        i.platform,
        &address,
        Secret::new(token.expose().clone()),
        &resource,
    )
    .map_err(in_form)?
    .test()
    .await
    .map_err(in_form)?;
    let mut tx = state.db.scoped(ctx.scope()).await?;
    store::save(
        &mut tx,
        &state.envelope,
        ctx.scope(),
        i.platform,
        &address,
        &token,
        &found,
    )
    .await?;
    tx.commit().await.map_err(db_err)?;
    Ok(Json(view(&state, &ctx).await?))
}

#[utoipa::path(delete, operation_id = "disconnectPlatform", path = "/api/v1/admin/platform", tag = "health",
    description = "Forgets the address and the token. Delete the token on the platform too.",
    responses((status = 204), (status = 403, body = Problem), (status = 409, body = Problem)))]
pub async fn disconnect(State(state): State<AppState>, Authed(ctx): Authed) -> ApiResult<StatusCode> {
    installed(&state, &ctx)?;
    let mut tx = state.db.scoped(ctx.scope()).await?;
    store::delete(&mut tx, ctx.scope()).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(post, operation_id = "testPlatform", path = "/api/v1/admin/platform/test", tag = "health",
    description = "Tests the saved connection; the outcome is in `connection.last_test_error`.",
    responses((status = 200, body = PlatformDto), (status = 403, body = Problem), (status = 409, body = Problem)))]
pub async fn test(State(state): State<AppState>, Authed(ctx): Authed) -> ApiResult<Json<PlatformDto>> {
    let i = installed(&state, &ctx)?;
    let (c, token) = open(&state, &ctx, i).await?.ok_or_else(not_connected)?;
    let outcome = match bragnan_platforms::connect(i.platform, &c.address, token, &c.resource_id) {
        Ok(client) => client.test().await.map(|_| ()),
        Err(e) => Err(e),
    };
    let mut tx = state.db.scoped(ctx.scope()).await?;
    store::record_test(&mut tx, outcome).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(Json(view(&state, &ctx).await?))
}

/// Writes one variable on the platform and deploys. When the deployment is refused, the variable
/// goes back to what runs now, so that a later deployment by hand changes nothing by surprise.
async fn apply(state: AppState, ctx: AuthContext, variable: Variable, before: Variable) -> Result<(), Error> {
    let i = installed(&state, &ctx)?.clone();
    let (c, token) = open(&state, &ctx, &i).await?.ok_or_else(not_connected)?;
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let started = store::begin(&mut tx, ctx.scope(), &variable).await?;
    tx.commit().await.map_err(db_err)?;
    if !started {
        return Err(conflict(
            "platform",
            "platform_change_running",
            "Another change is in progress on the platform.",
        ));
    }
    tracing::warn!(platform = i.platform.as_str(), name = variable.name(), value = %variable.value(),
        "change asked through the platform");
    let outcome = async {
        let client = bragnan_platforms::connect(i.platform, &c.address, token, &c.resource_id)?;
        client.set(vec![variable]).await?;
        match client.deploy().await {
            Ok(d) => Ok(d),
            Err(e) => {
                if let Err(undo) = client.set(vec![before]).await {
                    tracing::warn!(error = undo.code(), "the platform kept the refused change");
                }
                Err(e)
            }
        }
    }
    .await;
    let mut tx = state.db.scoped(ctx.scope()).await?;
    store::requested(&mut tx, ctx.scope(), &outcome).await?;
    tx.commit().await.map_err(db_err)?;
    outcome.map(|_| ()).map_err(|e| {
        conflict(
            "platform",
            field_code(e),
            "The platform did not accept the change.",
        )
    })
}

/// Runs [`apply`] to its end even when the browser goes away in the middle.
async fn apply_whole(
    state: &AppState,
    ctx: &AuthContext,
    variable: Variable,
    before: Variable,
) -> Result<(), Error> {
    tokio::spawn(apply(state.clone(), *ctx, variable, before))
        .await
        .map_err(Error::internal)?
}

#[utoipa::path(post, operation_id = "updateWithPlatform", path = "/api/v1/admin/platform/update", tag = "health",
    request_body = UpdateRequest,
    description = "Sets the version on the platform and deploys it. Follow it with getPlatformChange: Bragnan \
                   restarts on the way, so requests fail for a moment.",
    responses((status = 202, body = PlatformDto), (status = 403, body = Problem), (status = 409, body = Problem),
              (status = 422, body = Problem)))]
pub async fn update(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Json(req): Json<UpdateRequest>,
) -> ApiResult<(StatusCode, Json<PlatformDto>)> {
    let i = installed(&state, &ctx)?;
    if update_blocked(i).is_some() {
        return Err(conflict(
            "platform",
            "platform_old_template",
            "This deployment's template does not take its version from a variable.",
        )
        .into());
    }
    let variable = Variable::version(&req.version).map_err(|_| Error::field("version", "invalid"))?;
    let before = Variable::version(CURRENT).map_err(Error::internal)?;
    // Only a release of the signed list, and only forward: going back can need a backup.
    let offered = super::updates::offered(&state).await?;
    let newer = Version::parse(&req.version)
        .ok()
        .zip(Version::parse(CURRENT).ok())
        .is_some_and(|(to, from)| to > from);
    if !newer || !offered.iter().any(|r| r.version == req.version) {
        return Err(Error::field("version", "unknown_release").into());
    }
    apply_whole(&state, &ctx, variable, before).await?;
    Ok((StatusCode::ACCEPTED, Json(view(&state, &ctx).await?)))
}

#[utoipa::path(put, operation_id = "setPlatformServices", path = "/api/v1/admin/platform/services", tag = "health",
    request_body = Services,
    description = "Chooses the optional services on the platform and deploys. Follow it with getPlatformChange. \
                   Nothing happens when they are the ones that run.",
    responses((status = 202, body = PlatformDto), (status = 403, body = Problem), (status = 409, body = Problem)))]
pub async fn set_services(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Json(req): Json<Services>,
) -> ApiResult<(StatusCode, Json<PlatformDto>)> {
    let i = installed(&state, &ctx)?;
    if let Some(code) = services_blocked(i) {
        let code = match code {
            "not_supported" => "platform_no_services",
            "custom_profiles" => "platform_custom_profiles",
            _ => "platform_old_template",
        };
        return Err(conflict(
            "platform",
            code,
            "The optional services of this deployment cannot be changed here.",
        )
        .into());
    }
    if req.models && !i.offers_models {
        return Err(conflict(
            "platform",
            "platform_old_template",
            "The template this deployment was made with has no service for models.",
        )
        .into());
    }
    let wanted = [
        (Service::Antivirus, req.antivirus),
        (Service::Voice, req.voice),
        (Service::Models, req.models),
    ]
    .into_iter()
    .filter_map(|(s, on)| on.then_some(s))
    .collect();
    let variable = Variable::Services(wanted);
    let before = Variable::Services(i.services().into_iter().collect());
    if variable != before {
        apply_whole(&state, &ctx, variable, before).await?;
    }
    Ok((StatusCode::ACCEPTED, Json(view(&state, &ctx).await?)))
}

#[utoipa::path(get, operation_id = "getPlatformChange", path = "/api/v1/admin/platform/change", tag = "health",
    description = "Asks the platform where the last change stands. It has succeeded once this server is the new one.",
    responses((status = 200, body = Option<Change>), (status = 403, body = Problem), (status = 409, body = Problem)))]
pub async fn change(State(state): State<AppState>, Authed(ctx): Authed) -> ApiResult<Json<Option<Change>>> {
    let i = installed(&state, &ctx)?;
    let Some((mut c, token)) = open(&state, &ctx, i).await? else {
        return Ok(Json(None));
    };
    let Some(mut change) = c.change.take() else {
        return Ok(Json(None));
    };
    if change.state != ChangeState::Running {
        return Ok(Json(Some(change)));
    }
    let reached = change.reached(i, CURRENT);
    let answer = if reached {
        Ok(bragnan_platforms::State::Succeeded)
    } else {
        let deployment = bragnan_platforms::Deployment {
            id: change.deployment.clone(),
            requested_at: change.requested_at,
        };
        match bragnan_platforms::connect(i.platform, &c.address, token, &c.resource_id) {
            Ok(client) => client.deployment(&deployment).await,
            Err(e) => Err(e),
        }
    };
    let now = OffsetDateTime::now_utc();
    let (settled, error) = change.settle(reached, answer, now);
    change.error = error.map(str::to_owned);
    if settled != ChangeState::Running {
        let mut tx = state.db.scoped(ctx.scope()).await?;
        store::finish(&mut tx, settled, error).await?;
        tx.commit().await.map_err(db_err)?;
        change.state = settled;
        change.finished_at = Some(now);
    }
    Ok(Json(Some(change)))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;

    /// The web app shows `errors.fields.<code>`; change errors are shown with the same prefix.
    #[test]
    fn every_code_has_a_message() {
        let catalog: serde_json::Value =
            serde_json::from_str(include_str!("../../../../packages/i18n/messages/en.json")).unwrap();
        let fields = &catalog["errors"]["fields"];
        let all = [
            PlatformError::Unauthorized,
            PlatformError::Forbidden,
            PlatformError::ApiDisabled,
            PlatformError::Unreachable,
            PlatformError::HttpsRequired,
            PlatformError::Redirected,
            PlatformError::NotFound,
            PlatformError::Refused,
            PlatformError::Unexpected,
        ];
        let mut codes: Vec<String> = all.iter().map(|e| format!("platform_{}", e.code())).collect();
        for (e, code) in all.iter().zip(&codes) {
            assert_eq!(field_code(*e), code);
        }
        codes.extend(
            [
                "platform_deployment_failed",
                "platform_not_applied",
                "platform_timed_out",
                "platform_not_connected",
                "platform_change_running",
                "platform_old_template",
                "platform_custom_profiles",
                "platform_no_services",
                "not_on_platform",
                "unknown_release",
            ]
            .map(str::to_owned),
        );
        let missing: Vec<_> = codes.iter().filter(|c| !fields[c.as_str()].is_string()).collect();
        assert!(missing.is_empty(), "{missing:?}");
    }
}
