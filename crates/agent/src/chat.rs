//! Talking to the assistant from Telegram or WhatsApp (C-002, ADR-0022).
//!
//! [`handle`] takes one thing a person did in a chat: a link code, `/stop`, a message (which
//! starts a run like one typed in the app, with the same permissions) or an approval button.
//! [`relay`] runs every few seconds in the worker: it sends the answer of finished runs back to
//! their chat, what long ones found on the way, and the approval requests of waiting runs, with
//! Allow / Deny buttons when the person allowed approvals from that chat.
//!
//! Every update is handled once (`chat_updates`). An unlinked chat only ever gets instructions.

use bragnan_channels::links::{self, Link};
use bragnan_channels::{Button, Channel, Clients, Inbound, Outgoing, first_time};
use bragnan_core::error::{Error, ErrorKind};
use bragnan_db::{Db, db_err, sqlx};
use bragnan_views::Shows;
use uuid::Uuid;

use crate::approvals::{self, Remember};
use crate::runs::{self, StartRun};

const NOT_LINKED: &str = "This chat is not linked to a Bragnan account. In Bragnan, open My Bragnan → \
                          Chats, make a link code and send it here.";
const BAD_CODE: &str =
    "This code is not valid or has expired. Make a new one in Bragnan: My Bragnan → Chats.";
const LINKED: &str = "This chat is now linked to your Bragnan account. Write here to talk to your assistant. \
                      Send /stop to unlink it.";
const UNLINKED: &str = "This chat is no longer linked to Bragnan.";
const TEXT_ONLY: &str = "Here I read text messages. Send photos, voice notes and files from the Bragnan app.";

/// Prefix of approval button data: `a:<approval id>:y` or `a:<approval id>:n`.
const APPROVAL: &str = "a:";
/// Prefix of the data of an answer to press: `c:<run id>:<place in the list>`.
const CHOICE: &str = "c:";

async fn reply(clients: &Clients, channel: Channel, to: &str, out: Outgoing) {
    let sent = match channel {
        Channel::Telegram => match &clients.telegram {
            Some(t) => t.send(to, &out).await.map(|_| ()),
            None => Ok(()),
        },
        // An unlinked WhatsApp number just wrote to us, so the 24-hour window is open.
        Channel::Whatsapp => match &clients.whatsapp {
            Some(w) => w.send(to, &out).await.map(|_| ()),
            None => Ok(()),
        },
    };
    if let Err(e) = sent {
        tracing::info!(channel = channel.as_str(), error = %e.message, "chat reply not sent");
    }
}

/// Handles one update from a chat.
pub async fn handle(db: &Db, clients: &Clients, channel: Channel, inbound: Inbound) -> Result<(), Error> {
    if !first_time(db, channel, inbound.update_id()).await? {
        return Ok(());
    }
    let from = inbound.from().to_owned();
    match inbound {
        Inbound::Text { text, name, .. } => {
            if let Some(code) = links::code_in(&text) {
                let answer = match links::redeem(db, channel, &code, &from, &name).await {
                    Ok(Some(_)) => LINKED.to_owned(),
                    // A linked person writing one word that looks like a code ("STRENGTH") is
                    // talking to the assistant, unless they said it was a code.
                    Ok(None) if !explicit_code(&text) => match links::find(db, channel, &from).await? {
                        Some(link) => return start(db, clients, &link, text, None).await,
                        None => BAD_CODE.to_owned(),
                    },
                    Ok(None) => BAD_CODE.to_owned(),
                    Err(e) if e.kind == ErrorKind::Conflict => e.message,
                    Err(e) => return Err(e),
                };
                reply(clients, channel, &from, Outgoing::text(answer)).await;
                return Ok(());
            }
            if links::is_stop(&text) {
                let answer = if links::unlink_chat(db, channel, &from).await? {
                    UNLINKED
                } else {
                    NOT_LINKED
                };
                reply(clients, channel, &from, Outgoing::text(answer)).await;
                return Ok(());
            }
            let Some(link) = links::find(db, channel, &from).await? else {
                reply(clients, channel, &from, Outgoing::text(NOT_LINKED)).await;
                return Ok(());
            };
            start(db, clients, &link, text, None).await
        }
        Inbound::Button {
            data,
            callback_id,
            message_ref,
            ..
        } => {
            let link = links::find(db, channel, &from).await?;
            if let (Some(link), Some(rest)) = (&link, data.strip_prefix(CHOICE)) {
                if let (Some(t), Some(id)) = (&clients.telegram, callback_id.as_deref()) {
                    t.answer_button(id, None).await;
                }
                return choose(db, clients, link, rest, message_ref.as_deref()).await;
            }
            let notice = match (&link, data.strip_prefix(APPROVAL)) {
                (None, _) => Some(NOT_LINKED.to_owned()),
                (Some(link), Some(rest)) => {
                    Some(answer_approval(db, clients, link, rest, message_ref.as_deref()).await?)
                }
                (Some(_), None) => None,
            };
            if let (Some(t), Some(id)) = (&clients.telegram, callback_id.as_deref()) {
                t.answer_button(id, notice.as_deref()).await;
            } else if let Some(n) = notice {
                reply(clients, channel, &from, Outgoing::text(n)).await;
            }
            Ok(())
        }
        Inbound::Other { .. } => {
            let answer = if links::find(db, channel, &from).await?.is_some() {
                TEXT_ONLY
            } else {
                NOT_LINKED
            };
            reply(clients, channel, &from, Outgoing::text(answer)).await;
            Ok(())
        }
    }
}

