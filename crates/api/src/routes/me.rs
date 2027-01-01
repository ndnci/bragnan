//! The caller's profile, agent and workspaces.

use axum::{
    Json,
    extract::{Path, State},
    http::StatusCode,
};
use bragnan_agent::policy;
use bragnan_core::{Error, ErrorKind, players};
use bragnan_identity::home_layouts::{self, HomeLayout};
use bragnan_identity::preferences::PreferencesUpdate;
use bragnan_identity::profile::{self, Me, ProfileUpdate};
use bragnan_identity::roles::MyRole;
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;
use uuid::Uuid;

use crate::{
    auth::{Authed, ClientMeta},
    error::{ApiResult, Problem},
    state::AppState,
};

#[derive(Serialize, ToSchema)]
pub struct MeDto {
    pub user: UserDto,
    /// What their role lets them do on this instance, and spend (ADR-0096).
    pub role: MyRole,
    pub agent: Option<AgentDto>,
    pub workspaces: Vec<WorkspaceDto>,
    /// An administrator paused every agent on this instance.
    pub instance_halted: bool,
    /// The arrangement of the home screen of who chose nothing: one of `contracts/layouts.json`, or `made:` and the
    /// settings of one that the administrators made.
    pub home_layout: String,
    /// The arrangements of the home screen they made.
    pub layouts: Vec<OwnLayout>,
    /// The colour of the interface of who chose nothing: one of `contracts/accents.json`.
    pub accent: String,
    /// What this instance offers, among the features with a switch of their own (ADR-0157).
    pub features: Vec<String>,
    /// The most times it lets one request go on by itself at a limit; 0: never (ADR-0223).
    pub go_on_alone_most: u16,
    /// The PeerTube servers whose videos play in an answer, while `outside_media` is on (ADR-0180).
    pub video_sites: Vec<String>,
    /// Where the owner of an instance that a service hosts finds their subscription (ADR-0148). Nobody
    /// else is told, and an instance people host themselves has none.
    pub hosting_account_url: Option<String>,
    /// The service that hosts this instance also tells it the subscription: the owner has the screen
    /// Administration, Subscription.
    pub hosting_subscription: bool,
}

#[derive(Serialize, ToSchema)]
pub struct UserDto {
    pub id: Uuid,
    pub email: String,
    /// The whole name: the first one, then the last one.
    pub display_name: String,
    pub first_name: String,
    /// Empty when they gave none.
    pub last_name: String,
    pub locale: String,
    pub theme: String,
    pub timezone: String,
    pub mfa_enabled: bool,
    /// `false` for an account made by the sign-in provider that has not chosen a password yet:
    /// the changes that ask for the password need one first (`PUT /me/password`).
    pub has_password: bool,
    pub onboarding_done: bool,
    pub preferences: PreferencesDto,
    pub avatar: AvatarDto,
}

