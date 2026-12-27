//! What every sign-in through somewhere else shares (ADR-0017, ADR-0051, ADR-0208): OpenID Connect, SAML and an
//! LDAP directory each prove who somebody is in their own way, then the same rules say which account that is,
//! whether one is made, which role their groups give, and ask for the second factor.
//!
//! A person is recognised by the pair of who proved it and the identifier it gives them. Their address only counts
//! once, to find an account that exists already, when the administrator allows it.

use std::collections::HashMap;

use bragnan_core::redact::Secret;
use bragnan_core::{Error, ErrorKind};
use bragnan_db::{AuditEntry, Db, Tx, audit, db_err};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::name::PersonName;
use crate::session::{self, IssuedSession, SessionKind, SessionMeta, SessionTtls};
use crate::{bootstrap, validate};

/// How somebody proved who they are.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Way {
    Oidc,
    Saml,
    Ldap,
}

impl Way {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Oidc => "oidc",
            Self::Saml => "saml",
            Self::Ldap => "ldap",
        }
    }
}

/// What the administrator lets this way in do.
#[derive(Debug, Clone, Copy)]
pub struct Rules<'a> {
    /// Someone new here with the address of an account signs in to that account.
    pub link_by_email: bool,
    /// Someone new here gets an account.
    pub create_accounts: bool,
    /// The one person who may set up an instance that nobody set up.
    pub owner_subject: Option<&'a str>,
}

/// What was said of somebody, once it was proved.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Person {
    /// Who says it: an address that does not change.
    pub issuer: String,
    /// Its identifier for this person, which stays when their name or their address changes.
    pub subject: String,
    /// Trimmed and lower case.
    pub email: Option<String>,
    pub email_verified: bool,
    pub name: Option<String>,
    pub given_name: Option<String>,
    pub family_name: Option<String>,
    pub locale: Option<String>,
    /// `None` when it said nothing about groups: roles stay as they are.
    pub groups: Option<Vec<String>>,
}

/// How a sign-in ends.
#[derive(Debug)]
pub enum Completed {
    SignedIn {
        session: IssuedSession,
        kind: SessionKind,
        /// This sign-in created the first administrator: the instance has just been set up.
        first_admin: bool,
    },
    /// The account has two-step sign-in: continue with this challenge (see [`crate::mfa`]).
    SecondFactor {
        user: Uuid,
        challenge: Secret<String>,
        kind: SessionKind,
    },
    /// A signed-in person linked their account.
    Linked,
    /// No account is linked to this identity (and none could be linked by email).
    NoAccount,
}

pub(crate) fn refused() -> Error {
    Error::new(
        ErrorKind::Unauthenticated,
        "This sign-in could not be completed. Try again.",
    )
}

/// Signs in somebody who proved who they are (system path).
pub async fn enter(
    db: &Db,
    way: Way,
    rules: &Rules<'_>,
    person: &Person,
    kind: SessionKind,
    ttls: SessionTtls,
    meta: &SessionMeta,
) -> Result<Completed, Error> {
    let mut tx = db.system().begin().await.map_err(db_err)?;
    let linked: Option<(Uuid, Uuid, Uuid)> = sqlx::query_as(
        "SELECT i.id, i.tenant_id, i.user_id FROM user_identities i WHERE i.issuer = $1 AND i.subject = $2",
    )
    .bind(&person.issuer)
    .bind(&person.subject)
    .fetch_optional(&mut *tx)
    .await
    .map_err(db_err)?;
    let (tenant, user, first_admin) = match linked {
        Some((id, tenant, user)) => {
            sqlx::query("UPDATE user_identities SET last_used_at = now(), email = $2 WHERE id = $1")
                .bind(id)
                .bind(person.email.as_deref())
                .execute(&mut *tx)
                .await
                .map_err(db_err)?;
            (tenant, user, false)
        }
        None => {
            let Some(found) = admit(&mut tx, way, rules, person, meta).await? else {
                audit_entry(
                    &mut tx,
                    None,
                    None,
                    "auth.oidc.login",
                    "failure",
                    meta,
                    way,
                    "no_account",
                )
                .await?;
                tx.commit().await.map_err(db_err)?;
                return Ok(Completed::NoAccount);
            };
            found
        }
    };

    let (disabled, totp): (bool, bool) = sqlx::query_as(
        "SELECT u.disabled_at IS NOT NULL,
                EXISTS (SELECT 1 FROM user_totp t WHERE t.id = u.id AND t.confirmed_at IS NOT NULL)
         FROM users u WHERE u.id = $1",
    )
    .bind(user)
    .fetch_one(&mut *tx)
    .await
    .map_err(db_err)?;
    let note = async |tx: &mut Tx, action, outcome, reason: &str| {
        audit_entry(tx, Some(tenant), Some(user), action, outcome, meta, way, reason).await
    };
    if disabled {
        note(&mut tx, "auth.oidc.login", "denied", "disabled").await?;
        tx.commit().await.map_err(db_err)?;
        return Err(refused());
    }
    if let Some(groups) = &person.groups {
        role_of_groups(&mut tx, tenant, user, groups).await?;
    }
    if totp {
        let challenge = crate::mfa::start_challenge(&mut tx, tenant, user, kind, meta).await?;
        note(&mut tx, "auth.second_factor_requested", "success", way.as_str()).await?;
        tx.commit().await.map_err(db_err)?;
        return Ok(Completed::SecondFactor {
            user,
            challenge,
            kind,
        });
    }
    let session = session::issue_in(&mut tx, tenant, user, kind, ttls.for_kind(kind), meta).await?;
    note(&mut tx, "auth.oidc.login", "success", "").await?;
    tx.commit().await.map_err(db_err)?;
    Ok(Completed::SignedIn {
        session,
        kind,
        first_admin,
    })
}

