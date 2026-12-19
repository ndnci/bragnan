//! Chat apps (C-002): background loops of the worker.
//!
//! - Telegram updates: with a webhook secret the API receives them and the worker only registers
//!   the webhook; otherwise one worker at a time (PostgreSQL advisory lock) long-polls Telegram.
//! - Relay, every two seconds: answers of finished runs and approval requests go back to chats.

use std::time::Duration;

use bragnan_agent::chat;
use bragnan_channels::{Channel, Clients};
use bragnan_db::{Db, sqlx};
use tokio_util::sync::CancellationToken;

/// Advisory lock key held by the worker that polls Telegram.
const POLL_LOCK: i64 = 0x6272_6167_7467_6c31; // "bragtgl1"
pub const WEBHOOK_PATH: &str = "/api/v1/channels/telegram/webhook";

/// Runs until `shutdown`; does nothing without chat apps.
pub async fn run(db: Db, clients: Clients, public_url: String, shutdown: CancellationToken) {
    if !clients.any() {
        return;
    }
    let poller = clients.telegram.clone().map(|t| {
        let (db, clients, shutdown) = (db.clone(), clients.clone(), shutdown.clone());
        tokio::spawn(async move {
            if t.uses_webhook() {
                let url = format!("{}{WEBHOOK_PATH}", public_url.trim_end_matches('/'));
                if let Err(e) = t.set_webhook(Some(&url)).await {
                    tracing::warn!(error = %e.message, "could not register the Telegram webhook");
                }
            } else {
                poll_telegram(&db, &clients, &shutdown).await;
            }
        })
    });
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
    // It lets go of the lock by itself; one that does not answer in time is dropped with its
    // connection, which lets go of it too.
    if let Some(mut p) = poller
        && tokio::time::timeout(Duration::from_secs(10), &mut p)
            .await
            .is_err()
    {
        p.abort();
    }
}

/// Long-polls Telegram while this worker holds the lock (one poller per instance: Telegram
/// refuses two at once).
async fn poll_telegram(db: &Db, clients: &Clients, shutdown: &CancellationToken) {
    let Some(t) = clients.telegram.clone() else {
        return;
    };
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
            .bind(POLL_LOCK)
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
        if let Err(e) = t.set_webhook(None).await {
            tracing::warn!(error = %e.message, "Telegram is unavailable");
        }
        let mut offset = 0;
        let mut failures = 0u32;
        loop {
            let got = tokio::select! {
                _ = shutdown.cancelled() => break,
                got = t.updates(offset) => got,
            };
            match got {
                Ok((updates, next)) => {
                    failures = 0;
                    offset = next;
                    for u in updates {
                        if let Err(e) = chat::handle(db, clients, Channel::Telegram, u).await {
                            tracing::warn!(error = %e, "Telegram update not handled");
                        }
                    }
                }
                Err(e) => {
                    failures = failures.saturating_add(1);
                    tracing::info!(error = %e.message, "Telegram updates unavailable");
                    let wait = Duration::from_secs(u64::from(failures.min(6)) * 5);
                    tokio::select! {
                        _ = shutdown.cancelled() => break,
                        _ = tokio::time::sleep(wait) => {}
                    }
                }
            }
        }
        let _ = sqlx::query("SELECT pg_advisory_unlock($1)")
            .bind(POLL_LOCK)
            .execute(&mut *conn)
            .await;
        return;
    }
}
