//! Invitations and workspace members (B-012).
//!
//! - An instance administrator can invite anyone to the instance; an owner or admin of a shared
//!   workspace can invite someone into it (creating their account if they have none).
//! - The link carries a one-time token (`bgi_…`, 7 days, hashed). A new person opens it and creates
//!   their account (the email is the invited one); an existing account accepts while signed in.
//!   Nobody is added to a workspace without accepting.
//! - Somebody who has an account can be invited by name ([`find`], [`create_for`]), among those the
//!   setting of the instance and the role let the person find (ADR-0302). They accept in the app:
//!   no link is given, and whoever invites them never reads their address.
//! - Only the token's hash is kept, so a link cannot be shown twice: [`renew`] makes another one,
//!   and the one before stops working. Sending it by email is up to the caller, which has the
//!   instance's outgoing email.
//! - Members are listed to every member; owners and admins change roles and remove people; anyone
//!   can leave. A workspace always keeps an owner, and personal workspaces have no other members.

use bragnan_core::access::Capability;
use bragnan_core::config::PeopleFound;
use bragnan_core::{Error, ErrorKind, redact::Secret, token};
use bragnan_db::{AuditEntry, Db, Scope, Tx, audit, db_err};
use serde::Serialize;
use time::{Duration, OffsetDateTime};
use uuid::Uuid;

use crate::avatar::Avatar;
use crate::name::PersonName;
use crate::session::{self, IssuedSession, SessionKind, SessionMeta};
use crate::{bootstrap, password, validate};

pub const INVITE_TTL: Duration = Duration::days(7);
const PREFIX: &str = "bgi_";
const MAX_PENDING: i64 = 50;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Role {
    Owner,
    Admin,
    Member,
    Viewer,
}

impl Role {
    pub fn parse(s: &str) -> Option<Self> {
        Some(match s {
            "owner" => Role::Owner,
            "admin" => Role::Admin,
            "member" => Role::Member,
            "viewer" => Role::Viewer,
            _ => return None,
        })
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Role::Owner => "owner",
            Role::Admin => "admin",
            Role::Member => "member",
            Role::Viewer => "viewer",
        }
    }
}

fn entry<'a>(
    scope: Scope,
    action: &'a str,
    target_type: &'a str,
    id: Uuid,
    metadata: serde_json::Value,
) -> AuditEntry<'a> {
    AuditEntry {
        tenant_id: Some(scope.tenant_id),
        actor_type: "user",
        actor_id: Some(scope.user_id),
        target_type: Some(target_type),
        target_id: Some(id.to_string()),
        metadata,
        ..AuditEntry::new(action, "success")
    }
}

