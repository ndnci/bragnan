//! The homes people connect (ADR-0309): each gathers one or several systems (Home Assistant and others), says how its devices
//! are called and in which room they are, and who else sees or commands them.
//!
//! - A system is a connection of one person to an API, with their key. It stays theirs: a home only says which ones it
//!   gathers, and the server asks them with the key of who connected them ([`Hub::owner`]), once [`role`] has said what the
//!   person who asks may do.
//! - Somebody who no longer manages a home takes their systems with them (the triggers of the migration).

mod sharing;

use bragnan_core::error::{Error, ErrorKind, FieldError};
use bragnan_db::{Scope, Tx, db_err, sqlx};
use serde::{Deserialize, Serialize};
use time::OffsetDateTime;
use utoipa::ToSchema;
use uuid::Uuid;

pub use sharing::{Candidate, Look, Share, ShareRequest, Shares, leave, share, shares, stop};

/// The feature of the instance that allows it (contracts/features.json).
pub const FEATURE: &str = "home";
/// Homes one person can make.
pub const MAX_HOMES: i64 = 20;
/// Systems of one home.
pub const MAX_HUBS: i64 = 12;
/// Devices whose name, room or place in the list was changed.
pub const MAX_ARRANGED: i64 = 2_000;
const MAX_NAME: usize = 80;
/// The longest id of a device, its system included.
pub const MAX_DEVICE: usize = 300;

/// What somebody may do in a home; each can do what those before it can.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
#[schema(as = HomeRole)]
pub enum Role {
    /// See how the devices are.
    See,
    /// Command them too.
    Command,
    /// Connect systems, arrange the devices, and let people in.
    Manage,
    /// It is theirs: they may delete it, and say who manages it.
    Own,
}

impl Role {
    fn read(word: &str) -> Option<Self> {
        Some(match word {
            "see" => Self::See,
            "command" => Self::Command,
            "manage" => Self::Manage,
            "own" => Self::Own,
            _ => return None,
        })
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::See => "see",
            Self::Command => "command",
            Self::Manage => "manage",
            Self::Own => "own",
        }
    }
}

/// A system of a home.
#[derive(Debug, Clone, Serialize, sqlx::FromRow, ToSchema)]
#[schema(as = HomeHub)]
pub struct Hub {
    /// Its number in the home: the devices it gives are `1/light.kitchen`.
    pub number: i16,
    /// Who connected it: their key is used.
    #[serde(skip)]
    pub user_id: Uuid,
    /// The connection to its API, which only who connected it can open.
    pub connection_id: Uuid,
    pub name: String,
    /// The ready-made API it is: `homeassistant`.
    pub service: String,
    /// Its devices can be commanded; otherwise they are only read.
    #[sqlx(rename = "changes")]
    pub commands: bool,
    /// The name of who connected it.
    pub connected_by: String,
    /// It is the person who asks.
    #[sqlx(default)]
    pub mine: bool,
}

impl Hub {
    /// Whose key it is asked with.
    pub fn owner(&self, tenant_id: Uuid) -> Scope {
        Scope {
            tenant_id,
            user_id: self.user_id,
        }
    }
}

#[derive(Debug, Clone, Serialize, ToSchema)]
#[schema(as = ConnectedHome)]
pub struct Home {
    pub id: Uuid,
    pub name: String,
    pub role: Role,
    /// Who made it, when it is somebody else.
    pub owner: Option<String>,
    /// Somebody else may open it.
    pub shared: bool,
    pub hubs: Vec<Hub>,
    #[serde(with = "time::serde::rfc3339")]
    pub created_at: OffsetDateTime,
}

/// How a device is shown in a home, when that is not as its system says.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, sqlx::FromRow, ToSchema)]
#[schema(as = HomeArrangement)]
pub struct Arranged {
    /// `1/light.kitchen`
    pub device: String,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub room: Option<String>,
    /// Not shown, but to who arranges the home.
    #[serde(default)]
    pub hidden: bool,
}

/// The system and the own id of `1/light.kitchen`.
pub fn device_of(id: &str) -> Option<(i16, &str)> {
    let (hub, device) = id.split_once('/')?;
    let hub = hub.parse().ok().filter(|n| *n > 0)?;
    (!device.is_empty() && id.len() <= MAX_DEVICE).then_some((hub, device))
}

fn clean(field: &str, name: &str) -> Result<String, Error> {
    let name = name.trim();
    if name.is_empty() {
        return Err(Error::field(field, "required"));
    }
    if name.chars().count() > MAX_NAME {
        return Err(Error::field(field, "too_long"));
    }
    if name.chars().any(char::is_control) {
        return Err(Error::field(field, "invalid"));
    }
    Ok(name.to_owned())
}

fn full(field: &str, why: &str) -> Error {
    Error {
        fields: vec![FieldError {
            field: field.into(),
            code: "too_many".into(),
        }],
        ..Error::new(ErrorKind::Conflict, why)
    }
}

