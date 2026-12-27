// A word of a test in French. cspell:ignore bien
//! Groups and topics (ADR-0186): where, in a chat app, a conversation goes on.
//!
//! A person's private chat is one conversation. A topic of it, a group and a topic of a group are others: each is a
//! *place*, with its own thread of messages, and the same assistant and memory behind. A message names three things
//! that are never taken for one another: who writes ([`At::sender`]), the group ([`At::group`]), the topic
//! ([`At::topic`]).
//!
//! A group is connected by a person whose own chat is linked, from the group itself. It belongs to them
//! ([`Group::user_id`]), whoever writes there, and the assistant answers only them, unless they tied it to a shared
//! space ([`Group::space_id`], ADR-0221): it then answers the members of that space, about that space.

use bragnan_core::error::{Error, ErrorKind};
use bragnan_db::{AuditEntry, Db, Scope, Tx, audit, db_err, sqlx};
use serde::Serialize;
use time::OffsetDateTime;
use uuid::Uuid;

use crate::Channel;
use crate::links::{self, Link};

/// The switch of the instance: groups may be tied to a shared space.
pub const SPACES: &str = "group_spaces";

/// Where a message was written, and by whom.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct At {
    /// Who wrote, as the app names people. Absent where nothing but the private chat names them.
    pub sender: Option<String>,
    /// The group it was written in; absent in a private chat. Its id is [`crate::Inbound::from`].
    pub group: Option<Named>,
    /// The topic (a thread, where the app calls it so); absent outside of any.
    pub topic: Option<Topic>,
    /// The message names the assistant, or answers it.
    pub mentioned: bool,
}

/// A group, with the name the app gives, when it gives one.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Named {
    pub title: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Topic {
    /// What [`crate::Outgoing::thread`] receives to write in it.
    pub id: String,
    pub title: Option<String>,
}

impl At {
    /// In the private chat of a person.
    pub fn private(sender: Option<String>) -> Self {
        Self {
            sender,
            ..Self::default()
        }
    }

    pub fn in_topic(mut self, id: Option<String>, title: Option<&str>) -> Self {
        self.topic = id.filter(|i| !i.is_empty() && i.len() <= 200).map(|id| Topic {
            id,
            title: title.map(str::to_owned),
        });
        self
    }
}

/// The words of a message in a group without the assistant's name (`@nova`, `<@42>`…), and whether it was there.
pub(crate) fn unnamed(text: &str, names: &[&str]) -> (String, bool) {
    // Case matters for no app; only ASCII is folded, so that the bytes stay at the same place.
    let lower = text.to_ascii_lowercase();
    for name in names.iter().filter(|n| n.len() > 1) {
        let name = name.to_ascii_lowercase();
        let follows = |at: usize| {
            lower[at + name.len()..].starts_with(|c: char| c.is_ascii_alphanumeric() || c == '_' || c == '-')
        };
        // `@nova_2` is somebody else.
        let Some(at) = lower.match_indices(&name).map(|(i, _)| i).find(|i| !follows(*i)) else {
            continue;
        };
        let before = text[..at].trim_end();
        let after = text[at + name.len()..].trim_start_matches([',', ':', ' ']);
        let space = if before.is_empty() || after.is_empty() {
            ""
        } else {
            " "
        };
        return (format!("{before}{space}{after}"), true);
    }
    (text.to_owned(), false)
}

/// What an app can say of a group.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct GroupFacts {
    /// Its name, from an app that does not write it in each message.
    pub title: Option<String>,
    /// How many are in it, the assistant included.
    pub members: Option<u32>,
    /// The app gives the assistant every message, not only those that mention it. Absent when it cannot say.
    pub hears_all: Option<bool>,
}

/// A connected group.
#[derive(Debug, Clone, Serialize)]
pub struct Group {
    pub id: Uuid,
    /// Who connected it.
    pub user_id: Uuid,
    pub link_id: Uuid,
    pub channel: Channel,
    pub external_id: String,
    pub title: String,
    /// Everything that person writes there is for the assistant; otherwise only what mentions it.
    pub every_message: bool,
    pub created_at: OffsetDateTime,
    /// The shared space it is tied to: its members are answered there when they call the assistant, about that space
    /// and nothing else.
    pub space_id: Option<Uuid>,
}