/// Links the account of somebody who is signed in to who they just proved to be there (system path).
pub async fn link(
    db: &Db,
    way: Way,
    tenant: Uuid,
    user: Uuid,
    person: &Person,
    meta: &SessionMeta,
) -> Result<(), Error> {
    let mut tx = db.system().begin().await.map_err(db_err)?;
    let owner: Option<Uuid> =
        sqlx::query_scalar("SELECT user_id FROM user_identities WHERE issuer = $1 AND subject = $2")
            .bind(&person.issuer)
            .bind(&person.subject)
            .fetch_optional(&mut *tx)
            .await
            .map_err(db_err)?;
    let taken = owner.is_some_and(|o| o != user);
    if owner.is_none() {
        insert_identity(&mut tx, way, tenant, user, person, person.email.as_deref()).await?;
    }
    audit_entry(
        &mut tx,
        Some(tenant),
        Some(user),
        "auth.oidc.link",
        if taken { "denied" } else { "success" },
        meta,
        way,
        if taken { "taken" } else { "" },
    )
    .await?;
    tx.commit().await.map_err(db_err)?;
    if taken {
        return Err(Error::new(
            ErrorKind::Conflict,
            "This account at the provider is already linked to another person.",
        ));
    }
    Ok(())
}

/// Finds or creates the account of someone no account is linked to yet: `(tenant, user, whether
/// they were just made the first administrator)`, or `None` when they have no account here.
///
/// In order: an existing account with the same verified address, when the operator allows linking
/// by email, or when the directory itself made that account by SCIM; the first administrator, on an
/// instance nobody set up, for the subject the operator named; a regular account, on an instance that
/// is set up, when the operator lets this way in create them and the address is verified and free.
async fn admit(
    tx: &mut Tx,
    way: Way,
    rules: &Rules<'_>,
    who: &Person,
    meta: &SessionMeta,
) -> Result<Option<(Uuid, Uuid, bool)>, Error> {
    if let (Some(email), true) = (who.email.as_deref(), who.email_verified) {
        let existing: Option<(Uuid, Uuid)> = sqlx::query_as(
            "SELECT u.tenant_id, u.id FROM users u
              WHERE u.email = $1 AND ($2 OR EXISTS (SELECT 1 FROM directory_accounts d WHERE d.user_id = u.id AND d.made))",
        )
        .bind(email)
        .bind(rules.link_by_email)
        .fetch_optional(&mut **tx)
        .await
        .map_err(db_err)?;
        if let Some((tenant, user)) = existing {
            insert_identity(tx, way, tenant, user, who, Some(email)).await?;
            audit_entry(
                tx,
                Some(tenant),
                Some(user),
                "auth.oidc.link",
                "success",
                meta,
                way,
                "verified_email",
            )
            .await?;
            return Ok(Some((tenant, user, false)));
        }
    }

    let is_owner = rules.owner_subject == Some(who.subject.as_str());
    if !is_owner && !rules.create_accounts {
        return Ok(None);
    }
    // users.email is required: without a usable address there is no account to create.
    let Some(email) = who.email.as_deref().and_then(|e| validate::email(e).ok()) else {
        return Ok(None);
    };
    // One at a time, with setup: two first sign-ins at once must not create two instances.
    bootstrap::lock(tx).await?;
    let raced: Option<(Uuid, Uuid)> =
        sqlx::query_as("SELECT tenant_id, user_id FROM user_identities WHERE issuer = $1 AND subject = $2")
            .bind(&who.issuer)
            .bind(&who.subject)
            .fetch_optional(&mut **tx)
            .await
            .map_err(db_err)?;
    if let Some((tenant, user)) = raced {
        return Ok(Some((tenant, user, false)));
    }
    let name = name_of(who, &email);
    let locale = who
        .locale
        .as_deref()
        .and_then(|l| l.split(['-', '_']).next())
        .and_then(|l| validate::locale(l).ok())
        .unwrap_or_else(|| "en".to_owned());

    let Some(tenant) = home(tx).await? else {
        // Nobody is set up: only the subject the operator named may come in, as the administrator.
        if !is_owner {
            return Ok(None);
        }
        // A setup link handed out earlier must not create a second administrator's instance.
        sqlx::query(
            "UPDATE bootstrap_tokens SET expires_at = now() WHERE used_at IS NULL AND expires_at > now()",
        )
        .execute(&mut **tx)
        .await
        .map_err(db_err)?;
        let ids =
            bootstrap::insert_first_admin(tx, &email, &name, &locale, bootstrap::Zone::UNKNOWN, None).await?;
        insert_identity(tx, way, ids.tenant_id, ids.user_id, who, Some(&email)).await?;
        audit_entry(
            tx,
            Some(ids.tenant_id),
            Some(ids.user_id),
            "bootstrap.complete",
            "success",
            meta,
            way,
            "oidc_owner",
        )
        .await?;
        return Ok(Some((ids.tenant_id, ids.user_id, true)));
    };

    // The instance is set up: being the named owner gives nothing any more.
    if !rules.create_accounts || !who.email_verified {
        return Ok(None);
    }
    let Some(user) = create_account(tx, tenant, &email, &name, &locale).await? else {
        return Ok(None);
    };
    insert_identity(tx, way, tenant, user, who, Some(&email)).await?;
    audit_entry(
        tx,
        Some(tenant),
        Some(user),
        "auth.oidc.account_created",
        "success",
        meta,
        way,
        "",
    )
    .await?;
    Ok(Some((tenant, user, false)))
}