/// The caller's role in a workspace and its kind, or not found.
async fn my_role(tx: &mut Tx, scope: Scope, workspace_id: Uuid) -> Result<(Role, String), Error> {
    let row: Option<(String, String)> = sqlx::query_as(
        "SELECT m.role::text, w.kind::text FROM memberships m JOIN workspaces w ON w.id = m.workspace_id
         WHERE m.workspace_id = $1 AND m.user_id = $2",
    )
    .bind(workspace_id)
    .bind(scope.user_id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(db_err)?;
    let (role, kind) = row.ok_or_else(Error::not_found)?;
    Ok((Role::parse(&role).unwrap_or(Role::Viewer), kind))
}

#[derive(Debug, Clone, Serialize, sqlx::FromRow)]
pub struct Invitation {
    pub id: Uuid,
    /// None for somebody chosen by name, for who may not read their address: `invitee_name` says who it is.
    pub email: Option<String>,
    pub invitee_id: Option<Uuid>,
    pub invitee_name: Option<String>,
    pub workspace_id: Option<Uuid>,
    pub workspace_name: Option<String>,
    pub role: String,
    /// The role of the account it creates, for those who manage people.
    pub account_role_id: Option<Uuid>,
    pub invited_by_name: Option<String>,
    #[serde(with = "time::serde::rfc3339")]
    pub expires_at: OffsetDateTime,
    #[serde(with = "time::serde::rfc3339::option")]
    pub accepted_at: Option<OffsetDateTime>,
    /// When its link was last sent by email.
    #[serde(with = "time::serde::rfc3339::option")]
    pub emailed_at: Option<OffsetDateTime>,
    #[serde(with = "time::serde::rfc3339")]
    pub created_at: OffsetDateTime,
}

const SELECT: &str =
    "SELECT i.id,
        CASE WHEN i.invitee_id IS NULL OR i.invitee_id = app_user() OR app_can('people') THEN i.email::text END AS email,
        i.invitee_id, i.invitee_name, i.workspace_id, i.workspace_name, i.role::text AS role,
        CASE WHEN app_can('people') THEN i.role_id END AS account_role_id, i.invited_by_name, i.expires_at, i.accepted_at, i.emailed_at, i.created_at
   FROM invitations i";

impl Invitation {
    /// Who is invited, as whoever invited them may read it.
    pub fn whom(&self) -> &str {
        self.email
            .as_deref()
            .or(self.invitee_name.as_deref())
            .unwrap_or_default()
    }
}

pub struct NewInvitation {
    pub invitation: Invitation,
    pub token: Secret<String>,
}

/// The address that opens an invitation: whoever holds it gets in, so it goes to the person invited, or to who invites
/// them, and nowhere else.
pub fn link(public_url: &str, token: &Secret<String>) -> String {
    format!(
        "{}/invite#token={}",
        public_url.trim_end_matches('/'),
        token.expose()
    )
}

/// Invites `email` to the instance and/or a shared workspace with `role`. The account it creates
/// gets `account_role` (those who manage people only), else the one everyone starts with: member,
/// or the inviter's own when it allows less.
pub async fn create(
    tx: &mut Tx,
    scope: Scope,
    manages_people: bool,
    email: &str,
    workspace_id: Option<Uuid>,
    role: Role,
    account_role: Option<Uuid>,
) -> Result<NewInvitation, Error> {
    let email = validate::email(email)?;
    if role == Role::Owner {
        return Err(Error::field("role", "invalid"));
    }
    match workspace_id {
        None if !manages_people => return Err(Capability::People.refusal()),
        None => {}
        Some(ws) => runs(tx, scope, ws).await?,
    }
    if let Some(r) = account_role {
        if !manages_people {
            return Err(Capability::People.refusal());
        }
        let holds: Option<bool> = sqlx::query_scalar("SELECT app_holds(r) FROM roles r WHERE r.id = $1")
            .bind(r)
            .fetch_optional(&mut **tx)
            .await
            .map_err(db_err)?;
        match holds {
            None => return Err(Error::field("account_role_id", "invalid")),
            Some(false) => return Err(Error::field("account_role_id", "role_above_yours")),
            Some(true) => {}
        }
    }
    // Does the person already have an account here? (system-level fact, asked without RLS.)
    let existing: Option<Uuid> = sqlx::query_scalar("SELECT app_user_id_by_email($1::citext)")
        .bind(&email)
        .fetch_one(&mut **tx)
        .await
        .map_err(db_err)?;
    if let Some(user) = existing {
        let Some(ws) = workspace_id else {
            return Err(Error::new(
                ErrorKind::Conflict,
                "This person already has an account here.",
            ));
        };
        let member: bool = sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM memberships WHERE workspace_id = $1 AND user_id = $2)",
        )
        .bind(ws)
        .bind(user)
        .fetch_one(&mut **tx)
        .await
        .map_err(db_err)?;
        if member {
            return Err(Error::field("email", "already_member"));
        }
    }
    let issued = token::issue(PREFIX);
    let id = insert(
        tx,
        scope,
        &email,
        workspace_id,
        role,
        account_role,
        None,
        &issued.hash,
        existing.is_some(),
    )
    .await?;
    Ok(NewInvitation {
        invitation: one(tx, id).await?,
        token: issued.plaintext,
    })
}