fn explicit_code(text: &str) -> bool {
    let t = text.trim_start();
    t.starts_with('/') || t.get(..4).is_some_and(|w| w.eq_ignore_ascii_case("link"))
}

/// Starts a run for a message from a linked chat, like a message typed in the app.
///
/// `follows`: the run whose question it answers; it goes on in the same conversation and subject.
async fn start(
    db: &Db,
    clients: &Clients,
    link: &Link,
    text: String,
    follows: Option<Place>,
) -> Result<(), Error> {
    let scope = link.scope();
    let (conversation_id, context_id) = follows.map_or((None, None), |(c, x)| (Some(c), x));
    let run = match runs::start(
        db,
        scope,
        StartRun {
            text,
            conversation_id,
            context_id,
            ..Default::default()
        },
    )
    .await
    {
        Ok((run, _)) => run,
        Err(e) if e.kind != ErrorKind::Internal => {
            // Stopped agent, budget, invalid text…: the person learns why where they wrote.
            let _ = clients.send(link, &Outgoing::text(e.message)).await;
            return Ok(());
        }
        Err(e) => return Err(e),
    };
    let mut tx = db.scoped(scope).await?;
    sqlx::query("INSERT INTO chat_runs (run_id, tenant_id, user_id, link_id) VALUES ($1, $2, $3, $4)")
        .bind(run.id)
        .bind(scope.tenant_id)
        .bind(scope.user_id)
        .bind(link.id)
        .execute(&mut *tx)
        .await
        .map_err(db_err)?;
    tx.commit().await.map_err(db_err)?;
    if let (Channel::Telegram, Some(t)) = (link.channel, &clients.telegram) {
        t.typing(&link.external_id).await;
    }
    Ok(())
}

/// Where a run is: its conversation, and its subject when it has one.
type Place = (Uuid, Option<Uuid>);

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
    let found: Option<(Uuid, Option<Uuid>, String, String)> = sqlx::query_as(
        "SELECT r.conversation_id, r.context_id, u.locale, m.content
         FROM runs r JOIN users u ON u.id = r.user_id JOIN messages m ON m.run_id = r.id AND m.role = 'agent'
         WHERE r.id = $1 AND r.user_id = $2 ORDER BY m.created_at DESC LIMIT 1",
    )
    .bind(run)
    .bind(link.user_id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(db_err)?;
    tx.commit().await.map_err(db_err)?;
    let Some((conversation, context, locale, answer)) = found else {
        return Ok(());
    };
    let words = &bragnan_notify::text::texts(&locale).views;
    let Some(asked) = bragnan_views::plain(&answer, words, &locale, SHOWS).choices else {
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
    start(db, clients, link, option.clone(), Some((conversation, context))).await
}

/// Sends an answer: its charts as pictures, its text, then its last question with buttons.
async fn send_answer(
    clients: &Clients,
    link: &Link,
    locale: &str,
    run_id: Uuid,
    answer: &str,
) -> Result<(), Error> {
    let t = bragnan_notify::text::texts(locale);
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
        clients.send(link, &out).await?;
    }
    Ok(())
}

/// Answers an approval from a button; returns what to tell the person.
async fn answer_approval(
    db: &Db,
    clients: &Clients,
    link: &Link,
    rest: &str,
    message_ref: Option<&str>,
) -> Result<String, Error> {
    let Some((id, choice)) = rest.split_once(':') else {
        return Ok("This button is not valid.".into());
    };
    let (Ok(id), approve) = (Uuid::parse_str(id), choice == "y") else {
        return Ok("This button is not valid.".into());
    };
    if !link.approvals {
        return Ok("Approvals from this chat are turned off. Answer in the Bragnan app.".into());
    }
    // Scoped to the chat's owner: an approval of anyone else is not found.
    match approvals::decide(db, link.scope(), id, approve, Remember::Once, None).await {
        Ok(a) => {
            let text = format!(
                "{} {}",
                if approve { "✅ Allowed:" } else { "⛔ Denied:" },
                a.summary
            );
            if let Some(m) = message_ref {
                clients.settle(link, m, &text).await;
            }
            Ok(if approve { "Allowed." } else { "Denied." }.into())
        }
        Err(e) if matches!(e.kind, ErrorKind::Conflict | ErrorKind::NotFound) => Ok(e.message),
        Err(e) => Err(e),
    }
}