/// The tenant of the instance: the one of its owner, as for an invitation.
async fn home(tx: &mut Tx) -> Result<Option<Uuid>, Error> {
    sqlx::query_scalar(
        "SELECT u.tenant_id FROM users u JOIN roles r ON r.id = u.role_id
         ORDER BY r.key IS NOT DISTINCT FROM 'owner' DESC, u.created_at, u.id LIMIT 1",
    )
    .fetch_optional(&mut **tx)
    .await
    .map_err(db_err)
}

/// A regular account without a password, with its own space. `None` when the address is taken: an account that
/// exists is never taken over here.
pub(crate) async fn create_account(
    tx: &mut Tx,
    tenant: Uuid,
    email: &str,
    name: &PersonName,
    locale: &str,
) -> Result<Option<Uuid>, Error> {
    let user = bragnan_core::ids::new_id();
    let made = sqlx::query(
        // The company's directory does not say where they are: their first device does (ADR-0227).
        r#"INSERT INTO users (id, tenant_id, email, first_name, last_name, locale, timezone, preferences)
         VALUES ($1, $2, $3, $4, $5, $6, 'UTC', '{"timezone_guessed": true}') ON CONFLICT DO NOTHING"#,
    )
    .bind(user)
    .bind(tenant)
    .bind(email)
    .bind(name.first())
    .bind(name.last())
    .bind(locale)
    .execute(&mut **tx)
    .await
    .map_err(db_err)?
    .rows_affected();
    if made == 0 {
        return Ok(None);
    }
    bootstrap::create_personal_space(
        tx,
        tenant,
        user,
        bragnan_core::ids::new_id(),
        bragnan_core::ids::new_id(),
    )
    .await?;
    Ok(Some(user))
}

