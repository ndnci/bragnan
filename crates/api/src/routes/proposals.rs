//! What the assistant proposes to change (ADR-0140): the card under its answer, and what people sent to those
//! whose role covers it. Accepting does what the screen of the setting does, through the same code: the same
//! checks, the same password, the same line in the audit log. The assistant cannot call any of this.

use axum::{
    Json,
    extract::{Path, State},
};
use bragnan_agent::proposals::{self, Change, Proposal, Thing, Wanted};
use bragnan_agent::settings_catalog;
use bragnan_core::Error;
use bragnan_core::error::ErrorKind;
use bragnan_db::{db_err, sqlx};
use bragnan_identity::profile;
use bragnan_identity::session::AuthContext;
use bragnan_manager::{Action, Component, Status};
use bragnan_settings::{Accept, Stored};
use serde::{Deserialize, Serialize};
use time::OffsetDateTime;
use utoipa::ToSchema;
use uuid::Uuid;

use crate::{
    auth::Authed,
    error::{ApiResult, Problem},
    state::AppState,
};

/// What the person can do with a proposal.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, ToSchema)]
#[serde(rename_all = "snake_case")]
#[schema(as = ProposalStep)]
pub enum Step {
    /// Accept it: it applies at once.
    Apply,
    /// The same, with the password unless they signed in a moment ago.
    Password,
    /// Open its form with what was proposed filled in; saving it answers.
    Screen,
    /// Open its screen: there is nothing to fill in.
    Open,
    /// Run a command on the server: this install has no manager.
    Command,
    /// Send it to the administrators.
    Ask,
    /// Wait: the administrators have it.
    Wait,
    /// Nothing: whoever runs the server sets it.
    Managed,
    /// It is already so; accepting tells whoever asked.
    Done,
    /// Nothing more: it was answered.
    Answered,
}

#[derive(Serialize, ToSchema)]
#[schema(as = Proposal)]
pub struct ProposalDto {
    pub id: Uuid,
    /// `feature`, `instance`, `personal`, `part` or `show` (a feature to put back in the person's own menus).
    pub kind: String,
    pub target: String,
    /// The section of the app that shows it.
    pub section: String,
    /// The address of that section, for what is not the web app.
    pub path: Option<String>,
    /// Its name, in the person's language.
    pub name: String,
    /// What it is for, and in which unit it counts.
    pub about: Option<String>,
    pub changes: Vec<Change>,
    /// The values, by field, to fill in its form.
    #[schema(value_type = HashMap<String, String>)]
    pub wanted: Wanted,
    /// What it is for, in the assistant's words.
    pub note: String,
    /// The request had read content from outside before it was proposed.
    pub outside: bool,
    pub step: Step,
    /// The command to run, for `command`.
    pub command: Option<String>,
    pub needs_password: bool,
    pub has_password: bool,
    /// `open`, `asked`, `accepted`, `declined` or `replaced`.
    pub status: String,
    /// It was proposed to the person who reads this.
    pub mine: bool,
    pub user_name: String,
    /// The request it was proposed in, for its owner.
    pub run_id: Option<Uuid>,
    #[serde(with = "time::serde::rfc3339")]
    pub created_at: OffsetDateTime,
    #[serde(with = "time::serde::rfc3339::option")]
    #[schema(value_type = Option<String>, format = DateTime)]
    pub decided_at: Option<OffsetDateTime>,
}

/// What every card of an answer needs, read once.
struct Reader<'a> {
    state: &'a AppState,
    ctx: &'a AuthContext,
    locale: String,
    stored: Stored,
    recent: bool,
    has_password: bool,
    /// What the manager sees, when a card is about a part.
    server: Option<Status>,
}

