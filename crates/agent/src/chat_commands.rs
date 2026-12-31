//! Commands in the chat apps (ADR-0183): what a person can ask with one word, `/tasks` or `tasks`.
//!
//! Bragnan answers them by itself, from the database, with the rights of the person: no model, no cost,
//! at once. [`ALL`] is the one list of them. [`menus`] gives it to the chat apps that show such a list
//! beside their message box (Telegram's menu), and `/help` writes it in the others. What is about a conversation
//! (`/new`, `/stop`, `/retry`) is about the one of the topic or group where it was sent (ADR-0186).

use bragnan_channels::links::Link;
use bragnan_channels::places::{self, Group};
use bragnan_channels::{Button, Channel, Clients, MenuCommand, Outgoing};
use bragnan_core::error::{Error, ErrorKind};
use bragnan_db::{Db, Tx, db_err, sqlx};
use bragnan_notify::text::{CommandTexts, fill, texts};
use bragnan_tasks::{Actor, Fields, Filter, Status};
use jiff::Timestamp;
use jiff::civil::Date;
use jiff::tz::TimeZone;
use sha2::{Digest, Sha256};
use time::OffsetDateTime;
use uuid::Uuid;

use crate::model_choice::{self, Choosable};
use crate::protocol::RunStatus;
use crate::runs;

/// Prefix of the data of a model to press: `m:<its mark>`, or `m:` for Bragnan's own choice.
pub const MODEL: &str = "m:";
/// Prefix of the data of a task to tick: `t:<task id>`.
pub const TASK: &str = "t:";

/// How many lines a list has in a chat; the rest is in the app.
const LINES: usize = 10;
/// How many tasks have a button: with one more, WhatsApp shows none of them.
const TICKS: usize = 8;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Command {
    New,
    Stop,
    Status,
    Retry,
    Tasks,
    Agenda,
    Inbox,
    Model,
    Automations,
    Usage,
    App,
    /// Connects a group, and says what is answered there.
    Here,
    Help,
    Unlink,
}

/// Every command, in the order it is shown.
pub const ALL: &[Command] = &[
    Command::New,
    Command::Stop,
    Command::Status,
    Command::Retry,
    Command::Tasks,
    Command::Agenda,
    Command::Inbox,
    Command::Model,
    Command::Automations,
    Command::Usage,
    Command::App,
    Command::Here,
    Command::Help,
    Command::Unlink,
];

/// What is answered in a group tied to a shared space, whoever of its members writes it.
const IN_SPACE: &[Command] = &[
    Command::New,
    Command::Stop,
    Command::Retry,
    Command::Here,
    Command::Help,
];

impl Command {
    /// What is written after the slash: the same in every language, as chat apps only take these letters.
    pub fn name(self) -> &'static str {
        match self {
            Command::New => "new",
            Command::Stop => "stop",
            Command::Status => "status",
            Command::Retry => "retry",
            Command::Tasks => "tasks",
            Command::Agenda => "agenda",
            Command::Inbox => "inbox",
            Command::Model => "model",
            Command::Automations => "automations",
            Command::Usage => "usage",
            Command::App => "app",
            Command::Here => "here",
            Command::Help => "help",
            Command::Unlink => "unlink",
        }
    }

    pub fn emoji(self) -> &'static str {
        match self {
            Command::New => "✨",
            Command::Stop => "⏹️",
            Command::Status => "⏳",
            Command::Retry => "🔁",
            Command::Tasks => "✅",
            Command::Agenda => "📅",
            Command::Inbox => "🔔",
            Command::Model => "🧠",
            Command::Automations => "⚙️",
            Command::Usage => "💰",
            Command::App => "🌐",
            Command::Here => "💬",
            Command::Help => "❓",
            Command::Unlink => "🔌",
        }
    }

    pub fn title(self, w: &CommandTexts) -> &'static str {
        match self {
            Command::New => w.new,
            Command::Stop => w.stop,
            Command::Status => w.status,
            Command::Retry => w.retry,
            Command::Tasks => w.tasks,
            Command::Agenda => w.agenda,
            Command::Inbox => w.inbox,
            Command::Model => w.model,
            Command::Automations => w.automations,
            Command::Usage => w.usage,
            Command::App => w.app,
            Command::Here => w.here,
            Command::Help => w.help,
            Command::Unlink => w.unlink,
        }
    }

    fn named(word: &str) -> Option<Self> {
        ALL.iter().copied().find(|c| word.eq_ignore_ascii_case(c.name()))
    }
}

