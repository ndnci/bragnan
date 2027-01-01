//! Tools of the shared spaces (ADR-0292): the agent looks at them, makes or renames one, and invites people, through the
//! same functions as the API and with the role of the person in each space. Who gets in, or out, is never decided without
//! them: it asks every time, with each name and each role. The link of an invitation opens the door to whoever holds it:
//! it goes in the email and nowhere else, never to the model.

use std::sync::{Arc, LazyLock};
use std::time::Duration;

use bragnan_core::Error;
use bragnan_core::app_links;
use bragnan_core::config::PeopleFound;
use bragnan_core::error::ErrorKind;
use bragnan_db::{Tx, db_err, sqlx};
use bragnan_identity::invitations::{self, Invitation, Member, NewInvitation, Role};
use bragnan_identity::workspace::{self, SharedKind};
use bragnan_notify::outgoing::Outgoing;
use bragnan_providers::BoxFuture;
use serde_json::{Value, json};
use uuid::Uuid;

use super::{Effect, Refusal, Risk, Shown, Subject, Tool, ToolCtx, ToolDef, ToolError, ToolOutput};

pub const LIST: &str = "list_spaces";
pub const CHANGE: &str = "change_space";
pub const PEOPLE: &str = "change_space_people";

/// People invited, changed or removed in one call: more is not read before it is allowed.
const AT_ONCE: usize = 10;
/// Where the person manages who is in their shared spaces.
const SCREEN: &str = "/account/people";

pub fn all() -> Vec<Arc<dyn Tool>> {
    vec![
        Arc::new(ListSpaces),
        Arc::new(ChangeSpace),
        Arc::new(ChangePeople { mail: None }),
    ]
}

/// What sends the invitations: the outgoing email of the instance, and its address for the link.
#[derive(Clone)]
pub struct Mail {
    pub outgoing: Outgoing,
    pub public_url: String,
    /// Whom people find by name on this instance (ADR-0302).
    pub found: PeopleFound,
}

/// `change_space_people` where the instance can send email.
pub fn with_mail(mail: Mail) -> Arc<dyn Tool> {
    Arc::new(ChangePeople { mail: Some(mail) })
}

fn said<'a>(args: &'a Value, key: &str) -> Option<&'a str> {
    args.get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
}

/// What the server refused, in words the model can act on.
fn explained(e: Error) -> ToolError {
    if e.kind == ErrorKind::Forbidden {
        return ToolError::Invalid(
            "only an owner or an administrator of the space can do this, and only an owner changes another owner"
                .into(),
        );
    }
    let Some(f) = e.fields.first() else {
        return match e.kind {
            ErrorKind::Conflict | ErrorKind::NotFound | ErrorKind::Validation => {
                ToolError::Invalid(e.message)
            }
            _ => e.into(),
        };
    };
    ToolError::Invalid(match f.code.as_str() {
        "already_member" => "this person is in the space already".into(),
        "last_owner" => "the last owner of a space stays its owner".into(),
        _ => format!("{} is not valid", f.field),
    })
}

/// A workspace the person belongs to, with their role in it.
#[derive(Debug, Clone, sqlx::FromRow)]
pub(super) struct Space {
    pub id: Uuid,
    pub kind: String,
    pub name: String,
    pub role: String,
}

impl Space {
    fn runs(&self) -> bool {
        matches!(Role::parse(&self.role), Some(Role::Owner | Role::Admin))
    }
}

pub(super) async fn spaces(tx: &mut Tx) -> Result<Vec<Space>, ToolError> {
    Ok(sqlx::query_as(
        "SELECT w.id, w.kind::text AS kind, w.name, m.role::text AS role
         FROM workspaces w JOIN memberships m ON m.workspace_id = w.id AND m.user_id = app_user()
         WHERE w.kind <> 'personal' ORDER BY lower(w.name)",
    )
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)?)
}

