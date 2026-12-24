//! Apps written by the assistant (PL-007, ADR-0032): the person's drafts, their last build, and
//! what only the person decides: installing one for themselves, submitting one to the registry
//! this instance serves (confirmed each time), or downloading it signed to publish elsewhere.
//! Building is the assistant's job, in the sandbox; there is no build route.

use axum::{
    Json,
    extract::{Path, State},
    http::{HeaderMap, HeaderValue, StatusCode, header},
    response::IntoResponse,
};
use bragnan_agent::app_review;
use bragnan_apps::{
    drafts::{self, BuildReport, Draft},
    package,
    publish::CheckStatus,
    review::{Review, State as ReviewState},
};
use bragnan_core::{Error, ErrorKind};
use serde::{Deserialize, Serialize};
use time::OffsetDateTime;
use utoipa::ToSchema;
use uuid::Uuid;

use crate::{
    auth::Authed,
    error::{ApiResult, Problem},
    routes::apps::{ApiNeedDto, api_needs},
    routes::registry::{CheckDto, SubmissionDto, submission_dto},
    state::AppState,
};

#[derive(Serialize, ToSchema)]
#[schema(as = AppDraftFile)]
pub struct FileDto {
    pub path: String,
    pub size: usize,
}

#[derive(Serialize, ToSchema)]
#[schema(as = AppDraftBuild)]
pub struct BuildDto {
    pub revision: i32,
    /// `passed` or `failed`.
    pub status: String,
    /// Where it ended: `manifest`, `compile`, `tests`, `module`, `package` or `done`.
    pub stage: String,
    pub tests: Option<String>,
    pub log: Option<String>,
    pub checks: Vec<CheckDto>,
    /// Paths inside the built package, served by `getAppDraftScreenshot`.
    pub screenshots: Vec<String>,
    pub notes: Vec<String>,
    #[serde(with = "time::serde::rfc3339")]
    #[schema(value_type = String, format = DateTime)]
    pub at: OffsetDateTime,
}

#[derive(Serialize, ToSchema)]
#[schema(as = AppDraftFinding)]
pub struct FindingDto {
    /// `critical`, `high`, `medium` or `low`.
    pub severity: String,
    /// `permissions`, `network`, `secrets`, `hidden`, `instructions`, `injection`, `personal` or `other`.
    pub topic: String,
    pub path: Option<String>,
    pub line: Option<u32>,
    /// What Bragnan found by itself: `hidden_characters`, `packed_code`, `unused_host`,
    /// `personal_email`, `personal_phone`, `personal_iban`, `personal_name` or `personal_link`.
    pub code: Option<String>,
    /// The explanation; for `unused_host`, the address; for something personal, what it is.
    pub detail: String,
}

/// The security review of the current revision (ADR-0115).
#[derive(Serialize, ToSchema)]
#[schema(as = AppDraftReview)]
pub struct ReviewDto {
    /// `running`, `done` or `failed`.
    pub state: String,
    /// Why it failed: `no_model`, `model_without_tools`, `budget`, `cancelled`, `no_answer`,
    /// `interrupted` or `failed`.
    pub problem: Option<String>,
    /// The most serious first.
    pub findings: Vec<FindingDto>,
    /// Files read.
    pub files: usize,
    /// Something critical was found: the draft cannot be published as it is.
    pub blocks: bool,
    /// Something personal was found: it is published as it is only when the person says so.
    pub personal: bool,
    #[serde(with = "time::serde::rfc3339")]
    #[schema(value_type = String, format = DateTime)]
    pub at: OffsetDateTime,
}

fn review_dto(r: &Review) -> ReviewDto {
    ReviewDto {
        state: match r.state {
            ReviewState::Running => "running",
            ReviewState::Done => "done",
            ReviewState::Failed => "failed",
        }
        .into(),
        problem: r.problem.clone(),
        findings: r
            .findings
            .iter()
            .map(|f| FindingDto {
                severity: f.severity.as_str().into(),
                topic: f.topic.as_str().into(),
                path: f.path.clone(),
                line: f.line,
                code: f.code.clone(),
                detail: f.detail.clone(),
            })
            .collect(),
        files: r.files,
        blocks: r.critical(),
        personal: r.holds_personal(),
        at: r.at,
    }
}