/// What a message asks for.
#[derive(Debug, PartialEq, Eq)]
pub enum Asked<'a> {
    /// A command, and what was written after it.
    Command(Command, &'a str),
    /// `/something` that is no command: said, not sent to the assistant.
    Unknown,
    /// Words for the assistant.
    Words,
}

/// Reads a message. With a slash or an exclamation mark (where the app keeps the slash for itself), a command
/// may be followed by words; alone, its name is enough. `/tasks@the_bot` is Telegram's own way to write it.
pub fn read(text: &str) -> Asked<'_> {
    let t = text.trim();
    let Some(rest) = t.strip_prefix(['/', '!']) else {
        return Command::named(t).map_or(Asked::Words, |c| Asked::Command(c, ""));
    };
    let (word, after) = rest.split_once(char::is_whitespace).unwrap_or((rest, ""));
    let word = word.split_once('@').map_or(word, |(w, _)| w);
    match Command::named(word) {
        Some(c) => Asked::Command(c, after.trim()),
        None if t.starts_with('/')
            && after.is_empty()
            && !word.is_empty()
            && word.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_') =>
        {
            Asked::Unknown
        }
        None => Asked::Words,
    }
}

/// Whether a message begins with the sign of a command: in a group, a single word is not one.
pub fn is_marked(text: &str) -> bool {
    text.trim_start().starts_with(['/', '!'])
}

/// What was written after the first word.
pub fn after(text: &str) -> &str {
    text.trim()
        .split_once(char::is_whitespace)
        .map_or("", |(_, a)| a.trim())
}

/// The list for the menu of a chat app, in one language.
pub fn menu(locale: &str) -> Vec<MenuCommand> {
    let w = &texts(locale).chat.commands;
    ALL.iter()
        .map(|c| MenuCommand {
            name: c.name(),
            emoji: c.emoji(),
            title: c.title(w),
            words: matches!(c, Command::New | Command::Model | Command::Here),
            in_groups: matches!(c, Command::Here),
        })
        .collect()
}

/// Every language's menu, `first` at the top: an app shows it in a language it does not have.
pub fn menus(first: &str) -> Vec<(&'static str, Vec<MenuCommand>)> {
    let mut all: Vec<_> = bragnan_core::locale::codes().collect();
    all.sort_by_key(|l| *l != first);
    all.into_iter().map(|l| (l, menu(l))).collect()
}

/// The language most people of this instance use: the one of the apps' menus that have only one.
pub async fn main_language(db: &Db) -> Result<String, Error> {
    let most: Option<String> =
        sqlx::query_scalar("SELECT locale FROM users GROUP BY locale ORDER BY count(*) DESC, locale LIMIT 1")
            .fetch_optional(db.system())
            .await
            .map_err(db_err)?;
    Ok(most.unwrap_or_else(|| "en".into()))
}

/// How a command is written in a chat app: `/help`, or `help` where the app keeps the slash for itself.
pub fn written(channel: Channel, c: Command) -> String {
    format!("{}{}", channel.about().slash, c.name())
}

/// [`written`] in a group, where a single word is for everybody: `!help` where the app keeps the slash for itself.
pub fn written_in_group(channel: Channel, c: Command) -> String {
    let slash = channel.about().slash;
    format!("{}{}", if slash.is_empty() { "!" } else { slash }, c.name())
}

/// Connects the group a linked person wrote in, or changes what they are answered there (`after`: `all`, `mention`, or
/// nothing), and says it. `link` writes to that group.
pub async fn connect(
    db: &Db,
    clients: &Clients,
    link: &Link,
    group: Option<&Group>,
    title: &str,
    after: &str,
) -> Result<Outgoing, Error> {
    let mut tx = db.scoped(link.scope()).await?;
    let who = person(&mut tx).await?;
    tx.commit().await.map_err(db_err)?;
    let w = who.words();
    let facts = match clients.get(link.channel) {
        Some(app) => app.group(&link.external_id).await,
        None => bragnan_channels::GroupFacts::default(),
    };
    let every = match (after.to_ascii_lowercase().as_str(), group) {
        ("all", _) => true,
        ("mention", _) => false,
        (_, Some(g)) => g.every_message,
        // Alone with the assistant, everything is for it.
        (_, None) => facts.members.is_some_and(|m| m <= 2),
    };
    let title = match &facts.title {
        Some(given) if title.is_empty() => given,
        _ => title,
    };
    match places::connect(db, link, &link.external_id, title, every).await {
        // Only what mentions the assistant, about that space: nothing else to choose from here.
        Ok(g) if g.space_id.is_some() => return about_space(db, link, g.space_id).await,
        Ok(_) => {}
        Err(e) if e.kind == ErrorKind::Conflict => return Ok(Outgoing::text(w.group_taken)),
        Err(e) => return Err(e),
    }
    let here = written_in_group(link.channel, Command::Here);
    let (all, mention) = (format!("{here} all"), format!("{here} mention"));
    let mut said = vec![
        if every { w.group_all } else { w.group_mention }.to_owned(),
        w.group_note.to_owned(),
    ];
    if !link.channel.about().topics.is_empty() {
        said.push(w.group_topics.to_owned());
    }
    said.push(if every {
        fill(w.group_less, &[("mention", &mention)])
    } else {
        fill(w.group_more, &[("all", &all)])
    });
    if every && facts.hears_all == Some(false) {
        said.push(
            if link.channel == Channel::DISCORD {
                w.group_deaf_discord
            } else {
                w.group_deaf
            }
            .to_owned(),
        );
    }
    Ok(Outgoing::text(said.join("\n\n")))
}