/// The shared space of that name or id.
pub(super) async fn named(tx: &mut Tx, wanted: &str) -> Result<Space, ToolError> {
    let all = spaces(tx).await?;
    let id = Uuid::parse_str(wanted).ok();
    let low = wanted.to_lowercase();
    let mut found = all
        .iter()
        .filter(|s| id == Some(s.id) || s.name.to_lowercase() == low);
    match (found.next(), found.next()) {
        (Some(s), None) => Ok(s.clone()),
        (Some(_), Some(_)) => Err(ToolError::Invalid(format!(
            "several shared spaces are called “{wanted}”: give the id of one, from list_spaces"
        ))),
        _ if all.is_empty() => Err(ToolError::Invalid(format!(
            "there is no shared space “{wanted}”: the user has none yet. change_space makes one"
        ))),
        _ => {
            let names: Vec<&str> = all.iter().map(|s| s.name.as_str()).take(50).collect();
            Err(ToolError::Invalid(format!(
                "there is no shared space “{wanted}”; there are: {}",
                names.join(", ")
            )))
        }
    }
}

/// Nobody is invited or removed, and no space made, by a request that the person did not make.
async fn asked_by_the_person(tx: &mut Tx, run: Uuid) -> Result<(), ToolError> {
    match super::automations::by_itself(tx, run).await? {
        true => Err(ToolError::Invalid(
            "what runs without the user cannot make a shared space nor choose who is in one: suggest it to the user".into(),
        )),
        false => Ok(()),
    }
}

// ── list_spaces ─────────────────────────────────────────────────────────────

struct ListSpaces;

static LIST_DEF: LazyLock<ToolDef> = LazyLock::new(|| ToolDef {
    name: LIST,
    title: "Look at the shared spaces",
    description: "Lists the spaces that the user shares with other people (a family, a team), with the user's role, who is in \
                  each with their role, and the invitations that wait for an answer. Use it before change_space or \
                  change_space_people, and to know who shares what with the user.",
    parameters: json!({ "type": "object", "properties": {}, "additionalProperties": false }),
    effect: Effect::Read,
    risk: Risk::Low,
    timeout: Duration::from_secs(15),
    internal: false,
    core: false,
});

impl Tool for ListSpaces {
    fn def(&self) -> &ToolDef {
        &LIST_DEF
    }

    fn call(&self, ctx: ToolCtx, _args: Value) -> BoxFuture<'_, Result<ToolOutput, ToolError>> {
        Box::pin(async move {
            let mut tx = ctx.db.scoped(ctx.scope).await?;
            let all = spaces(&mut tx).await?;
            let sent = invitations::list_sent(&mut tx, ctx.scope).await?;
            let mut out = String::new();
            for s in &all {
                out.push_str(&format!(
                    "- [{}]({}) ({}, id {}). The user is {} of it.\n",
                    s.name,
                    app_links::space(s.id),
                    s.kind,
                    s.id,
                    s.role
                ));
                for m in invitations::members(&mut tx, ctx.scope, s.id).await? {
                    let me = if m.user_id == ctx.scope.user_id {
                        ", the user"
                    } else {
                        ""
                    };
                    out.push_str(&format!("  - {} <{}>: {}{me}\n", m.display_name, m.email, m.role));
                }
                for i in sent.iter().filter(|i| i.workspace_id == Some(s.id)) {
                    out.push_str(&format!(
                        "  - {}: invited as {}, no answer yet\n",
                        i.whom(),
                        i.role
                    ));
                }
            }
            tx.commit().await.map_err(db_err)?;
            if all.is_empty() {
                out = "The user shares no space yet. change_space makes one.".into();
            } else {
                out.push_str(&format!("Who is in them: [Shared spaces]({SCREEN})"));
            }
            Ok(ToolOutput {
                content: out,
                summary: said!("Looked at the shared spaces: {n}.", n = all.len()),
                subject: None,
            })
        })
    }
}

