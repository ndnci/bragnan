//! Talking to the assistant from a chat app (C-002, ADR-0022, ADR-0101).
//!
//! [`handle`] takes one thing a person did in a chat: a link code, a command ([`chat_commands`]), a
//! message (which starts a run like one typed in the app, with the same permissions) or a button.
//! [`relay`] runs every few seconds in the worker: it sends the answer of finished runs back to
//! their chat, what long ones found on the way, and the approval requests of waiting runs, with
//! Allow / Deny buttons when the person allowed approvals from that chat.
//!
//! Every update is handled once (`chat_updates`). An unlinked chat only ever gets instructions.
//!
//! In a group (ADR-0186), only the person who connected it is answered, where they wrote: whatever anybody else writes
//! there is neither answered nor kept. Once they tied it to a shared space (ADR-0221), the members of that space are
//! answered too when they call the assistant, about that space. A topic is a conversation of its own, in a group as in a
//! private chat.
//! What the assistant writes by itself is in the person's language, or in the one the chat app
//! gives for a chat not linked yet.

use bragnan_channels::links::{self, Link};
use bragnan_channels::places::{self, Group};
use bragnan_channels::{At, Button, Channel, Clients, Inbound, Kind, Outgoing, first_time};
use bragnan_core::app_links;
use bragnan_core::error::{Error, ErrorKind};
use bragnan_db::{Db, db_err, sqlx};
use bragnan_notify::text::{ChatTexts, fill, texts};
use bragnan_views::Shows;
use uuid::Uuid;

use crate::approvals::{self, Answer, Remember};
use crate::chat_commands::{self as commands, Asked, Command, Done};
use crate::chat_files;
use crate::group_space::InSpace;
use crate::runs::{self, StartRun};

fn words(locale: &str) -> &'static ChatTexts {
    &texts(locale).chat
}

/// The language of a linked person.
async fn locale_of(db: &Db, user_id: Uuid) -> Result<String, Error> {
    let locale: Option<String> = sqlx::query_scalar("SELECT locale FROM users WHERE id = $1")
        .bind(user_id)
        .fetch_optional(db.system())
        .await
        .map_err(db_err)?;
    Ok(locale.unwrap_or_else(|| "en".into()))
}

/// Tells a chat it is no longer linked, in its owner's language (unlinked from the app).
pub async fn say_unlinked(db: &Db, clients: &Clients, link: &Link) {
    // A one-way app's destination is no longer kept: there is nowhere to say it.
    if !link.channel.about().two_way {
        return;
    }
    let locale = locale_of(db, link.user_id).await.unwrap_or_else(|_| "en".into());
    let _ = clients.send(link, &Outgoing::text(words(&locale).unlinked)).await;
}

/// Prefix of approval button data: `a:<approval id>:y` or `a:<approval id>:n`.
const APPROVAL: &str = "a:";
/// Prefix of the data of an answer to press: `c:<run id>:<place in the list>`.
const CHOICE: &str = "c:";

/// The chat, group or topic that just wrote, linked or not: whatever window the app has is open.
struct Room<'a> {
    clients: &'a Clients,
    channel: Channel,
    to: String,
    topic: Option<String>,
}

impl Room<'_> {
    async fn reply(&self, out: Outgoing) {
        let out = out.in_thread(self.topic.clone());
        if let Err(e) = self.clients.reply(self.channel, &self.to, &out).await {
            tracing::info!(channel = self.channel.as_str(), error = %e.message, "chat reply not sent");
        }
    }

    async fn say(&self, text: impl Into<String>) {
        self.reply(Outgoing::text(text)).await;
    }
}

/// Answers a linked chat; what can be pressed is numbered where the app has no buttons.
async fn say(db: &Db, clients: &Clients, link: &Link, out: &Outgoing, w: &ChatTexts) {
    if let Err(e) = bragnan_channels::ask(db, clients, link, out, w.reply_number).await {
        tracing::info!(channel = link.channel.as_str(), error = %e.message, "chat reply not sent");
    }
}

/// Handles one update from a chat.
pub async fn handle(db: &Db, clients: &Clients, channel: Channel, inbound: Inbound) -> Result<(), Error> {
    if !first_time(db, channel, &inbound.update_id).await? {
        return Ok(());
    }
    if let Kind::Moved { to } = &inbound.kind {
        return places::moved(db, channel, &inbound.from, to).await;
    }
    let room = Room {
        clients,
        channel,
        to: inbound.from.clone(),
        topic: inbound.at.topic.as_ref().map(|t| t.id.clone()),
    };
    if inbound.at.group.is_some() {
        in_group(db, &room, inbound).await
    } else {
        in_private(db, &room, inbound).await
    }
}