/// Somebody the person may invite without their address.
#[derive(Debug, Clone, Serialize)]
pub struct Found {
    pub id: Uuid,
    pub display_name: String,
    pub avatar: Avatar,
    /// An invitation into this space already waits for them.
    pub invited: bool,
}

/// Id, name, drawn avatar, when their picture changed, and whether an invitation waits.
type FoundRow = (Uuid, String, Option<String>, Option<OffsetDateTime>, bool);

/// The accounts the person may invite into a space they run: ten at most, the newest first, whose name holds `query`.
/// `among` is the setting of the instance; the database also looks at the role, and decides (ADR-0302).
pub async fn find(
    tx: &mut Tx,
    scope: Scope,
    workspace_id: Uuid,
    among: PeopleFound,
    query: &str,
) -> Result<Vec<Found>, Error> {
    runs(tx, scope, workspace_id).await?;
    let query: String = query.trim().chars().take(120).collect();
    let rows: Vec<FoundRow> = sqlx::query_as(
        "SELECT id, display_name, avatar_drawn, picture_at, invited FROM app_find_people($1, $2, $3)",
    )
    .bind(workspace_id)
    .bind(among.as_str())
    .bind(query)
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)?;
    Ok(rows
        .into_iter()
        .map(|(id, display_name, drawn, at, invited)| Found {
            avatar: Avatar::of_found(id, workspace_id, drawn, at),
            id,
            display_name,
            invited,
        })
        .collect())
}

/// Refuses who does not run the shared space.
async fn runs(tx: &mut Tx, scope: Scope, workspace_id: Uuid) -> Result<(), Error> {
    let (mine, kind) = my_role(tx, scope, workspace_id).await?;
    if kind == "personal" {
        return Err(Error::field("workspace_id", "invalid"));
    }
    if !matches!(mine, Role::Owner | Role::Admin) {
        return Err(Error::forbidden());
    }
    Ok(())
}

/// Invites somebody who has an account here, chosen by name. They accept in the app: no link is given, since it would
/// say their address. An account that the person does not find is answered as one that does not exist.
pub async fn create_for(
    tx: &mut Tx,
    scope: Scope,
    workspace_id: Uuid,
    among: PeopleFound,
    user_id: Uuid,
    role: Role,
) -> Result<Invitation, Error> {
    if role == Role::Owner {
        return Err(Error::field("role", "invalid"));
    }
    runs(tx, scope, workspace_id).await?;
    let found: Option<(String, String)> =
        sqlx::query_as("SELECT email, display_name FROM app_found_person($1, $2, $3)")
            .bind(workspace_id)
            .bind(among.as_str())
            .bind(user_id)
            .fetch_optional(&mut **tx)
            .await
            .map_err(db_err)?;
    let (email, name) = found.ok_or_else(|| Error::field("user_id", "not_found"))?;
    // Nobody is given this link; the table wants one for each invitation.
    let issued = token::issue(PREFIX);
    let id = insert(
        tx,
        scope,
        &email,
        Some(workspace_id),
        role,
        None,
        Some((user_id, &name)),
        &issued.hash,
        true,
    )
    .await?;
    one(tx, id).await
}