// ── change_space ────────────────────────────────────────────────────────────

struct ChangeSpace;

static CHANGE_DEF: LazyLock<ToolDef> = LazyLock::new(|| ToolDef {
    name: CHANGE,
    title: "Make or rename a shared space",
    description: "Makes a space that the user can share with other people: its tables, files, tasks and knowledge are for \
                  everyone in it. Or gives one a new name. Nobody is in a new space but the user: change_space_people then \
                  invites people, change_table makes a table in it with `space`. Look at list_spaces first: do not make a \
                  second one for the same people. Deleting a space is for the user, on its screen.",
    parameters: json!({
        "type": "object",
        "properties": {
            "space": { "type": "string", "maxLength": 120, "description": "The space to rename, by its name or id; leave it out to make a new one" },
            "name": { "type": "string", "minLength": 1, "maxLength": 120, "description": "Of the new space, or its new name" },
            "kind": { "type": "string", "enum": ["family", "team"], "description": "For a new space: family for relatives, friends or a home; team for work, a club or a project. Default: team" }
        },
        "required": ["name"],
        "additionalProperties": false
    }),
    effect: Effect::Write,
    risk: Risk::Low,
    timeout: Duration::from_secs(20),
    internal: false,
    core: false,
});

impl Tool for ChangeSpace {
    fn def(&self) -> &ToolDef {
        &CHANGE_DEF
    }

    /// Everybody in it sees the new name.
    fn risk_for(&self, args: &Value) -> Risk {
        match said(args, "space") {
            Some(_) => Risk::Sensitive,
            None => Risk::Low,
        }
    }

    fn approval_shown<'a>(&'a self, ctx: &'a ToolCtx, args: &'a Value) -> BoxFuture<'a, Option<Vec<Shown>>> {
        Box::pin(async move {
            let name = said(args, "name")?;
            let Some(space) = said(args, "space") else {
                return Some(vec![Shown::text("space_made", name)]);
            };
            let mut tx = ctx.db.scoped(ctx.scope).await.ok()?;
            let was = named(&mut tx, space).await.ok()?;
            Some(vec![
                Shown::text("space", was.name),
                Shown::text("name_new", name),
            ])
        })
    }

    fn call(&self, ctx: ToolCtx, args: Value) -> BoxFuture<'_, Result<ToolOutput, ToolError>> {
        Box::pin(async move {
            let name = said(&args, "name").ok_or_else(|| ToolError::Invalid("name is missing".into()))?;
            let mut tx = ctx.db.scoped(ctx.scope).await?;
            asked_by_the_person(&mut tx, ctx.run_id).await?;
            if let Some(space) = said(&args, "space") {
                let was = named(&mut tx, space).await?;
                tx.commit().await.map_err(db_err)?;
                workspace::rename(&ctx.db, ctx.scope, was.id, name)
                    .await
                    .map_err(explained)?;
                return Ok(ToolOutput {
                    content: format!(
                        "Renamed: “{}” is now [{name}]({}).",
                        was.name,
                        app_links::space(was.id)
                    ),
                    summary: said!(
                        "Renamed the shared space “{was}” to “{name}”.",
                        was = was.name,
                        name = name
                    ),
                    subject: None,
                });
            }
            // Asked again after an interruption, or by a model that forgot: one space is enough.
            let same = spaces(&mut tx)
                .await?
                .into_iter()
                .find(|s| s.name.to_lowercase() == name.to_lowercase());
            tx.commit().await.map_err(db_err)?;
            if let Some(s) = same {
                return Err(ToolError::Invalid(format!(
                    "the user has a shared space “{}” already (id {}): use it, or ask them for another name",
                    s.name, s.id
                )));
            }
            let kind = match said(&args, "kind") {
                Some("family") => SharedKind::Family,
                _ => SharedKind::Team,
            };
            let id = workspace::create_shared(&ctx.db, ctx.scope, kind, name)
                .await
                .map_err(explained)?;
            Ok(ToolOutput {
                content: format!(
                    "Made the shared space [{name}]({}) (id {id}). The user is its owner and alone in it: \
                     change_space_people invites people, change_table with space makes a table in it.",
                    app_links::space(id)
                ),
                summary: said!("Made the shared space “{name}”.", name = name),
                subject: None,
            })
        })
    }
}

