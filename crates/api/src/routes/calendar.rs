//! Calendars (ADR-0071): the person's own calendar, and the accounts they connect (Google,
//! Outlook through Microsoft Graph, CalDAV servers, ICS links read only), their calendars, and
//! the events of a range with repeating events expanded. Passwords and ICS addresses are sealed
//! and never returned; tokens stay in the OAuth connection. Events are written at the service
//! first, then kept here.

use axum::{
    Json,
    extract::{Path, Query, State},
    http::StatusCode,
};
use bragnan_agent::ways;
use bragnan_calendar::store::{self, Account, Calendar, Event, NewAccount, Occurrence, Secret};
use bragnan_calendar::write::{Change, Repeat};
use bragnan_calendar::{EventTime, Failure, Kind, Settings, caldav, google, graph, ics, sync};
use bragnan_core::{Error, ErrorKind};
use bragnan_db::{Scope, db_err};
use bragnan_oauth::Provider;
use serde::{Deserialize, Serialize};
use time::OffsetDateTime;
use utoipa::{IntoParams, ToSchema};
use uuid::Uuid;
use zeroize::Zeroizing;

use crate::{
    auth::Authed,
    error::{ApiResult, Problem},
    state::AppState,
};

/// Each call reaches another service: limited like sign-in attempts.
fn limit(state: &AppState, user: Uuid) -> Result<(), Error> {
    if !state.auth_limiter.check(&format!("calendar|{user}")) {
        return Err(Error::new(
            ErrorKind::RateLimited,
            "Too many attempts. Try again in a few minutes.",
        ));
    }
    Ok(())
}

#[derive(Serialize, ToSchema)]
#[schema(as = CalendarProviders)]
pub struct ProvidersDto {
    /// Sign-in with Google is set up by the administrator.
    pub google: bool,
    /// Sign-in with Microsoft is set up by the administrator.
    pub microsoft: bool,
}

#[derive(Serialize, ToSchema)]
#[schema(as = CalendarAccounts)]
pub struct AccountsDto {
    /// The person's own calendar comes first.
    pub accounts: Vec<Account>,
    pub calendars: Vec<Calendar>,
    pub providers: ProvidersDto,
}

async fn accounts_dto(state: &AppState, scope: Scope) -> Result<AccountsDto, Error> {
    let mut tx = state.db.scoped(scope).await?;
    store::ensure_local(&mut tx, scope).await?;
    let accounts = store::list_accounts(&mut tx).await?;
    let calendars = store::list_calendars(&mut tx).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(AccountsDto {
        accounts,
        calendars,
        providers: ProvidersDto {
            google: state.oauth.google.is_some(),
            microsoft: state.oauth.microsoft.is_some(),
        },
    })
}

#[utoipa::path(get, operation_id = "listCalendarAccounts", path = "/api/v1/calendar/accounts", tag = "calendar",
    responses((status = 200, body = AccountsDto), (status = 401, body = Problem)))]
pub async fn list(State(state): State<AppState>, Authed(ctx): Authed) -> ApiResult<Json<AccountsDto>> {
    Ok(Json(accounts_dto(&state, ctx.scope()).await?))
}

#[derive(Deserialize, ToSchema)]
#[schema(as = NewCalendarAccount)]
pub struct CreateBody {
    /// `caldav` or `ics` (Google and Outlook sign in through `/calendar/accounts/oauth`).
    pub kind: String,
    #[serde(default)]
    pub label: String,
    /// CalDAV: the server, the principal or a calendar address. ICS: the link (kept secret).
    pub url: String,
    /// CalDAV only.
    pub username: Option<String>,
    /// CalDAV only (an app password at iCloud and Fastmail). Never returned.
    pub password: Option<String>,
}

fn caldav_url(url: &str) -> Result<String, Error> {
    let u = url::Url::parse(url.trim()).map_err(|_| Error::field("url", "invalid"))?;
    if !matches!(u.scheme(), "https" | "http") || u.host_str().is_none() || url.len() > 2000 {
        return Err(Error::field("url", "invalid"));
    }
    if !u.username().is_empty() || u.password().is_some() {
        // A password in an address would be stored in the clear.
        return Err(Error::field("url", "invalid"));
    }
    Ok(u.into())
}

/// A failure while checking an account names the field to fix.
fn checked(f: Failure, kind: Kind) -> Error {
    match (f, kind) {
        (Failure::AuthFailed, Kind::Caldav) => Error::field("password", "auth_failed"),
        (f, _) => f.into_field("url"),
    }
}