type GroupRow = (
    Uuid,
    Uuid,
    Uuid,
    String,
    String,
    String,
    bool,
    OffsetDateTime,
    Option<Uuid>,
);
const GROUP: &str = "id, user_id, link_id, channel, external_id, title, every_message, created_at, space_id";

fn group(r: GroupRow) -> Option<Group> {
    Some(Group {
        id: r.0,
        user_id: r.1,
        link_id: r.2,
        channel: Channel::parse(&r.3)?,
        external_id: r.4,
        title: r.5,
        every_message: r.6,
        created_at: r.7,
        space_id: r.8,
    })
}

/// The place of a [`Link`] that is not the private chat as a whole.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Place {
    pub id: Uuid,
    pub in_group: bool,
    pub topic: Option<String>,
    /// The subject of the memory it is about, when the person chose one.
    pub context_id: Option<Uuid>,
    /// The space its group is tied to ([`Group::space_id`]).
    pub space_id: Option<Uuid>,
}

fn short(title: &str) -> String {
    title
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .take(200)
        .collect()
}

/// Remembers who the person of a private chat is in the app, to know them in a group (system path).
pub async fn learn(db: &Db, link: &Link, sender: &str) -> Result<(), Error> {
    if sender.is_empty() || sender.len() > 500 {
        return Ok(());
    }
    sqlx::query("UPDATE chat_links SET sender_id = $2 WHERE id = $1 AND sender_id IS DISTINCT FROM $2")
        .bind(link.id)
        .bind(sender)
        .execute(db.system())
        .await
        .map_err(db_err)?;
    Ok(())
}

/// The linked person who wrote in a group (system path).
pub async fn person(db: &Db, channel: Channel, sender: &str) -> Result<Option<Link>, Error> {
    let id: Option<Uuid> = sqlx::query_scalar(
        "SELECT l.id FROM chat_links l JOIN users u ON u.id = l.user_id AND u.disabled_at IS NULL
         WHERE l.channel = $1 AND l.sender_id = $2 ORDER BY l.created_at DESC LIMIT 1",
    )
    .bind(channel.as_str())
    .bind(sender)
    .fetch_optional(db.system())
    .await
    .map_err(db_err)?;
    match id {
        Some(id) => links::by_id(db, id).await,
        None => Ok(None),
    }
}

/// The connected group with this id in the app (system path).
pub async fn find(db: &Db, channel: Channel, external_id: &str) -> Result<Option<Group>, Error> {
    let row: Option<GroupRow> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {GROUP} FROM chat_groups WHERE channel = $1 AND external_id = $2"
    )))
    .bind(channel.as_str())
    .bind(external_id)
    .fetch_optional(db.system())
    .await
    .map_err(db_err)?;
    Ok(row.and_then(group))
}

/// Connects a group to a linked person (system path), or changes what they are answered there. A group belongs to
/// one person: `Conflict` when it is someone else's. In a group tied to a space, the assistant is always called.
pub async fn connect(
    db: &Db,
    link: &Link,
    external_id: &str,
    title: &str,
    every_message: bool,
) -> Result<Group, Error> {
    let mut tx = db.system().begin().await.map_err(db_err)?;
    let row: Option<GroupRow> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "INSERT INTO chat_groups (id, tenant_id, user_id, link_id, channel, external_id, title, every_message)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8)
         ON CONFLICT (channel, external_id) DO UPDATE
            SET every_message = EXCLUDED.every_message AND chat_groups.space_id IS NULL, link_id = EXCLUDED.link_id,
                title = CASE WHEN EXCLUDED.title = '' THEN chat_groups.title ELSE EXCLUDED.title END
            WHERE chat_groups.user_id = EXCLUDED.user_id
         RETURNING {GROUP}"
    )))
    .bind(Uuid::now_v7())
    .bind(link.tenant_id)
    .bind(link.user_id)
    .bind(link.id)
    .bind(link.channel.as_str())
    .bind(external_id)
    .bind(short(title))
    .bind(every_message)
    .fetch_optional(&mut *tx)
    .await
    .map_err(db_err)?;
    let Some(made) = row.and_then(group) else {
        return Err(Error::new(
            ErrorKind::Conflict,
            "This group is connected to someone else's assistant.",
        ));
    };
    audit(&mut tx, entry(link.scope(), "chat.group_connected", &made)).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(made)
}