// ── change_space_people ─────────────────────────────────────────────────────

struct ChangePeople {
    mail: Option<Mail>,
}

static PEOPLE_DEF: LazyLock<ToolDef> = LazyLock::new(|| ToolDef {
    name: PEOPLE,
    title: "Choose who is in a shared space",
    description: "Invites people to a shared space by their email address, changes the role of somebody in it, removes \
                  somebody, or cancels an invitation that waits. The user allows it each time, with each name and role. Use \
                  the addresses that the user gave or that find_contact gives, never a guess; for somebody who has an account \
                  here, their name is enough. Who is invited by address gets an email with a link, and whoever has an account \
                  here sees the invitation in Bragnan. Roles: viewer sees, member \
                  also adds and changes, admin also manages people. Only the user makes somebody an owner, or leaves a space, on \
                  its screen.",
    parameters: json!({
        "type": "object",
        "properties": {
            "space": { "type": "string", "minLength": 1, "maxLength": 120, "description": "The name or id of the space" },
            "invite": {
                "type": "array", "minItems": 1, "maxItems": AT_ONCE,
                "items": {
                    "type": "object",
                    "properties": {
                        "email": { "type": "string", "maxLength": 254 },
                        "name": { "type": "string", "maxLength": 120, "description": "Instead of email: the whole name of somebody who has an account here" },
                        "role": { "type": "string", "enum": ["admin", "member", "viewer"], "description": "Default: member" }
                    },
                    "additionalProperties": false
                }
            },
            "roles": {
                "type": "array", "minItems": 1, "maxItems": AT_ONCE,
                "description": "New roles of people who are in the space",
                "items": {
                    "type": "object",
                    "properties": {
                        "person": { "type": "string", "maxLength": 254, "description": "Their email address, or their name as list_spaces gives it" },
                        "role": { "type": "string", "enum": ["admin", "member", "viewer"] }
                    },
                    "required": ["person", "role"],
                    "additionalProperties": false
                }
            },
            "remove": {
                "type": "array", "minItems": 1, "maxItems": AT_ONCE,
                "description": "People to remove, by email address or name",
                "items": { "type": "string", "maxLength": 254 }
            },
            "cancel": {
                "type": "array", "minItems": 1, "maxItems": AT_ONCE,
                "description": "Invitations to cancel, by email address, or by name for who was invited by name",
                "items": { "type": "string", "maxLength": 254 }
            }
        },
        "required": ["space"],
        "minProperties": 2,
        "additionalProperties": false
    }),
    // An email leaves: done once at most, even after an interruption.
    effect: Effect::External,
    risk: Risk::Critical,
    timeout: Duration::from_secs(120),
    internal: false,
    core: false,
});

/// Somebody to invite: an address, or an account of this instance that the user finds by name.
#[derive(Debug, Clone, PartialEq)]
enum Invitee {
    Address(String),
    Account { id: Uuid, name: String },
}

impl Invitee {
    fn said(&self) -> &str {
        match self {
            Invitee::Address(email) => email,
            Invitee::Account { name, .. } => name,
        }
    }
}