#[derive(Serialize, ToSchema)]
#[schema(as = AppDraft)]
pub struct DraftDto {
    pub id: Uuid,
    pub app_id: Option<String>,
    pub version: Option<String>,
    /// The manifest's English name, when it is valid.
    pub name: Option<String>,
    /// The license its manifest names (SPDX), when it is valid.
    pub license: Option<String>,
    pub revision: i32,
    pub files: Vec<FileDto>,
    /// Why the manifest is not valid yet.
    pub manifest_problem: Option<String>,
    /// What the app may do, as the person accepts it on install.
    pub permissions: Vec<String>,
    /// The APIs its page needs, as its permissions name them.
    pub apis: Vec<ApiNeedDto>,
    /// The last build, when it is of the current revision.
    pub build: Option<BuildDto>,
    /// The current revision built and passed: it can be installed or submitted.
    pub built: bool,
    /// Lines that look like secrets (`path:line`): the draft cannot be published while any is left.
    pub secret_lines: Vec<String>,
    /// The last security review, when it is of the current revision. Publishing needs one.
    pub review: Option<ReviewDto>,
    pub submission_id: Option<Uuid>,
    #[serde(with = "time::serde::rfc3339")]
    #[schema(value_type = String, format = DateTime)]
    pub created_at: OffsetDateTime,
    #[serde(with = "time::serde::rfc3339")]
    #[schema(value_type = String, format = DateTime)]
    pub updated_at: OffsetDateTime,
}

#[derive(Serialize, ToSchema)]
#[schema(as = AppDraftFileContent)]
pub struct FileContentDto {
    pub path: String,
    pub content: String,
}

#[derive(Serialize, ToSchema)]
#[schema(as = AppDraftDetail)]
pub struct DetailDto {
    #[serde(flatten)]
    pub draft: DraftDto,
    pub contents: Vec<FileContentDto>,
}

#[derive(Serialize, ToSchema)]
#[schema(as = AppDrafts)]
pub struct DraftsDto {
    pub drafts: Vec<DraftDto>,
    /// The assistant can build apps in Rust here (ADR-0045); JavaScript apps need nothing.
    pub builds: bool,
    /// This instance serves a registry drafts can be submitted to.
    pub registry: bool,
    /// The caller's publisher key (base64), once they have submitted or downloaded a signed app.
    pub publisher_key: Option<String>,
}

fn build_dto(b: &BuildReport) -> BuildDto {
    BuildDto {
        revision: b.revision,
        status: b.status.clone(),
        stage: b.stage.clone(),
        tests: b.tests.clone(),
        log: b.log.clone(),
        checks: b
            .checks
            .iter()
            .map(|c| CheckDto {
                code: c.code.clone(),
                status: match c.status {
                    CheckStatus::Pass => "pass",
                    CheckStatus::Warn => "warn",
                    CheckStatus::Fail => "fail",
                }
                .into(),
                detail: c.detail.clone(),
            })
            .collect(),
        screenshots: b.screenshots.clone(),
        notes: b.notes.clone(),
        at: b.at,
    }
}

pub(crate) fn draft_dto(d: &Draft) -> DraftDto {
    let m = d.manifest();
    DraftDto {
        id: d.id,
        app_id: d.app_id.clone(),
        version: d.version.clone(),
        name: d.name(),
        license: m.as_ref().ok().map(|m| m.license.clone()),
        revision: d.revision,
        files: d
            .files
            .iter()
            .map(|(p, c)| FileDto {
                path: p.clone(),
                size: c.len(),
            })
            .collect(),
        apis: m.as_ref().map(api_needs).unwrap_or_default(),
        permissions: m.as_ref().map(|m| m.permission_list()).unwrap_or_default(),
        manifest_problem: m.err(),
        build: d.build.as_ref().map(build_dto),
        built: d.built(),
        secret_lines: drafts::secret_lines(d),
        review: d.review.as_ref().map(review_dto),
        submission_id: d.submission_id,
        created_at: d.created_at,
        updated_at: d.updated_at,
    }
}