async fn words_for(db: &Db, link: &Link) -> Result<&'static ChatTexts, Error> {
    Ok(words(&locale_of(db, link.user_id).await?))
}

async fn in_private(db: &Db, room: &Room<'_>, inbound: Inbound) -> Result<(), Error> {
    let channel = room.channel;
    // Until the chat is linked, the language the chat app gives.
    let guess = words(inbound.locale());
    let sender = inbound.at.sender.clone().unwrap_or_default();
    // Whether what looks like a code was one.
    let mut refused = false;
    if let Kind::Text { text, name } = &inbound.kind
        && let Some(code) = links::code_in(text)
    {
        match links::redeem(db, channel, &code, &room.to, name).await {
            Ok(Some(link)) => {
                places::learn(db, &link, &sender).await?;
                let w = words_for(db, &link).await?;
                let help = commands::written(channel, Command::Help);
                let said = fill(w.linked, &[("stop", channel.about().stop), ("help", &help)]);
                room.say(said).await;
                return Ok(());
            }
            // A linked person writing one word that looks like a code ("STRENGTH") is talking to the
            // assistant, unless they said it was a code.
            Ok(None) if !explicit_code(text) => refused = true,
            Ok(None) => {
                room.say(guess.bad_code).await;
                return Ok(());
            }
            Err(e) if e.kind == ErrorKind::Conflict => {
                room.say(guess.taken).await;
                return Ok(());
            }
            Err(e) => return Err(e),
        }
    }
    let Some(link) = links::find(db, channel, &room.to).await? else {
        // Another room of two (Matrix makes as many as wanted): a person known from their linked one connects it
        // like a group, where they are alone with the assistant.
        if channel.about().groups && places::person(db, channel, &sender).await?.is_some() {
            let at = At {
                group: Some(places::Named::default()),
                mentioned: true,
                ..inbound.at
            };
            return in_group(db, room, Inbound { at, ..inbound }).await;
        }
        match &inbound.kind {
            Kind::Topic { .. } => {}
            Kind::Encrypted => room.say(guess.encrypted).await,
            Kind::Button { callback_id, .. } => {
                tell(room, callback_id.as_deref(), Some(guess.not_linked)).await
            }
            _ => {
                room.say(if refused { guess.bad_code } else { guess.not_linked })
                    .await
            }
        }
        return Ok(());
    };
    places::learn(db, &link, &sender).await?;
    let link = places::at(db, link, None, inbound.at.topic.as_ref(), sentence(&inbound.kind)).await?;
    act(db, room, link, None, inbound.kind).await
}

/// A message written in a group: only the person who connected it is answered, or the members of the shared space it is
/// tied to. To anybody else, silence: a group is not told what the assistant is, nor who has an account.
async fn in_group(db: &Db, room: &Room<'_>, inbound: Inbound) -> Result<(), Error> {
    let channel = room.channel;
    let Inbound { at, kind, .. } = inbound;
    let group = places::find(db, channel, &room.to).await?;
    let title = at.group.as_ref().and_then(|g| g.title.as_deref());
    if let (Some(group), Some(title)) = (&group, title) {
        places::rename(db, group, title).await?;
    }
    if let Kind::Renamed { from } = &kind {
        if let (Some(group), Some(topic)) = (&group, &at.topic) {
            places::renamed(db, group, from, topic).await?;
        }
        return Ok(());
    }
    // The name of a topic, whoever gave it: only kept where the group is connected.
    if let Kind::Topic { .. } = kind {
        if let Some(group) = &group
            && let Some(link) = links::by_id(db, group.link_id).await?
        {
            places::at(db, link, Some(group), at.topic.as_ref(), "").await?;
        }
        return Ok(());
    }
    let link = match &at.sender {
        Some(sender) => places::person(db, channel, sender).await?,
        None => None,
    };
    let Some(link) = link else {
        return unheard(room, &kind).await;
    };
    let asked = match &kind {
        Kind::Text { text, .. } if commands::is_marked(text) => commands::read(text),
        _ => Asked::Words,
    };
    let Some(group) = group else {
        let here = matches!(&kind, Kind::Text { text, .. }
            if matches!(commands::read(text), Asked::Command(Command::Here, _)));
        if here && (at.mentioned || asked != Asked::Words) {
            let after = match &kind {
                Kind::Text { text, .. } => commands::after(text),
                _ => "",
            };
            let link = Link {
                external_id: room.to.clone(),
                ..link
            };
            let said =
                commands::connect(db, room.clients, &link, None, title.unwrap_or_default(), after).await?;
            room.reply(said).await;
        } else if at.mentioned || matches!(asked, Asked::Command(..)) {
            let w = words_for(db, &link).await?;
            let here = commands::written_in_group(channel, Command::Here);
            room.say(fill(w.commands.group_unknown, &[("here", &here)])).await;
        }
        return Ok(());
    };
    let answered = match group.space_id {
        None => group.user_id == link.user_id,
        // Turned off on the instance: silence, rather than the things of one person before everybody.
        Some(space) => {
            room.clients.spaces() && places::both_in(db, space, link.user_id, group.user_id).await?
        }
    };
    // Who connected it can always disconnect it.
    let leaves = group.user_id == link.user_id && matches!(asked, Asked::Command(Command::Unlink, _));
    if !answered && !leaves {
        return unheard(room, &kind).await;
    }
    let meant = group.every_message
        || at.mentioned
        || matches!(asked, Asked::Command(..))
        || matches!(kind, Kind::Button { .. });
    if !meant {
        return Ok(());
    }
    let link = places::at(db, link, Some(&group), at.topic.as_ref(), sentence(&kind)).await?;
    act(db, room, link, Some(&group), kind).await
}