/// How the calendars and the address books of this person are reached: by their way out, if they have one for them.
pub(crate) async fn by(state: &AppState, scope: Scope) -> Result<Settings, Error> {
    ways::calendars(&state.db, scope, &state.envelope, &state.calendar).await
}

/// Syncs an account now; a failure of its service is recorded on it.
async fn sync_account(state: &AppState, scope: Scope, id: Uuid) -> Result<(), Error> {
    let by = by(state, scope).await?;
    let _ = sync::account(&state.db, &state.envelope, &by, scope, id).await?;
    Ok(())
}

/// Syncs an account just made or signed in again.
async fn first_sync(state: &AppState, scope: Scope, id: Uuid) {
    if let Err(e) = sync_account(state, scope, id).await {
        tracing::warn!(error = %e.message, "first calendar sync failed");
    }
}

#[utoipa::path(post, operation_id = "createCalendarAccount", path = "/api/v1/calendar/accounts", tag = "calendar",
    request_body = CreateBody,
    responses((status = 201, body = Account), (status = 422, body = Problem), (status = 429, body = Problem)))]
pub async fn create(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Json(body): Json<CreateBody>,
) -> ApiResult<(StatusCode, Json<Account>)> {
    let kind = match body.kind.as_str() {
        "caldav" => Kind::Caldav,
        "ics" => Kind::Ics,
        _ => return Err(Error::field("kind", "invalid").into()),
    };
    if body.label.trim().chars().count() > 80 {
        return Err(Error::field("label", "too_long").into());
    }
    let scope = ctx.scope();
    let new = match kind {
        Kind::Caldav => {
            let url = caldav_url(&body.url)?;
            let username = body
                .username
                .as_deref()
                .map(str::trim)
                .unwrap_or_default()
                .to_owned();
            if username.is_empty() {
                return Err(Error::field("username", "required").into());
            }
            if username.chars().count() > 200 {
                return Err(Error::field("username", "too_long").into());
            }
            let password = Zeroizing::new(body.password.clone().unwrap_or_default());
            if password.is_empty() {
                return Err(Error::field("password", "required").into());
            }
            if password.len() > 1000 {
                return Err(Error::field("password", "too_long").into());
            }
            limit(&state, ctx.user_id)?;
            let conn = caldav::Conn {
                settings: &by(&state, scope).await?,
                username: &username,
                password: &password,
            };
            caldav::discover(&conn, &url)
                .await
                .map_err(|f| checked(f, kind))?;
            NewAccount {
                kind,
                label: body.label.clone(),
                url: Some(url),
                username: Some(username),
                secret: Some(Secret {
                    password: Some(password.to_string()),
                    url: None,
                }),
                oauth_connection_id: None,
            }
        }
        _ => {
            if body.url.trim().is_empty() {
                return Err(Error::field("url", "required").into());
            }
            if body.url.len() > 2000 {
                return Err(Error::field("url", "too_long").into());
            }
            let url = ics::normalise(&body.url).map_err(|_| Error::field("url", "invalid"))?;
            limit(&state, ctx.user_id)?;
            let feed = ics::fetch(&by(&state, scope).await?, &url, None)
                .await
                .map_err(|f| checked(f, kind))?
                .ok_or_else(|| Error::field("url", "protocol"))?;
            let name = feed.calendar.name.clone();
            NewAccount {
                kind,
                label: if body.label.trim().is_empty() {
                    name
                } else {
                    body.label.clone()
                },
                url: None,
                username: None,
                secret: Some(Secret {
                    password: None,
                    url: Some(url),
                }),
                oauth_connection_id: None,
            }
        }
    };
    let mut tx = state.db.scoped(scope).await?;
    let account = store::create_account(&mut tx, &state.envelope, scope, new).await?;
    tx.commit().await.map_err(db_err)?;
    first_sync(&state, scope, account.id).await;
    let mut tx = state.db.scoped(scope).await?;
    let account = store::get_account(&mut tx, account.id).await?;
    tx.commit().await.map_err(db_err)?;
    Ok((StatusCode::CREATED, Json(account)))
}

#[derive(Deserialize, ToSchema)]
#[schema(as = CalendarAccountUpdate)]
pub struct UpdateBody {
    pub label: Option<String>,
    /// CalDAV: a new password, checked before it is kept.
    pub password: Option<String>,
}