/// Writes an invitation that was allowed.
#[allow(clippy::too_many_arguments)]
async fn insert(
    tx: &mut Tx,
    scope: Scope,
    email: &str,
    workspace_id: Option<Uuid>,
    role: Role,
    account_role: Option<Uuid>,
    invitee: Option<(Uuid, &str)>,
    token_hash: &[u8],
    existing_account: bool,
) -> Result<Uuid, Error> {
    let pending: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM invitations WHERE invited_by = $1 AND accepted_at IS NULL AND revoked_at IS NULL
           AND expires_at > now()",
    )
    .bind(scope.user_id)
    .fetch_one(&mut **tx)
    .await
    .map_err(db_err)?;
    if pending >= MAX_PENDING {
        return Err(Error::new(
            ErrorKind::Conflict,
            "Too many invitations are waiting.",
        ));
    }
    // A new invitation to the same place replaces the previous one.
    sqlx::query(
        "UPDATE invitations SET revoked_at = now()
         WHERE email = $1 AND workspace_id IS NOT DISTINCT FROM $2 AND accepted_at IS NULL AND revoked_at IS NULL",
    )
    .bind(email)
    .bind(workspace_id)
    .execute(&mut **tx)
    .await
    .map_err(db_err)?;
    let id = bragnan_core::ids::new_id();
    sqlx::query(
        "INSERT INTO invitations (id, tenant_id, invited_by, email, token_hash, workspace_id, role, expires_at,
                                  workspace_name, invited_by_name, role_id, invitee_id, invitee_name)
         VALUES ($1, $2, $3, $4, $5, $6, $7::member_role, $8,
                 (SELECT name FROM workspaces WHERE id = $6), (SELECT display_name FROM users WHERE id = $3),
                 coalesce($9, app_default_role()), $10, $11)",
    )
    .bind(id)
    .bind(scope.tenant_id)
    .bind(scope.user_id)
    .bind(email)
    .bind(token_hash)
    .bind(workspace_id)
    .bind(role.as_str())
    .bind(OffsetDateTime::now_utc() + INVITE_TTL)
    .bind(account_role)
    .bind(invitee.map(|(id, _)| id))
    .bind(invitee.map(|(_, name)| name))
    .execute(&mut **tx)
    .await
    .map_err(db_err)?;
    audit(
        tx,
        entry(
            scope,
            "invitation.created",
            "invitation",
            id,
            serde_json::json!({ "workspace_id": workspace_id, "role": role.as_str(), "existing_account": existing_account }),
        ),
    )
    .await?;
    Ok(id)
}

async fn one(tx: &mut Tx, id: Uuid) -> Result<Invitation, Error> {
    sqlx::query_as(sqlx::AssertSqlSafe(format!("{SELECT} WHERE i.id = $1")))
        .bind(id)
        .fetch_one(&mut **tx)
        .await
        .map_err(db_err)
}