/// What the caller may do in a home; not found for one that they cannot open.
pub async fn role(tx: &mut Tx, home: Uuid) -> Result<Role, Error> {
    let word: Option<String> = sqlx::query_scalar("SELECT app_home_access($1)")
        .bind(home)
        .fetch_one(&mut **tx)
        .await
        .map_err(db_err)?;
    word.as_deref().and_then(Role::read).ok_or_else(Error::not_found)
}

/// The same, refused to who may not do `least`.
pub async fn at_least(tx: &mut Tx, home: Uuid, least: Role) -> Result<Role, Error> {
    let role = role(tx, home).await?;
    if role >= least {
        return Ok(role);
    }
    Err(Error::new(
        ErrorKind::Forbidden,
        match least {
            Role::Own => "Only the person who made this home can do that.",
            Role::Manage => "Only who manages this home can do that.",
            _ => "You can see this home, and not command it.",
        },
    ))
}

/// The systems of a home, for whoever can open it.
pub async fn hubs(tx: &mut Tx, home: Uuid) -> Result<Vec<Hub>, Error> {
    sqlx::query_as("SELECT *, user_id = app_user() AS mine FROM app_home_hubs($1)")
        .bind(home)
        .fetch_all(&mut **tx)
        .await
        .map_err(db_err)
}

#[derive(sqlx::FromRow)]
struct Row {
    id: Uuid,
    name: String,
    access: Option<String>,
    owner: Option<String>,
    shared: bool,
    created_at: OffsetDateTime,
}

const ROWS: &str = "SELECT h.id, h.name, h.created_at, app_home_access(h.id) AS access,
        CASE WHEN h.user_id <> app_user() THEN u.display_name END AS owner,
        EXISTS (SELECT 1 FROM home_shares s WHERE s.home_id = h.id) AS shared
     FROM homes h LEFT JOIN users u ON u.id = h.user_id";

async fn whole(tx: &mut Tx, row: Row) -> Result<Home, Error> {
    Ok(Home {
        hubs: hubs(tx, row.id).await?,
        id: row.id,
        name: row.name,
        role: row
            .access
            .as_deref()
            .and_then(Role::read)
            .ok_or_else(Error::not_found)?,
        owner: row.owner,
        shared: row.shared,
        created_at: row.created_at,
    })
}

/// The homes the caller can open: their own first.
pub async fn list(tx: &mut Tx) -> Result<Vec<Home>, Error> {
    let rows: Vec<Row> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "{ROWS} ORDER BY h.user_id <> app_user(), h.created_at, h.id"
    )))
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)?;
    let mut all = Vec::with_capacity(rows.len());
    for row in rows {
        all.push(whole(tx, row).await?);
    }
    Ok(all)
}

pub async fn get(tx: &mut Tx, id: Uuid) -> Result<Home, Error> {
    let row: Option<Row> = sqlx::query_as(sqlx::AssertSqlSafe(format!("{ROWS} WHERE h.id = $1")))
        .bind(id)
        .fetch_optional(&mut **tx)
        .await
        .map_err(db_err)?;
    whole(tx, row.ok_or_else(Error::not_found)?).await
}

pub async fn create(tx: &mut Tx, name: &str) -> Result<Uuid, Error> {
    let name = clean("name", name)?;
    let many: i64 = sqlx::query_scalar("SELECT count(*) FROM homes WHERE user_id = app_user()")
        .fetch_one(&mut **tx)
        .await
        .map_err(db_err)?;
    if many >= MAX_HOMES {
        return Err(full("name", "You have as many homes as you can."));
    }
    sqlx::query_scalar(
        "INSERT INTO homes (id, tenant_id, user_id, name) VALUES ($1, app_tenant(), app_user(), $2) RETURNING id",
    )
    .bind(Uuid::now_v7())
    .bind(name)
    .fetch_one(&mut **tx)
    .await
    .map_err(db_err)
}

pub async fn rename(tx: &mut Tx, id: Uuid, name: &str) -> Result<(), Error> {
    at_least(tx, id, Role::Manage).await?;
    sqlx::query("UPDATE homes SET name = $2, updated_at = now() WHERE id = $1")
        .bind(id)
        .bind(clean("name", name)?)
        .execute(&mut **tx)
        .await
        .map(drop)
        .map_err(db_err)
}

/// Deletes a home, and nothing of its systems: the connections stay with who made them.
pub async fn delete(tx: &mut Tx, id: Uuid) -> Result<(), Error> {
    at_least(tx, id, Role::Own).await?;
    sqlx::query("DELETE FROM homes WHERE id = $1")
        .bind(id)
        .execute(&mut **tx)
        .await
        .map(drop)
        .map_err(db_err)
}