impl<'a> Reader<'a> {
    async fn new(state: &'a AppState, ctx: &'a AuthContext, parts: bool) -> Result<Self, Error> {
        let locale = sqlx::query_scalar("SELECT locale FROM users WHERE id = $1")
            .bind(ctx.user_id)
            .fetch_one(state.db.system())
            .await
            .map_err(db_err)?;
        let (recent, has_password) = super::server::sign_in(state, ctx).await?;
        let server = match &state.manager {
            Some(m) if parts => m.status().await.ok(),
            _ => None,
        };
        Ok(Self {
            state,
            ctx,
            locale,
            stored: super::instance_settings::stored(state).await?,
            recent,
            has_password,
            server,
        })
    }

    fn installed(&self, part: &str) -> bool {
        self.server.as_ref().is_some_and(|s| {
            s.components
                .iter()
                .any(|c| c.component.name() == part && c.installed)
        })
    }

    /// What it would change, and what the person can do. `None`: this version no longer has it.
    async fn card(&self, p: Proposal) -> Result<Option<ProposalDto>, Error> {
        let Some(thing) = p.thing() else {
            return Ok(None);
        };
        let mine = p.user_id == self.ctx.user_id;
        let covered = match thing.capability() {
            Some(c) => self.ctx.can(c),
            None => mine,
        };
        let changes = match thing {
            Thing::Instance(unit) if covered => proposals::changes(
                &self.state.environment,
                unit,
                &self.stored,
                &p.wanted,
                &self.locale,
            ),
            Thing::Instance(unit) => proposals::asked_changes(unit, &p.wanted, &self.locale),
            Thing::Personal(s) if mine => {
                let now = settings_catalog::snapshot(&self.state.db, self.ctx.scope()).await?;
                proposals::my_changes(s, &now, &p.wanted, &self.locale)
            }
            _ => Vec::new(),
        };
        let step = if !p.waits() {
            Step::Answered
        } else if !covered && p.status == "asked" {
            Step::Wait
        } else if !covered {
            Step::Ask
        } else {
            self.step(thing, &changes).await?
        };
        let command =
            (step == Step::Command).then(|| format!("./install.sh component add {}", thing.target()));
        Ok(Some(ProposalDto {
            id: p.id,
            kind: thing.kind().into(),
            target: thing.target().into(),
            section: thing.section().into(),
            path: bragnan_core::app_links::section(thing.section()).map(str::to_owned),
            name: thing.name(&self.locale).into(),
            about: thing.about(&self.locale),
            changes,
            command,
            needs_password: step == Step::Password && !self.recent,
            has_password: self.has_password,
            step,
            mine,
            run_id: p.run_id.filter(|_| mine),
            status: p.status,
            note: p.note,
            outside: p.outside,
            user_name: p.user_name,
            wanted: p.wanted.0,
            created_at: p.created_at,
            decided_at: p.decided_at,
        }))
    }

    /// For someone whose role covers it.
    async fn step(&self, thing: Thing, changes: &[Change]) -> Result<Step, Error> {
        Ok(match thing {
            Thing::Instance(unit) if self.state.environment.editable(unit).is_err() => Step::Managed,
            Thing::Instance(_) | Thing::Personal(_) if changes.is_empty() => Step::Done,
            Thing::Shown(f) => {
                let mut tx = self.state.db.scoped(self.ctx.scope()).await?;
                let now = profile::preferences(&mut tx).await?;
                tx.commit().await.map_err(db_err)?;
                if now.hidden_features.contains(&f.id) {
                    Step::Apply
                } else {
                    Step::Done
                }
            }
            Thing::Part(part) if self.installed(part) => Step::Done,
            Thing::Part(_) if self.state.manager.is_none() => Step::Command,
            // It needs gVisor on the machine first: its screen says how.
            Thing::Part("sandbox") if self.server.as_ref().is_some_and(|s| !s.gvisor) => Step::Open,
            Thing::Feature(f) => {
                if super::sandbox::is_on(self.state, self.ctx.scope(), f).await? {
                    Step::Done
                } else if f.set_up_in().is_some() {
                    Step::Open
                } else {
                    Step::Apply
                }
            }
            _ => match proposals::accept(thing) {
                Accept::Apply => Step::Apply,
                Accept::Password => Step::Password,
                Accept::Screen => Step::Screen,
                Accept::Never => Step::Open,
            },
        })
    }
}