/// Makes another link for an invitation that waits, good for as long as a new one; the link before
/// it stops working. Whoever makes it becomes its sender, and must be allowed to send the same
/// invitation: in the end they hold a link that opens an account with its role.
pub async fn renew(
    tx: &mut Tx,
    scope: Scope,
    manages_people: bool,
    id: Uuid,
) -> Result<NewInvitation, Error> {
    // Never the person it is addressed to, who sees it too.
    let row: Option<(Option<Uuid>, bool)> = sqlx::query_as(
        "SELECT i.workspace_id,
                i.role_id IS NULL OR i.role_id = app_default_role()
                  OR (app_can('people') AND coalesce((SELECT app_holds(r) FROM roles r WHERE r.id = i.role_id), false))
         FROM invitations i
         WHERE i.id = $1 AND i.accepted_at IS NULL AND i.revoked_at IS NULL AND i.expires_at > now()
           AND i.email <> (SELECT email FROM users WHERE id = $2)
           -- Somebody chosen by name has no link: it would say their address.
           AND i.invitee_id IS NULL
         FOR UPDATE OF i",
    )
    .bind(id)
    .bind(scope.user_id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(db_err)?;
    let (workspace_id, may_give_role) = row.ok_or_else(Error::not_found)?;
    match workspace_id {
        None if !manages_people => return Err(Capability::People.refusal()),
        Some(ws) if !matches!(my_role(tx, scope, ws).await?.0, Role::Owner | Role::Admin) => {
            return Err(Error::forbidden());
        }
        _ => {}
    }
    if !may_give_role {
        return Err(Error::field("account_role_id", "role_above_yours"));
    }
    let issued = token::issue(PREFIX);
    sqlx::query(
        "UPDATE invitations SET token_hash = $2, expires_at = $3, emailed_at = NULL, invited_by = $4,
                invited_by_name = (SELECT display_name FROM users WHERE id = $4)
         WHERE id = $1",
    )
    .bind(id)
    .bind(&issued.hash)
    .bind(OffsetDateTime::now_utc() + INVITE_TTL)
    .bind(scope.user_id)
    .execute(&mut **tx)
    .await
    .map_err(db_err)?;
    audit(
        tx,
        entry(
            scope,
            "invitation.renewed",
            "invitation",
            id,
            serde_json::json!({ "workspace_id": workspace_id }),
        ),
    )
    .await?;
    Ok(NewInvitation {
        invitation: one(tx, id).await?,
        token: issued.plaintext,
    })
}

/// Notes that the link of an invitation left by email.
pub async fn emailed(tx: &mut Tx, id: Uuid) -> Result<Invitation, Error> {
    sqlx::query("UPDATE invitations SET emailed_at = now() WHERE id = $1")
        .bind(id)
        .execute(&mut **tx)
        .await
        .map_err(db_err)?;
    one(tx, id).await
}

/// Pending invitations the caller can see: sent by them, to workspaces they run (or all, for
/// those who manage people), excluding those addressed to themselves.
pub async fn list_sent(tx: &mut Tx, scope: Scope) -> Result<Vec<Invitation>, Error> {
    sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "{SELECT} WHERE i.accepted_at IS NULL AND i.revoked_at IS NULL AND i.expires_at > now()
           AND i.email <> (SELECT email FROM users WHERE id = $1)
         ORDER BY i.created_at DESC LIMIT 100"
    )))
    .bind(scope.user_id)
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)
}

/// Pending invitations addressed to the caller's email.
pub async fn list_mine(tx: &mut Tx, scope: Scope) -> Result<Vec<Invitation>, Error> {
    sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "{SELECT} WHERE i.accepted_at IS NULL AND i.revoked_at IS NULL AND i.expires_at > now()
           AND i.email = (SELECT email FROM users WHERE id = $1)
         ORDER BY i.created_at DESC"
    )))
    .bind(scope.user_id)
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)
}

/// Revokes an invitation the caller sent or administers, or declines one addressed to them.
pub async fn revoke(tx: &mut Tx, scope: Scope, id: Uuid) -> Result<(), Error> {
    let n = sqlx::query(
        "UPDATE invitations SET revoked_at = now() WHERE id = $1 AND accepted_at IS NULL AND revoked_at IS NULL",
    )
    .bind(id)
    .execute(&mut **tx)
    .await
    .map_err(db_err)?
    .rows_affected();
    if n == 0 {
        return Err(Error::not_found());
    }
    audit(
        tx,
        entry(
            scope,
            "invitation.revoked",
            "invitation",
            id,
            serde_json::json!({}),
        ),
    )
    .await
}

/// What the invited person sees before accepting (public, by token).
#[derive(Debug, Clone, Serialize)]
pub struct Preview {
    pub email: String,
    pub invited_by_name: String,
    pub workspace_name: Option<String>,
    pub role: String,
    pub account_exists: bool,
    #[serde(with = "time::serde::rfc3339")]
    pub expires_at: OffsetDateTime,
}

fn link_refused() -> Error {
    Error::new(
        ErrorKind::NotFound,
        "This invitation is not valid any more. Ask for a new one.",
    )
}

type InviteRow = (Uuid, Uuid, String, Option<Uuid>, String, OffsetDateTime);