/// How the person likes the app to show things, on every device.
#[derive(Serialize, ToSchema)]
#[schema(as = Preferences)]
pub struct PreferencesDto {
    /// The steps of a finished request are shown at the top of its answer.
    pub steps_open: bool,
    /// The cards of the requests are unfolded beside the sphere.
    pub cards_open: bool,
    /// How many hours the card of a request that ended stays once its answer was read: 1, 6, 24,
    /// 72 or 168.
    pub cards_hours: i32,
    /// Private conversations have a card too, until they are deleted. Administrators can hide them for
    /// everybody (`GET /private-requests` says so).
    pub cards_private: bool,
    /// The sphere projects what the assistant is doing, above it.
    pub hologram: bool,
    /// A right-click opens the menu of Bragnan in a browser, not that of the browser.
    pub right_click: bool,
    /// How the home screen of the web app is arranged: `instance` (as `home_layout` says), one of
    /// `contracts/layouts.json`, or `own:` and the id of one they made.
    pub layout: String,
    /// The same on a phone: `same` as on a wide screen, one of the `phones` of `contracts/layouts.json`, or `own:`
    /// and the id of one they made.
    pub layout_phone: String,
    /// The page that opens first (ADR-0260), by its id; empty for the home screen, also once that page is gone.
    pub first_page: String,
    /// The colour of the interface: `instance` (as `accent` says), or one of `contracts/accents.json`.
    pub accent: String,
    /// Whether the sphere is on it: `layout` (as the arrangement has it), `on` or `off`.
    pub sphere: String,
    /// What the assistant does with what it learns from their requests: `instance` (as the instance
    /// does), `propose` or `off`.
    pub learning: String,
    /// Whether requests are filed under topics by themselves: `instance` (as the instance does), `auto`,
    /// `propose` or `off`.
    pub topics: String,
    /// Which of their requests give way to one they mark as urgent: `all`, `needed` (as few as it takes for it
    /// to start at once) or `off` (no request is urgent).
    pub urgent: String,
    /// Their requests see each other, tell each other what they found, wait for one another and hand work over.
    pub together: bool,
    /// The helpers of one request tell each other what they find.
    pub helpers_talk: bool,
    /// What they correct by hand teaches their assistant; `false` turns off all the ones below.
    pub corrections: bool,
    /// The requests they file under a topic themselves teach it.
    pub corrections_topics: bool,
    /// The files the assistant made that they put in another folder.
    pub corrections_files: bool,
    /// The tasks it created that they change.
    pub corrections_tasks: bool,
    /// What they approve each time: it is proposed to stop asking.
    pub corrections_approvals: bool,
    /// The messages they remove without opening them: it is proposed to stop sending them.
    pub corrections_notifications: bool,
    /// The email drafts they rewrite before sending them.
    pub corrections_drafts: bool,
    /// The limits that stop their requests again and again: better ones are proposed (ADR-0223).
    pub corrections_limits: bool,
    /// How many times one request goes on by itself at a limit of the instance: 1, 2, 3, 5 or 10; 0 never.
    pub go_on_alone: i32,
    /// The tasks left to the assistant are begun by it (ADR-0163).
    pub tasks_alone: bool,
    /// The assistant proposes better automations and repairs programs that fail (ADR-0194).
    pub automation_care: bool,
    pub tested_code: bool,
    /// The files the assistant makes and those sent to it go to a folder each, when nothing else says where (ADR-0228).
    pub sort_files: bool,
    /// What the assistant does when it tidies their memory (ADR-0191): `propose`, `apply` or `off`.
    pub memory_tidy: String,
    /// How often it is tidied: `day`, `week` or `month`.
    pub memory_tidy_every: String,
    /// What the assistant does with what it finds when it reads the day again at night (ADR-0256): `apply`, `propose` or
    /// `off`.
    pub memory_reread: String,
    /// The most the memory spends by itself in a day, in hundredths of the currency; 0: as the instance.
    pub memory_daily: i32,
    /// Where a weighty action that nobody is asked about is looked at once more (ADR-0195): `free` (where the
    /// assistant acts without asking), `always` or `never`.
    pub second_opinion: String,
    /// Bragnan proposes what they could have chosen: thinking longer, other models, letting a request go first.
    pub advice: bool,
    /// What every new request is given unless they choose otherwise for it: how much it thinks, `auto` (as the model
    /// does), `quick` or `deep`.
    pub usual_thinking: String,
    /// It is a deep research.
    pub usual_research: bool,
    /// It checks its answer before it gives it.
    pub usual_check: bool,
    /// It gives a quick answer (ADR-0286).
    pub usual_fast: bool,
    /// What the assistant does in it is accepted beforehand (ADR-0283).
    pub usual_accept_all: bool,
    /// The most it may cost, in millionths of the currency of the instance; 0: no limit of its own.
    pub usual_budget_micros: i64,
    /// How long it may work, in minutes; 0: no limit of its own.
    pub usual_minutes: i32,
    /// Personal data is taken out of what is sent to every model that is not on their own network (ADR-0197).
    pub hide_personal: bool,
    /// What is hidden besides addresses and numbers, which are recognized: 100 words or groups of words at most.
    pub hidden_words: Vec<String>,
    /// Online models may read what their phone says of their health (ADR-0217). What comes from an iPhone stays out.
    pub health_online: bool,
    /// The time zone was guessed when the account was made (by the installer, or for a company account): a client sets
    /// the one of the device, without asking.
    pub timezone_guessed: bool,
    /// The time zone of a device they prefer not to follow: a client does not ask about it again. Empty for none.
    pub timezone_kept: String,
    /// The rows of the avatar's menu that also have a button in the bar at the top: a place of the menu
    /// (`files`, `tasks`…), `theme`, `logout`, or `workspace:<id>`.
    pub header: Vec<String>,
    /// The features whose screens are out of this person's own menus: ids of `GET /features`.
    pub hidden_features: Vec<String>,
}