/// Whether a command is answered in a group. In one tied to a shared space, everybody of that space may use those that are
/// about the conversation; the others are about the things of whoever writes, and only who connected it takes it away.
pub fn suits(command: Command, group: &Group, link: &Link) -> bool {
    match command {
        _ if group.space_id.is_none() => true,
        Command::Unlink => group.user_id == link.user_id,
        c => IN_SPACE.contains(&c),
    }
}

/// What `/here` answers to a member of the space a group is tied to.
pub async fn about_space(db: &Db, link: &Link, space: Option<Uuid>) -> Result<Outgoing, Error> {
    let mut tx = db.scoped(link.scope()).await?;
    let who = person(&mut tx).await?;
    let name = space_name(&mut tx, space).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(Outgoing::text(fill(who.words().group_space, &[("space", &name)])))
}

async fn space_name(tx: &mut Tx, space: Option<Uuid>) -> Result<String, Error> {
    let name: Option<String> = sqlx::query_scalar("SELECT name FROM workspaces WHERE id = $1")
        .bind(space)
        .fetch_optional(&mut **tx)
        .await
        .map_err(db_err)?;
    Ok(name.unwrap_or_default())
}

/// Who asks, and how to write to them.
struct Person {
    locale: String,
    zone: TimeZone,
}

async fn person(tx: &mut Tx) -> Result<Person, Error> {
    let (locale, zone): (String, String) =
        sqlx::query_as("SELECT locale, timezone FROM users WHERE id = app_user()")
            .fetch_one(&mut **tx)
            .await
            .map_err(db_err)?;
    Ok(Person {
        locale,
        zone: TimeZone::get(&zone).unwrap_or(TimeZone::UTC),
    })
}

impl Person {
    fn words(&self) -> &'static CommandTexts {
        &texts(&self.locale).chat.commands
    }

    fn at(&self, t: OffsetDateTime) -> jiff::ZonedDateTime {
        Timestamp::from_second(t.unix_timestamp())
            .unwrap_or_default()
            .to_zoned_datetime(self.zone.clone())
    }

    fn today(&self) -> Date {
        Timestamp::now().to_zoned_datetime(self.zone.clone()).date()
    }

    /// Midnight at the start of `day`.
    fn start(&self, day: Date) -> Result<OffsetDateTime, Error> {
        let at = day
            .to_zoned_datetime(self.zone.clone())
            .map_err(Error::internal)?;
        OffsetDateTime::from_unix_timestamp(at.timestamp().as_second()).map_err(Error::internal)
    }

    fn tomorrow(&self) -> Result<Date, Error> {
        self.today().tomorrow().map_err(Error::internal)
    }

    /// `18:30` today, `2026-12-28 18:30` another day.
    fn moment(&self, t: OffsetDateTime) -> String {
        let at = self.at(t);
        let hour = at.strftime("%H:%M");
        if at.date() == self.today() {
            hour.to_string()
        } else {
            format!("{} {hour}", at.date())
        }
    }
}

/// People's own words inside Markdown: nothing in them makes a link or a title.
fn plain(text: &str) -> String {
    let one: String = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let cut: String = one.chars().take(120).collect();
    let mut out = String::with_capacity(cut.len());
    for c in cut.chars() {
        if matches!(
            c,
            '\\' | '`' | '*' | '_' | '[' | ']' | '<' | '>' | '#' | '~' | '|'
        ) {
            out.push('\\');
        }
        out.push(c);
    }
    if cut.len() < one.len() {
        out.push('…');
    }
    out
}

fn bullets(title: &str, lines: impl IntoIterator<Item = String>) -> String {
    let mut out = format!("**{title}**\n");
    for l in lines {
        out.push_str("\n- ");
        out.push_str(&l);
    }
    out
}