fn entry(scope: Scope, action: &'static str, g: &Group) -> AuditEntry<'static> {
    AuditEntry {
        tenant_id: Some(scope.tenant_id),
        actor_type: "user",
        actor_id: Some(scope.user_id),
        target_type: Some("chat_group"),
        target_id: Some(g.id.to_string()),
        metadata: serde_json::json!({
            "channel": g.channel.as_str(), "every_message": g.every_message, "workspace_id": g.space_id,
        }),
        ..AuditEntry::new(action, "success")
    }
}

/// The name the app gives a group now (system path).
pub async fn rename(db: &Db, group: &Group, title: &str) -> Result<(), Error> {
    let title = short(title);
    if title.is_empty() || title == group.title {
        return Ok(());
    }
    sqlx::query("UPDATE chat_groups SET title = $2 WHERE id = $1")
        .bind(group.id)
        .bind(title)
        .execute(db.system())
        .await
        .map_err(db_err)?;
    Ok(())
}

/// The group has another id since the app made another kind of group of it (system path).
pub async fn moved(db: &Db, channel: Channel, from: &str, to: &str) -> Result<(), Error> {
    sqlx::query(
        "UPDATE chat_groups g SET external_id = $3 WHERE g.channel = $1 AND g.external_id = $2
           AND NOT EXISTS (SELECT 1 FROM chat_groups o WHERE o.channel = $1 AND o.external_id = $3)",
    )
    .bind(channel.as_str())
    .bind(from)
    .bind(to)
    .execute(db.system())
    .await
    .map_err(db_err)?;
    Ok(())
}

/// A topic has another id from now on, in an app that names them by their title (system path).
pub async fn renamed(db: &Db, group: &Group, from: &str, to: &Topic) -> Result<(), Error> {
    sqlx::query(
        "UPDATE chat_places p SET topic = $3, title = $4 WHERE p.group_id = $1 AND p.topic = $2
           AND NOT EXISTS (SELECT 1 FROM chat_places o
                            WHERE o.link_id = p.link_id AND o.group_id = $1 AND o.topic = $3)",
    )
    .bind(group.id)
    .bind(from)
    .bind(&to.id)
    .bind(short(to.title.as_deref().unwrap_or_default()))
    .execute(db.system())
    .await
    .map_err(db_err)?;
    Ok(())
}

/// The first words of a message, short enough for a list.
fn beginning(said: &str) -> String {
    let line = said.trim().lines().next().unwrap_or_default().trim();
    let mut short: String = line.chars().take(60).collect();
    if short.len() < line.len() {
        short.truncate(short.trim_end().len());
        short.push('…');
    }
    short
}

/// The link of a person, at the place where they just wrote (system path): what is sent with it goes there. The private
/// chat outside of any topic is the link as it is. `said` names a new topic the app gives no name to (a thread of
/// Slack or Matrix): people know it by how it began.
pub async fn at(
    db: &Db,
    link: Link,
    group: Option<&Group>,
    topic: Option<&Topic>,
    said: &str,
) -> Result<Link, Error> {
    if group.is_none() && topic.is_none() {
        return Ok(link);
    }
    let (id, context_id): (Uuid, Option<Uuid>) = sqlx::query_as(
        "INSERT INTO chat_places (id, tenant_id, user_id, link_id, group_id, topic, title)
         VALUES ($1, $2, $3, $4, $5, $6, CASE WHEN $7 = '' THEN $8 ELSE $7 END)
         ON CONFLICT (link_id, group_id, topic) DO UPDATE
            SET last_used_at = now(),
                title = CASE WHEN $7 = '' THEN chat_places.title ELSE $7 END
         RETURNING id, context_id",
    )
    .bind(Uuid::now_v7())
    .bind(link.tenant_id)
    .bind(link.user_id)
    .bind(link.id)
    .bind(group.map(|g| g.id))
    .bind(topic.map(|t| &t.id))
    .bind(short(topic.and_then(|t| t.title.as_deref()).unwrap_or_default()))
    .bind(topic.map(|_| beginning(said)).unwrap_or_default())
    .fetch_one(db.system())
    .await
    .map_err(db_err)?;
    Ok(Link {
        external_id: group.map_or(link.external_id, |g| g.external_id.clone()),
        place: Some(Place {
            id,
            in_group: group.is_some(),
            topic: topic.map(|t| t.id.clone()),
            context_id,
            space_id: group.and_then(|g| g.space_id),
        }),
        ..link
    })
}

/// A link by id, at one of its places (system path): the private chat when that place is gone.
pub async fn by_id(db: &Db, link: Uuid, place: Option<Uuid>) -> Result<Option<Link>, Error> {
    let Some(found) = links::by_id(db, link).await? else {
        return Ok(None);
    };
    type Row = (Uuid, Option<String>, Option<Uuid>, Option<String>, Option<Uuid>);
    let at: Option<Row> = match place {
        Some(place) => sqlx::query_as(
            "SELECT p.id, p.topic, p.context_id, g.external_id, g.space_id
             FROM chat_places p LEFT JOIN chat_groups g ON g.id = p.group_id WHERE p.id = $1 AND p.link_id = $2",
        )
        .bind(place)
        .bind(link)
        .fetch_optional(db.system())
        .await
        .map_err(db_err)?,
        None => None,
    };
    Ok(Some(match at {
        Some((id, topic, context_id, group, space_id)) => Link {
            place: Some(Place {
                id,
                in_group: group.is_some(),
                topic,
                context_id,
                space_id,
            }),
            external_id: group.unwrap_or(found.external_id),
            ..found
        },
        None => found,
    }))
}

/// The caller's groups.
pub async fn groups(tx: &mut Tx) -> Result<Vec<Group>, Error> {
    let rows: Vec<GroupRow> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {GROUP} FROM chat_groups ORDER BY channel, lower(title), id"
    )))
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)?;
    Ok(rows.into_iter().filter_map(group).collect())
}