/// What a message says, when it is not a command.
fn sentence(kind: &Kind) -> &str {
    match kind {
        Kind::Text { text, .. } if !commands::is_marked(text) => text,
        _ => "",
    }
}

/// Someone the assistant does not answer: only the button they pressed is told that it was seen.
async fn unheard(room: &Room<'_>, kind: &Kind) -> Result<(), Error> {
    if let (Kind::Button { callback_id, .. }, Some(app)) = (kind, room.clients.get(room.channel))
        && let Some(id) = callback_id
    {
        app.acknowledge(id, None).await;
    }
    Ok(())
}

/// Does what a linked person asked, where they asked it.
async fn act(db: &Db, room: &Room<'_>, link: Link, group: Option<&Group>, kind: Kind) -> Result<(), Error> {
    let (clients, channel) = (room.clients, room.channel);
    match kind {
        Kind::Text { text, .. } => {
            let text = match commands::read(&text) {
                Asked::Words => text,
                Asked::Unknown => {
                    let w = words_for(db, &link).await?;
                    room.reply(commands::unknown(channel, &w.commands)).await;
                    return Ok(());
                }
                Asked::Command(Command::Here, after) => {
                    let said = match group {
                        // Another member of its space: they are told what is answered there, and change nothing.
                        Some(g) if g.user_id != link.user_id => {
                            commands::about_space(db, &link, g.space_id).await?
                        }
                        Some(g) => commands::connect(db, clients, &link, Some(g), "", after).await?,
                        None => Outgoing::text(words_for(db, &link).await?.commands.here_private),
                    };
                    room.reply(said).await;
                    return Ok(());
                }
                Asked::Command(command, _) if group.is_some_and(|g| !commands::suits(command, g, &link)) => {
                    let w = words_for(db, &link).await?;
                    room.say(match command {
                        Command::Unlink => w.commands.group_taken,
                        _ => w.commands.group_own,
                    })
                    .await;
                    return Ok(());
                }
                Asked::Command(command, after) => {
                    match commands::answer(db, clients, &link, command, after).await? {
                        Done::Say(out) => {
                            let w = words_for(db, &link).await?;
                            say(db, clients, &link, &out, w).await;
                            return Ok(());
                        }
                        Done::Quiet => return Ok(()),
                        Done::Unlink => {
                            let w = words_for(db, &link).await?;
                            let said = match group {
                                Some(g) => {
                                    let mut tx = db.scoped(link.scope()).await?;
                                    places::remove_group(&mut tx, link.scope(), g.id).await?;
                                    tx.commit().await.map_err(db_err)?;
                                    w.commands.group_off
                                }
                                None => {
                                    links::unlink_chat(db, channel, &room.to).await?;
                                    w.unlinked
                                }
                            };
                            room.say(said).await;
                            return Ok(());
                        }
                        Done::Start(words) => words,
                    }
                }
            };
            // Words sent right after files are about them.
            if channel.about().files && chat_files::joins(db, &link, &text).await? {
                return Ok(());
            }
            // Where there are no buttons, a number answers the last question.
            if !channel.about().buttons
                && let Some((data, message_ref)) = bragnan_channels::choices::take(db, &link, &text).await?
            {
                let pressed = Pressed {
                    data,
                    callback_id: None,
                    message_ref,
                };
                return press(db, room, &link, pressed).await;
            }
            start(db, clients, &link, text, None).await
        }
        Kind::Button {
            data,
            callback_id,
            message_ref,
        } => {
            let pressed = Pressed {
                data,
                callback_id,
                message_ref,
            };
            press(db, room, &link, pressed).await
        }
        Kind::Files { text, files, .. } => chat_files::keep(db, &link, &text, &files).await,
        Kind::Other | Kind::Encrypted => {
            // In a group, a sticker is for everybody.
            if group.is_some() {
                return Ok(());
            }
            let w = words_for(db, &link).await?;
            room.say(match kind {
                Kind::Encrypted => w.encrypted,
                _ if channel.about().files => w.not_read,
                _ => w.text_only,
            })
            .await;
            Ok(())
        }
        // The name was kept with the place.
        Kind::Topic { .. } | Kind::Renamed { .. } | Kind::Moved { .. } => Ok(()),
    }
}