fn about_a_part(p: &Proposal) -> bool {
    matches!(p.thing(), Some(Thing::Part(_)))
}

async fn read(state: &AppState, ctx: &AuthContext, id: Uuid) -> Result<Proposal, Error> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let found = proposals::get(&mut tx, id).await?;
    tx.commit().await.map_err(db_err)?;
    found.ok_or_else(Error::not_found)
}

async fn shown(state: &AppState, ctx: &AuthContext, id: Uuid) -> Result<ProposalDto, Error> {
    let p = read(state, ctx, id).await?;
    let reader = Reader::new(state, ctx, about_a_part(&p)).await?;
    reader.card(p).await?.ok_or_else(Error::not_found)
}

/// What people asked for and nobody answered, that the role of the person covers. Oldest first.
#[utoipa::path(get, operation_id = "listProposals", path = "/api/v1/proposals", tag = "agent",
    responses((status = 200, body = Vec<ProposalDto>)))]
pub async fn list(State(state): State<AppState>, Authed(ctx): Authed) -> ApiResult<Json<Vec<ProposalDto>>> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let asked = proposals::asked(&mut tx).await?;
    tx.commit().await.map_err(db_err)?;
    if asked.is_empty() {
        return Ok(Json(Vec::new()));
    }
    let reader = Reader::new(&state, &ctx, asked.iter().any(about_a_part)).await?;
    let mut cards = Vec::with_capacity(asked.len());
    for p in asked {
        cards.extend(reader.card(p).await?);
    }
    Ok(Json(cards))
}

/// One's own, or one that was sent to those whose role covers it.
#[utoipa::path(get, operation_id = "getProposal", path = "/api/v1/proposals/{id}", tag = "agent",
    params(("id" = Uuid, Path)),
    responses((status = 200, body = ProposalDto), (status = 404, body = Problem)))]
pub async fn get(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<ProposalDto>> {
    Ok(Json(shown(&state, &ctx, id).await?))
}

#[derive(Deserialize, ToSchema)]
#[schema(as = ProposalAcceptance)]
pub struct AcceptBody {
    /// The password, when `needs_password`.
    #[schema(value_type = Option<String>)]
    pub password: Option<String>,
}

/// Does what is proposed, with the checks of its screen. Refused for what is only done on its screen, or by
/// whoever runs the server.
#[utoipa::path(post, operation_id = "acceptProposal", path = "/api/v1/proposals/{id}/accept", tag = "agent",
    params(("id" = Uuid, Path)), request_body = AcceptBody,
    responses((status = 200, body = ProposalDto), (status = 403, body = Problem), (status = 404, body = Problem),
              (status = 409, body = Problem), (status = 422, body = Problem), (status = 429, body = Problem)))]
