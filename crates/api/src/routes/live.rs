//! What the views of an answer read from an API, and what its buttons send to one (ADR-0138). The page
//! gives the view as the answer holds it; the server finds it there before anything is asked. The page of
//! an installed app does the same (ADR-0139).

use axum::{
    Json,
    extract::{Path, State},
    http::StatusCode,
};
use bragnan_agent::live::{Live, Place, Press, PressState, State as Read, Why};
use bragnan_core::error::Error;
use bragnan_identity::session::AuthContext;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use time::OffsetDateTime;
use utoipa::ToSchema;
use uuid::Uuid;

use crate::{
    auth::Authed,
    error::{ApiResult, Problem},
    state::AppState,
};

/// The largest view a page names.
const MAX_VIEW: usize = 100_000;

/// A view of an answer, as it is written there.
#[derive(Deserialize, ToSchema)]
pub struct AnswerView {
    /// `table`, `chart`…
    pub name: String,
    /// The body of its block.
    pub body: String,
}

impl AnswerView {
    fn read(&self) -> Result<Value, Error> {
        if self.body.len() > MAX_VIEW {
            return Err(Error::field("body", "too_long"));
        }
        serde_json::from_str(&self.body).map_err(|_| Error::field("body", "invalid"))
    }
}

/// The connection something goes to.
#[derive(Serialize, ToSchema)]
pub struct LiveApi {
    pub id: Uuid,
    pub name: String,
}

#[derive(Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum LiveWhy {
    /// The answer is opened: what was kept will do.
    Opened,
    /// It has been on screen for a while.
    Again,
    /// The person asks for it.
    Pressed,
}

#[derive(Deserialize, ToSchema)]
pub struct ReadLiveView {
    #[serde(flatten)]
    pub view: AnswerView,
    pub why: LiveWhy,
    /// The person lets this view read its API from now on.
    #[serde(default)]
    pub approve: bool,
}

#[derive(Serialize, ToSchema)]
pub struct LiveView {
    pub state: Read,
    /// What the view shows, as if the answer held it.
    pub data: Option<Value>,
    #[serde(with = "time::serde::rfc3339::option")]
    #[schema(value_type = Option<String>, format = DateTime)]
    pub read_at: Option<OffsetDateTime>,
    /// Seconds during which opening the answer again asks nothing.
    pub keep: i32,
    /// Seconds between two readings while it is on screen; 0: never by itself.
    pub every: i32,
    pub api: Option<LiveApi>,
    /// What is read there: `GET /orders`.
    pub asks: String,
    /// Why the last reading failed: `no_connection`, `waiting`, `off`, `no_key`, `unauthorized`,
    /// `not_allowed`, `not_found`, `rate_limited`, `unreachable`, `timeout`, `refused`, `too_large`,
    /// `not_json`, `misfit` or `invalid`.
    pub problem: Option<String>,
}

#[derive(Deserialize, ToSchema)]
pub struct SettleLiveView {
    #[serde(flatten)]
    pub view: AnswerView,
    pub keep: i32,
    pub every: i32,
}

#[derive(Deserialize, ToSchema)]
pub struct PressAnswerButton {
    #[serde(flatten)]
    pub view: AnswerView,
    /// The card the button is on, from 0; none for a form.
    #[serde(default)]
    pub item: Option<usize>,
    pub action: usize,
    /// The values of the form's fields, by their names.
    #[serde(default)]
    #[schema(value_type = Object)]
    pub values: Map<String, Value>,
    /// `read_at` of the data on screen, for a live view.
    #[serde(default, with = "time::serde::rfc3339::option")]
    #[schema(value_type = Option<String>, format = DateTime)]
    pub read_at: Option<OffsetDateTime>,
    /// The person was told where it goes, and agrees.
    #[serde(default)]
    pub approve: bool,
}

#[derive(Serialize, ToSchema)]
pub struct AnswerButtonPressed {
    pub state: PressState,
    pub api: Option<LiveApi>,
    /// What is sent there: `POST /bookings`.
    pub asks: String,
    /// The labels of the fields whose values leave.
    pub fields: Vec<String>,
    /// It is asked every time, not once.
    pub every_time: bool,
    /// Why nothing came of it: the codes of `LiveView`, or `read_only`.
    pub problem: Option<String>,
    /// What the API said of its refusal.
    pub said: Option<String>,
    /// What to tell the person once it is done.
    pub done: Option<String>,
}

pub(super) fn live<'a>(state: &'a AppState, ctx: &AuthContext) -> Live<'a> {
    Live {
        db: &state.db,
        scope: ctx.scope(),
        envelope: &state.envelope,
        private: &state.cfg.api_private,
        tunnels: state.tunnels.as_ref(),
    }
}

async fn read_at(
    state: &AppState,
    ctx: &AuthContext,
    place: Place<'_>,
    b: ReadLiveView,
) -> ApiResult<Json<LiveView>> {
    let why = match b.why {
        LiveWhy::Opened => Why::Opened,
        LiveWhy::Again => Why::Again,
        LiveWhy::Pressed => Why::Pressed,
    };
    let body = b.view.read()?;
    let s = live(state, ctx)
        .show(place, &b.view.name, &body, why, b.approve)
        .await?;
    Ok(Json(LiveView {
        state: s.state,
        data: s.data,
        read_at: s.read_at,
        keep: s.keep,
        every: s.every,
        api: s.api.map(|(id, name)| LiveApi { id, name }),
        asks: s.asks,
        problem: s.problem,
    }))
}