/// A button pressed, or the number of one sent where there are no buttons.
struct Pressed {
    data: String,
    callback_id: Option<String>,
    message_ref: Option<String>,
}

/// Tells the person who pressed a button what came of it: over the button where the app can, else as a message.
async fn tell(room: &Room<'_>, callback_id: Option<&str>, notice: Option<&str>) {
    let shown = match (room.clients.get(room.channel), callback_id) {
        (Some(app), Some(id)) => app.acknowledge(id, notice).await,
        _ => false,
    };
    if let (false, Some(n)) = (shown, notice) {
        room.say(n).await;
    }
}

/// Answers a press: a choice goes on as the person's next message, an approval is decided.
async fn press(db: &Db, room: &Room<'_>, link: &Link, pressed: Pressed) -> Result<(), Error> {
    let Pressed {
        data,
        callback_id,
        message_ref,
    } = pressed;
    let callback_id = callback_id.as_deref();
    if let Some(rest) = data.strip_prefix(CHOICE) {
        tell(room, callback_id, None).await;
        return choose(db, room.clients, link, rest, message_ref.as_deref()).await;
    }
    let said = if let Some(rest) = data.strip_prefix(commands::MODEL) {
        Some(commands::choose_model(db, link, rest).await?)
    } else if let Some(rest) = data.strip_prefix(commands::TASK) {
        Some(commands::tick(db, link, rest).await?)
    } else {
        None
    };
    if let Some(out) = said {
        // The list stays as it is: another of its lines may be pressed.
        tell(room, callback_id, None).await;
        room.reply(out).await;
        return Ok(());
    }
    let notice = match data.strip_prefix(APPROVAL) {
        Some(rest) => {
            let w = words_for(db, link).await?;
            Some(answer_approval(db, room.clients, w, link, rest, message_ref.as_deref()).await?)
        }
        None => None,
    };
    tell(room, callback_id, notice.as_deref()).await;
    Ok(())
}

fn explicit_code(text: &str) -> bool {
    let t = text.trim_start();
    t.starts_with('/') || t.get(..4).is_some_and(|w| w.eq_ignore_ascii_case("link"))
}

/// Starts a run for a message from a linked chat, like a message typed in the app.
///
/// `follows`: the run whose question it answers; it goes on in the same conversation and subject. Any
/// other message goes on with the conversation of the place it was written in: the private chat, a group, or one of
/// their topics. Nobody opens a request there.
async fn start(
    db: &Db,
    clients: &Clients,
    link: &Link,
    text: String,
    follows: Option<Thread>,
) -> Result<(), Error> {
    begin(db, clients, link, text, Vec::new(), follows).await
}

/// [`start`], with files the person sent.
pub(crate) async fn start_with(
    db: &Db,
    clients: &Clients,
    link: &Link,
    text: String,
    files: Vec<Uuid>,
) -> Result<(), Error> {
    begin(db, clients, link, text, files, None).await
}