#[utoipa::path(patch, operation_id = "updateCalendarAccount", path = "/api/v1/calendar/accounts/{id}",
    tag = "calendar", params(("id" = Uuid, Path)), request_body = UpdateBody,
    responses((status = 200, body = Account), (status = 404, body = Problem), (status = 422, body = Problem)))]
pub async fn update(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
    Json(body): Json<UpdateBody>,
) -> ApiResult<Json<Account>> {
    let scope = ctx.scope();
    let mut tx = state.db.scoped(scope).await?;
    let current = store::get_account(&mut tx, id).await?;
    tx.commit().await.map_err(db_err)?;
    let secret = match body.password.as_deref().filter(|p| !p.is_empty()) {
        Some(_) if current.kind() != Kind::Caldav => return Err(Error::field("password", "invalid").into()),
        Some(p) => {
            if p.len() > 1000 {
                return Err(Error::field("password", "too_long").into());
            }
            limit(&state, ctx.user_id)?;
            let username = current.username.clone().unwrap_or_default();
            let conn = caldav::Conn {
                settings: &by(&state, scope).await?,
                username: &username,
                password: p,
            };
            caldav::discover(&conn, current.url.as_deref().unwrap_or_default())
                .await
                .map_err(|f| checked(f, Kind::Caldav))?;
            Some(Secret {
                password: Some(p.to_owned()),
                url: None,
            })
        }
        None => None,
    };
    if current.kind() == Kind::Local && body.label.is_some() {
        return Err(Error::field("label", "invalid").into());
    }
    let changed_secret = secret.is_some();
    let mut tx = state.db.scoped(scope).await?;
    let account = store::update_account(
        &mut tx,
        &state.envelope,
        scope,
        id,
        body.label.as_deref(),
        secret,
        None,
    )
    .await?;
    tx.commit().await.map_err(db_err)?;
    if changed_secret {
        first_sync(&state, scope, id).await;
        let mut tx = state.db.scoped(scope).await?;
        let account = store::get_account(&mut tx, id).await?;
        tx.commit().await.map_err(db_err)?;
        return Ok(Json(account));
    }
    Ok(Json(account))
}

#[utoipa::path(delete, operation_id = "deleteCalendarAccount", path = "/api/v1/calendar/accounts/{id}",
    tag = "calendar", params(("id" = Uuid, Path)),
    responses((status = 204), (status = 404, body = Problem), (status = 409, body = Problem)))]
pub async fn delete(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
) -> ApiResult<StatusCode> {
    let scope = ctx.scope();
    let mut tx = state.db.scoped(scope).await?;
    let removed = store::delete_account(&mut tx, scope, id).await?;
    tx.commit().await.map_err(db_err)?;
    // The sign-in was made for this account only: revoked with it.
    if let Some(c) = removed.oauth_connection_id {
        crate::routes::oauth::drop_connection(&state, scope, c).await;
    }
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(post, operation_id = "syncCalendarAccount", path = "/api/v1/calendar/accounts/{id}/sync",
    tag = "calendar", params(("id" = Uuid, Path)),
    responses((status = 200, body = Account, description = "The account, with the outcome in `status`"),
        (status = 404, body = Problem), (status = 429, body = Problem)))]
pub async fn sync_now(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<Account>> {
    let scope = ctx.scope();
    // Unknown accounts are refused before anything is counted.
    let mut tx = state.db.scoped(scope).await?;
    store::get_account(&mut tx, id).await?;
    tx.commit().await.map_err(db_err)?;
    limit(&state, ctx.user_id)?;
    // A failure is recorded on the account and shown from there.
    sync_account(&state, scope, id).await?;
    let mut tx = state.db.scoped(scope).await?;
    let account = store::get_account(&mut tx, id).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(Json(account))
}

#[derive(Deserialize, ToSchema)]
#[schema(as = CalendarOAuthStart)]
pub struct OAuthStartBody {
    /// `google` or `microsoft`.
    pub provider: String,
    /// A name for a new account (the address signed in by default).
    #[serde(default)]
    pub label: String,
    /// Sign an existing account in again.
    pub account_id: Option<Uuid>,
}

#[utoipa::path(post, operation_id = "startCalendarOAuth", path = "/api/v1/calendar/accounts/oauth", tag = "calendar",
    request_body = OAuthStartBody,
    responses((status = 201, body = crate::routes::oauth::StartDto, description = "Where to send the browser"),
        (status = 404, body = Problem), (status = 422, body = Problem), (status = 429, body = Problem)))]
