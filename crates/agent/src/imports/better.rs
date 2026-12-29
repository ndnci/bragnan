//! What Bragnan could do itself instead of what the old assistant used (ADR-0239): its own calendar instead of a calendar service,
//! its tables instead of a base elsewhere. The assistant proposes, from what it saw in the import; the person ticks; the
//! assistant does what was ticked once the import is done, and says of each what became of it.

use bragnan_core::error::{Error, ErrorKind};
use bragnan_db::{Tx, db_err, sqlx};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::reach::Data;

/// Proposals of one import, at most: more would not be read.
pub const MAX: usize = 12;
/// Characters of a title, and of what it takes the place of.
pub const MAX_TITLE: usize = 80;
/// Characters of the explanation.
pub const MAX_WHAT: usize = 600;
/// Characters of what to know first, and of what became of it.
pub const MAX_NOTE: usize = 400;

/// A part of Bragnan that can take the place of something else. The screens have its name and its picture.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
#[schema(as = AgentImportBetterPlace)]
pub enum Place {
    Calendar,
    Contacts,
    Mail,
    Tables,
    Notes,
    Tasks,
    Goals,
    Automations,
    Files,
    Vault,
    WebSearch,
    Browser,
    Memory,
    Voice,
    Apis,
    Workshop,
    Github,
    Computers,
    Apps,
    Creation,
}

impl Place {
    pub const ALL: [Self; 20] = [
        Self::Calendar,
        Self::Contacts,
        Self::Mail,
        Self::Tables,
        Self::Notes,
        Self::Tasks,
        Self::Goals,
        Self::Automations,
        Self::Files,
        Self::Vault,
        Self::WebSearch,
        Self::Browser,
        Self::Memory,
        Self::Voice,
        Self::Apis,
        Self::Workshop,
        Self::Github,
        Self::Computers,
        Self::Apps,
        Self::Creation,
    ];

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Calendar => "calendar",
            Self::Contacts => "contacts",
            Self::Mail => "mail",
            Self::Tables => "tables",
            Self::Notes => "notes",
            Self::Tasks => "tasks",
            Self::Goals => "goals",
            Self::Automations => "automations",
            Self::Files => "files",
            Self::Vault => "vault",
            Self::WebSearch => "web_search",
            Self::Browser => "browser",
            Self::Memory => "memory",
            Self::Voice => "voice",
            Self::Apis => "apis",
            Self::Workshop => "workshop",
            Self::Github => "github",
            Self::Computers => "computers",
            Self::Apps => "apps",
            Self::Creation => "creation",
        }
    }

    /// What it does here, for the model: only what is true of it, so that nothing is promised that it cannot do.
    pub const fn does(self) -> &'static str {
        match self {
            Self::Calendar => {
                "a calendar of its own, with views, repeated events and reminders; it also connects Google, Outlook, CalDAV and ICS \
                 calendars, which stay where they are"
            }
            Self::Contacts => {
                "reads the address books people connect (Google, Outlook, CardDAV, a vCard file), without changing them"
            }
            Self::Mail => {
                "reads, drafts and sends with the mailboxes people connect, and can have addresses of its own on a domain"
            }
            Self::Tables => {
                "lists with typed columns, views, sorting and filters, filled by people, by the assistant and by automations: what a \
                 Notion database, an Airtable base or a sheet is used for"
            }
            Self::Notes => "Markdown files in Files, linked with [[names]], with comments and shared spaces",
            Self::Tasks => {
                "tasks and projects with dates, priorities and who takes them, on a board, a list or a calendar, and reminders"
            }
            Self::Goals => {
                "goals the assistant works towards by itself, step by step, until they are reached"
            }
            Self::Automations => {
                "work at a rhythm or on an event: a request to the assistant, or a small program that runs without a model and costs nothing"
            }
            Self::Files => {
                "folders, versions, sharing and a trash on this server, searched by what files say"
            }
            Self::Vault => {
                "passwords and keys, encrypted: used by the assistant without ever being shown to it"
            }
            Self::WebSearch => {
                "searches the web with the service set up for this instance, which can run on this server without a key"
            }
            Self::Browser => {
                "opens and uses web pages in a browser of its own, and hands it over to the person to sign in"
            }
            Self::Memory => {
                "remembers facts, preferences and people, says where each came from, and lets the person change them"
            }
            Self::Voice => "listens and speaks, on this server when its speech part is installed",
            Self::Apis => {
                "connects web APIs and MCP servers, with their keys in the vault and what may be read or written decided for each"
            }
            Self::Workshop => {
                "a Linux space of each person where the assistant installs programs, keeps files and runs long work"
            }
            Self::Github => {
                "reads repositories, writes commits and opens pull requests with a connected account"
            }
            Self::Computers => {
                "files, commands and screen of the person's own computers, once Bragnan is installed on them"
            }
            Self::Apps => "small apps with their own page and data, made by the assistant from a description",
            Self::Creation => "images, videos, music and speech with the models set up for this instance",
        }
    }
}