async fn by_token(tx: &mut Tx, token_plain: &str, lock: bool) -> Result<InviteRow, Error> {
    if !token_plain.starts_with(PREFIX) || token_plain.len() > 100 {
        return Err(link_refused());
    }
    let sql = format!(
        "SELECT id, tenant_id, email::text, workspace_id, role::text, expires_at FROM invitations
         WHERE token_hash = $1 AND accepted_at IS NULL AND revoked_at IS NULL AND expires_at > now(){}",
        if lock { " FOR UPDATE" } else { "" }
    );
    sqlx::query_as::<_, InviteRow>(sqlx::AssertSqlSafe(sql))
        .bind(token::hash_token(token_plain))
        .fetch_optional(&mut **tx)
        .await
        .map_err(db_err)?
        .ok_or_else(link_refused)
}

/// Public lookup (system path): who invites you, where, and whether you already have an account.
pub async fn preview(db: &Db, token_plain: &str) -> Result<Preview, Error> {
    let mut tx = db.system().begin().await.map_err(db_err)?;
    let (id, _, email, workspace_id, role, expires_at) = by_token(&mut tx, token_plain, false).await?;
    let (invited_by_name, workspace_name): (String, Option<String>) = sqlx::query_as(
        "SELECT u.display_name, w.name FROM invitations i JOIN users u ON u.id = i.invited_by
         LEFT JOIN workspaces w ON w.id = i.workspace_id WHERE i.id = $1",
    )
    .bind(id)
    .fetch_one(&mut *tx)
    .await
    .map_err(db_err)?;
    let account_exists: bool = sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM users WHERE email = $1)")
        .bind(&email)
        .fetch_one(&mut *tx)
        .await
        .map_err(db_err)?;
    tx.commit().await.map_err(db_err)?;
    Ok(Preview {
        email,
        invited_by_name,
        workspace_name: workspace_id.and(workspace_name),
        role,
        account_exists,
        expires_at,
    })
}

async fn join(
    tx: &mut Tx,
    tenant: Uuid,
    workspace_id: Option<Uuid>,
    user: Uuid,
    role: &str,
) -> Result<(), Error> {
    if let Some(ws) = workspace_id {
        sqlx::query(
            "INSERT INTO memberships (tenant_id, workspace_id, user_id, role) VALUES ($1, $2, $3, $4::member_role)
             ON CONFLICT (workspace_id, user_id) DO NOTHING",
        )
        .bind(tenant)
        .bind(ws)
        .bind(user)
        .bind(role)
        .execute(&mut **tx)
        .await
        .map_err(db_err)?;
    }
    Ok(())
}

pub struct NewAccount {
    pub token: String,
    pub name: PersonName,
    pub password: String,
    pub locale: String,
    pub timezone: String,
}

/// A new person accepts: creates their account (with the invited email), personal space and agent,
/// joins the workspace if any, and signs in on the web (system path).
pub async fn accept_new(
    db: &Db,
    input: NewAccount,
    session_ttl: Duration,
    meta: &SessionMeta,
) -> Result<IssuedSession, Error> {
    let locale = validate::locale(&input.locale)?;
    let timezone = validate::timezone(&input.timezone)?;
    let mut tx = db.system().begin().await.map_err(db_err)?;
    let (id, tenant, email, workspace_id, role, _) = by_token(&mut tx, &input.token, true).await?;
    let taken: bool = sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM users WHERE email = $1)")
        .bind(&email)
        .fetch_one(&mut *tx)
        .await
        .map_err(db_err)?;
    if taken {
        return Err(Error::new(
            ErrorKind::Conflict,
            "An account with this email exists. Sign in to accept the invitation.",
        ));
    }
    password::check_policy(&input.password, &email)?;
    let password_hash = password::hash(input.password).await?;
    let user = bragnan_core::ids::new_id();
    sqlx::query(
        "INSERT INTO users (id, tenant_id, email, first_name, last_name, locale, timezone, password_hash, role_id)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, (SELECT role_id FROM invitations WHERE id = $9))",
    )
    .bind(user)
    .bind(tenant)
    .bind(&email)
    .bind(input.name.first())
    .bind(input.name.last())
    .bind(&locale)
    .bind(&timezone)
    .bind(&password_hash)
    .bind(id)
    .execute(&mut *tx)
    .await
    .map_err(db_err)?;
    bootstrap::create_personal_space(
        &mut tx,
        tenant,
        user,
        bragnan_core::ids::new_id(),
        bragnan_core::ids::new_id(),
    )
    .await?;
    join(&mut tx, tenant, workspace_id, user, &role).await?;
    sqlx::query("UPDATE invitations SET accepted_at = now(), accepted_by = $2 WHERE id = $1")
        .bind(id)
        .bind(user)
        .execute(&mut *tx)
        .await
        .map_err(db_err)?;
    let scope = Scope {
        tenant_id: tenant,
        user_id: user,
    };
    audit(
        &mut tx,
        AuditEntry {
            ip: meta.ip.clone(),
            request_id: meta.request_id.clone(),
            ..entry(
                scope,
                "invitation.accepted",
                "invitation",
                id,
                serde_json::json!({ "new_account": true }),
            )
        },
    )
    .await?;
    let issued = session::issue_in(&mut tx, tenant, user, SessionKind::Web, session_ttl, meta).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(issued)
}