pub async fn start_oauth(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Json(body): Json<OAuthStartBody>,
) -> ApiResult<(StatusCode, Json<crate::routes::oauth::StartDto>)> {
    let provider = Provider::parse(&body.provider)
        .filter(|p| !matches!(p, Provider::Mcp | Provider::Api))
        .ok_or_else(|| Error::field("provider", "invalid"))?;
    if state.oauth.app(provider).is_none() {
        return Err(Error::field("provider", "not_configured").into());
    }
    let label = body.label.trim();
    if label.chars().count() > 80 {
        return Err(Error::field("label", "too_long").into());
    }
    let scope = ctx.scope();
    let mut tx = state.db.scoped(scope).await?;
    let (connection_id, login_hint) = match body.account_id {
        Some(id) => {
            let a = store::get_account(&mut tx, id).await?;
            if a.kind != provider.as_str() {
                return Err(Error::field("provider", "invalid").into());
            }
            (a.oauth_connection_id, a.oauth_account)
        }
        // The address of an email account signed in at the same provider, as a hint.
        None => {
            let mail = bragnan_mail::accounts::list(&mut tx).await?;
            let hint = mail
                .into_iter()
                .find(|m| m.oauth_provider.as_deref() == Some(provider.as_str()))
                .map(|m| m.address);
            (None, hint)
        }
    };
    tx.commit().await.map_err(db_err)?;
    crate::routes::oauth::limit(&state, ctx.user_id)?;
    let url = bragnan_oauth::flow::begin(
        &state.db,
        &state.envelope,
        &state.oauth,
        scope,
        bragnan_oauth::flow::Start {
            provider,
            purpose: bragnan_oauth::Purpose::Calendar,
            target_id: body.account_id,
            connection_id,
            extra: serde_json::json!({ "label": label }),
            login_hint,
        },
        None,
    )
    .await?;
    Ok(crate::routes::oauth::started(url))
}

/// After a sign-in at Google or Microsoft: reads the calendar list with the new token, then
/// creates the account (or signs the existing one in with it) and syncs it. On failure the
/// connection is dropped.
pub(crate) async fn finish_oauth(
    state: &AppState,
    scope: Scope,
    c: &bragnan_oauth::flow::Completed,
) -> Result<(), String> {
    let kind = match c.provider {
        Provider::Google => Kind::Google,
        Provider::Microsoft => Kind::Microsoft,
        Provider::Dropbox | Provider::Mcp | Provider::Api | Provider::Chatgpt | Provider::Openrouter => {
            return Err("invalid_response".into());
        }
    };
    let settings = by(state, scope).await.map_err(|e| e.message)?;
    let checked = match bragnan_oauth::connections::access_token(
        &state.db,
        &state.envelope,
        &state.oauth,
        scope,
        c.connection_id,
    )
    .await
    {
        Ok(token) if kind == Kind::Google => google::calendars(&settings, &token).await.map(|_| ()),
        Ok(token) => graph::calendars(&settings, &token).await.map(|_| ()),
        Err(_) => Err(Failure::NeedsSignIn),
    };
    let outcome: Result<Uuid, Error> = async {
        if let Err(f) = &checked {
            return Err(Error::field("account", f.code()));
        }
        let mut tx = state.db.scoped(scope).await?;
        let existing = match c.target_id {
            Some(id) => Some(store::get_account(&mut tx, id).await?),
            None => store::list_accounts(&mut tx)
                .await?
                .into_iter()
                .find(|a| a.kind() == kind && a.oauth_account.as_deref() == Some(c.account.as_str())),
        };
        match existing {
            Some(a) if a.kind() != kind => Err(Error::field("account", "invalid")),
            Some(a) => {
                let old = a.oauth_connection_id.filter(|o| *o != c.connection_id);
                store::update_account(
                    &mut tx,
                    &state.envelope,
                    scope,
                    a.id,
                    None,
                    None,
                    Some(c.connection_id),
                )
                .await?;
                tx.commit().await.map_err(db_err)?;
                if let Some(old) = old {
                    crate::routes::oauth::drop_connection(state, scope, old).await;
                }
                Ok(a.id)
            }
            None => {
                let label = c.extra["label"].as_str().unwrap_or_default();
                let new = NewAccount {
                    kind,
                    label: if label.is_empty() {
                        c.account.clone()
                    } else {
                        label.to_owned()
                    },
                    url: None,
                    username: None,
                    secret: None,
                    oauth_connection_id: Some(c.connection_id),
                };
                let a = store::create_account(&mut tx, &state.envelope, scope, new).await?;
                tx.commit().await.map_err(db_err)?;
                Ok(a.id)
            }
        }
    }
    .await;
    match outcome {
        Ok(id) => {
            first_sync(state, scope, id).await;
            Ok(())
        }
        Err(e) => {
            if c.target_id.is_none() {
                crate::routes::oauth::drop_connection(state, scope, c.connection_id).await;
            }
            Err(e
                .fields
                .first()
                .map(|f| f.code.clone())
                .unwrap_or_else(|| "protocol".into()))
        }
    }
}