/// One of the caller's groups.
pub async fn group_of(tx: &mut Tx, id: Uuid) -> Result<Group, Error> {
    let row: Option<GroupRow> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {GROUP} FROM chat_groups WHERE id = $1"
    )))
    .bind(id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(db_err)?;
    row.and_then(group).ok_or_else(Error::not_found)
}

/// A place the caller wrote in, as the app lists it.
#[derive(Debug, Clone, Serialize, sqlx::FromRow)]
pub struct Listed {
    pub id: Uuid,
    pub link_id: Uuid,
    pub group_id: Option<Uuid>,
    pub topic: Option<String>,
    pub title: String,
    pub context_id: Option<Uuid>,
    pub last_used_at: OffsetDateTime,
}

/// At most this many places are listed, the last used first.
const LISTED: i64 = 200;

pub async fn places(tx: &mut Tx) -> Result<Vec<Listed>, Error> {
    sqlx::query_as(
        "SELECT id, link_id, group_id, topic, title, context_id, last_used_at FROM chat_places
         ORDER BY last_used_at DESC LIMIT $1",
    )
    .bind(LISTED)
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)
}

/// What the caller is answered in one of their groups.
pub async fn set_group(tx: &mut Tx, id: Uuid, every_message: bool) -> Result<Group, Error> {
    let row: Option<GroupRow> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "UPDATE chat_groups SET every_message = $2 AND space_id IS NULL WHERE id = $1 RETURNING {GROUP}"
    )))
    .bind(id)
    .bind(every_message)
    .fetch_optional(&mut **tx)
    .await
    .map_err(db_err)?;
    row.and_then(group).ok_or_else(Error::not_found)
}