async fn settle_at(
    state: &AppState,
    ctx: &AuthContext,
    place: Place<'_>,
    b: SettleLiveView,
) -> ApiResult<StatusCode> {
    let body = b.view.read()?;
    live(state, ctx)
        .settle(place, &b.view.name, &body, b.keep, b.every)
        .await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn press_at(
    state: &AppState,
    ctx: &AuthContext,
    place: Place<'_>,
    b: PressAnswerButton,
) -> ApiResult<Json<AnswerButtonPressed>> {
    let body = b.view.read()?;
    let press = Press {
        name: &b.view.name,
        body: &body,
        item: b.item,
        action: b.action,
        values: &b.values,
        read_at: b.read_at,
        approve: b.approve,
    };
    let p = live(state, ctx).press(place, press).await?;
    Ok(Json(AnswerButtonPressed {
        state: p.state,
        api: p.api.map(|(id, name)| LiveApi { id, name }),
        asks: p.asks,
        fields: p.fields,
        every_time: p.every_time,
        problem: p.problem,
        said: p.said,
        done: p.done,
    }))
}

/// What a view of an answer shows of an API: kept since the last time, or read now. Only a view the
/// answer holds is read; any other is not found.
#[utoipa::path(post, operation_id = "readLiveView", path = "/api/v1/runs/{id}/live", tag = "runs",
    params(("id" = Uuid, Path)), request_body = ReadLiveView,
    responses((status = 200, body = LiveView), (status = 404, body = Problem)))]
pub async fn read(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
    Json(b): Json<ReadLiveView>,
) -> ApiResult<Json<LiveView>> {
    read_at(&state, &ctx, Place::Run(id), b).await
}

/// How long a live view keeps what it read, and how often it is read again while it is on screen.
#[utoipa::path(put, operation_id = "settleLiveView", path = "/api/v1/runs/{id}/live", tag = "runs",
    params(("id" = Uuid, Path)), request_body = SettleLiveView,
    responses((status = 204), (status = 404, body = Problem), (status = 422, body = Problem)))]
pub async fn settle(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
    Json(b): Json<SettleLiveView>,
) -> ApiResult<StatusCode> {
    settle_at(&state, &ctx, Place::Run(id), b).await
}

/// The person presses a button of an answer that sends to an API they connected. Asked first where it
/// goes, once for each button, every time to delete; only the values of the form's own fields leave.
#[utoipa::path(post, operation_id = "pressAnswerButton", path = "/api/v1/runs/{id}/press", tag = "runs",
    params(("id" = Uuid, Path)), request_body = PressAnswerButton,
    responses((status = 200, body = AnswerButtonPressed), (status = 404, body = Problem),
              (status = 409, body = Problem), (status = 422, body = Problem)))]
pub async fn press(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
    Json(b): Json<PressAnswerButton>,
) -> ApiResult<Json<AnswerButtonPressed>> {
    press_at(&state, &ctx, Place::Run(id), b).await
}

/// What a view of the page of an installed app shows of an API, through the connection its person chose.
#[utoipa::path(post, operation_id = "readAppLiveView", path = "/api/v1/apps/{app_id}/live", tag = "apps",
    params(("app_id" = String, Path)), request_body = ReadLiveView,
    responses((status = 200, body = LiveView), (status = 403, body = Problem), (status = 404, body = Problem)))]
pub async fn read_app(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(app_id): Path<String>,
    Json(b): Json<ReadLiveView>,
) -> ApiResult<Json<LiveView>> {
    read_at(&state, &ctx, Place::App(&app_id), b).await
}

/// How long a live view of an app's page keeps what it read, and how often it is read again.
#[utoipa::path(put, operation_id = "settleAppLiveView", path = "/api/v1/apps/{app_id}/live", tag = "apps",
    params(("app_id" = String, Path)), request_body = SettleLiveView,
    responses((status = 204), (status = 403, body = Problem), (status = 404, body = Problem),
              (status = 422, body = Problem)))]
pub async fn settle_app(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(app_id): Path<String>,
    Json(b): Json<SettleLiveView>,
) -> ApiResult<StatusCode> {
    settle_at(&state, &ctx, Place::App(&app_id), b).await
}

/// The person presses a button of the page of an app that sends to an API. What it sends was accepted
/// when the app was installed; deleting is asked every time.
#[utoipa::path(post, operation_id = "pressAppButton", path = "/api/v1/apps/{app_id}/press", tag = "apps",
    params(("app_id" = String, Path)), request_body = PressAnswerButton,
    responses((status = 200, body = AnswerButtonPressed), (status = 403, body = Problem),
              (status = 404, body = Problem), (status = 409, body = Problem), (status = 422, body = Problem)))]
pub async fn press_app(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(app_id): Path<String>,
    Json(b): Json<PressAnswerButton>,
) -> ApiResult<Json<AnswerButtonPressed>> {
    press_at(&state, &ctx, Place::App(&app_id), b).await
}