/// What to know before ticking one.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[schema(as = AgentImportBetterNote)]
pub struct Note {
    /// Something may be lost, cost money, or need the person: shown as a warning. Otherwise it is good to know.
    pub warning: bool,
    pub text: String,
}

/// Where one is.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
#[schema(as = AgentImportBetterState)]
pub enum State {
    /// Waits for the person to tick it, or was left unticked.
    #[default]
    Proposed,
    /// Ticked: the assistant does it once the import is done.
    Chosen,
    Done,
    /// Ticked, and it could not be done as it was said: `outcome` says why, or what is left.
    NotDone,
}

/// One card: something Bragnan would do itself.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[schema(as = AgentImportBetter)]
pub struct Proposal {
    /// Its name in this import.
    pub id: String,
    pub place: Place,
    pub title: String,
    /// What the old assistant used, as people know it: `Google Calendar`.
    pub instead_of: String,
    /// What it changes for them, and what the assistant will do.
    pub what: String,
    #[serde(default)]
    pub note: Option<Note>,
    /// Whether the assistant would do it: ticked at first.
    pub advised: bool,
    /// The outside service that holds its data, and whether they can come (ADR-0243).
    #[serde(default)]
    pub data: Option<Data>,
    #[serde(default)]
    pub state: State,
    /// What became of it, in a sentence.
    #[serde(default)]
    pub outcome: Option<String>,
}

/// One as the model writes it.
#[derive(Debug, Clone, Deserialize)]
pub struct Written {
    pub place: Place,
    pub title: String,
    pub instead_of: String,
    pub what: String,
    #[serde(default)]
    pub note: Option<Note>,
    #[serde(default)]
    pub advised: bool,
    /// The id of the ready-made service that holds its data.
    #[serde(default)]
    pub service: Option<String>,
}

fn cut(text: &str, most: usize) -> String {
    text.trim().chars().take(most).collect()
}

/// What the person is shown of what was written: cut to its size, without the empty ones and those said twice.
fn shown(written: Vec<Written>, kept: &[Proposal], reached: &[Data]) -> Vec<Proposal> {
    let same = |a: &str, b: &str| a.to_lowercase() == b.to_lowercase();
    let mut out: Vec<Proposal> = kept.to_vec();
    for w in written {
        let (title, what, instead_of) = (
            cut(&w.title, MAX_TITLE),
            cut(&w.what, MAX_WHAT),
            cut(&w.instead_of, MAX_TITLE),
        );
        let known = out
            .iter()
            .any(|p| p.place == w.place && same(&p.instead_of, &instead_of));
        if title.is_empty() || what.is_empty() || instead_of.is_empty() || known || out.len() >= MAX {
            continue;
        }
        let place = w.place.as_str();
        let id = (1..)
            .map(|n| format!("{place}_{n}"))
            .find(|id| out.iter().all(|p| p.id != *id))
            .unwrap_or_default();
        out.push(Proposal {
            id,
            place: w.place,
            title,
            instead_of,
            what,
            note: w
                .note
                .map(|n| Note {
                    warning: n.warning,
                    text: cut(&n.text, MAX_NOTE),
                })
                .filter(|n| !n.text.is_empty()),
            advised: w.advised,
            data: w
                .service
                .and_then(|s| reached.iter().find(|d| d.service == s).cloned()),
            state: State::Proposed,
            outcome: None,
        });
    }
    out
}

/// Those of an import, locked until the end of the transaction.
async fn of(tx: &mut Tx, import: Uuid) -> Result<Vec<Proposal>, Error> {
    let found: serde_json::Value =
        sqlx::query_scalar("SELECT proposals FROM agent_imports WHERE id = $1 FOR UPDATE")
            .bind(import)
            .fetch_optional(&mut **tx)
            .await
            .map_err(db_err)?
            .ok_or_else(Error::not_found)?;
    serde_json::from_value(found).map_err(Error::internal)
}

async fn write(tx: &mut Tx, import: Uuid, proposals: &[Proposal]) -> Result<(), Error> {
    sqlx::query("UPDATE agent_imports SET proposals = $2 WHERE id = $1")
        .bind(import)
        .bind(serde_json::to_value(proposals).map_err(Error::internal)?)
        .execute(&mut **tx)
        .await
        .map(|_| ())
        .map_err(db_err)
}

/// Replaces what was proposed and that nobody ticked. What was ticked stays, with what became of it.
pub async fn propose(
    tx: &mut Tx,
    import: Uuid,
    written: Vec<Written>,
    reached: &[Data],
) -> Result<Vec<Proposal>, Error> {
    let kept: Vec<Proposal> = of(tx, import)
        .await?
        .into_iter()
        .filter(|p| p.state != State::Proposed)
        .collect();
    let all = shown(written, &kept, reached);
    write(tx, import, &all).await?;
    Ok(all)
}

