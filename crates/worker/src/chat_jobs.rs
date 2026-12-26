//! Chat apps (C-002, ADR-0101): background loops of the worker.
//!
//! - Updates: a chat app that sends webhooks has its address registered (when it has a way to);
//!   one that is polled (Telegram without a webhook secret) is polled by one worker at a time
//!   (a PostgreSQL advisory lock per chat app).
//! - Menu: the commands are given to the chat apps that show them beside their message box.
//! - Receive: voice messages, pictures and files are fetched, then their request starts (ADR-0184).
//! - Relay, every two seconds: answers of finished runs and approval requests go back to chats.

use std::sync::Arc;
use std::time::Duration;

use bragnan_agent::chat_files::{RECEIVE_KIND, Receiver};
use bragnan_agent::{chat, chat_commands};
use bragnan_channels::{ChatChannel, Clients};
use bragnan_db::{Db, sqlx};
use bragnan_queue::{ClaimedJob, Handler, HandlerFuture, JobContext, JobError};
use serde::Deserialize;
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

#[derive(Deserialize)]
struct Received {
    id: Uuid,
    link_id: Uuid,
    #[serde(default)]
    place_id: Option<Uuid>,
}

/// The files of a chat message.
pub struct Receive(pub Receiver);

impl Handler for Receive {
    fn kind(&self) -> &'static str {
        RECEIVE_KIND
    }

    fn handle(&self, job: ClaimedJob, _ctx: JobContext) -> HandlerFuture {
        let receiver = self.0.clone();
        Box::pin(async move {
            let r: Received =
                serde_json::from_value(job.payload).map_err(|e| JobError::Permanent(e.to_string()))?;
            receiver
                .receive(r.id, r.link_id, r.place_id)
                .await
                .map_err(|e| JobError::Retryable(e.message))
        })
    }
}

/// The advisory lock held by the worker that polls a chat app: "brag" then a hash of its name.
fn poll_lock(channel: &str) -> i64 {
    // FNV-1a, 32 bits: the same on every worker and every version.
    let hash = channel.bytes().fold(0x811c_9dc5_u32, |h, b| {
        (h ^ u32::from(b)).wrapping_mul(0x0100_0193)
    });
    (0x6272_6167_i64 << 32) | i64::from(hash)
}

/// Runs until `shutdown`; does nothing without chat apps.
pub async fn run(db: Db, clients: Clients, public_url: String, shutdown: CancellationToken) {
    if !clients.any() {
        return;
    }
    let mut receivers = Vec::new();
    for app in clients.all() {
        let app = app.clone();
        let (db, clients, shutdown) = (db.clone(), clients.clone(), shutdown.clone());
        let url = bragnan_channels::webhook_url(&public_url, app.channel().as_str());
        receivers.push(tokio::spawn(async move {
            if app.polls() {
                poll(&db, &clients, &app, &shutdown).await;
            } else if let Err(e) = app.set_webhook(Some(&url)).await {
                tracing::warn!(channel = app.channel().as_str(), error = %e.message, "could not register the webhook");
            }
        }));
    }
    receivers.push(tokio::spawn(give_menus(
        db.clone(),
        clients.clone(),
        shutdown.clone(),
    )));
    let mut tick = tokio::time::interval(Duration::from_secs(2));
    let mut pruned = tokio::time::Instant::now();
    loop {
        tokio::select! {
            _ = shutdown.cancelled() => break,
            _ = tick.tick() => {}
        }
        if let Err(e) = chat::relay(&db, &clients).await {
            tracing::warn!(error = %e, "chat relay failed");
        }
        if pruned.elapsed() > Duration::from_secs(3600) {
            pruned = tokio::time::Instant::now();
            let _ = bragnan_channels::prune_updates(&db).await;
        }
    }
    // Each lets go of its lock by itself; one that does not answer in time is dropped with its
    // connection, which lets go of it too.
    for mut r in receivers {
        if tokio::time::timeout(Duration::from_secs(10), &mut r)
            .await
            .is_err()
        {
            r.abort();
        }
    }
}

/// How long to wait before giving a menu again to an app that did not take it: three times, then not
/// before Bragnan starts again. Without it, `/help` still lists the commands.
const MENU_TRIES: [Duration; 3] = [
    Duration::from_secs(10),
    Duration::from_secs(120),
    Duration::from_secs(1800),
];