#[utoipa::path(get, operation_id = "listAppDrafts", path = "/api/v1/apps/drafts", tag = "apps",
    responses((status = 200, body = DraftsDto)))]
pub async fn list(State(state): State<AppState>, Authed(ctx): Authed) -> ApiResult<Json<DraftsDto>> {
    let scope = ctx.scope();
    let list = drafts::list(&state.db, scope).await?;
    let on = super::sandbox::features_on(&state, scope).await?;
    Ok(Json(DraftsDto {
        drafts: list.iter().map(draft_dto).collect(),
        builds: on.app_builds,
        registry: state.cfg.apps.registry.is_some(),
        publisher_key: drafts::publisher(&state.db, scope).await?,
    }))
}

#[utoipa::path(get, operation_id = "getAppDraft", path = "/api/v1/apps/drafts/{id}", tag = "apps",
    params(("id" = Uuid, Path)),
    responses((status = 200, body = DetailDto), (status = 404, body = Problem)))]
pub async fn detail(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<DetailDto>> {
    let d = drafts::get(&state.db, ctx.scope(), id).await?;
    Ok(Json(DetailDto {
        draft: draft_dto(&d),
        contents: d
            .files
            .iter()
            .map(|(p, c)| FileContentDto {
                path: p.clone(),
                content: c.clone(),
            })
            .collect(),
    }))
}

#[utoipa::path(delete, operation_id = "deleteAppDraft", path = "/api/v1/apps/drafts/{id}", tag = "apps",
    params(("id" = Uuid, Path)),
    responses((status = 204), (status = 404, body = Problem)))]
pub async fn remove(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
) -> ApiResult<StatusCode> {
    drafts::remove(&state.db, ctx.scope(), id).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(post, operation_id = "reviewAppDraft", path = "/api/v1/apps/drafts/{id}/review", tag = "apps",
    params(("id" = Uuid, Path)),
    responses((status = 202, body = DraftDto, description = "The security review runs; read the draft again to follow it"),
              (status = 404, body = Problem), (status = 409, body = Problem), (status = 422, body = Problem)))]
pub async fn review(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
) -> ApiResult<(StatusCode, Json<DraftDto>)> {
    let d = app_review::start(&state.db, ctx.scope(), id).await?;
    Ok((StatusCode::ACCEPTED, Json(draft_dto(&d))))
}

#[derive(Deserialize, ToSchema)]
#[schema(as = AppDraftInstall)]
pub struct InstallBody {
    /// The permission list the person saw and accepted.
    pub accepted_permissions: Vec<String>,
}

#[utoipa::path(post, operation_id = "installAppDraft", path = "/api/v1/apps/drafts/{id}/install", tag = "apps",
    params(("id" = Uuid, Path)), request_body = InstallBody,
    responses((status = 204), (status = 404, body = Problem), (status = 409, body = Problem)))]
pub async fn install(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
    Json(body): Json<InstallBody>,
) -> ApiResult<StatusCode> {
    let runtime = state.app_runtime()?;
    drafts::install(
        &state.db,
        ctx.scope(),
        &runtime,
        &state.cfg.apps.data_dir,
        id,
        &body.accepted_permissions,
    )
    .await?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize, ToSchema)]
#[schema(as = AppDraftSubmit)]
pub struct SubmitBody {
    /// For the reviewers (up to 4000 characters).
    #[serde(default)]
    pub notes: String,
    /// Another license than the manifest's (SPDX): the draft takes it before it is sent.
    pub license: Option<String>,
    /// The person confirmed they reviewed the app and want it published.
    pub confirm: bool,
    /// The review found something personal in it, and the person wants it sent as it is.
    #[serde(default)]
    pub keep_personal: bool,
}