async fn begin(
    db: &Db,
    clients: &Clients,
    link: &Link,
    text: String,
    attachments: Vec<Uuid>,
    follows: Option<Thread>,
) -> Result<(), Error> {
    let scope = link.scope();
    let space = link.place.as_ref().and_then(|p| p.space_id);
    let (conversation_id, context_id) = match follows {
        Some((conversation, topic, about)) if about == space => (Some(conversation), topic),
        _ => {
            if attachments.is_empty() && said_instead(db, clients, link, &text).await? {
                return Ok(());
            }
            let mut tx = db.scoped(scope).await?;
            let last: Option<Uuid> = sqlx::query_scalar(
                "SELECT r.conversation_id FROM chat_runs c JOIN runs r ON r.id = c.run_id
                   JOIN conversations v ON v.id = r.conversation_id AND v.archived_at IS NULL
                   JOIN chat_links l ON l.id = c.link_id LEFT JOIN chat_places p ON p.id = c.place_id
                 WHERE c.link_id = $1 AND c.place_id IS NOT DISTINCT FROM $2
                   -- What was said before the group was tied to a space, or untied from it, stays apart (ADR-0221).
                   AND v.space_id IS NOT DISTINCT FROM $3
                   AND r.created_at >= coalesce(CASE WHEN $2::uuid IS NULL THEN l.fresh_from ELSE p.fresh_from END,
                                                '-infinity'::timestamptz)
                 ORDER BY r.created_at DESC LIMIT 1",
            )
            .bind(link.id)
            .bind(link.place_id())
            .bind(space)
            .fetch_optional(&mut *tx)
            .await
            .map_err(db_err)?;
            tx.commit().await.map_err(db_err)?;
            // The subject the person chose for this place; otherwise the assistant finds it.
            (last, link.place.as_ref().and_then(|p| p.context_id))
        }
    };
    let input = StartRun {
        text,
        attachments,
        conversation_id,
        context_id,
        space: space
            .zip(link.place_id())
            .map(|(space, place)| InSpace { space, place }),
        ..Default::default()
    };
    let input = crate::usual::given(db, scope, input).await?;
    let run = match runs::start(db, scope, input).await {
        Ok((run, _)) => run,
        Err(e) if e.kind != ErrorKind::Internal => {
            // Stopped agent, budget, invalid text…: the person learns why where they wrote.
            let _ = clients.send(link, &Outgoing::text(e.message)).await;
            return Ok(());
        }
        Err(e) => return Err(e),
    };
    let mut tx = db.scoped(scope).await?;
    sqlx::query(
        "INSERT INTO chat_runs (run_id, tenant_id, user_id, link_id, place_id) VALUES ($1, $2, $3, $4, $5)",
    )
    .bind(run.id)
    .bind(scope.tenant_id)
    .bind(scope.user_id)
    .bind(link.id)
    .bind(link.place_id())
    .execute(&mut *tx)
    .await
    .map_err(db_err)?;
    tx.commit().await.map_err(db_err)?;
    clients.typing(link).await;
    Ok(())
}

/// A message written where a request waits for the person answers it (ADR-0241): what waits is not done, and the request
/// goes on with the message. False when nothing waits there.
async fn said_instead(db: &Db, clients: &Clients, link: &Link, text: &str) -> Result<bool, Error> {
    let scope = link.scope();
    let mut tx = db.scoped(scope).await?;
    let waits: Option<(Uuid, String)> = sqlx::query_as(
        "SELECT r.id, u.locale FROM chat_runs c JOIN runs r ON r.id = c.run_id JOIN users u ON u.id = r.user_id
          WHERE c.link_id = $1 AND c.place_id IS NOT DISTINCT FROM $2 AND r.status = 'waiting_user'
            AND EXISTS (SELECT 1 FROM approvals a WHERE a.run_id = r.id AND a.status = 'pending')
          ORDER BY r.created_at DESC LIMIT 1",
    )
    .bind(link.id)
    .bind(link.place_id())
    .fetch_optional(&mut *tx)
    .await
    .map_err(db_err)?;
    let Some((run, locale)) = waits else {
        return Ok(false);
    };
    let asked: Vec<(String, String)> = sqlx::query_as(
        "SELECT p.message_ref,
                (SELECT string_agg(b.summary, E'\n' ORDER BY b.created_at, b.id) FROM approvals b
                  WHERE coalesce(b.batch_id, b.id) = coalesce(a.batch_id, a.id) AND b.status = 'pending')
           FROM chat_prompts p JOIN approvals a ON a.id = p.approval_id
          WHERE a.run_id = $1 AND a.status = 'pending' AND p.link_id = $2 AND p.message_ref IS NOT NULL",
    )
    .bind(run)
    .bind(link.id)
    .fetch_all(&mut *tx)
    .await
    .map_err(db_err)?;
    tx.commit().await.map_err(db_err)?;
    match runs::steer(db, scope, run, text).await {
        Ok(_) => {}
        // It ended meanwhile, or the message is too long for that: a request of its own.
        Err(e) if e.kind != ErrorKind::Internal => return Ok(false),
        Err(e) => return Err(e),
    }
    let w = words(&locale);
    for (message, summary) in asked {
        let line = fill(w.denied_line, &[("summary", &summary)]);
        clients.settle(link, &message, &line).await;
    }
    clients.typing(link).await;
    Ok(true)
}