/// The name of a new account: the first and last names that were given, else the whole name, else the
/// part of the address before the @.
pub(crate) fn name_of(who: &Person, email: &str) -> PersonName {
    let fit = |raw: &str| -> String {
        let kept: String = raw.chars().filter(|c| !c.is_control()).collect();
        kept.trim().chars().take(120).collect()
    };
    let given = who.given_name.as_deref().map(fit).filter(|n| !n.is_empty());
    given
        .and_then(|first| PersonName::new(&first, &fit(who.family_name.as_deref().unwrap_or_default())).ok())
        .or_else(|| PersonName::split(&fit(who.name.as_deref()?)).ok())
        .or_else(|| PersonName::split(&fit(email.split('@').next()?)).ok())
        .or_else(|| PersonName::split(&fit(email)).ok())
        .expect("an address that was checked is not empty")
}

async fn insert_identity(
    tx: &mut Tx,
    way: Way,
    tenant: Uuid,
    user: Uuid,
    who: &Person,
    email: Option<&str>,
) -> Result<(), Error> {
    sqlx::query(
        "INSERT INTO user_identities (id, tenant_id, user_id, way, issuer, subject, email, last_used_at)
         VALUES ($1, $2, $3, $4, $5, $6, $7, now())",
    )
    .bind(bragnan_core::ids::new_id())
    .bind(tenant)
    .bind(user)
    .bind(way.as_str())
    .bind(&who.issuer)
    .bind(&who.subject)
    .bind(email)
    .execute(&mut **tx)
    .await
    .map_err(db_err)?;
    Ok(())
}

#[allow(clippy::too_many_arguments)]
async fn audit_entry(
    tx: &mut Tx,
    tenant: Option<Uuid>,
    user: Option<Uuid>,
    action: &'static str,
    outcome: &'static str,
    meta: &SessionMeta,
    way: Way,
    reason: &str,
) -> Result<(), Error> {
    let mut metadata = serde_json::json!({ "via": way.as_str() });
    if !reason.is_empty() {
        metadata["reason"] = reason.into();
    }
    audit(
        tx,
        AuditEntry {
            tenant_id: tenant,
            actor_type: if user.is_some() { "user" } else { "anonymous" },
            actor_id: user,
            ip: meta.ip.clone(),
            request_id: meta.request_id.clone(),
            metadata,
            ..AuditEntry::new(action, outcome)
        },
    )
    .await
}

// ── Groups ───────────────────────────────────────────────────────────────────

/// Groups counted for one person: beyond, a directory is being asked for something else.
const MOST_GROUPS: usize = 1000;

/// The names a group can be written under: as it is, without the `/` some providers put before it, and the
/// name alone of an LDAP address (`cn=Research,ou=groups,dc=example,dc=org`).
fn names_of(group: &str) -> Vec<String> {
    let group = group.trim();
    let mut names = vec![group.to_owned()];
    if let Some(bare) = group.strip_prefix('/') {
        names.push(bare.to_owned());
    }
    if let Some((first, rest)) = group.split_once(',')
        && rest.contains('=')
        && let Some((key, name)) = first.split_once('=')
        && key.trim().eq_ignore_ascii_case("cn")
    {
        names.push(name.trim().to_owned());
    }
    names
}

/// The groups of somebody that a directory keeps here by SCIM.
pub(crate) async fn kept_groups(tx: &mut Tx, user: Uuid) -> Result<Vec<String>, Error> {
    sqlx::query_scalar(
        "SELECT g.name::text FROM directory_group_members m JOIN directory_groups g ON g.id = m.group_id
          WHERE m.user_id = $1 ORDER BY g.name",
    )
    .bind(user)
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)
}

/// The role that these groups give, by the list of the administrators; `None` when none does.
pub(crate) async fn wanted_role(tx: &mut Tx, tenant: Uuid, groups: &[String]) -> Result<Option<Uuid>, Error> {
    let names: Vec<String> = groups.iter().flat_map(|g| names_of(g)).collect();
    sqlx::query_scalar(
        "SELECT g.role_id FROM group_roles g JOIN roles r ON r.id = g.role_id AND r.key IS DISTINCT FROM 'owner'
          WHERE g.tenant_id = $1 AND g.name = ANY ($2::citext[]) ORDER BY g.position LIMIT 1",
    )
    .bind(tenant)
    .bind(&names)
    .fetch_optional(&mut **tx)
    .await
    .map_err(db_err)
}

