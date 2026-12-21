//! What a process sends through a connection another worker holds ([`ChatChannel::held`]): an
//! IRC server lets the bot's nickname in once, so the worker that reads the chats is the only one
//! that can write to them. The others leave the message in `chat_sends`; that worker sends it
//! within seconds ([`drain`]), in order. What waited a day is dropped.

use bragnan_core::error::Error;
use bragnan_db::{Db, db_err, sqlx};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::channel::{Channel, ChatChannel};
use crate::{Button, Outgoing};

/// At most this many sent at each turn of the worker's loop.
const BATCH: i64 = 20;

#[derive(Serialize, Deserialize)]
struct Stored {
    text: String,
    #[serde(default)]
    buttons: Vec<(String, String)>,
    #[serde(default)]
    heading: Option<String>,
    #[serde(default)]
    thread: Option<String>,
    #[serde(default)]
    markdown: bool,
}

fn stored(out: &Outgoing) -> Stored {
    Stored {
        text: out.text.clone(),
        buttons: out
            .buttons
            .iter()
            .map(|b| (b.label.clone(), b.data.clone()))
            .collect(),
        heading: out.heading.clone(),
        thread: out.thread.clone(),
        markdown: out.markdown,
    }
}

fn outgoing(s: Stored) -> Outgoing {
    Outgoing {
        text: s.text,
        buttons: s
            .buttons
            .into_iter()
            .map(|(label, data)| Button { label, data })
            .collect(),
        choose: None,
        heading: s.heading,
        thread: s.thread,
        markdown: s.markdown,
    }
}

/// Leaves a message for the worker that holds the connection.
pub(crate) async fn put(db: &Db, channel: Channel, to: &str, out: &Outgoing) -> Result<(), Error> {
    let message = serde_json::to_value(stored(out)).map_err(Error::internal)?;
    sqlx::query("INSERT INTO chat_sends (channel, recipient, message) VALUES ($1, $2, $3)")
        .bind(channel.as_str())
        .bind(to)
        .bind(message)
        .execute(db.system())
        .await
        .map_err(db_err)?;
    Ok(())
}

/// Sends what other processes left for `app`; returns how many were sent. A message the app
/// refuses is dropped (it would be refused again), and so is one that waited a day.
pub async fn drain(db: &Db, app: &dyn ChatChannel) -> Result<u64, Error> {
    let channel = app.channel();
    sqlx::query("DELETE FROM chat_sends WHERE channel = $1 AND created_at < now() - interval '1 day'")
        .bind(channel.as_str())
        .execute(db.system())
        .await
        .map_err(db_err)?;
    let mut rows: Vec<(i64, String, Value)> = sqlx::query_as(
        "WITH next AS (SELECT id FROM chat_sends WHERE channel = $1 ORDER BY id LIMIT $2
                       FOR UPDATE SKIP LOCKED)
         DELETE FROM chat_sends s USING next WHERE s.id = next.id
         RETURNING s.id, s.recipient, s.message",
    )
    .bind(channel.as_str())
    .bind(BATCH)
    .fetch_all(db.system())
    .await
    .map_err(db_err)?;
    rows.sort_by_key(|r| r.0);
    let mut sent = 0;
    for (_, to, message) in rows {
        let Ok(s) = serde_json::from_value::<Stored>(message) else {
            continue;
        };
        match app.send(&to, &outgoing(s)).await {
            Ok(_) => sent += 1,
            Err(e) => tracing::info!(channel = channel.as_str(), error = %e.message, "chat message not sent"),
        }
    }
    Ok(sent)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn a_message_is_kept_whole() {
        let mut out = Outgoing::markdown("**Done**").headed("Trip");
        out.buttons = vec![Button {
            label: "Yes".into(),
            data: "a:1".into(),
        }];
        let back = outgoing(serde_json::from_value(serde_json::to_value(stored(&out)).unwrap()).unwrap());
        assert_eq!(back, out);
    }
}