/// The person ticked these. Before the import starts, the others are no longer chosen; afterwards, these are added. Gives
/// back what they were.
pub async fn choose(tx: &mut Tx, import: Uuid, ids: &[String], only: bool) -> Result<Vec<Proposal>, Error> {
    let mut all = of(tx, import).await?;
    let was = all.clone();
    if ids.iter().any(|id| all.iter().all(|p| p.id != *id)) {
        return Err(Error::field("proposals", "invalid"));
    }
    for p in &mut all {
        match (ids.contains(&p.id), p.state) {
            // One that could not be done is asked again.
            (true, State::Proposed | State::NotDone) => (p.state, p.outcome) = (State::Chosen, None),
            (false, State::Chosen) if only => p.state = State::Proposed,
            _ => {}
        }
    }
    write(tx, import, &all).await?;
    Ok(was)
}

/// What [`choose`] had changed, when nothing could be asked in the end.
pub async fn put_back(tx: &mut Tx, import: Uuid, was: &[Proposal]) -> Result<(), Error> {
    write(tx, import, was).await
}

/// What became of one that was ticked.
pub async fn finished(
    tx: &mut Tx,
    import: Uuid,
    id: &str,
    done: bool,
    words: &str,
) -> Result<Proposal, Error> {
    let mut all = of(tx, import).await?;
    let Some(p) = all.iter_mut().find(|p| p.id == id && p.state != State::Proposed) else {
        return Err(Error::new(
            ErrorKind::NotFound,
            "The user ticked nothing of that id.",
        ));
    };
    p.state = if done { State::Done } else { State::NotDone };
    p.outcome = Some(cut(words, MAX_NOTE)).filter(|w| !w.is_empty());
    let out = p.clone();
    write(tx, import, &all).await?;
    Ok(out)
}

/// The data of a card is copied (ADR-0243): the card is done, unless something else of it is still being copied.
pub async fn copied(tx: &mut Tx, copy: Uuid) -> Result<(), Error> {
    let of_card: Option<(Uuid, String)> = sqlx::query_as(
        "SELECT c.import_id, c.card FROM data_copies c WHERE c.id = $1 AND c.import_id IS NOT NULL AND c.card IS NOT NULL
           AND NOT EXISTS (SELECT 1 FROM data_copies o WHERE o.import_id = c.import_id AND o.card = c.card
                           AND o.id <> c.id AND o.status IN ('running', 'stuck'))",
    )
    .bind(copy)
    .fetch_optional(&mut **tx)
    .await
    .map_err(db_err)?;
    let Some((import, card)) = of_card else {
        return Ok(());
    };
    let mut all = of(tx, import).await?;
    let Some(p) = all
        .iter_mut()
        .find(|p| p.id == card && matches!(p.state, State::Chosen | State::NotDone))
    else {
        return Ok(());
    };
    (p.state, p.outcome) = (State::Done, None);
    write(tx, import, &all).await
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    fn written(place: Place, instead_of: &str) -> Written {
        Written {
            place,
            title: "Your calendar in Bragnan".into(),
            instead_of: instead_of.into(),
            what: "Your events come here.".into(),
            note: Some(Note {
                warning: false,
                text: "  ".into(),
            }),
            advised: true,
            service: None,
        }
    }

    #[test]
    fn each_place_has_its_name_and_says_what_it_does() {
        for place in Place::ALL {
            assert_eq!(serde_json::to_value(place).unwrap(), place.as_str());
            assert!(!place.does().is_empty());
        }
    }

    #[test]
    fn what_is_shown_is_short_and_said_once() {
        let mut long = written(Place::Tables, "Notion");
        long.what = "a".repeat(MAX_WHAT + 50);
        let mut empty = written(Place::Mail, "Gmail");
        empty.title = " ".into();
        let first = shown(
            vec![
                written(Place::Calendar, "Google Calendar"),
                written(Place::Calendar, "google calendar"),
                written(Place::Calendar, "Outlook"),
                long,
                empty,
            ],
            &[],
            &[],
        );
        let ids: Vec<_> = first.iter().map(|p| p.id.as_str()).collect();
        assert_eq!(ids, ["calendar_1", "calendar_2", "tables_1"]);
        assert_eq!(first[2].what.chars().count(), MAX_WHAT);
        assert!(
            first
                .iter()
                .all(|p| p.note.is_none() && p.state == State::Proposed)
        );

        let many = (0..MAX + 3)
            .map(|n| written(Place::Apis, &format!("Service {n}")))
            .collect();
        let all = shown(many, &first[..1], &[]);
        assert_eq!((all.len(), all[0].id.as_str()), (MAX, "calendar_1"));
    }
}