/// The one account of that name among those the user finds.
async fn account(
    tx: &mut Tx,
    ctx: &ToolCtx,
    space: &Space,
    found: PeopleFound,
    name: &str,
) -> Result<Invitee, ToolError> {
    let low = name.to_lowercase();
    let all = invitations::find(tx, ctx.scope, space.id, found, name)
        .await
        .map_err(explained)?;
    let mut same = all.into_iter().filter(|f| f.display_name.to_lowercase() == low);
    match (same.next(), same.next()) {
        (Some(f), None) => Ok(Invitee::Account {
            id: f.id,
            name: f.display_name,
        }),
        (Some(_), Some(_)) => Err(ToolError::Invalid(format!(
            "several people here are called “{name}”: the user chooses on [Shared spaces]({SCREEN}), or gives an email address"
        ))),
        _ => Err(ToolError::Invalid(format!(
            "the user finds nobody called “{name}” here who is not in the space: ask them for an email address"
        ))),
    }
}

/// What a call does, each person found: what the user reads before allowing it is what is then done.
struct Plan {
    space: Space,
    invite: Vec<(Invitee, Role)>,
    roles: Vec<(Member, Role)>,
    remove: Vec<Member>,
    cancel: Vec<Invitation>,
}

fn role(v: &Value) -> Result<Role, ToolError> {
    match said(v, "role") {
        None => Ok(Role::Member),
        Some(r) => Role::parse(r)
            .filter(|r| *r != Role::Owner)
            .ok_or_else(|| ToolError::Invalid("a role is admin, member or viewer".into())),
    }
}

fn list<'a>(args: &'a Value, key: &str) -> impl Iterator<Item = &'a Value> {
    args.get(key).and_then(Value::as_array).into_iter().flatten()
}

fn member(all: &[Member], wanted: &str, me: Uuid) -> Result<Member, ToolError> {
    let low = wanted.trim().to_lowercase();
    let mut found = all
        .iter()
        .filter(|m| m.email.to_lowercase() == low || m.display_name.to_lowercase() == low);
    let m = match (found.next(), found.next()) {
        (Some(m), None) => m,
        (Some(_), Some(_)) => {
            return Err(ToolError::Invalid(format!(
                "several people there are called “{wanted}”: give the email address of one"
            )));
        }
        _ => {
            return Err(ToolError::Invalid(format!(
                "“{wanted}” is not in this space: list_spaces says who is"
            )));
        }
    };
    if m.user_id == me {
        return Err(ToolError::Invalid(format!(
            "the user changes their own place in a space on its screen: [Shared spaces]({SCREEN})"
        )));
    }
    Ok(m.clone())
}