/// Where a run is: its conversation, its subject when it has one, and the shared space it is about.
type Thread = (Uuid, Option<Uuid>, Option<Uuid>);

/// What a chat shows beside text.
const SHOWS: Shows = Shows {
    pictures: true,
    buttons: true,
};

/// Sends the answer pressed as the person's next message.
async fn choose(
    db: &Db,
    clients: &Clients,
    link: &Link,
    rest: &str,
    message_ref: Option<&str>,
) -> Result<(), Error> {
    let Some((Ok(run), Ok(at))) = rest
        .split_once(':')
        .map(|(id, at)| (Uuid::parse_str(id), at.parse::<usize>()))
    else {
        return Ok(());
    };
    // Scoped to the chat's owner: a run of anyone else is not found.
    let mut tx = db.scoped(link.scope()).await?;
    // The conversation, its subject, the shared space it is about; the language, and the answer.
    type Found = (Uuid, Option<Uuid>, Option<Uuid>, String, String);
    let found: Option<Found> = sqlx::query_as(
        "SELECT r.conversation_id, r.context_id, v.space_id, u.locale, m.content
         FROM runs r JOIN conversations v ON v.id = r.conversation_id JOIN users u ON u.id = r.user_id JOIN messages m ON m.run_id = r.id AND m.role = 'agent'
         WHERE r.id = $1 AND r.user_id = $2 ORDER BY m.created_at DESC LIMIT 1",
    )
    .bind(run)
    .bind(link.user_id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(db_err)?;
    tx.commit().await.map_err(db_err)?;
    let Some((conversation, context, space, locale, answer)) = found else {
        return Ok(());
    };
    let views = &texts(&locale).views;
    let Some(asked) = bragnan_views::plain(&answer, views, &locale, SHOWS).choices else {
        return Ok(());
    };
    let Some(option) = asked.options.get(at) else {
        return Ok(());
    };
    if let Some(m) = message_ref {
        clients
            .settle(link, m, &format!("{}\n✅ {option}", asked.question))
            .await;
    }
    start(
        db,
        clients,
        link,
        option.clone(),
        Some((conversation, context, space)),
    )
    .await
}

/// Sends an answer: its charts as pictures, its text, then its last question with buttons.
async fn send_answer(
    db: &Db,
    clients: &Clients,
    link: &Link,
    locale: &str,
    run_id: Uuid,
    answer: &str,
) -> Result<(), Error> {
    let t = texts(locale);
    // Its links to screens of the app open the instance from there.
    let answer = app_links::absolute(answer, clients.site());
    let answer = &bragnan_notify::readings::with_last_reading(db.system(), run_id, &answer).await?;
    let mut plain = bragnan_views::plain(answer, &t.views, locale, SHOWS);
    for picture in std::mem::take(&mut plain.pictures) {
        if let Err(e) = clients.send_picture(link, picture.png, &picture.title).await {
            // Its numbers are said in the text instead.
            tracing::info!(channel = link.channel.as_str(), error = %e.message, "chart not sent as a picture");
            let written = Shows {
                pictures: false,
                ..SHOWS
            };
            plain = bragnan_views::plain(answer, &t.views, locale, written);
            break;
        }
    }
    if !plain.markdown.is_empty() {
        clients.send(link, &Outgoing::markdown(plain.markdown)).await?;
    }
    if let Some(asked) = plain.choices {
        let buttons = asked.options.into_iter().enumerate().map(|(i, label)| Button {
            label,
            data: format!("{CHOICE}{run_id}:{i}"),
        });
        let out = Outgoing {
            buttons: buttons.collect(),
            choose: Some(t.views.choose),
            ..Outgoing::text(asked.question)
        };
        bragnan_channels::ask(db, clients, link, &out, t.chat.reply_number).await?;
    }
    Ok(())
}

/// Answers an approval from a button; returns what to tell the person.
async fn answer_approval(
    db: &Db,
    clients: &Clients,
    w: &ChatTexts,
    link: &Link,
    rest: &str,
    message_ref: Option<&str>,
) -> Result<String, Error> {
    let Some((id, choice)) = rest.split_once(':') else {
        return Ok(w.bad_button.into());
    };
    let (Ok(id), approve) = (Uuid::parse_str(id), choice == "y") else {
        return Ok(w.bad_button.into());
    };
    if !link.approvals {
        return Ok(w.approvals_off.into());
    }
    // The chat may be open on the computer whose mouse the assistant uses: it would answer itself.
    let mut tx = db.scoped(link.scope()).await?;
    let hands_out = crate::computers::hands_out(&mut tx).await?;
    tx.commit().await.map_err(db_err)?;
    if approve && hands_out {
        return Ok(w.approvals_hands.into());
    }
    // Scoped to the chat's owner: an approval of anyone else is not found. The message listed those asked
    // at the same time: the answer is for all of them.
    let answer = Answer {
        approve,
        remember: Remember::Once,
        service: false,
        everything: false,
        all: true,
    };
    match approvals::answer(db, link.scope(), id, answer, None).await {
        Ok(a) => {
            let line = if approve { w.allowed_line } else { w.denied_line };
            let text = fill(line, &[("summary", &a.summary)]);
            if let Some(m) = message_ref {
                clients.settle(link, m, &text).await;
            }
            Ok(if approve { w.allowed } else { w.denied }.into())
        }
        Err(e) if matches!(e.kind, ErrorKind::Conflict | ErrorKind::NotFound) => Ok(w.answered.into()),
        Err(e) => Err(e),
    }
}

type Finished = (
    Uuid,
    Uuid,
    Option<Uuid>,
    String,
    Option<String>,
    Option<String>,
    String,
);
type Report = (Uuid, Uuid, Option<Uuid>, String);
type Waiting = (Uuid, Uuid, Option<Uuid>, String, String, bool, bool);

/// Sends answers of finished runs and approval requests of waiting ones (system path).
pub async fn relay(db: &Db, clients: &Clients) -> Result<u64, Error> {
    let mut sent = 0;
    let finished: Vec<Finished> = sqlx::query_as(
        "SELECT c.run_id, c.link_id, c.place_id, r.status::text, r.error_message,
                (SELECT m.content FROM messages m WHERE m.run_id = r.id AND m.role = 'agent'
                 ORDER BY m.created_at DESC LIMIT 1), u.locale
         FROM chat_runs c JOIN runs r ON r.id = c.run_id JOIN users u ON u.id = c.user_id
         WHERE c.replied_at IS NULL AND r.status IN ('succeeded', 'failed', 'cancelled')
         ORDER BY c.created_at LIMIT 50",
    )
    .fetch_all(db.system())
    .await
    .map_err(db_err)?;
    for (run_id, link_id, place_id, status, error, answer, locale) in finished {
        // Marked first: an answer is never sent twice, even if sending fails.
        let claimed =
            sqlx::query("UPDATE chat_runs SET replied_at = now() WHERE run_id = $1 AND replied_at IS NULL")
                .bind(run_id)
                .execute(db.system())
                .await
                .map_err(db_err)?
                .rows_affected();
        let Some(link) = places::by_id(db, link_id, place_id).await? else {
            continue;
        };
        if claimed == 0 {
            continue;
        }
        let w = words(&locale);
        let out = match (status.as_str(), answer) {
            ("succeeded", Some(a)) if !a.trim().is_empty() => {
                match send_answer(db, clients, &link, &locale, run_id, &a).await {
                    Ok(()) => sent += 1,
                    Err(e) => {
                        tracing::info!(channel = link.channel.as_str(), error = %e.message, "chat answer not sent")
                    }
                }
                continue;
            }
            ("succeeded", _) => Outgoing::text(w.done),
            ("cancelled", _) => Outgoing::text(w.stopped),
            (_, _) => Outgoing::text(match error {
                Some(e) => fill(w.failed_because, &[("error", &e)]),
                None => w.failed.to_owned(),
            }),
        };
        match clients.send(&link, &out).await {
            Ok(_) => sent += 1,
            Err(e) => {
                tracing::info!(channel = link.channel.as_str(), error = %e.message, "chat answer not sent")
            }
        }
    }

    // What long requests found on the way (ADR-0098), in the chat they came from.
    let reports: Vec<Report> = sqlx::query_as(
        "SELECT p.id, c.link_id, c.place_id, p.content
         FROM run_reports p JOIN chat_runs c ON c.run_id = p.run_id
         WHERE p.sent_at IS NULL AND c.replied_at IS NULL AND p.created_at > now() - interval '1 day'
         ORDER BY p.created_at LIMIT 50",
    )
    .fetch_all(db.system())
    .await
    .map_err(db_err)?;
    for (report_id, link_id, place_id, content) in reports {
        // Marked first: a report is never sent twice, even if sending fails.
        let claimed = sqlx::query("UPDATE run_reports SET sent_at = now() WHERE id = $1 AND sent_at IS NULL")
            .bind(report_id)
            .execute(db.system())
            .await
            .map_err(db_err)?
            .rows_affected();
        let Some(link) = places::by_id(db, link_id, place_id).await? else {
            continue;
        };
        if claimed == 0 {
            continue;
        }
        match clients
            .send(&link, &Outgoing::markdown(format!("⏳ {content}")))
            .await
        {
            Ok(_) => sent += 1,
            Err(e) => {
                tracing::info!(channel = link.channel.as_str(), error = %e.message, "progress report not sent")
            }
        }
    }

    let waiting: Vec<Waiting> = sqlx::query_as(
        // Those asked at the same time make one message, of the first that still waits.
        "SELECT a.id, c.link_id, c.place_id,
                (SELECT string_agg(b.summary, E'\n' ORDER BY b.created_at, b.id) FROM approvals b
                  WHERE coalesce(b.batch_id, b.id) = coalesce(a.batch_id, a.id) AND b.status = 'pending'),
                u.locale, a.question IS NOT NULL,
                a.question->>'phone' IS NOT NULL
         FROM approvals a JOIN chat_runs c ON c.run_id = a.run_id JOIN users u ON u.id = c.user_id
         WHERE a.status = 'pending' AND a.expires_at > now()
           AND NOT EXISTS (SELECT 1 FROM chat_prompts p JOIN approvals b ON b.id = p.approval_id
                            WHERE coalesce(b.batch_id, b.id) = coalesce(a.batch_id, a.id))
           AND NOT EXISTS (SELECT 1 FROM approvals b
                            WHERE b.batch_id = a.batch_id AND b.status = 'pending'
                              AND (b.created_at, b.id) < (a.created_at, a.id))
         ORDER BY a.created_at LIMIT 50",
    )
    .fetch_all(db.system())
    .await
    .map_err(db_err)?;
    for (approval_id, link_id, place_id, summary, locale, question, phone) in waiting {
        let Some(link) = places::by_id(db, link_id, place_id).await? else {
            continue;
        };
        let inserted = sqlx::query(
            "INSERT INTO chat_prompts (approval_id, tenant_id, user_id, link_id) VALUES ($1, $2, $3, $4)
             ON CONFLICT DO NOTHING",
        )
        .bind(approval_id)
        .bind(link.tenant_id)
        .bind(link.user_id)
        .bind(link.id)
        .execute(db.system())
        .await
        .map_err(db_err)?
        .rows_affected();
        if inserted == 0 {
            continue;
        }
        let w = words(&locale);
        let out = if question {
            // Answered in a form, which a chat does not have, or by the phone itself.
            let how = if phone { w.phone } else { w.question };
            Outgoing::text(format!("{how}\n\n{summary}"))
        } else if link.approvals {
            Outgoing {
                text: fill(w.asks, &[("summary", &summary)]),
                buttons: vec![
                    Button {
                        label: w.allow.into(),
                        data: format!("{APPROVAL}{approval_id}:y"),
                    },
                    Button {
                        label: w.deny.into(),
                        data: format!("{APPROVAL}{approval_id}:n"),
                    },
                ],
                ..Outgoing::default()
            }
        } else {
            Outgoing::text(fill(w.waits, &[("summary", &summary)]))
        };
        match bragnan_channels::ask(db, clients, &link, &out, w.reply_number).await {
            Ok(r) => {
                sent += 1;
                sqlx::query("UPDATE chat_prompts SET message_ref = $2 WHERE approval_id = $1")
                    .bind(approval_id)
                    .bind((!r.is_empty()).then_some(r))
                    .execute(db.system())
                    .await
                    .map_err(db_err)?;
            }
            Err(e) => {
                tracing::info!(channel = link.channel.as_str(), error = %e.message, "approval request not sent")
            }
        }
    }
    Ok(sent)
}