/// Gives the role of these groups, and of those a directory keeps here by SCIM (system path). Without one, a role
/// that a group had given goes back to the one of a member; one that an administrator gave stays. Owners are never
/// changed from outside.
async fn role_of_groups(tx: &mut Tx, tenant: Uuid, user: Uuid, groups: &[String]) -> Result<(), Error> {
    let (role, by_group, owner): (Uuid, bool, bool) = sqlx::query_as(
        "SELECT u.role_id, u.role_by_group, r.key IS NOT DISTINCT FROM 'owner'
           FROM users u JOIN roles r ON r.id = u.role_id WHERE u.id = $1 FOR UPDATE OF u",
    )
    .bind(user)
    .fetch_one(&mut **tx)
    .await
    .map_err(db_err)?;
    if owner {
        return Ok(());
    }
    let mut all: Vec<String> = kept_groups(tx, user).await?;
    all.extend(groups.iter().take(MOST_GROUPS).cloned());
    let given = wanted_role(tx, tenant, &all).await?;
    let to = match given {
        Some(r) => r,
        None if by_group => sqlx::query_scalar("SELECT provided_role($1, 'member')")
            .bind(tenant)
            .fetch_one(&mut **tx)
            .await
            .map_err(db_err)?,
        None => return Ok(()),
    };
    // Already theirs: one that an administrator gave stays the one that they gave.
    if to == role {
        return Ok(());
    }
    sqlx::query("UPDATE users SET role_id = $2, role_by_group = $3, updated_at = now() WHERE id = $1")
        .bind(user)
        .bind(to)
        .bind(given.is_some())
        .execute(&mut **tx)
        .await
        .map_err(db_err)?;
    // What the former role let them give is no longer theirs to give.
    sqlx::query("SELECT admin_revoke_invitations($1, $2)")
        .bind(user)
        .bind(to)
        .execute(&mut **tx)
        .await
        .map_err(db_err)?;
    role_changed(tx, tenant, user, to, None).await
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, sqlx::FromRow, utoipa::ToSchema)]
pub struct GroupRole {
    /// The group, as the directory writes it.
    pub name: String,
    /// One of `listRoles`, never the one of owner.
    pub role_id: Uuid,
}

/// Groups an administrator may list.
const MOST_ROLES: usize = 200;

pub async fn group_roles(tx: &mut Tx) -> Result<Vec<GroupRole>, Error> {
    sqlx::query_as("SELECT name::text AS name, role_id FROM group_roles ORDER BY position")
        .fetch_all(&mut **tx)
        .await
        .map_err(db_err)
}

/// The names of the groups the directory keeps here (SCIM), to pick from.
pub async fn known_groups(tx: &mut Tx) -> Result<Vec<String>, Error> {
    sqlx::query_scalar("SELECT name::text FROM directory_groups ORDER BY name LIMIT 1000")
        .fetch_all(&mut **tx)
        .await
        .map_err(db_err)
}

/// What the groups a directory keeps here give each of these people now: compared with the same after a change,
/// it says whose role follows ([`follow_groups`]).
pub(crate) async fn given_by_groups(
    tx: &mut Tx,
    tenant: Uuid,
    users: &[Uuid],
) -> Result<HashMap<Uuid, Option<Uuid>>, Error> {
    let mut given = HashMap::new();
    for user in users {
        let groups = kept_groups(tx, *user).await?;
        given.insert(*user, wanted_role(tx, tenant, &groups).await?);
    }
    Ok(given)
}

/// Gives the roles that the groups give since a change, with the rights of who makes it: somebody who may do more
/// than them, or a role above theirs, is left as it is.
pub(crate) async fn follow_groups(
    tx: &mut Tx,
    scope: bragnan_db::Scope,
    before: &HashMap<Uuid, Option<Uuid>>,
) -> Result<(), Error> {
    let users: Vec<Uuid> = before.keys().copied().collect();
    let now = given_by_groups(tx, scope.tenant_id, &users).await?;
    for (user, was) in before {
        let given = now.get(user).copied().flatten();
        if given == *was {
            continue;
        }
        let row: Option<(Uuid, bool, bool)> = sqlx::query_as(
            "SELECT a.role_id, directory_role_by_group(a.id), a.changeable FROM admin_list_users() a WHERE a.id = $1",
        )
        .bind(user)
        .fetch_optional(&mut **tx)
        .await
        .map_err(db_err)?;
        let Some((role, by_group, true)) = row else {
            continue;
        };
        let to = match given {
            Some(r) => r,
            // Theirs came from the group they left; any other stays.
            None if by_group && *was == Some(role) => {
                sqlx::query_scalar("SELECT id FROM roles WHERE tenant_id = $1 AND key = 'member'")
                    .bind(scope.tenant_id)
                    .fetch_one(&mut **tx)
                    .await
                    .map_err(db_err)?
            }
            None => continue,
        };
        if to == role {
            continue;
        }
        // A refusal is about this person alone: the others still follow.
        sqlx::query("SAVEPOINT one_role")
            .execute(&mut **tx)
            .await
            .map_err(db_err)?;
        let done = sqlx::query("SELECT admin_set_user_role_by_group($1, $2, $3)")
            .bind(user)
            .bind(to)
            .bind(given.is_some())
            .execute(&mut **tx)
            .await;
        match done {
            Ok(_) => {
                role_changed(tx, scope.tenant_id, *user, to, Some(scope.user_id)).await?;
                sqlx::query("RELEASE SAVEPOINT one_role")
                    .execute(&mut **tx)
                    .await
                    .map_err(db_err)?;
            }
            Err(e) => {
                sqlx::query("ROLLBACK TO SAVEPOINT one_role")
                    .execute(&mut **tx)
                    .await
                    .map_err(db_err)?;
                let e = crate::roles::refused(e);
                if e.fields.is_empty() {
                    return Err(e);
                }
                tracing::warn!(target: "bragnan::directory", why = %e.fields[0].code, "a role could not follow a group");
            }
        }
    }
    Ok(())
}