async fn plan(tx: &mut Tx, ctx: &ToolCtx, found: PeopleFound, args: &Value) -> Result<Plan, ToolError> {
    asked_by_the_person(tx, ctx.run_id).await?;
    let wanted = said(args, "space").ok_or_else(|| ToolError::Invalid("space is missing".into()))?;
    let space = named(tx, wanted).await?;
    if !space.runs() {
        return Err(ToolError::Invalid(format!(
            "the user is {} of “{}”: only its owners and administrators choose who is in it",
            space.role, space.name
        )));
    }
    let members = invitations::members(tx, ctx.scope, space.id).await?;
    let mut invite: Vec<(Invitee, Role)> = Vec::new();
    for v in list(args, "invite") {
        if let (None, Some(name)) = (said(v, "email"), said(v, "name")) {
            let who = account(tx, ctx, &space, found, name).await?;
            if !invite.iter().any(|(i, _)| *i == who) {
                invite.push((who, role(v)?));
            }
            continue;
        }
        let email = said(v, "email").ok_or_else(|| {
            ToolError::Invalid(
                "say whom to invite: an email, or the name of somebody who has an account here".into(),
            )
        })?;
        let email = bragnan_identity::validate::email(email)
            .map_err(|_| ToolError::Invalid(format!("“{email}” is not an email address")))?;
        if members.iter().any(|m| m.email.eq_ignore_ascii_case(&email)) {
            return Err(ToolError::Invalid(format!(
                "{email} is in this space already: roles changes what they may do there"
            )));
        }
        if !invite.iter().any(|(i, _)| i.said().eq_ignore_ascii_case(&email)) {
            invite.push((Invitee::Address(email), role(v)?));
        }
    }
    let mut roles = Vec::new();
    for v in list(args, "roles") {
        let m = member(&members, said(v, "person").unwrap_or_default(), ctx.scope.user_id)?;
        roles.push((m, role(v)?));
    }
    let mut remove = Vec::new();
    for v in list(args, "remove") {
        remove.push(member(
            &members,
            v.as_str().unwrap_or_default(),
            ctx.scope.user_id,
        )?);
    }
    // An administrator of the space does not touch its owners.
    let owner = |m: &Member| m.role == Role::Owner.as_str() && space.role != Role::Owner.as_str();
    if let Some(m) = roles.iter().map(|(m, _)| m).chain(&remove).find(|m| owner(m)) {
        return Err(ToolError::Invalid(format!(
            "{} is an owner of the space: only another owner changes that",
            m.display_name
        )));
    }
    let sent = invitations::list_sent(tx, ctx.scope).await?;
    let mut cancel = Vec::new();
    for v in list(args, "cancel") {
        let email = v.as_str().unwrap_or_default().trim();
        let found = sent
            .iter()
            .find(|i| i.workspace_id == Some(space.id) && i.whom().to_lowercase() == email.to_lowercase());
        cancel.push(
            found
                .cloned()
                .ok_or_else(|| ToolError::Invalid(format!("no invitation of {email} waits in this space")))?,
        );
    }
    if invite.is_empty() && roles.is_empty() && remove.is_empty() && cancel.is_empty() {
        return Err(ToolError::Invalid(
            "say whom to invite, change, remove or cancel".into(),
        ));
    }
    Ok(Plan {
        space,
        invite,
        roles,
        remove,
        cancel,
    })
}

fn person(m: &Member) -> String {
    format!("{} ({})", m.display_name, m.email)
}

impl Plan {
    /// One line for each thing done, by the name the request for approval gives it.
    fn shown(&self) -> Vec<Shown> {
        let mut out = vec![Shown::text("space", self.space.name.clone())];
        for (word, r) in [
            ("admin", Role::Admin),
            ("member", Role::Member),
            ("viewer", Role::Viewer),
        ] {
            let invited: Vec<&str> = self
                .invite
                .iter()
                .filter(|(_, is)| *is == r)
                .map(|(who, _)| who.said())
                .collect();
            if !invited.is_empty() {
                out.push(Shown::text(&format!("space_invite_{word}"), invited.join(", ")));
            }
            let changed: Vec<String> = self
                .roles
                .iter()
                .filter(|(_, is)| *is == r)
                .map(|(m, _)| person(m))
                .collect();
            if !changed.is_empty() {
                out.push(Shown::text(&format!("space_role_{word}"), changed.join(", ")));
            }
        }
        if !self.remove.is_empty() {
            let gone: Vec<String> = self.remove.iter().map(person).collect();
            out.push(Shown::text("space_remove", gone.join(", ")));
        }
        if !self.cancel.is_empty() {
            let gone: Vec<&str> = self.cancel.iter().map(Invitation::whom).collect();
            out.push(Shown::text("space_cancel", gone.join(", ")));
        }
        out
    }
}

impl ChangePeople {
    fn found(&self) -> PeopleFound {
        self.mail.as_ref().map(|m| m.found).unwrap_or_default()
    }

    /// Sends the link of one invitation. The model is told whether it left, never the link.
    async fn send(&self, ctx: &ToolCtx, new: &NewInvitation) -> Result<bool, Error> {
        let Some(mail) = &self.mail else { return Ok(false) };
        let i = &new.invitation;
        let link = invitations::link(&mail.public_url, &new.token);
        let refused = bragnan_notify::invitation::send(
            &mail.outgoing,
            &ctx.db,
            &ctx.envelope,
            ctx.scope,
            &bragnan_notify::invitation::Invited {
                to: i.email.as_deref().unwrap_or_default(),
                inviter: i.invited_by_name.as_deref().unwrap_or("Bragnan"),
                space: i.workspace_name.as_deref(),
                link: &link,
                days: invitations::INVITE_TTL.whole_days(),
            },
        )
        .await?;
        if refused.is_some() {
            return Ok(false);
        }
        let mut tx = ctx.db.scoped(ctx.scope).await?;
        invitations::emailed(&mut tx, i.id).await?;
        tx.commit().await.map_err(db_err)?;
        Ok(true)
    }
}