#[derive(Deserialize, ToSchema)]
#[schema(as = CalendarUpdate)]
pub struct CalendarBody {
    /// Shown in the calendar views (and read by the assistant).
    pub shown: Option<bool>,
    /// `#rrggbb`.
    pub color: Option<String>,
}

#[utoipa::path(patch, operation_id = "updateCalendar", path = "/api/v1/calendar/calendars/{id}",
    tag = "calendar", params(("id" = Uuid, Path)), request_body = CalendarBody,
    responses((status = 200, body = Calendar), (status = 404, body = Problem), (status = 422, body = Problem)))]
pub async fn update_calendar(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
    Json(body): Json<CalendarBody>,
) -> ApiResult<Json<Calendar>> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let cal = store::set_calendar(&mut tx, id, body.shown, body.color.as_deref()).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(Json(cal))
}

#[derive(Deserialize, IntoParams)]
pub struct RangeQuery {
    /// Start of the range (RFC 3339).
    #[serde(with = "time::serde::rfc3339")]
    #[param(value_type = String, format = DateTime)]
    pub from: OffsetDateTime,
    /// End of the range (RFC 3339), at most 400 days after `from`.
    #[serde(with = "time::serde::rfc3339")]
    #[param(value_type = String, format = DateTime)]
    pub to: OffsetDateTime,
    /// Only these calendars (comma separated), shown or not; the shown ones by default.
    pub calendars: Option<String>,
}

#[derive(Serialize, ToSchema)]
#[schema(as = CalendarRange)]
pub struct RangeDto {
    pub occurrences: Vec<Occurrence>,
    /// The range held too many events: narrow it.
    pub cut: bool,
}

#[utoipa::path(get, operation_id = "listCalendarEvents", path = "/api/v1/calendar/events", tag = "calendar",
    params(RangeQuery),
    responses((status = 200, body = RangeDto), (status = 422, body = Problem)))]
pub async fn events(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Query(q): Query<RangeQuery>,
) -> ApiResult<Json<RangeDto>> {
    let only = match q.calendars.as_deref().filter(|s| !s.is_empty()) {
        Some(s) => Some(
            s.split(',')
                .take(100)
                .map(|p| Uuid::parse_str(p.trim()).map_err(|_| Error::field("calendars", "invalid")))
                .collect::<Result<Vec<_>, _>>()?,
        ),
        None => None,
    };
    let scope = ctx.scope();
    let mut tx = state.db.scoped(scope).await?;
    store::ensure_local(&mut tx, scope).await?;
    let (occurrences, cut) = store::range(&mut tx, q.from, q.to, only.as_deref()).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(Json(RangeDto { occurrences, cut }))
}

#[derive(Serialize, ToSchema)]
#[schema(as = CalendarEvent)]
pub struct EventDto {
    pub id: Uuid,
    pub calendar_id: Uuid,
    pub title: String,
    pub description: Option<String>,
    pub location: Option<String>,
    pub all_day: bool,
    /// Timed events: RFC 3339. All-day events: `YYYY-MM-DD`.
    pub start: String,
    /// Timed events: RFC 3339. All-day events: the day after the last day.
    pub end: String,
    pub time_zone: Option<String>,
    /// The repeat rule (RFC 5545), for a series.
    pub rrule: Option<String>,
}

fn time_text(t: EventTime) -> String {
    match t {
        EventTime::Date(d) => d.to_string(),
        EventTime::At(t) => t
            .format(&time::format_description::well_known::Rfc3339)
            .unwrap_or_default(),
    }
}