async fn role_changed(
    tx: &mut Tx,
    tenant: Uuid,
    user: Uuid,
    to: Uuid,
    by: Option<Uuid>,
) -> Result<(), Error> {
    let what: String = sqlx::query_scalar("SELECT coalesce(key, 'custom') FROM roles WHERE id = $1")
        .bind(to)
        .fetch_one(&mut **tx)
        .await
        .map_err(db_err)?;
    audit(
        tx,
        AuditEntry {
            tenant_id: Some(tenant),
            actor_type: if by.is_some() { "user" } else { "system" },
            actor_id: by,
            target_type: Some("user"),
            target_id: Some(user.to_string()),
            metadata: serde_json::json!({ "role": what, "role_id": to, "via": "group" }),
            ..AuditEntry::new("admin.user.role_changed", "success")
        },
    )
    .await
}

/// Replaces the list, in its order. Nobody writes a role that allows more than theirs. People a directory put in
/// these groups have their role at once; the others at their following sign-in.
pub async fn set_group_roles(
    tx: &mut Tx,
    scope: bragnan_db::Scope,
    list: &[GroupRole],
) -> Result<Vec<GroupRole>, Error> {
    if list.len() > MOST_ROLES {
        return Err(Error::field("groups", "too_many"));
    }
    let mut seen = std::collections::HashSet::new();
    for g in list {
        let name = g.name.trim();
        if name.is_empty() {
            return Err(Error::field("name", "required"));
        }
        if name.chars().count() > 500 || name.chars().any(char::is_control) {
            return Err(Error::field("name", "invalid"));
        }
        if !seen.insert(name.to_lowercase()) {
            return Err(Error::field("name", "duplicate"));
        }
    }
    let users: Vec<Uuid> = sqlx::query_scalar("SELECT DISTINCT user_id FROM directory_group_members")
        .fetch_all(&mut **tx)
        .await
        .map_err(db_err)?;
    let before = given_by_groups(tx, scope.tenant_id, &users).await?;
    sqlx::query("SELECT set_group_roles($1, $2)")
        .bind(list.iter().map(|g| g.name.trim().to_owned()).collect::<Vec<_>>())
        .bind(list.iter().map(|g| g.role_id).collect::<Vec<_>>())
        .execute(&mut **tx)
        .await
        .map_err(crate::roles::refused)?;
    audit(
        tx,
        AuditEntry {
            tenant_id: Some(scope.tenant_id),
            actor_type: "user",
            actor_id: Some(scope.user_id),
            metadata: serde_json::json!({ "count": list.len() }),
            ..AuditEntry::new("admin.group_roles.changed", "success")
        },
    )
    .await?;
    follow_groups(tx, scope, &before).await?;
    group_roles(tx).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_group_is_known_by_each_way_of_writing_it() {
        assert_eq!(names_of(" Research "), ["Research"]);
        assert_eq!(names_of("/staff/research"), ["/staff/research", "staff/research"]);
        assert_eq!(
            names_of("CN=Research team,OU=Groups,DC=example,DC=org")[1],
            "Research team"
        );
        // A name with a comma is a name.
        assert_eq!(names_of("Sales, Europe"), ["Sales, Europe"]);
        assert_eq!(names_of("ou=people,dc=example").len(), 1);
    }
}