/// What to do once a command was read: say something, or go on with words for the assistant.
pub enum Done {
    Say(Outgoing),
    /// Nothing to say: the answer comes by another way.
    Quiet,
    /// The chat has a new conversation, and these words start it.
    Start(String),
    Unlink,
}

/// Answers a command of a linked chat.
pub async fn answer(
    db: &Db,
    clients: &Clients,
    link: &Link,
    command: Command,
    after: &str,
) -> Result<Done, Error> {
    match command {
        Command::New => new(db, link, after).await,
        Command::Stop => stop(db, link).await,
        Command::Retry => retry(db, link).await,
        Command::Unlink => Ok(Done::Unlink),
        // Where it was sent decides: the caller answers it.
        Command::Here => Ok(Done::Quiet),
        Command::Help => {
            let mut tx = db.scoped(link.scope()).await?;
            let who = person(&mut tx).await?;
            tx.commit().await.map_err(db_err)?;
            let place = link.place.as_ref();
            let in_group = place.is_some_and(|p| p.in_group);
            let shown = match place.and_then(|p| p.space_id) {
                Some(_) => IN_SPACE,
                None => ALL,
            };
            Ok(Done::Say(help(link.channel, in_group, shown, who.words())))
        }
        Command::App => {
            let mut tx = db.scoped(link.scope()).await?;
            let who = person(&mut tx).await?;
            tx.commit().await.map_err(db_err)?;
            Ok(Done::Say(Outgoing::text(fill(
                who.words().open,
                &[("url", clients.site())],
            ))))
        }
        // What only reads: one transaction, with the rights of the person.
        _ => {
            let mut tx = db.scoped(link.scope()).await?;
            let who = person(&mut tx).await?;
            let out = match command {
                Command::Status => status(&mut tx, &who).await?,
                Command::Tasks => tasks(&mut tx, &who).await?,
                Command::Agenda => agenda(&mut tx, &who).await?,
                Command::Inbox => inbox(&mut tx, &who).await?,
                Command::Automations => automations(&mut tx, &who).await?,
                Command::Usage => usage(&mut tx, &who, link).await?,
                _ => models(&mut tx, &who, link, after).await?,
            };
            tx.commit().await.map_err(db_err)?;
            Ok(Done::Say(out))
        }
    }
}

/// The list of the commands, for the apps without a menu.
pub fn help(channel: Channel, in_group: bool, shown: &[Command], w: &CommandTexts) -> Outgoing {
    let write = if in_group { written_in_group } else { written };
    let lines = shown
        .iter()
        .filter(|c| in_group || **c != Command::Here)
        .map(|c| format!("{} {} · {}", c.emoji(), write(channel, *c), c.title(w)));
    // As it is, without Markdown: a command is then pressed as such where the app makes links of them.
    let mut out = format!("{}\n", w.can);
    for l in lines {
        out.push('\n');
        out.push_str(&l);
    }
    out.push_str("\n\n");
    out.push_str(w.else_words);
    Outgoing::text(out)
}

/// `/something` that Bragnan does not know.
pub fn unknown(channel: Channel, w: &CommandTexts) -> Outgoing {
    Outgoing::text(fill(w.unknown, &[("help", &written(channel, Command::Help))]))
}

async fn new(db: &Db, link: &Link, after: &str) -> Result<Done, Error> {
    let mut tx = db.scoped(link.scope()).await?;
    let who = person(&mut tx).await?;
    let (fresh, id) = match link.place_id() {
        Some(place) => ("UPDATE chat_places SET fresh_from = now() WHERE id = $1", place),
        None => ("UPDATE chat_links SET fresh_from = now() WHERE id = $1", link.id),
    };
    sqlx::query(fresh)
        .bind(id)
        .execute(&mut *tx)
        .await
        .map_err(db_err)?;
    tx.commit().await.map_err(db_err)?;
    Ok(if after.is_empty() {
        Done::Say(Outgoing::text(who.words().fresh))
    } else {
        Done::Start(after.to_owned())
    })
}