impl From<Event> for EventDto {
    fn from(e: Event) -> Self {
        EventDto {
            start: time_text(e.start()),
            end: time_text(e.end()),
            id: e.id,
            calendar_id: e.calendar_id,
            title: e.title,
            description: e.description,
            location: e.location,
            all_day: e.all_day,
            time_zone: e.time_zone,
            rrule: e.rrule,
        }
    }
}

#[derive(Deserialize, ToSchema)]
#[schema(as = CalendarEventBody)]
pub struct EventBody {
    /// Required to create; ignored when changing.
    pub calendar_id: Option<Uuid>,
    pub title: String,
    pub description: Option<String>,
    pub location: Option<String>,
    #[serde(default)]
    pub all_day: bool,
    /// Timed: RFC 3339. All day: `YYYY-MM-DD`.
    pub start: String,
    /// Timed: RFC 3339. All day: the day after the last day (`YYYY-MM-DD`).
    pub end: String,
    /// IANA zone of a timed event (its wall clock when it repeats).
    pub time_zone: Option<String>,
    /// New events only.
    pub repeat: Option<Repeat>,
}

/// Reads a time typed in a form or by the agent.
pub fn parse_time(s: &str, all_day: bool, field: &str) -> Result<EventTime, Error> {
    let s = s.trim();
    if all_day {
        let d: jiff::civil::Date = s.parse().map_err(|_| Error::field(field, "invalid"))?;
        return Ok(EventTime::Date(d));
    }
    OffsetDateTime::parse(s, &time::format_description::well_known::Rfc3339)
        .map(EventTime::At)
        .map_err(|_| Error::field(field, "invalid"))
}

impl EventBody {
    fn change(&self) -> Result<Change, Error> {
        Ok(Change {
            title: self.title.clone(),
            description: self.description.clone(),
            location: self.location.clone(),
            start: parse_time(&self.start, self.all_day, "start")?,
            end: parse_time(&self.end, self.all_day, "end")?,
            time_zone: self.time_zone.clone(),
            repeat: self.repeat,
        })
    }
}

#[utoipa::path(post, operation_id = "createCalendarEvent", path = "/api/v1/calendar/events", tag = "calendar",
    request_body = EventBody,
    responses((status = 201, body = EventDto), (status = 404, body = Problem), (status = 409, body = Problem),
        (status = 422, body = Problem)))]
pub async fn create_event(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Json(body): Json<EventBody>,
) -> ApiResult<(StatusCode, Json<EventDto>)> {
    let calendar = body
        .calendar_id
        .ok_or_else(|| Error::field("calendar_id", "required"))?;
    let change = body.change()?;
    let e = bragnan_calendar::write::create(
        &state.db,
        &state.envelope,
        &by(&state, ctx.scope()).await?,
        ctx.scope(),
        calendar,
        change,
        None,
    )
    .await?;
    Ok((StatusCode::CREATED, Json(e.into())))
}

#[utoipa::path(patch, operation_id = "updateCalendarEvent", path = "/api/v1/calendar/events/{id}",
    tag = "calendar", params(("id" = Uuid, Path)), request_body = EventBody,
    responses((status = 200, body = EventDto), (status = 404, body = Problem), (status = 409, body = Problem),
        (status = 422, body = Problem)))]
pub async fn update_event(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
    Json(body): Json<EventBody>,
) -> ApiResult<Json<EventDto>> {
    let change = body.change()?;
    let e = bragnan_calendar::write::update(
        &state.db,
        &state.envelope,
        &by(&state, ctx.scope()).await?,
        ctx.scope(),
        id,
        change,
    )
    .await?;
    Ok(Json(e.into()))
}

#[utoipa::path(delete, operation_id = "deleteCalendarEvent", path = "/api/v1/calendar/events/{id}",
    tag = "calendar", params(("id" = Uuid, Path)),
    responses((status = 204), (status = 404, body = Problem), (status = 409, body = Problem)))]
pub async fn delete_event(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
) -> ApiResult<StatusCode> {
    let by = by(&state, ctx.scope()).await?;
    bragnan_calendar::write::delete(&state.db, &state.envelope, &by, ctx.scope(), id).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(get, operation_id = "getCalendarEvent", path = "/api/v1/calendar/events/{id}",
    tag = "calendar", params(("id" = Uuid, Path)),
    responses((status = 200, body = EventDto), (status = 404, body = Problem)))]
pub async fn get_event(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<EventDto>> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let e = store::get_event(&mut tx, id).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(Json(e.into()))
}