/// Gives the list of the commands to the apps that have a menu for it, once each time Bragnan starts: a
/// new version may have other commands, or say them in another way.
async fn give_menus(db: Db, clients: Clients, shutdown: CancellationToken) {
    let first = chat_commands::main_language(&db)
        .await
        .unwrap_or_else(|_| "en".into());
    let menus = chat_commands::menus(&first);
    let mut left: Vec<_> = clients.all().cloned().collect();
    for wait in std::iter::once(Duration::ZERO).chain(MENU_TRIES) {
        tokio::select! {
            _ = shutdown.cancelled() => return,
            _ = tokio::time::sleep(wait) => {}
        }
        let mut again = Vec::new();
        for app in left {
            if let Err(e) = app.set_menu(&menus).await {
                tracing::info!(channel = app.channel().as_str(), error = %e.message, "the menu of commands was not taken");
                again.push(app);
            }
        }
        if again.is_empty() {
            return;
        }
        left = again;
    }
}

/// Polls a chat app while this worker holds its lock (one poller per instance: Telegram refuses
/// two at once).
async fn poll(db: &Db, clients: &Clients, app: &Arc<dyn ChatChannel>, shutdown: &CancellationToken) {
    let channel = app.channel();
    loop {
        if shutdown.is_cancelled() {
            return;
        }
        let mut conn = match db.system().acquire().await {
            Ok(c) => c,
            Err(_) => {
                tokio::time::sleep(Duration::from_secs(10)).await;
                continue;
            }
        };
        let locked: bool = sqlx::query_scalar("SELECT pg_try_advisory_lock($1)")
            .bind(poll_lock(channel.as_str()))
            .fetch_one(&mut *conn)
            .await
            .unwrap_or(false);
        if !locked {
            drop(conn);
            tokio::select! {
                _ = shutdown.cancelled() => return,
                _ = tokio::time::sleep(Duration::from_secs(30)) => continue,
            }
        }
        // The lock belongs to this connection: it never goes back to the pool still holding it.
        conn.close_on_drop();
        // Polling needs the webhook removed (it may be left from an earlier configuration).
        if let Err(e) = app.set_webhook(None).await {
            tracing::warn!(channel = channel.as_str(), error = %e.message, "chat app unavailable");
        }
        let mut cursor = String::new();
        let mut failures = 0u32;
        loop {
            let got = tokio::select! {
                _ = shutdown.cancelled() => break,
                got = app.poll(&cursor) => got,
            };
            match got {
                Ok((updates, after)) => {
                    failures = 0;
                    cursor = after;
                    for u in updates {
                        if let Err(e) = chat::handle(db, clients, channel, u).await {
                            tracing::warn!(channel = channel.as_str(), error = %e, "chat update not handled");
                        }
                    }
                    // What other workers left for the connection this one holds.
                    if app.held()
                        && let Err(e) = bragnan_channels::outbox::drain(db, app.as_ref()).await
                    {
                        tracing::warn!(channel = channel.as_str(), error = %e, "chat messages not sent");
                    }
                }
                Err(e) => {
                    failures = failures.saturating_add(1);
                    tracing::info!(channel = channel.as_str(), error = %e.message, "chat updates unavailable");
                    let wait = Duration::from_secs(u64::from(failures.min(6)) * 5);
                    tokio::select! {
                        _ = shutdown.cancelled() => break,
                        _ = tokio::time::sleep(wait) => {}
                    }
                }
            }
        }
        let _ = sqlx::query("SELECT pg_advisory_unlock($1)")
            .bind(poll_lock(channel.as_str()))
            .execute(&mut *conn)
            .await;
        return;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_chat_app_has_its_own_lock() {
        let locks: Vec<i64> = bragnan_channels::ALL
            .iter()
            .map(|c| poll_lock(c.as_str()))
            .collect();
        let mut unique = locks.clone();
        unique.sort_unstable();
        unique.dedup();
        assert_eq!(unique.len(), locks.len());
        assert_eq!(poll_lock("telegram"), poll_lock("telegram"));
        assert_eq!(
            bragnan_channels::webhook_path("telegram"),
            "/api/v1/channels/telegram/webhook"
        );
    }
}