/// Ties one of the caller's groups to a shared space they manage, or unties it (`None`). Everybody in the group reads
/// what is answered there: those who manage the space decide that its content may be.
pub async fn set_space(tx: &mut Tx, scope: Scope, id: Uuid, space: Option<Uuid>) -> Result<Group, Error> {
    if let Some(space) = space {
        let manages: bool = sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM workspaces WHERE id = $1 AND kind <> 'personal'
                              AND app_workspace_role(id) IN ('owner', 'admin'))",
        )
        .bind(space)
        .fetch_one(&mut **tx)
        .await
        .map_err(db_err)?;
        if !manages {
            return Err(Error::field("space_id", "manager_only"));
        }
    }
    let row: Option<GroupRow> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "UPDATE chat_groups SET space_id = $2, every_message = every_message AND $2::uuid IS NULL
         WHERE id = $1 RETURNING {GROUP}"
    )))
    .bind(id)
    .bind(space)
    .fetch_optional(&mut **tx)
    .await
    .map_err(db_err)?;
    let changed = row.and_then(group).ok_or_else(Error::not_found)?;
    let action = match space {
        Some(_) => "chat.group_tied",
        None => "chat.group_untied",
    };
    audit(tx, entry(scope, action, &changed)).await?;
    Ok(changed)
}

/// Whether both the person who writes in a group and the one who connected it are in the space it is tied to
/// (system path).
pub async fn both_in(db: &Db, space: Uuid, writer: Uuid, owner: Uuid) -> Result<bool, Error> {
    sqlx::query_scalar(
        "SELECT NOT EXISTS (SELECT 1 FROM unnest(ARRAY[$2, $3]::uuid[]) p(id)
                             WHERE NOT EXISTS (SELECT 1 FROM memberships m
                                                WHERE m.workspace_id = $1 AND m.user_id = p.id))",
    )
    .bind(space)
    .bind(writer)
    .bind(owner)
    .fetch_one(db.system())
    .await
    .map_err(db_err)
}

/// Disconnects one of the caller's groups: nothing is answered there any more. What was said stays in the app.
pub async fn remove_group(tx: &mut Tx, scope: Scope, id: Uuid) -> Result<Group, Error> {
    let row: Option<GroupRow> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "DELETE FROM chat_groups WHERE id = $1 RETURNING {GROUP}"
    )))
    .bind(id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(db_err)?;
    let gone = row.and_then(group).ok_or_else(Error::not_found)?;
    audit(tx, entry(scope, "chat.group_disconnected", &gone)).await?;
    Ok(gone)
}

/// The subject of the memory everything written in a place is filed under; `None` lets the assistant decide.
pub async fn set_subject(tx: &mut Tx, id: Uuid, context_id: Option<Uuid>) -> Result<(), Error> {
    if let Some(context) = context_id {
        // Read with the rights of the caller: a subject they do not see is not found.
        let there: bool = sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM contexts WHERE id = $1)")
            .bind(context)
            .fetch_one(&mut **tx)
            .await
            .map_err(db_err)?;
        if !there {
            return Err(Error::field("context_id", "not_found"));
        }
    }
    let changed = sqlx::query("UPDATE chat_places SET context_id = $2 WHERE id = $1")
        .bind(id)
        .bind(context_id)
        .execute(&mut **tx)
        .await
        .map_err(db_err)?
        .rows_affected();
    if changed == 0 {
        return Err(Error::not_found());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{beginning, unnamed};

    #[test]
    fn a_topic_without_a_name_is_known_by_how_it_began() {
        assert_eq!(beginning("  The trip to Rome\nin May"), "The trip to Rome");
        assert_eq!(beginning(""), "");
        let long = beginning(&"é".repeat(80));
        assert_eq!((long.chars().count(), long.ends_with('…')), (61, true));
    }

    #[test]
    fn the_name_of_the_assistant_is_taken_out_and_no_other() {
        for (said, kept, named) in [
            ("@Nova, what now?", "what now?", true),
            ("what now @nova", "what now", true),
            ("ask @nova about it", "ask about it", true),
            ("<@42> !here", "!here", true),
            ("@nova_2 and @nova", "@nova_2 and", true),
            ("@nova-bot", "@nova-bot", false),
            ("très bien, @nova : ça va ?", "très bien, ça va ?", true),
            ("nothing", "nothing", false),
        ] {
            assert_eq!(
                unnamed(said, &["@nova", "<@42>"]),
                (kept.to_owned(), named),
                "{said}"
            );
        }
    }
}