/// A signed-in person accepts an invitation addressed to their email (by token or by id).
pub async fn accept_existing(
    db: &Db,
    scope: Scope,
    token_plain: Option<&str>,
    id: Option<Uuid>,
) -> Result<(), Error> {
    let mut tx = db.system().begin().await.map_err(db_err)?;
    let row = match (token_plain, id) {
        (Some(t), _) => by_token(&mut tx, t, true).await?,
        (None, Some(id)) => sqlx::query_as::<_, InviteRow>(
            "SELECT id, tenant_id, email::text, workspace_id, role::text, expires_at FROM invitations
             WHERE id = $1 AND accepted_at IS NULL AND revoked_at IS NULL AND expires_at > now() FOR UPDATE",
        )
        .bind(id)
        .fetch_optional(&mut *tx)
        .await
        .map_err(db_err)?
        .ok_or_else(link_refused)?,
        (None, None) => return Err(link_refused()),
    };
    let (id, tenant, email, workspace_id, role, _) = row;
    let mine: Option<String> =
        sqlx::query_scalar("SELECT email::text FROM users WHERE id = $1 AND tenant_id = $2")
            .bind(scope.user_id)
            .bind(scope.tenant_id)
            .fetch_optional(&mut *tx)
            .await
            .map_err(db_err)?;
    // The invitation is for someone else (or another instance's tenant): same answer as unknown.
    if tenant != scope.tenant_id || mine.as_deref().map(str::to_lowercase) != Some(email.to_lowercase()) {
        return Err(link_refused());
    }
    join(&mut tx, tenant, workspace_id, scope.user_id, &role).await?;
    sqlx::query("UPDATE invitations SET accepted_at = now(), accepted_by = $2 WHERE id = $1")
        .bind(id)
        .bind(scope.user_id)
        .execute(&mut *tx)
        .await
        .map_err(db_err)?;
    audit(
        &mut tx,
        entry(
            scope,
            "invitation.accepted",
            "invitation",
            id,
            serde_json::json!({ "new_account": false }),
        ),
    )
    .await?;
    tx.commit().await.map_err(db_err)?;
    Ok(())
}

// ── Members ─────────────────────────────────────────────────────────────────

#[derive(Debug, Clone, Serialize, sqlx::FromRow)]
pub struct Member {
    pub user_id: Uuid,
    pub display_name: String,
    pub email: String,
    pub role: String,
    #[serde(with = "time::serde::rfc3339")]
    pub joined_at: OffsetDateTime,
}