/// What shows a person: their picture, else a drawn avatar, else their initials (neither set).
#[derive(Serialize, ToSchema, Clone, Default)]
#[schema(as = Avatar)]
pub struct AvatarDto {
    /// One of the drawn avatars of the web app: `f1`…`f5`, `m1`…`m5`.
    pub drawn: Option<String>,
    /// Where their picture is read (PNG or JPEG, 256 × 256 at most); it changes with every new picture.
    pub picture_url: Option<String>,
}

impl From<bragnan_identity::avatar::Avatar> for AvatarDto {
    fn from(a: bragnan_identity::avatar::Avatar) -> Self {
        AvatarDto {
            drawn: a.drawn,
            picture_url: a.picture_url,
        }
    }
}

/// What shows a workspace: its picture, else its symbol, else the first letter of its name. The
/// symbol and the letter take its colour (gray when none was chosen).
#[derive(Serialize, ToSchema)]
#[schema(as = WorkspaceIcon)]
pub struct WorkspaceIconDto {
    /// A Tabler icon name from a short list (`home`, `briefcase`, `rocket`…).
    pub symbol: Option<String>,
    /// `gray`, `red`, `orange`, `yellow`, `green`, `teal`, `blue`, `indigo`, `violet` or `pink`.
    pub color: Option<String>,
    /// Where its picture is read (PNG or JPEG); it changes with every new picture.
    pub picture_url: Option<String>,
}

#[derive(Serialize, ToSchema)]
pub struct AgentDto {
    pub id: Uuid,
    /// The user's kill switch is on (My Bragnan → Permissions).
    pub halted: bool,
}

#[derive(Serialize, ToSchema)]
pub struct WorkspaceDto {
    pub id: Uuid,
    /// `personal`, `family` or `team`.
    pub kind: String,
    pub name: String,
    /// `owner`, `admin`, `member` or `viewer`.
    pub role: String,
    /// A personal workspace that still has the name it was created with: apps show the word
    /// "Personal" in the reader's language instead of `name`.
    pub default_name: bool,
    pub icon: WorkspaceIconDto,
}