#[utoipa::path(post, operation_id = "submitAppDraft", path = "/api/v1/apps/drafts/{id}/submit", tag = "apps",
    params(("id" = Uuid, Path)), request_body = SubmitBody,
    responses((status = 201, body = SubmissionDto), (status = 400, body = Problem), (status = 404, body = Problem),
              (status = 409, body = Problem), (status = 422, body = Problem)))]
pub async fn submit(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
    Json(body): Json<SubmitBody>,
) -> ApiResult<(StatusCode, Json<SubmissionDto>)> {
    if !body.confirm {
        return Err(Error::new(
            ErrorKind::Validation,
            "Confirm that you want to publish this app.",
        )
        .into());
    }
    if state.cfg.apps.registry.is_none() {
        return Err(Error::new(
            ErrorKind::NotFound,
            "This instance does not serve an app registry.",
        )
        .into());
    }
    let runtime = state.app_runtime()?;
    if let Some(l) = &body.license {
        drafts::set_license(&state.db, ctx.scope(), id, l).await?;
    }
    let s = drafts::submit(
        &state.db,
        &state.envelope,
        ctx.scope(),
        &runtime,
        id,
        &body.notes,
        body.keep_personal,
    )
    .await?;
    Ok((StatusCode::CREATED, Json(submission_dto(s))))
}

#[utoipa::path(get, operation_id = "downloadAppDraft", path = "/api/v1/apps/drafts/{id}/package", tag = "apps",
    params(("id" = Uuid, Path)),
    responses((status = 200, description = "The package, signed with the caller's publisher key"),
              (status = 404, body = Problem), (status = 409, body = Problem), (status = 422, body = Problem)))]
pub async fn download(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
) -> ApiResult<impl IntoResponse> {
    let (d, bytes) = drafts::signed_package(&state.db, &state.envelope, ctx.scope(), id).await?;
    let name = format!(
        "{}-{}.{}",
        d.app_id.as_deref().unwrap_or("app"),
        d.version.as_deref().unwrap_or("0.0.0"),
        package::EXTENSION
    );
    let mut h = HeaderMap::new();
    h.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("application/octet-stream"),
    );
    // App ids and versions are restricted to letters, digits, dots, dashes and plus signs.
    let disposition = format!("attachment; filename=\"{name}\"");
    h.insert(
        header::CONTENT_DISPOSITION,
        HeaderValue::from_str(&disposition).map_err(|_| Error::new(ErrorKind::Internal, "file name"))?,
    );
    h.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    Ok((h, bytes))
}

#[utoipa::path(get, operation_id = "getAppDraftScreenshot", path = "/api/v1/apps/drafts/{id}/screenshots/{name}", tag = "apps",
    params(("id" = Uuid, Path), ("name" = String, Path)),
    responses((status = 200, description = "A PNG image"), (status = 404, body = Problem)))]
pub async fn screenshot(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path((id, name)): Path<(Uuid, String)>,
) -> ApiResult<impl IntoResponse> {
    let (_, bytes) = drafts::built_package(&state.db, ctx.scope(), id)
        .await
        .map_err(|e| {
            if e.kind == ErrorKind::Conflict {
                Error::not_found()
            } else {
                e
            }
        })?;
    let pkg = package::read(&bytes).map_err(Error::from)?;
    let path = format!("screenshots/{name}");
    if !pkg.manifest.screenshots.contains(&path) || !name.ends_with(".png") {
        return Err(Error::not_found().into());
    }
    let png = pkg.file(&path).ok_or_else(Error::not_found)?.to_vec();
    let mut h = HeaderMap::new();
    h.insert(header::CONTENT_TYPE, HeaderValue::from_static("image/png"));
    h.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    h.insert(
        header::CONTENT_SECURITY_POLICY,
        HeaderValue::from_static("default-src 'none'; sandbox"),
    );
    h.insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("private, no-cache"),
    );
    Ok((h, png))
}