/// The requests of this chat that have not ended, latest first.
async fn stop(db: &Db, link: &Link) -> Result<Done, Error> {
    let mut tx = db.scoped(link.scope()).await?;
    let who = person(&mut tx).await?;
    let going: Vec<Uuid> = sqlx::query_scalar(
        "SELECT r.id FROM chat_runs c JOIN runs r ON r.id = c.run_id
         WHERE c.link_id = $1 AND c.place_id IS NOT DISTINCT FROM $2
           AND r.status IN ('queued', 'running', 'waiting_user', 'paused')
         ORDER BY r.created_at DESC LIMIT 20",
    )
    .bind(link.id)
    .bind(link.place_id())
    .fetch_all(&mut *tx)
    .await
    .map_err(db_err)?;
    tx.commit().await.map_err(db_err)?;
    let mut stopped = false;
    for id in going {
        match runs::cancel(db, link.scope(), id).await {
            Ok(_) => stopped = true,
            // It ended in the meantime.
            Err(e) if e.kind == ErrorKind::Conflict => {}
            Err(e) => return Err(e),
        }
    }
    // The relay says of each one that it stopped, once it has.
    Ok(if stopped {
        Done::Quiet
    } else {
        Done::Say(Outgoing::text(fill(
            who.words().nothing_to_stop,
            &[("unlink", &written(link.channel, Command::Unlink))],
        )))
    })
}

async fn retry(db: &Db, link: &Link) -> Result<Done, Error> {
    let mut tx = db.scoped(link.scope()).await?;
    let who = person(&mut tx).await?;
    let last: Option<(Uuid, String)> = sqlx::query_as(
        "SELECT r.id, r.status::text FROM chat_runs c JOIN runs r ON r.id = c.run_id
           JOIN conversations v ON v.id = r.conversation_id AND v.space_id IS NOT DISTINCT FROM $3
         WHERE c.link_id = $1 AND c.place_id IS NOT DISTINCT FROM $2 ORDER BY r.created_at DESC LIMIT 1",
    )
    .bind(link.id)
    .bind(link.place_id())
    .bind(link.place.as_ref().and_then(|p| p.space_id))
    .fetch_optional(&mut *tx)
    .await
    .map_err(db_err)?;
    tx.commit().await.map_err(db_err)?;
    let w = who.words();
    let Some((id, status)) = last.filter(|(_, s)| RunStatus::parse(s).is_some_and(RunStatus::is_terminal))
    else {
        return Ok(Done::Say(Outgoing::text(w.nothing_to_retry)));
    };
    // What failed or was stopped goes on; what was answered is answered once more.
    let launched = if status == RunStatus::Succeeded.as_str() {
        // No goal is given from a chat app.
        runs::ask_anew(db, link.scope(), id, None, None, false).await
    } else {
        runs::retry(db, link.scope(), id, None, None).await
    };
    let run = match launched {
        Ok(run) => run.id,
        // A budget, a model that is no longer there…: the reason, where the person asked.
        Err(e) if e.kind != ErrorKind::Internal => return Ok(Done::Say(Outgoing::text(e.message))),
        Err(e) => return Err(e),
    };
    let mut tx = db.scoped(link.scope()).await?;
    // Its answer is sent here when it comes, as the first time.
    sqlx::query(
        "INSERT INTO chat_runs (run_id, tenant_id, user_id, link_id, place_id) VALUES ($1, $2, $3, $4, $5)
         ON CONFLICT (run_id) DO UPDATE SET replied_at = NULL",
    )
    .bind(run)
    .bind(link.scope().tenant_id)
    .bind(link.scope().user_id)
    .bind(link.id)
    .bind(link.place_id())
    .execute(&mut *tx)
    .await
    .map_err(db_err)?;
    tx.commit().await.map_err(db_err)?;
    Ok(Done::Say(Outgoing::text(w.retried)))
}

async fn status(tx: &mut Tx, who: &Person) -> Result<Outgoing, Error> {
    let w = who.words();
    let going: Vec<_> = runs::recent(tx, None, 50)
        .await?
        .into_iter()
        .filter(|r| {
            matches!(
                r.status.as_str(),
                "queued" | "running" | "waiting_user" | "paused"
            )
        })
        .take(LINES)
        .collect();
    if going.is_empty() {
        return Ok(Outgoing::text(w.nothing_going));
    }
    let lines = going.into_iter().map(|r| {
        let state = match r.status.as_str() {
            "queued" => w.queued,
            "waiting_user" => w.waiting,
            "paused" => w.paused,
            _ => w.working,
        };
        format!("{} · *{state}*", plain(&r.question))
    });
    Ok(Outgoing::markdown(bullets(w.going, lines)))
}