impl From<Me> for MeDto {
    fn from(m: Me) -> Self {
        let avatar = m.user.avatar().into();
        MeDto {
            role: m.role,
            user: UserDto {
                id: m.user.id,
                email: m.user.email,
                display_name: m.user.display_name,
                first_name: m.user.first_name,
                last_name: m.user.last_name,
                locale: m.user.locale,
                theme: m.user.theme,
                timezone: m.user.timezone,
                mfa_enabled: m.user.mfa_enabled,
                has_password: m.user.has_password,
                onboarding_done: m.user.onboarding_done,
                preferences: PreferencesDto {
                    steps_open: m.user.preferences.steps_open,
                    cards_open: m.user.preferences.cards_open,
                    cards_hours: m.user.preferences.cards_hours,
                    cards_private: m.user.preferences.cards_private,
                    hologram: m.user.preferences.hologram,
                    right_click: m.user.preferences.right_click,
                    layout: m.user.preferences.layout,
                    layout_phone: m.user.preferences.layout_phone,
                    first_page: m.user.preferences.first_page,
                    accent: m.user.preferences.accent,
                    sphere: m.user.preferences.sphere,
                    learning: m.user.preferences.learning,
                    topics: m.user.preferences.topics,
                    urgent: m.user.preferences.urgent,
                    together: m.user.preferences.together,
                    helpers_talk: m.user.preferences.helpers_talk,
                    corrections: m.user.preferences.corrections,
                    corrections_topics: m.user.preferences.corrections_topics,
                    corrections_files: m.user.preferences.corrections_files,
                    corrections_tasks: m.user.preferences.corrections_tasks,
                    corrections_approvals: m.user.preferences.corrections_approvals,
                    corrections_notifications: m.user.preferences.corrections_notifications,
                    corrections_drafts: m.user.preferences.corrections_drafts,
                    corrections_limits: m.user.preferences.corrections_limits,
                    go_on_alone: m.user.preferences.go_on_alone,
                    tasks_alone: m.user.preferences.tasks_alone,
                    automation_care: m.user.preferences.automation_care,
                    tested_code: m.user.preferences.tested_code,
                    sort_files: m.user.preferences.sort_files,
                    memory_tidy: m.user.preferences.memory_tidy,
                    memory_tidy_every: m.user.preferences.memory_tidy_every,
                    memory_reread: m.user.preferences.memory_reread,
                    memory_daily: m.user.preferences.memory_daily,
                    second_opinion: m.user.preferences.second_opinion,
                    advice: m.user.preferences.advice,
                    usual_thinking: m.user.preferences.usual_thinking.clone(),
                    usual_research: m.user.preferences.usual_research,
                    usual_check: m.user.preferences.usual_check,
                    usual_fast: m.user.preferences.usual_fast,
                    usual_accept_all: m.user.preferences.usual_accept_all,
                    usual_budget_micros: m.user.preferences.usual_budget_micros,
                    usual_minutes: m.user.preferences.usual_minutes,
                    hide_personal: m.user.preferences.hide_personal,
                    hidden_words: m.user.preferences.hidden_words,
                    health_online: m.user.preferences.health_online,
                    timezone_guessed: m.user.preferences.timezone_guessed,
                    timezone_kept: m.user.preferences.timezone_kept,
                    header: m.user.preferences.header,
                    hidden_features: m.user.preferences.hidden_features,
                },
                avatar,
            },
            agent: m.agent.map(|a| AgentDto {
                id: a.id,
                halted: false,
            }),
            workspaces: m
                .workspaces
                .into_iter()
                .map(|w| {
                    let icon = w.icon();
                    WorkspaceDto {
                        id: w.id,
                        kind: w.kind,
                        name: w.name,
                        role: w.role,
                        default_name: w.default_name,
                        icon: WorkspaceIconDto {
                            symbol: icon.symbol,
                            color: icon.color,
                            picture_url: icon.picture_url,
                        },
                    }
                })
                .collect(),
            instance_halted: false,
            home_layout: bragnan_core::layouts::FIRST.into(),
            layouts: m.layouts.into_iter().map(Into::into).collect(),
            accent: bragnan_core::accents::FIRST.into(),
            features: Vec::new(),
            go_on_alone_most: 0,
            video_sites: Vec::new(),
            hosting_account_url: None,
            hosting_subscription: false,
        }
    }
}