type Finished = (Uuid, Uuid, String, Option<String>, Option<String>, String);
type Report = (Uuid, Uuid, String);
type Waiting = (Uuid, Uuid, String);

/// Sends answers of finished runs and approval requests of waiting ones (system path).
pub async fn relay(db: &Db, clients: &Clients) -> Result<u64, Error> {
    let mut sent = 0;
    let finished: Vec<Finished> = sqlx::query_as(
        "SELECT c.run_id, c.link_id, r.status::text, r.error_message,
                (SELECT m.content FROM messages m WHERE m.run_id = r.id AND m.role = 'agent'
                 ORDER BY m.created_at DESC LIMIT 1), u.locale
         FROM chat_runs c JOIN runs r ON r.id = c.run_id JOIN users u ON u.id = c.user_id
         WHERE c.replied_at IS NULL AND r.status IN ('succeeded', 'failed', 'cancelled')
         ORDER BY c.created_at LIMIT 50",
    )
    .fetch_all(db.system())
    .await
    .map_err(db_err)?;
    for (run_id, link_id, status, error, answer, locale) in finished {
        // Marked first: an answer is never sent twice, even if sending fails.
        let claimed =
            sqlx::query("UPDATE chat_runs SET replied_at = now() WHERE run_id = $1 AND replied_at IS NULL")
                .bind(run_id)
                .execute(db.system())
                .await
                .map_err(db_err)?
                .rows_affected();
        let Some(link) = links::by_id(db, link_id).await? else {
            continue;
        };
        if claimed == 0 {
            continue;
        }
        let out = match (status.as_str(), answer) {
            ("succeeded", Some(a)) if !a.trim().is_empty() => {
                match send_answer(clients, &link, &locale, run_id, &a).await {
                    Ok(()) => sent += 1,
                    Err(e) => {
                        tracing::info!(channel = link.channel.as_str(), error = %e.message, "chat answer not sent")
                    }
                }
                continue;
            }
            ("succeeded", _) => Outgoing::text("Done."),
            ("cancelled", _) => Outgoing::text("Stopped."),
            (_, _) => Outgoing::text(format!(
                "I could not finish this{}",
                error.map(|e| format!(": {e}")).unwrap_or_else(|| ".".into())
            )),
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
        "SELECT p.id, c.link_id, p.content
         FROM run_reports p JOIN chat_runs c ON c.run_id = p.run_id
         WHERE p.sent_at IS NULL AND c.replied_at IS NULL AND p.created_at > now() - interval '1 day'
         ORDER BY p.created_at LIMIT 50",
    )
    .fetch_all(db.system())
    .await
    .map_err(db_err)?;
    for (report_id, link_id, content) in reports {
        // Marked first: a report is never sent twice, even if sending fails.
        let claimed = sqlx::query("UPDATE run_reports SET sent_at = now() WHERE id = $1 AND sent_at IS NULL")
            .bind(report_id)
            .execute(db.system())
            .await
            .map_err(db_err)?
            .rows_affected();
        let Some(link) = links::by_id(db, link_id).await? else {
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
        "SELECT a.id, c.link_id, a.summary
         FROM approvals a JOIN chat_runs c ON c.run_id = a.run_id
         WHERE a.status = 'pending' AND a.expires_at > now()
           AND NOT EXISTS (SELECT 1 FROM chat_prompts p WHERE p.approval_id = a.id)
         ORDER BY a.created_at LIMIT 50",
    )
    .fetch_all(db.system())
    .await
    .map_err(db_err)?;
    for (approval_id, link_id, summary) in waiting {
        let Some(link) = links::by_id(db, link_id).await? else {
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
        let out = if link.approvals {
            Outgoing {
                text: format!("Your assistant asks: {summary}"),
                buttons: vec![
                    Button {
                        label: "Allow".into(),
                        data: format!("{APPROVAL}{approval_id}:y"),
                    },
                    Button {
                        label: "Deny".into(),
                        data: format!("{APPROVAL}{approval_id}:n"),
                    },
                ],
                ..Outgoing::default()
            }
        } else {
            Outgoing::text(format!(
                "Your assistant waits for your approval in the Bragnan app: {summary}"
            ))
        };
        match clients.send(&link, &out).await {
            Ok(r) => {
                sent += 1;
                sqlx::query("UPDATE chat_prompts SET message_ref = $2 WHERE approval_id = $1")
                    .bind(approval_id)
                    .bind(r)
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