async fn tasks(tx: &mut Tx, who: &Person) -> Result<Outgoing, Error> {
    let w = who.words();
    let today = who.start(who.today())?;
    let filter = Filter {
        statuses: vec![Status::Todo, Status::InProgress],
        due_before: Some(who.start(who.tomorrow()?)?),
        needs_review: Some(false),
        sort: bragnan_tasks::Sort::Due,
        limit: 200,
        ..Filter::default()
    };
    let due = bragnan_tasks::list(tx, &filter).await?;
    if due.is_empty() {
        return Ok(Outgoing::text(w.no_tasks));
    }
    let lines = due.iter().take(LINES).map(|t| {
        let title = plain(&t.title);
        match t.due_at {
            Some(at) if at < today => format!("{title} · ⚠️ {}", who.at(at).date()),
            Some(at) if t.due_has_time => format!("{title} · {}", who.moment(at)),
            _ => title,
        }
    });
    let mut text = bullets(w.for_today, lines);
    if due.len() > LINES {
        text.push_str("\n\n");
        text.push_str(&fill(w.others, &[("count", &(due.len() - LINES).to_string())]));
    }
    let buttons = due
        .iter()
        .filter(|t| t.can_edit && !t.blocked)
        .take(TICKS)
        .map(|t| Button {
            label: format!("✅ {}", t.title),
            data: format!("{TASK}{}", t.id.simple()),
        });
    Ok(Outgoing {
        buttons: buttons.collect(),
        choose: Some(w.mark_done),
        ..Outgoing::markdown(text)
    })
}

/// Ticks a task from its button; returns what to say.
pub async fn tick(db: &Db, link: &Link, rest: &str) -> Result<Outgoing, Error> {
    let mut tx = db.scoped(link.scope()).await?;
    let who = person(&mut tx).await?;
    let w = who.words();
    let Ok(id) = Uuid::parse_str(rest) else {
        return Ok(Outgoing::text(texts(&who.locale).chat.bad_button));
    };
    let fields = Fields {
        status: Some(Status::Done),
        ..Fields::default()
    };
    // The rights are those of the person: a task they no longer see is not found.
    let said = match bragnan_tasks::update(&mut tx, Actor::user(link.user_id), id, fields).await {
        Ok(t) => {
            tx.commit().await.map_err(db_err)?;
            fill(w.task_done, &[("title", &t.title)])
        }
        Err(e) if e.kind != ErrorKind::Internal => e.message,
        Err(e) => return Err(e),
    };
    Ok(Outgoing::text(said))
}

async fn agenda(tx: &mut Tx, who: &Person) -> Result<Outgoing, Error> {
    let w = who.words();
    let (today, tomorrow) = (who.today(), who.tomorrow()?);
    let after = tomorrow.tomorrow().map_err(Error::internal)?;
    let (events, _) = bragnan_calendar::store::range(tx, who.start(today)?, who.start(after)?, None).await?;
    let mut text = String::new();
    for (name, day) in [(w.today, today), (w.tomorrow, tomorrow)] {
        let written = day.to_string();
        let lines: Vec<String> = events
            .iter()
            .filter(|e| match (&e.start_date, &e.end_date) {
                // The last day of an event of whole days is the one after it.
                (Some(first), Some(last)) => *first <= written && written < *last,
                _ => who.at(e.start).date() <= day && day <= who.at(e.end).date(),
            })
            .take(LINES)
            .map(|e| {
                let when = if e.all_day {
                    w.all_day.to_owned()
                } else {
                    format!(
                        "{}–{}",
                        who.at(e.start).strftime("%H:%M"),
                        who.at(e.end).strftime("%H:%M")
                    )
                };
                let place = e.location.as_deref().filter(|l| !l.trim().is_empty());
                let place = place.map(|l| format!(" · {}", plain(l))).unwrap_or_default();
                format!("{when} · {}{place}", plain(&e.title))
            })
            .collect();
        if lines.is_empty() {
            continue;
        }
        if !text.is_empty() {
            text.push_str("\n\n");
        }
        text.push_str(&bullets(name, lines));
    }
    Ok(if text.is_empty() {
        Outgoing::text(w.no_events)
    } else {
        Outgoing::markdown(text)
    })
}

async fn inbox(tx: &mut Tx, who: &Person) -> Result<Outgoing, Error> {
    let w = who.words();
    let count = bragnan_notify::unread_count(tx).await?;
    if count == 0 {
        return Ok(Outgoing::text(w.no_unread));
    }
    let filter = bragnan_notify::InboxFilter {
        unread_only: true,
        limit: i64::try_from(LINES).unwrap_or(10),
        ..Default::default()
    };
    let lines = bragnan_notify::list(tx, &filter)
        .await?
        .into_iter()
        .map(|n| format!("{} · {}", who.moment(n.created_at), plain(&n.title)));
    let title = fill(w.unread, &[("count", &count.to_string())]);
    Ok(Outgoing::markdown(bullets(&title, lines)))
}