/// Adds what is not in the profile: the kill-switch state, which lives with the agent runtime, what the
/// instance offers, and the hosting account, which only the owner pays for.
pub(crate) async fn with_halt_state(
    state: &AppState,
    scope: bragnan_db::Scope,
    mut dto: MeDto,
) -> Result<MeDto, bragnan_core::Error> {
    let mut tx = state.db.scoped(scope).await?;
    dto.instance_halted = policy::instance_halted(&mut tx).await?;
    dto.home_layout.clone_from(&state.cfg.home_layout);
    dto.accent = state.cfg.accent.into();
    dto.go_on_alone_most = state.cfg.requests.go_on_alone;
    dto.features = state.cfg.features.ids().map(str::to_owned).collect();
    if state.cfg.features.has(players::FEATURE) {
        dto.video_sites.clone_from(&state.cfg.video_sites);
    }
    if dto.role.key.as_deref() == Some("owner") {
        dto.hosting_account_url = state.cfg.cloud_account_url.clone();
        dto.hosting_subscription = state.cfg.cloud_subscription.is_some();
    }
    if let Some(agent) = dto.agent.as_mut() {
        agent.halted = policy::agent_halted(&mut tx, scope).await?;
    }
    tx.commit().await.map_err(bragnan_db::db_err)?;
    Ok(dto)
}

#[utoipa::path(get, path = "/api/v1/me", tag = "profile",
    responses((status = 200, body = MeDto), (status = 401, body = Problem)))]
pub async fn get_me(State(state): State<AppState>, Authed(ctx): Authed) -> ApiResult<Json<MeDto>> {
    let me = profile::me(&state.db, ctx.scope()).await?;
    Ok(Json(with_halt_state(&state, ctx.scope(), me.into()).await?))
}

#[derive(Deserialize, ToSchema, Default)]
pub struct UpdateMeRequest {
    pub first_name: Option<String>,
    /// Empty for none.
    pub last_name: Option<String>,
    /// The whole name, from a client that does not know the two others: its first word is the first name.
    pub display_name: Option<String>,
    pub locale: Option<String>,
    pub theme: Option<String>,
    pub timezone: Option<String>,
    pub onboarding_done: Option<bool>,
    pub preferences: Option<UpdatePreferencesRequest>,
}

/// The choices to change; those left out stay as they are.
#[derive(Deserialize, ToSchema, Default)]
pub struct UpdatePreferencesRequest {
    pub steps_open: Option<bool>,
    pub cards_open: Option<bool>,
    /// 1, 6, 24, 72 or 168.
    pub cards_hours: Option<i32>,
    pub cards_private: Option<bool>,
    pub hologram: Option<bool>,
    pub right_click: Option<bool>,
    /// `instance`, one of `contracts/layouts.json`, or `own:` and the id of one they made.
    pub layout: Option<String>,
    /// `same`, one of the `phones` of `contracts/layouts.json`, or `own:` and the id of one they made.
    pub layout_phone: Option<String>,
    /// The id of a page the person can open; empty for the home screen.
    pub first_page: Option<String>,
    /// `instance`, or one of `contracts/accents.json`.
    pub accent: Option<String>,
    /// `layout`, `on` or `off`.
    pub sphere: Option<String>,
    /// `instance`, `propose` or `off`.
    pub learning: Option<String>,
    pub topics: Option<String>,
    /// `all`, `needed` or `off`.
    pub urgent: Option<String>,
    pub together: Option<bool>,
    pub helpers_talk: Option<bool>,
    pub corrections: Option<bool>,
    pub corrections_topics: Option<bool>,
    pub corrections_files: Option<bool>,
    pub corrections_tasks: Option<bool>,
    pub corrections_approvals: Option<bool>,
    pub corrections_notifications: Option<bool>,
    pub corrections_drafts: Option<bool>,
    pub corrections_limits: Option<bool>,
    /// 0, 1, 2, 3, 5 or 10.
    pub go_on_alone: Option<i32>,
    pub tasks_alone: Option<bool>,
    pub automation_care: Option<bool>,
    pub tested_code: Option<bool>,
    pub sort_files: Option<bool>,
    pub memory_tidy: Option<String>,
    pub memory_tidy_every: Option<String>,
    pub memory_reread: Option<String>,
    pub memory_daily: Option<i32>,
    pub second_opinion: Option<String>,
    pub advice: Option<bool>,
    /// What every new request is given unless they choose otherwise for it: how much it thinks, `auto` (as the model
    /// does), `quick` or `deep`.
    pub usual_thinking: Option<String>,
    /// It is a deep research.
    pub usual_research: Option<bool>,
    /// It checks its answer before it gives it.
    pub usual_check: Option<bool>,
    /// It gives a quick answer (ADR-0286).
    pub usual_fast: Option<bool>,
    /// What the assistant does in it is accepted beforehand (ADR-0283).
    pub usual_accept_all: Option<bool>,
    /// The most it may cost, in millionths of the currency of the instance; 0: no limit of its own.
    pub usual_budget_micros: Option<i64>,
    /// How long it may work, in minutes; 0: no limit of its own.
    pub usual_minutes: Option<i32>,
    pub hide_personal: Option<bool>,
    /// The whole list, empty for none; 2 to 80 characters each.
    pub hidden_words: Option<Vec<String>>,
    pub health_online: Option<bool>,
    /// The time zone of a device not to follow, empty for none.
    pub timezone_kept: Option<String>,
    /// The whole list, empty for none.
    pub header: Option<Vec<String>>,
    /// The features whose screens are out of this person's own menus.
    pub hidden_features: Option<Vec<String>>,
}

