//! Live fan-out: one `LISTEN` connection per process relays run notifications to in-process
//! subscribers (SSE handlers). Subscribers authorize access to a run *before* subscribing and then
//! filter by run id; persisted events are always re-read from the database under RLS.

use std::time::Duration;

use bragnan_db::sqlx::{self, PgPool, postgres::PgListener};
use bragnan_files::together;
use serde_json::Value;
use tokio::sync::broadcast;
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

use crate::protocol::{CHANGES_CHANNEL, DELTAS_CHANNEL, EVENTS_CHANNEL};

/// Whom a change concerns.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Whose {
    Person(Uuid),
    /// Everyone in this space.
    Space(Uuid),
}

/// Something changed, without what: whoever may see it reads it under their own rights (ADR-0189).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Change {
    /// `inbox`, `automations`, `computers`, `tables`, `people` or `comments`.
    pub kind: String,
    pub whose: Whose,
    /// The table, for `tables`; the file, for `comments`.
    pub id: Option<Uuid>,
}

impl Change {
    /// `kind:p:<person>` or `kind:s:<space>`, then `:<id>` when it is about one thing.
    fn parse(payload: &str) -> Option<Self> {
        let mut parts = payload.split(':');
        let kind = parts.next()?.to_owned();
        let whose = match parts.next()? {
            "p" => Whose::Person,
            "s" => Whose::Space,
            _ => return None,
        }(parts.next()?.parse().ok()?);
        let id = match parts.next() {
            Some(id) => Some(id.parse().ok()?),
            None => None,
        };
        Some(Self { kind, whose, id })
    }
}

#[derive(Debug, Clone)]
pub enum HubMessage {
    /// A persisted event is available (re-read it from the database).
    Event { run_id: Uuid, seq: i64 },
    /// Ephemeral streamed data (not persisted).
    Delta { run_id: Uuid, data: Value },
    /// Something waits for a computer, or ended, or it was disconnected (ADR-0144).
    Computer(Uuid),
    /// Something happened where a file is written by several people (ADR-0219).
    Room { room: Uuid, what: Value },
    /// Something shown on a screen changed (ADR-0189).
    Changed(Change),
    /// The listener reconnected: subscribers should re-read from their cursor (notifications may
    /// have been missed while disconnected).
    Resync,
}

impl HubMessage {
    pub fn run_id(&self) -> Option<Uuid> {
        match self {
            HubMessage::Event { run_id, .. } | HubMessage::Delta { run_id, .. } => Some(*run_id),
            HubMessage::Computer(_)
            | HubMessage::Changed(_)
            | HubMessage::Room { .. }
            | HubMessage::Resync => None,
        }
    }
}

#[derive(Clone)]
pub struct EventHub {
    tx: broadcast::Sender<HubMessage>,
}

fn parse(channel: &str, payload: &str) -> Option<HubMessage> {
    match channel {
        EVENTS_CHANNEL => {
            let (run, seq) = payload.split_once(':')?;
            Some(HubMessage::Event {
                run_id: run.parse().ok()?,
                seq: seq.parse().ok()?,
            })
        }
        DELTAS_CHANNEL => {
            let v: Value = serde_json::from_str(payload).ok()?;
            let run_id = v.get("run_id")?.as_str()?.parse().ok()?;
            Some(HubMessage::Delta {
                run_id,
                data: v.get("data")?.clone(),
            })
        }
        crate::computers::CHANNEL => Some(HubMessage::Computer(payload.parse().ok()?)),
        together::CHANNEL => {
            let what: Value = serde_json::from_str(payload).ok()?;
            let room = what.get("room")?.as_str()?.parse().ok()?;
            Some(HubMessage::Room { room, what })
        }
        CHANGES_CHANNEL => Some(HubMessage::Changed(Change::parse(payload)?)),
        _ => None,
    }
}

impl EventHub {
    /// Starts the listener task; it reconnects with backoff until `shutdown` fires.
    pub fn spawn(pool: PgPool, shutdown: CancellationToken) -> Self {
        let (tx, _) = broadcast::channel(1024);
        let hub = Self { tx: tx.clone() };
        tokio::spawn(async move {
            let mut backoff = Duration::from_millis(250);
            loop {
                match listen(&pool, &tx, &shutdown).await {
                    Ok(()) => return,
                    Err(e) => {
                        tracing::warn!(error = %e, "run event listener disconnected; reconnecting");
                        tokio::select! {
                            _ = shutdown.cancelled() => return,
                            _ = tokio::time::sleep(backoff) => {}
                        }
                        backoff = (backoff * 2).min(Duration::from_secs(10));
                    }
                }
            }
        });
        hub
    }

    pub fn subscribe(&self) -> broadcast::Receiver<HubMessage> {
        self.tx.subscribe()
    }
}

async fn listen(
    pool: &PgPool,
    tx: &broadcast::Sender<HubMessage>,
    shutdown: &CancellationToken,
) -> Result<(), sqlx::Error> {
    let mut listener = PgListener::connect_with(pool).await?;
    listener
        .listen_all([
            EVENTS_CHANNEL,
            DELTAS_CHANNEL,
            CHANGES_CHANNEL,
            crate::computers::CHANNEL,
            together::CHANNEL,
        ])
        .await?;
    let _ = tx.send(HubMessage::Resync);
    loop {
        tokio::select! {
            _ = shutdown.cancelled() => return Ok(()),
            n = listener.recv() => {
                let n = n?;
                if let Some(msg) = parse(n.channel(), n.payload()) {
                    let _ = tx.send(msg);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    #[test]
    fn parses_notifications() {
        let id = Uuid::new_v4();
        match parse(EVENTS_CHANNEL, &format!("{id}:7")).unwrap() {
            HubMessage::Event { run_id, seq } => assert_eq!((run_id, seq), (id, 7)),
            other => panic!("{other:?}"),
        }
        let delta = serde_json::json!({ "run_id": id, "data": { "text": "hi" } }).to_string();
        match parse(DELTAS_CHANNEL, &delta).unwrap() {
            HubMessage::Delta { run_id, data } => {
                assert_eq!((run_id, data["text"].as_str()), (id, Some("hi")))
            }
            other => panic!("{other:?}"),
        }
        assert!(matches!(
            parse(crate::computers::CHANNEL, &id.to_string()),
            Some(HubMessage::Computer(computer)) if computer == id
        ));
        let change = serde_json::json!({ "room": id, "seq": 4 }).to_string();
        match parse(together::CHANNEL, &change).unwrap() {
            HubMessage::Room { room, what } => assert_eq!((room, what["seq"].as_i64()), (id, Some(4))),
            other => panic!("{other:?}"),
        }
        let table = Uuid::new_v4();
        assert!(matches!(
            parse(CHANGES_CHANNEL, &format!("tables:s:{id}:{table}")),
            Some(HubMessage::Changed(c)) if c.kind == "tables" && c.whose == Whose::Space(id) && c.id == Some(table)
        ));
        assert!(matches!(
            parse(CHANGES_CHANNEL, &format!("inbox:p:{id}")),
            Some(HubMessage::Changed(c)) if c.whose == Whose::Person(id) && c.id.is_none()
        ));
        for other in ["inbox", "inbox:x:1", "inbox:p:1"] {
            assert!(parse(CHANGES_CHANNEL, other).is_none(), "{other}");
        }
        assert!(parse(EVENTS_CHANNEL, "garbage").is_none());
        assert!(parse("other", "x").is_none());
    }
}