pub async fn members(tx: &mut Tx, scope: Scope, workspace_id: Uuid) -> Result<Vec<Member>, Error> {
    my_role(tx, scope, workspace_id).await?;
    sqlx::query_as(
        "SELECT m.user_id, u.display_name, u.email::text AS email, m.role::text AS role, m.created_at AS joined_at
         FROM memberships m JOIN users u ON u.id = m.user_id
         WHERE m.workspace_id = $1
         ORDER BY CASE m.role WHEN 'owner' THEN 0 WHEN 'admin' THEN 1 WHEN 'member' THEN 2 ELSE 3 END, u.display_name",
    )
    .bind(workspace_id)
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)
}

async fn owners(tx: &mut Tx, workspace_id: Uuid) -> Result<i64, Error> {
    sqlx::query_scalar("SELECT count(*) FROM memberships WHERE workspace_id = $1 AND role = 'owner'")
        .bind(workspace_id)
        .fetch_one(&mut **tx)
        .await
        .map_err(db_err)
}

async fn role_of(tx: &mut Tx, workspace_id: Uuid, user: Uuid) -> Result<Role, Error> {
    let r: Option<String> =
        sqlx::query_scalar("SELECT role::text FROM memberships WHERE workspace_id = $1 AND user_id = $2")
            .bind(workspace_id)
            .bind(user)
            .fetch_optional(&mut **tx)
            .await
            .map_err(db_err)?;
    r.as_deref().and_then(Role::parse).ok_or_else(Error::not_found)
}

/// Changes someone's role. Owners and admins manage members; only owners grant or remove the owner
/// role, and the last owner cannot step down.
pub async fn set_role(
    tx: &mut Tx,
    scope: Scope,
    workspace_id: Uuid,
    user: Uuid,
    role: Role,
) -> Result<(), Error> {
    let (mine, kind) = my_role(tx, scope, workspace_id).await?;
    if kind == "personal" {
        return Err(Error::forbidden());
    }
    let current = role_of(tx, workspace_id, user).await?;
    let touches_owner = current == Role::Owner || role == Role::Owner;
    if !matches!(mine, Role::Owner | Role::Admin) || (touches_owner && mine != Role::Owner) {
        return Err(Error::forbidden());
    }
    if current == Role::Owner && role != Role::Owner && owners(tx, workspace_id).await? <= 1 {
        return Err(Error::field("role", "last_owner"));
    }
    sqlx::query("UPDATE memberships SET role = $3::member_role WHERE workspace_id = $1 AND user_id = $2")
        .bind(workspace_id)
        .bind(user)
        .bind(role.as_str())
        .execute(&mut **tx)
        .await
        .map_err(db_err)?;
    audit(
        tx,
        entry(
            scope,
            "workspace.member.role",
            "workspace",
            workspace_id,
            serde_json::json!({ "user_id": user, "role": role.as_str() }),
        ),
    )
    .await
}

/// Removes someone (owners and admins), or leaves (anyone). The last owner cannot leave.
pub async fn remove(tx: &mut Tx, scope: Scope, workspace_id: Uuid, user: Uuid) -> Result<(), Error> {
    let (mine, kind) = my_role(tx, scope, workspace_id).await?;
    if kind == "personal" {
        return Err(Error::forbidden());
    }
    let current = role_of(tx, workspace_id, user).await?;
    let leaving = user == scope.user_id;
    if !leaving
        && (!matches!(mine, Role::Owner | Role::Admin) || (current == Role::Owner && mine != Role::Owner))
    {
        return Err(Error::forbidden());
    }
    if current == Role::Owner && owners(tx, workspace_id).await? <= 1 {
        return Err(Error::field("user_id", "last_owner"));
    }
    // Leaving runs as the person themself, who cannot write memberships through RLS.
    sqlx::query("SELECT app_leave_or_remove_member($1, $2)")
        .bind(workspace_id)
        .bind(user)
        .execute(&mut **tx)
        .await
        .map_err(db_err)?;
    audit(
        tx,
        entry(
            scope,
            if leaving {
                "workspace.member.left"
            } else {
                "workspace.member.removed"
            },
            "workspace",
            workspace_id,
            serde_json::json!({ "user_id": user }),
        ),
    )
    .await
}