#[utoipa::path(patch, path = "/api/v1/me", tag = "profile", request_body = UpdateMeRequest,
    responses((status = 200, body = MeDto), (status = 422, body = Problem)))]
pub async fn update_me(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Json(req): Json<UpdateMeRequest>,
) -> ApiResult<Json<MeDto>> {
    let me = profile::update(
        &state.db,
        ctx.scope(),
        ProfileUpdate {
            first_name: req.first_name,
            last_name: req.last_name,
            display_name: req.display_name,
            locale: req.locale,
            theme: req.theme,
            timezone: req.timezone,
            onboarding_done: req.onboarding_done,
            preferences: req.preferences.map(|p| PreferencesUpdate {
                steps_open: p.steps_open,
                cards_open: p.cards_open,
                cards_hours: p.cards_hours,
                cards_private: p.cards_private,
                hologram: p.hologram,
                right_click: p.right_click,
                layout: p.layout,
                layout_phone: p.layout_phone,
                first_page: p.first_page,
                accent: p.accent,
                sphere: p.sphere,
                learning: p.learning,
                topics: p.topics,
                urgent: p.urgent,
                together: p.together,
                helpers_talk: p.helpers_talk,
                corrections: p.corrections,
                corrections_topics: p.corrections_topics,
                corrections_files: p.corrections_files,
                corrections_tasks: p.corrections_tasks,
                corrections_approvals: p.corrections_approvals,
                corrections_notifications: p.corrections_notifications,
                corrections_drafts: p.corrections_drafts,
                corrections_limits: p.corrections_limits,
                go_on_alone: p.go_on_alone,
                tasks_alone: p.tasks_alone,
                automation_care: p.automation_care,
                tested_code: p.tested_code,
                sort_files: p.sort_files,
                memory_tidy: p.memory_tidy,
                memory_tidy_every: p.memory_tidy_every,
                memory_reread: p.memory_reread,
                memory_daily: p.memory_daily,
                second_opinion: p.second_opinion,
                advice: p.advice,
                usual_thinking: p.usual_thinking,
                usual_research: p.usual_research,
                usual_check: p.usual_check,
                usual_fast: p.usual_fast,
                usual_accept_all: p.usual_accept_all,
                usual_budget_micros: p.usual_budget_micros,
                usual_minutes: p.usual_minutes,
                hide_personal: p.hide_personal,
                hidden_words: p.hidden_words,
                health_online: p.health_online,
                timezone_kept: p.timezone_kept,
                header: p.header,
                hidden_features: p.hidden_features,
            }),
        },
    )
    .await?;
    Ok(Json(with_halt_state(&state, ctx.scope(), me.into()).await?))
}