pub async fn accept(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
    Json(body): Json<AcceptBody>,
) -> ApiResult<Json<ProposalDto>> {
    let p = read(&state, &ctx, id).await?;
    let thing = p.thing().ok_or_else(Error::not_found)?;
    if let Some(c) = thing.capability() {
        ctx.require(c)?;
    } else if p.user_id != ctx.user_id {
        return Err(Error::not_found().into());
    }
    let step = shown(&state, &ctx, id).await?.step;
    let elsewhere = |why: &'static str| Err(Error::new(ErrorKind::Conflict, why).into());
    match (step, thing) {
        (Step::Answered, _) => return elsewhere("This was already answered."),
        (Step::Managed, _) => return elsewhere("Whoever runs the server sets this."),
        (Step::Screen | Step::Open, _) => return elsewhere("This is set on its screen."),
        (Step::Command, _) => return elsewhere("This is installed with a command on the server."),
        (Step::Wait | Step::Ask, _) => return elsewhere("An administrator answers this."),
        // It is there: whoever asked hears about it.
        (Step::Done, Thing::Feature(f)) | (Step::Apply | Step::Password, Thing::Feature(f)) => {
            super::sandbox::settle(&state, ctx.scope(), f, true).await?;
        }
        (Step::Done, _) => proposals::decide(&state.db, ctx.scope(), &p, true).await?,
        (Step::Apply | Step::Password, Thing::Instance(unit)) => {
            let unit = super::instance_settings::editable(&state, &ctx, unit.id)?;
            let stored = super::instance_settings::stored(&state).await?;
            let typed = proposals::filled(&state.environment, unit, &stored, &p.wanted);
            // Saving it answers it, with every other request for it.
            super::instance_settings::save(&state, &ctx, unit, &typed, body.password).await?;
        }
        (Step::Apply | Step::Password, Thing::Personal(setting)) => {
            let value = p.value().ok_or_else(Error::not_found)?;
            settings_catalog::change(&state.db, ctx.scope(), setting.id, &value).await?;
            proposals::decide(&state.db, ctx.scope(), &p, true).await?;
        }
        (Step::Apply | Step::Password, Thing::Shown(f)) => {
            let mut tx = state.db.scoped(ctx.scope()).await?;
            profile::show_feature(&mut tx, &f.id).await?;
            tx.commit().await.map_err(db_err)?;
            proposals::decide(&state.db, ctx.scope(), &p, true).await?;
        }
        (Step::Apply | Step::Password, Thing::Part(part)) => {
            let component = Component::ALL
                .into_iter()
                .find(|c| c.name() == part)
                .ok_or_else(Error::not_found)?;
            let order = super::server::JobRequest {
                action: Action::Install { component },
                password: body.password,
            };
            super::server::start(&state, &ctx, order).await?;
            proposals::decide(&state.db, ctx.scope(), &p, true).await?;
        }
    }
    // What the change brought is in use now.
    let now = state
        .live
        .upgrade()
        .map_or_else(|| state.clone(), |live| live.state());
    Ok(Json(shown(&now, &ctx, id).await?))
}

/// Leaves it as it is, and tells whoever asked.
#[utoipa::path(post, operation_id = "declineProposal", path = "/api/v1/proposals/{id}/decline", tag = "agent",
    params(("id" = Uuid, Path)),
    responses((status = 200, body = ProposalDto), (status = 404, body = Problem), (status = 409, body = Problem)))]
pub async fn decline(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<ProposalDto>> {
    let p = read(&state, &ctx, id).await?;
    let covers = p.thing().and_then(Thing::capability).is_some_and(|c| ctx.can(c));
    match p.thing() {
        // Everyone who asked for the same feature gets the same answer.
        Some(Thing::Feature(f)) if covers && p.waits() => {
            super::sandbox::settle(&state, ctx.scope(), f, false).await?;
        }
        _ => proposals::decide(&state.db, ctx.scope(), &p, false).await?,
    }
    Ok(Json(shown(&state, &ctx, id).await?))
}

/// Sends it to those whose role covers it: they are notified, and the person is told of the answer.
#[utoipa::path(post, operation_id = "askForProposal", path = "/api/v1/proposals/{id}/ask", tag = "agent",
    params(("id" = Uuid, Path)),
    responses((status = 200, body = ProposalDto), (status = 404, body = Problem), (status = 409, body = Problem)))]
pub async fn ask(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<ProposalDto>> {
    let p = read(&state, &ctx, id).await?;
    if p.user_id != ctx.user_id {
        return Err(Error::not_found().into());
    }
    proposals::ask(&state.db, ctx.scope(), &p).await?;
    Ok(Json(shown(&state, &ctx, id).await?))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_assistant_names_the_parts_the_manager_installs() {
        assert_eq!(Component::ALL.map(Component::name), proposals::PARTS);
    }
}