async fn automations(tx: &mut Tx, who: &Person) -> Result<Outgoing, Error> {
    let w = who.words();
    let mut active: Vec<_> = bragnan_automations::list(tx)
        .await?
        .into_iter()
        .filter(|a| a.status == bragnan_automations::Status::Active)
        .collect();
    if active.is_empty() {
        return Ok(Outgoing::text(w.no_automations));
    }
    // Those with a time first, the next one at the top.
    active.sort_by_key(|a| (a.next_run_at.is_none(), a.next_run_at));
    let more = active.len().saturating_sub(LINES);
    let lines = active.into_iter().take(LINES).map(|a| match a.next_run_at {
        Some(at) => format!(
            "{} · {}",
            plain(&a.name),
            fill(w.next, &[("when", &who.moment(at))])
        ),
        None => plain(&a.name),
    });
    let mut text = bullets(w.running_alone, lines);
    if more > 0 {
        text.push_str("\n\n");
        text.push_str(&fill(w.others, &[("count", &more.to_string())]));
    }
    Ok(Outgoing::markdown(text))
}

async fn usage(tx: &mut Tx, who: &Person, link: &Link) -> Result<Outgoing, Error> {
    let w = who.words();
    let days =
        crate::budgets::usage_by_day(tx, link.scope(), i64::from(OffsetDateTime::now_utc().day())).await?;
    let month = OffsetDateTime::now_utc()
        .date()
        .replace_day(1)
        .map_err(Error::internal)?;
    let of_month = days.iter().filter(|d| d.day >= month);
    let (cost, unpriced) = of_month.fold((0i64, 0i64), |(c, u), d| {
        (c.saturating_add(d.cost_micros), u + d.unpriced_calls)
    });
    let currency = crate::usage::instance_currency(tx).await?;
    #[allow(clippy::cast_precision_loss)]
    let amount = bragnan_views::money(cost as f64 / 1e6, &currency, &who.locale);
    let mut text = fill(w.spent, &[("cost", &amount)]);
    if unpriced > 0 {
        text.push('\n');
        text.push_str(&fill(w.unpriced, &[("count", &unpriced.to_string())]));
    }
    Ok(Outgoing::text(text))
}

/// What a model's button sends back: its provider and name are longer than a button may hold.
fn mark(m: &Choosable) -> String {
    let digest = Sha256::digest(format!("{} {}", m.provider_id, m.model).as_bytes());
    digest.iter().take(10).map(|b| format!("{b:02x}")).collect()
}

/// The models that may be chosen in the person's own space.
async fn choosable(tx: &mut Tx) -> Result<Vec<Choosable>, Error> {
    let own = bragnan_tasks::personal_workspace(tx).await?;
    let gate = model_choice::gate(tx, own).await?;
    model_choice::choosable(tx, &gate).await
}

async fn models(tx: &mut Tx, who: &Person, link: &Link, search: &str) -> Result<Outgoing, Error> {
    let w = who.words();
    let all = choosable(tx).await?;
    if all.is_empty() {
        return Ok(Outgoing::text(w.no_choice));
    }
    let kept = model_choice::kept(tx).await?;
    let is_kept = |m: &Choosable| {
        kept.as_ref()
            .is_some_and(|(p, name)| *p == m.provider_id && *name == m.model)
    };
    let words: Vec<String> = search.split_whitespace().map(str::to_lowercase).collect();
    let found: Vec<&Choosable> = all
        .iter()
        .filter(|m| {
            let name = format!("{} {}", m.provider_label, m.model).to_lowercase();
            words.iter().all(|part| name.contains(part.as_str()))
        })
        .collect();
    if found.is_empty() {
        return Ok(Outgoing::text(fill(w.no_model, &[("words", search)])));
    }
    let now = match &kept {
        Some((_, model)) => fill(w.model_now, &[("model", model)]),
        None => w.model_auto.to_owned(),
    };
    // Bragnan's own choice takes a place when another one is kept.
    let room = if kept.is_some() { LINES - 1 } else { LINES };
    let mut buttons: Vec<Button> = Vec::new();
    if kept.is_some() {
        buttons.push(Button {
            label: format!("✨ {}", w.model_by_itself),
            data: MODEL.into(),
        });
    }
    let offered: Vec<&&Choosable> = found.iter().filter(|m| !is_kept(m)).collect();
    buttons.extend(offered.iter().take(room).map(|m| Button {
        label: m.model.clone(),
        data: format!("{MODEL}{}", mark(m)),
    }));
    let mut text = now;
    if offered.len() > room {
        text.push('\n');
        let command = format!("{} …", written_with_words(link.channel, Command::Model));
        text.push_str(&fill(
            w.model_search,
            &[
                ("count", &(offered.len() - room).to_string()),
                ("command", &command),
            ],
        ));
    }
    Ok(Outgoing {
        buttons,
        choose: Some(texts(&who.locale).views.choose),
        ..Outgoing::text(text)
    })
}