/// An arrangement of the home screen that a person made (ADR-0259).
#[derive(Serialize, ToSchema)]
pub struct OwnLayout {
    pub id: Uuid,
    pub name: String,
    /// `flow=thread,list=left,…`: every setting of `made` in `contracts/layouts.json`, in its order.
    pub settings: String,
}

impl From<HomeLayout> for OwnLayout {
    fn from(l: HomeLayout) -> Self {
        Self {
            id: l.id,
            name: l.name,
            settings: l.settings,
        }
    }
}

#[derive(Deserialize, ToSchema)]
pub struct KeepLayoutRequest {
    pub name: String,
    /// `flow=thread,list=left`: what is left out has its usual value.
    pub settings: String,
}

/// Keeps an arrangement of the home screen. The same settings are not kept twice.
#[utoipa::path(post, operation_id = "createLayout", path = "/api/v1/me/layouts", tag = "profile",
    request_body = KeepLayoutRequest,
    responses((status = 201, body = OwnLayout), (status = 409, body = Problem), (status = 422, body = Problem)))]
pub async fn create_layout(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Json(req): Json<KeepLayoutRequest>,
) -> ApiResult<(StatusCode, Json<OwnLayout>)> {
    let made = home_layouts::create(&state.db, ctx.scope(), &req.name, &req.settings).await?;
    Ok((StatusCode::CREATED, Json(made.into())))
}

#[utoipa::path(put, operation_id = "updateLayout", path = "/api/v1/me/layouts/{id}", tag = "profile",
    params(("id" = Uuid, Path)), request_body = KeepLayoutRequest,
    responses((status = 200, body = OwnLayout), (status = 404, body = Problem), (status = 409, body = Problem),
              (status = 422, body = Problem)))]
pub async fn update_layout(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
    Json(req): Json<KeepLayoutRequest>,
) -> ApiResult<Json<OwnLayout>> {
    let made = home_layouts::update(&state.db, ctx.scope(), id, &req.name, &req.settings).await?;
    Ok(Json(made.into()))
}

/// Deletes it. Where it was chosen, the arrangement of the instance comes back.
#[utoipa::path(delete, operation_id = "deleteLayout", path = "/api/v1/me/layouts/{id}", tag = "profile",
    params(("id" = Uuid, Path)), responses((status = 204), (status = 404, body = Problem)))]
pub async fn delete_layout(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
) -> ApiResult<StatusCode> {
    home_layouts::delete(&state.db, ctx.scope(), id).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize, ToSchema)]
pub struct SetPasswordRequest {
    /// The password in use. Left out by an account that has none yet (made by the sign-in
    /// provider), which may choose its first one in the ten minutes after signing in.
    pub current_password: Option<String>,
    pub new_password: String,
}

/// Changes the caller's password, or chooses the first one. Their other sessions are signed out.
#[utoipa::path(put, operation_id = "setPassword", path = "/api/v1/me/password", tag = "auth",
    request_body = SetPasswordRequest,
    responses((status = 204), (status = 403, body = Problem), (status = 422, body = Problem),
              (status = 429, body = Problem)))]
pub async fn set_password(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    ClientMeta(meta): ClientMeta,
    Json(req): Json<SetPasswordRequest>,
) -> ApiResult<StatusCode> {
    if !state.auth_limiter.check(&format!("reauth|{}", ctx.user_id)) {
        return Err(Error::new(ErrorKind::RateLimited, "Too many attempts. Try again later.").into());
    }
    bragnan_identity::password::set(
        &state.db,
        &ctx,
        req.current_password.filter(|p| !p.is_empty()),
        req.new_password,
        &meta,
    )
    .await?;
    Ok(StatusCode::NO_CONTENT)
}