/// Adds a system: one of the caller's own connections.
pub async fn add_hub(tx: &mut Tx, home: Uuid, connection: Uuid) -> Result<i16, Error> {
    at_least(tx, home, Role::Manage).await?;
    let there = hubs(tx, home).await?;
    if let Some(known) = there.iter().find(|h| h.connection_id == connection) {
        return Ok(known.number);
    }
    if i64::try_from(there.len()).unwrap_or(i64::MAX) >= MAX_HUBS {
        return Err(full("connection_id", "This home has as many systems as it can."));
    }
    let number: i16 = sqlx::query_scalar(
        "UPDATE homes SET next_hub = next_hub + 1, updated_at = now() WHERE id = $1 RETURNING (next_hub - 1)::smallint",
    )
    .bind(home)
    .fetch_one(&mut **tx)
    .await
    .map_err(db_err)?;
    sqlx::query(
        "INSERT INTO home_hubs (home_id, number, tenant_id, user_id, connection_id)
         VALUES ($1, $2, app_tenant(), app_user(), $3)",
    )
    .bind(home)
    .bind(number)
    .bind(connection)
    .execute(&mut **tx)
    .await
    .map_err(db_err)?;
    Ok(number)
}

/// Takes a system off, with what was said of its devices: who manages the home does, and who connected it.
pub async fn remove_hub(tx: &mut Tx, home: Uuid, number: i16) -> Result<(), Error> {
    let role = role(tx, home).await?;
    let hub = hubs(tx, home)
        .await?
        .into_iter()
        .find(|h| h.number == number)
        .ok_or_else(Error::not_found)?;
    if role < Role::Manage && !hub.mine {
        at_least(tx, home, Role::Manage).await?;
    }
    // First what it needs the right to manage for.
    sqlx::query("DELETE FROM home_devices WHERE home_id = $1 AND starts_with(device, $2)")
        .bind(home)
        .bind(format!("{number}/"))
        .execute(&mut **tx)
        .await
        .map_err(db_err)?;
    sqlx::query("DELETE FROM home_hubs WHERE home_id = $1 AND number = $2")
        .bind(home)
        .bind(number)
        .execute(&mut **tx)
        .await
        .map(drop)
        .map_err(db_err)
}

/// What was said of the devices of a home.
pub async fn arranged(tx: &mut Tx, home: Uuid) -> Result<Vec<Arranged>, Error> {
    sqlx::query_as("SELECT device, name, room, hidden FROM home_devices WHERE home_id = $1 ORDER BY device")
        .bind(home)
        .fetch_all(&mut **tx)
        .await
        .map_err(db_err)
}

/// Says how a device is called, where it is and whether it is shown; without any of them, it is as its system says again.
pub async fn arrange(tx: &mut Tx, home: Uuid, a: &Arranged) -> Result<(), Error> {
    at_least(tx, home, Role::Manage).await?;
    let (number, _) = device_of(&a.device).ok_or_else(|| Error::field("device", "invalid"))?;
    if !hubs(tx, home).await?.iter().any(|h| h.number == number) {
        return Err(Error::field("device", "invalid"));
    }
    let word = |field: &str, given: &Option<String>| {
        given
            .as_deref()
            .filter(|w| !w.trim().is_empty())
            .map(|w| clean(field, w))
            .transpose()
    };
    let (name, room) = (word("name", &a.name)?, word("room", &a.room)?);
    if name.is_none() && room.is_none() && !a.hidden {
        return sqlx::query("DELETE FROM home_devices WHERE home_id = $1 AND device = $2")
            .bind(home)
            .bind(&a.device)
            .execute(&mut **tx)
            .await
            .map(drop)
            .map_err(db_err);
    }
    let many: i64 =
        sqlx::query_scalar("SELECT count(*) FROM home_devices WHERE home_id = $1 AND device <> $2")
            .bind(home)
            .bind(&a.device)
            .fetch_one(&mut **tx)
            .await
            .map_err(db_err)?;
    if many >= MAX_ARRANGED {
        return Err(full(
            "device",
            "This home has as many devices arranged as it can.",
        ));
    }
    sqlx::query(
        "INSERT INTO home_devices (home_id, device, tenant_id, name, room, hidden)
         VALUES ($1, $2, app_tenant(), $3, $4, $5)
         ON CONFLICT (home_id, device) DO UPDATE SET name = excluded.name, room = excluded.room, hidden = excluded.hidden",
    )
    .bind(home)
    .bind(&a.device)
    .bind(name)
    .bind(room)
    .bind(a.hidden)
    .execute(&mut **tx)
    .await
    .map(drop)
    .map_err(db_err)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_device_is_named_by_its_system_and_its_own_id() {
        assert_eq!(device_of("1/light.kitchen"), Some((1, "light.kitchen")));
        // The id of some systems has one of its own.
        assert_eq!(device_of("12/a/b"), Some((12, "a/b")));
        for wrong in ["light.kitchen", "0/light.kitchen", "-1/x", "1/", "x/y", ""] {
            assert_eq!(device_of(wrong), None, "{wrong}");
        }
        assert_eq!(device_of(&format!("1/{}", "x".repeat(MAX_DEVICE))), None);
    }

    #[test]
    fn who_can_do_more_can_do_what_comes_before() {
        assert!(Role::Own > Role::Manage && Role::Manage > Role::Command && Role::Command > Role::See);
        for role in [Role::See, Role::Command, Role::Manage, Role::Own] {
            assert_eq!(Role::read(role.as_str()), Some(role));
        }
        assert_eq!(Role::read("another"), None);
    }
}