/// A command followed by words has its sign everywhere: alone, `model gpt` is a sentence for the assistant.
fn written_with_words(channel: Channel, c: Command) -> String {
    let sign = match channel.about().slash {
        "" => "!",
        s => s,
    };
    format!("{sign}{}", c.name())
}

/// Keeps the model of a button for every message; returns what to say.
pub async fn choose_model(db: &Db, link: &Link, rest: &str) -> Result<Outgoing, Error> {
    let scope = link.scope();
    let mut tx = db.scoped(scope).await?;
    let who = person(&mut tx).await?;
    let w = who.words();
    if rest.is_empty() {
        model_choice::clear_kept(&mut tx, None).await?;
        tx.commit().await.map_err(db_err)?;
        return Ok(Outgoing::text(w.model_auto));
    }
    // Among those that may be chosen now: a rule may have changed since the list was sent.
    let Some(m) = choosable(&mut tx).await?.into_iter().find(|m| mark(m) == rest) else {
        return Ok(Outgoing::text(w.model_gone));
    };
    let own = bragnan_tasks::personal_workspace(&mut tx).await?;
    let gate = model_choice::gate(&mut tx, own).await?;
    model_choice::set_kept(&mut tx, scope, &gate, m.provider_id, &m.model).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(Outgoing::text(fill(w.model_kept, &[("model", &m.model)])))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    /// The same words do the same thing in every message box: contracts/commands.json has them all.
    #[test]
    fn the_commands_are_those_of_the_contract() {
        let contract: serde_json::Value =
            serde_json::from_str(include_str!("../../../contracts/commands.json")).unwrap();
        let known: std::collections::BTreeSet<&str> = contract["commands"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|c| c["where"].as_array().unwrap().iter().any(|w| w == "chat"))
            .map(|c| c["name"].as_str().unwrap())
            .collect();
        assert_eq!(known, ALL.iter().map(|c| c.name()).collect());
    }

    #[test]
    fn a_command_is_read_with_its_sign_or_alone() {
        assert_eq!(read("/tasks"), Asked::Command(Command::Tasks, ""));
        assert_eq!(read("  Tasks "), Asked::Command(Command::Tasks, ""));
        assert_eq!(read("/tasks@my_bot"), Asked::Command(Command::Tasks, ""));
        assert_eq!(
            read("!model gpt mini"),
            Asked::Command(Command::Model, "gpt mini")
        );
        assert_eq!(
            read("/new plan a trip\nto Rome"),
            Asked::Command(Command::New, "plan a trip\nto Rome")
        );
    }

    #[test]
    fn a_sentence_is_for_the_assistant() {
        for text in [
            "stop it",
            "new ideas for dinner",
            "model gpt",
            "/etc/hosts",
            "/foo is a folder",
            "!important",
            "/",
            "",
        ] {
            assert_eq!(read(text), Asked::Words, "{text}");
        }
        assert_eq!(read("/reboot"), Asked::Unknown);
    }

    #[test]
    fn every_language_has_a_menu_the_chat_apps_accept() {
        let all = menus("fr");
        assert_eq!(all.first().map(|(l, _)| *l), Some("fr"));
        assert_eq!(all.len(), bragnan_core::locale::codes().count());
        for (locale, menu) in all {
            assert_eq!(menu.len(), ALL.len());
            // WhatsApp's: 20 characters to open a list, 24 for one of its lines, emoji included.
            let w = &texts(locale).chat.commands;
            assert!(w.mark_done.chars().count() <= 20, "{locale}: {}", w.mark_done);
            assert!(
                w.model_by_itself.chars().count() <= 18,
                "{locale}: {}",
                w.model_by_itself
            );
            for c in menu {
                assert!(
                    c.name.len() <= 32 && c.name.bytes().all(|b| b.is_ascii_lowercase()),
                    "{}",
                    c.name
                );
                // Messenger's descriptions are the shortest: 64 characters, the emoji included.
                let long = format!("{} {}", c.emoji, c.title).chars().count();
                assert!((5..=64).contains(&long), "{locale}: {}", c.title);
            }
        }
    }

    #[test]
    fn what_people_wrote_makes_no_link() {
        assert_eq!(plain("[a](http://b)\n*c*"), "\\[a\\](http://b) \\*c\\*");
        assert!(plain(&"x".repeat(500)).ends_with('…'));
    }
}