impl Tool for ChangePeople {
    fn def(&self) -> &ToolDef {
        &PEOPLE_DEF
    }

    /// What cannot be done is said to the model, never put to the person first.
    fn refusal<'a>(&'a self, ctx: &'a ToolCtx, args: &'a Value) -> BoxFuture<'a, Option<Refusal>> {
        Box::pin(async move {
            let mut tx = ctx.db.scoped(ctx.scope).await.ok()?;
            match plan(&mut tx, ctx, self.found(), args).await {
                Err(ToolError::Invalid(told) | ToolError::Failed(told)) => Some(Refusal {
                    summary: "This change is not possible.",
                    told,
                }),
                _ => None,
            }
        })
    }

    fn approval_shown<'a>(&'a self, ctx: &'a ToolCtx, args: &'a Value) -> BoxFuture<'a, Option<Vec<Shown>>> {
        Box::pin(async move {
            let mut tx = ctx.db.scoped(ctx.scope).await.ok()?;
            Some(plan(&mut tx, ctx, self.found(), args).await.ok()?.shown())
        })
    }

    fn call(&self, ctx: ToolCtx, args: Value) -> BoxFuture<'_, Result<ToolOutput, ToolError>> {
        Box::pin(async move {
            // All of it, or nothing: the emails leave once it is saved.
            let mut tx = ctx.db.scoped(ctx.scope).await?;
            let p = plan(&mut tx, &ctx, self.found(), &args).await?;
            let mut lines = Vec::new();
            let mut new = Vec::new();
            let mut invited = 0;
            for (who, role) in &p.invite {
                let id = match who {
                    Invitee::Address(email) => {
                        let made = invitations::create(
                            &mut tx,
                            ctx.scope,
                            false,
                            email,
                            Some(p.space.id),
                            *role,
                            None,
                        )
                        .await
                        .map_err(explained)?;
                        let id = made.invitation.id;
                        new.push(made);
                        id
                    }
                    Invitee::Account { id, name } => {
                        let made =
                            invitations::create_for(&mut tx, ctx.scope, p.space.id, self.found(), *id, *role)
                                .await
                                .map_err(explained)?;
                        lines.push(format!(
                            "{name} is invited, and is told in Bragnan: they join once they accept."
                        ));
                        made.id
                    }
                };
                invited += 1;
                bragnan_notify::invitation::tell(&mut tx, id).await?;
            }
            for (m, role) in &p.roles {
                invitations::set_role(&mut tx, ctx.scope, p.space.id, m.user_id, *role)
                    .await
                    .map_err(explained)?;
                lines.push(format!("{} is now {}.", person(m), role.as_str()));
            }
            for m in &p.remove {
                invitations::remove(&mut tx, ctx.scope, p.space.id, m.user_id)
                    .await
                    .map_err(explained)?;
                lines.push(format!("{} is no longer in the space.", person(m)));
            }
            for i in &p.cancel {
                invitations::revoke(&mut tx, ctx.scope, i.id)
                    .await
                    .map_err(explained)?;
                lines.push(format!("The invitation of {} is cancelled.", i.whom()));
            }
            tx.commit().await.map_err(db_err)?;
            for i in &new {
                let email = i.invitation.whom();
                // The invitation is made whatever becomes of its email.
                let left = self.send(&ctx, i).await.unwrap_or_else(|e| {
                    tracing::warn!(error = %e, "an invitation was not emailed");
                    false
                });
                lines.push(match left {
                    true => format!("{email} is invited, and the email with the link left."),
                    false => format!(
                        "{email} is invited, but no email could leave. Tell the user: the link to give them is on \
                         [Shared spaces]({SCREEN}), beside the invitation. With an account here, they also see it in \
                         Bragnan."
                    ),
                });
            }
            let summary = match (invited, lines.len()) {
                (n, all) if n == all && n > 0 => {
                    said!("Invited to “{space}”: {n}.", space = p.space.name, n = n)
                }
                _ => said!("Changed who is in “{space}”.", space = p.space.name),
            };
            Ok(ToolOutput {
                content: format!("In “{}”:\n{}", p.space.name, lines.join("\n")),
                summary,
                subject: None::<Subject>,
            })
        })
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    fn someone(name: &str, email: &str, role: &str) -> Member {
        Member {
            user_id: Uuid::new_v4(),
            display_name: name.into(),
            email: email.into(),
            role: role.into(),
            joined_at: time::OffsetDateTime::UNIX_EPOCH,
        }
    }

    #[test]
    fn a_space_alone_is_not_enough_said() {
        assert!(super::super::validate(&PEOPLE_DEF, &json!({ "space": "Home" })).is_err());
        let ok = json!({ "space": "Home", "invite": [{ "email": "sam@example.org" }] });
        assert!(super::super::validate(&PEOPLE_DEF, &ok).is_ok());
        let owner = json!({ "space": "Home", "invite": [{ "email": "sam@example.org", "role": "owner" }] });
        assert!(super::super::validate(&PEOPLE_DEF, &owner).is_err());
    }

    #[test]
    fn people_are_found_by_name_or_address_and_never_the_person_themself() {
        let all = [
            someone("Sam Lee", "sam@example.org", "member"),
            someone("Kim", "kim@example.org", "viewer"),
            someone("Kim", "kim.two@example.org", "viewer"),
        ];
        let me = all[1].user_id;
        assert_eq!(member(&all, "sam lee", me).unwrap().email, "sam@example.org");
        assert_eq!(
            member(&all, "Sam@Example.org", me).unwrap().email,
            "sam@example.org"
        );
        assert!(matches!(member(&all, "Kim", me), Err(ToolError::Invalid(m)) if m.contains("several")));
        assert!(
            matches!(member(&all, "kim@example.org", me), Err(ToolError::Invalid(m)) if m.contains(SCREEN))
        );
        assert!(member(&all, "Nobody", me).is_err());
    }

    #[test]
    fn what_is_asked_first_says_each_person_and_each_role() {
        let p = Plan {
            space: Space {
                id: Uuid::nil(),
                kind: "team".into(),
                name: "Book club".into(),
                role: "owner".into(),
            },
            invite: vec![
                (Invitee::Address("ann@example.org".into()), Role::Member),
                (Invitee::Address("bob@example.org".into()), Role::Viewer),
                (
                    Invitee::Account {
                        id: Uuid::nil(),
                        name: "Eve Moss".into(),
                    },
                    Role::Member,
                ),
            ],
            roles: vec![(someone("Sam Lee", "sam@example.org", "member"), Role::Admin)],
            remove: vec![someone("Kim", "kim@example.org", "viewer")],
            cancel: Vec::new(),
        };
        let shown: Vec<(String, String)> = p.shown().into_iter().map(|s| (s.name, s.text)).collect();
        let is = |name: &str, text: &str| (name.to_owned(), text.to_owned());
        assert_eq!(
            shown,
            [
                is("space", "Book club"),
                is("space_role_admin", "Sam Lee (sam@example.org)"),
                is("space_invite_member", "ann@example.org, Eve Moss"),
                is("space_invite_viewer", "bob@example.org"),
                is("space_remove", "Kim (kim@example.org)"),
            ]
        );
    }
}
