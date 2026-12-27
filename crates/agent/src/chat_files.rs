//! Voice messages, pictures and files sent from a chat app (ADR-0184).
//!
//! [`keep`] writes down what a message carries and leaves; a job of the worker, [`Receiver::receive`], then
//! fetches the files, writes down what is said in the voice messages, puts the others in Files, and starts
//! one request with all of it. Several messages sent together (an album) are one request: the job waits
//! [`GATHER`] and takes everything that came meanwhile.

use std::sync::Arc;

use bragnan_channels::links::Link;
use bragnan_channels::media::{Attached, MAX_BYTES};
use bragnan_channels::{Clients, Outgoing, places};
use bragnan_core::config::Mode;
use bragnan_core::error::{Error, ErrorKind};
use bragnan_db::{Db, Tx, db_err, sqlx};
use bragnan_files::{Limits, Stores, Upload};
use bragnan_notify::text::{ChatTexts, fill, texts};
use bragnan_queue::{NewJob, Queue};
use bragnan_vault::Envelope;
use serde_json::json;
use time::{Duration, OffsetDateTime};
use uuid::Uuid;

use crate::runs::MAX_ATTACHMENTS;
use crate::voice;
use crate::voice_local::LocalVoice;

pub const RECEIVE_KIND: &str = "chat.receive";

/// How long the rest of an album is waited for.
const GATHER: Duration = Duration::seconds(2);

/// The folder of Files where they are put, made the first time.
const FOLDER: &str = "From chats";

/// Writes down what a message carries, and asks the worker to fetch it.
pub async fn keep(db: &Db, link: &Link, text: &str, files: &[Attached]) -> Result<(), Error> {
    let id = Uuid::now_v7();
    let mut tx = db.scoped(link.scope()).await?;
    write(&mut tx, link, id, text, files).await?;
    let job = NewJob::new(
        "default",
        RECEIVE_KIND,
        json!({ "id": id, "link_id": link.id, "place_id": link.place_id() }),
    )
    .tenant(link.tenant_id)
    .priority(10)
    .run_at(OffsetDateTime::now_utc() + GATHER)
    .max_attempts(3);
    Queue::enqueue_in(&mut tx, job).await?;
    tx.commit().await.map_err(db_err)
}

async fn write(tx: &mut Tx, link: &Link, id: Uuid, text: &str, files: &[Attached]) -> Result<(), Error> {
    sqlx::query(
        "INSERT INTO chat_received (id, tenant_id, user_id, link_id, words, files, place_id)
         VALUES ($1, $2, $3, $4, $5, $6, $7)",
    )
    .bind(id)
    .bind(link.tenant_id)
    .bind(link.user_id)
    .bind(link.id)
    .bind(text)
    .bind(serde_json::to_value(files).map_err(Error::internal)?)
    .bind(link.place_id())
    .execute(&mut **tx)
    .await
    .map_err(db_err)?;
    Ok(())
}

/// One at a time for a chat: what is added while the job takes what waits would else be seen by neither.
async fn alone(tx: &mut Tx, link: &Link) -> Result<(), Error> {
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended('bragnan.chat_files.' || $1::text, 0))")
        .bind(link.id)
        .execute(&mut **tx)
        .await
        .map_err(db_err)?;
    Ok(())
}

/// Words sent right after files are about them: they go with what is waiting. `false` when nothing is.
pub async fn joins(db: &Db, link: &Link, text: &str) -> Result<bool, Error> {
    let mut tx = db.scoped(link.scope()).await?;
    alone(&mut tx, link).await?;
    let waiting: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM chat_received
          WHERE link_id = $1 AND place_id IS NOT DISTINCT FROM $2 AND taken_by IS NULL)",
    )
    .bind(link.id)
    .bind(link.place_id())
    .fetch_one(&mut *tx)
    .await
    .map_err(db_err)?;
    if waiting {
        write(&mut tx, link, Uuid::now_v7(), text, &[]).await?;
    }
    tx.commit().await.map_err(db_err)?;
    Ok(waiting)
}

/// What the job works with.
#[derive(Clone)]
pub struct Receiver {
    pub db: Db,
    pub clients: Clients,
    pub stores: Arc<Stores>,
    pub limits: Limits,
    pub envelope: Envelope,
    pub mode: Mode,
    pub voice: Option<LocalVoice>,
}

/// What came of the files of a message.
#[derive(Default)]
struct Got {
    /// What was said in the voice messages.
    heard: Vec<String>,
    files: Vec<Uuid>,
    /// What to tell the person, each once.
    trouble: Vec<String>,
}

impl Got {
    fn tell(&mut self, text: String) {
        if !self.trouble.contains(&text) {
            self.trouble.push(text);
        }
    }
}

impl Receiver {
    /// Takes what waits in a chat, `id` being the message the job was made for. A job that starts again
    /// after the worker stopped finds what it had taken.
    pub async fn receive(&self, id: Uuid, link_id: Uuid, place_id: Option<Uuid>) -> Result<(), Error> {
        let Some(link) = places::by_id(&self.db, link_id, place_id).await? else {
            return Ok(());
        };
        let mut tx = self.db.scoped(link.scope()).await?;
        alone(&mut tx, &link).await?;
        let mut rows: Vec<(Uuid, String, serde_json::Value)> = sqlx::query_as(
            "UPDATE chat_received SET taken_by = $2 WHERE link_id = $1 AND place_id IS NOT DISTINCT FROM $3
               AND (taken_by IS NULL OR taken_by = $2)
             RETURNING id, words, files",
        )
        .bind(link.id)
        .bind(id)
        .bind(link.place_id())
        .fetch_all(&mut *tx)
        .await
        .map_err(db_err)?;
        let locale: String = sqlx::query_scalar("SELECT locale FROM users WHERE id = app_user()")
            .fetch_one(&mut *tx)
            .await
            .map_err(db_err)?;
        tx.commit().await.map_err(db_err)?;
        // Taken with the first message of the album.
        if rows.is_empty() {
            return Ok(());
        }
        rows.sort_by_key(|r| r.0);
        self.clients.typing(&link).await;
        let w = &texts(&locale).chat;
        let mut words: Vec<String> = Vec::new();
        let mut got = Got::default();
        let mut left_out = 0usize;
        for (_, text, files) in rows {
            if !text.trim().is_empty() {
                words.push(text);
            }
            let files: Vec<Attached> = serde_json::from_value(files).unwrap_or_default();
            for f in files {
                if !f.voice && got.files.len() >= MAX_ATTACHMENTS {
                    left_out += 1;
                    continue;
                }
                self.take(&link, &f, w, &mut got).await?;
            }
        }
        if left_out > 0 {
            got.tell(fill(
                w.too_many_files,
                &[
                    ("max", &MAX_ATTACHMENTS.to_string()),
                    ("count", &left_out.to_string()),
                ],
            ));
        }
        if !got.trouble.is_empty() {
            self.say(&link, got.trouble.join("\n")).await;
        }
        // What was understood is shown, but where each message is paid for.
        if !got.heard.is_empty() && !link.channel.about().batches {
            self.say(&link, format!("🎙️ « {} »", got.heard.join("\n"))).await;
        }
        words.extend(got.heard);
        if !words.is_empty() || !got.files.is_empty() {
            crate::chat::start_with(&self.db, &self.clients, &link, words.join("\n"), got.files).await?;
        }
        let mut tx = self.db.scoped(link.scope()).await?;
        sqlx::query("DELETE FROM chat_received WHERE link_id = $1 AND taken_by = $2")
            .bind(link.id)
            .bind(id)
            .execute(&mut *tx)
            .await
            .map_err(db_err)?;
        tx.commit().await.map_err(db_err)
    }

    async fn say(&self, link: &Link, text: String) {
        if let Err(e) = self.clients.send(link, &Outgoing::text(text)).await {
            tracing::info!(channel = link.channel.as_str(), error = %e.message, "chat reply not sent");
        }
    }

    /// One file: heard, or put in Files. What goes wrong is told; only the database makes the job fail.
    async fn take(&self, link: &Link, f: &Attached, w: &ChatTexts, got: &mut Got) -> Result<(), Error> {
        let too_big = || {
            fill(
                w.file_too_big,
                &[
                    ("max", &(MAX_BYTES / 1024 / 1024).to_string()),
                    ("url", self.clients.site()),
                ],
            )
        };
        if f.size.is_some_and(|n| n > MAX_BYTES as u64) {
            got.tell(too_big());
            return Ok(());
        }
        let bytes = match self.fetch(link, f).await {
            Ok(b) => b,
            Err(e) if e.kind == ErrorKind::PayloadTooLarge => {
                got.tell(too_big());
                return Ok(());
            }
            Err(e) => {
                tracing::info!(channel = link.channel.as_str(), error = %e.message, "chat file not received");
                let name = f.name.as_deref().unwrap_or(link.channel.title());
                got.tell(fill(
                    w.file_failed,
                    &[("name", name), ("url", self.clients.site())],
                ));
                return Ok(());
            }
        };
        let read = bragnan_files::sniff::sniff(&bytes, f.name.as_deref().unwrap_or_default());
        if f.voice {
            return self.hear(link, f, bytes, read, w, got).await;
        }
        let name = f
            .name
            .as_deref()
            .and_then(bragnan_files::names::clean)
            .unwrap_or_else(|| name_for(read, OffsetDateTime::now_utc()));
        match self.store(link, name, &bytes).await {
            Ok(id) => got.files.push(id),
            // A full storage, a file no longer accepted…: the reason, where the person sent it.
            Err(e) if e.kind != ErrorKind::Internal => got.tell(e.message),
            Err(e) => return Err(e),
        }
        Ok(())
    }

    /// The content of a file, asked once more when the app does not answer.
    async fn fetch(&self, link: &Link, f: &Attached) -> Result<Vec<u8>, Error> {
        let app = self.clients.get(link.channel).ok_or_else(Error::not_found)?;
        match app.fetch(&link.external_id, f, MAX_BYTES).await {
            Err(e) if e.kind == ErrorKind::Unavailable => {
                tokio::time::sleep(std::time::Duration::from_secs(2)).await;
                app.fetch(&link.external_id, f, MAX_BYTES).await
            }
            done => done,
        }
    }

    /// Writes down a voice message with what the person chose for their voice.
    async fn hear(
        &self,
        link: &Link,
        f: &Attached,
        bytes: Vec<u8>,
        read: &str,
        w: &ChatTexts,
        got: &mut Got,
    ) -> Result<(), Error> {
        // A recording in an MP4 container has no picture: it is sent as the sound it is.
        let mime = match (read, f.mime.as_deref()) {
            ("video/mp4", _) => "audio/mp4",
            (t, _) if t.starts_with("audio/") => t,
            (_, Some(said)) if said.starts_with("audio/") => said,
            _ => "audio/ogg",
        };
        let heard = voice::listen(
            &self.db,
            &self.envelope,
            self.mode,
            link.scope(),
            self.voice.as_ref(),
            bytes,
            mime,
        )
        .await;
        match heard {
            Ok(Some(text)) if text.trim().is_empty() => got.tell(w.heard_nothing.to_owned()),
            Ok(Some(text)) => got.heard.push(text.trim().to_owned()),
            Ok(None) => {
                let url = format!("{}/account/voice", self.clients.site().trim_end_matches('/'));
                got.tell(fill(w.no_voice, &[("url", &url)]));
            }
            Err(e) if e.kind != ErrorKind::Internal => {
                tracing::info!(channel = link.channel.as_str(), error = %e.message, "voice message not written down");
                got.tell(fill(w.voice_failed, &[("error", &e.message)]));
            }
            Err(e) => return Err(e),
        }
        Ok(())
    }

    async fn store(&self, link: &Link, name: String, bytes: &[u8]) -> Result<Uuid, Error> {
        let mut tx = self.db.scoped(link.scope()).await?;
        let space = link.place.as_ref().and_then(|p| p.space_id);
        let folder = folder(&mut tx, space).await?;
        tx.commit().await.map_err(db_err)?;
        let staged = bragnan_storage::stage::stage_bytes(&self.stores.staging_dir(), bytes)
            .await
            .map_err(bragnan_files::backends::store_err)?;
        let up = Upload {
            name,
            folder_id: Some(folder),
            provenance: Some(json!({ "source": "chat", "channel": link.channel.as_str() })),
            ..Upload::default()
        };
        let stored =
            bragnan_files::store_upload(&self.db, &self.stores, link.scope(), &up, &staged, self.limits)
                .await;
        staged.discard().await;
        stored.map(|f| f.id)
    }
}

/// In the space the group is tied to, when the person may write there; else among their own files.
async fn folder(tx: &mut Tx, space: Option<Uuid>) -> Result<Uuid, Error> {
    let shared = match space {
        Some(_) => bragnan_files::writable_workspace(tx, space).await.ok(),
        None => None,
    };
    let ws = match shared {
        Some(ws) => ws,
        None => bragnan_files::writable_workspace(tx, None).await?,
    };
    let known: Option<Uuid> = sqlx::query_scalar(
        "SELECT id FROM folders WHERE workspace_id = $1 AND parent_id IS NULL AND name = $2
            AND deleted_at IS NULL LIMIT 1",
    )
    .bind(ws)
    .bind(FOLDER)
    .fetch_optional(&mut **tx)
    .await
    .map_err(db_err)?;
    match known {
        Some(id) => Ok(id),
        None => Ok(bragnan_files::create_folder(tx, Some(ws), None, FOLDER).await?.id),
    }
}

/// A name for a picture or a recording, which most apps send without one.
fn name_for(mime: &str, at: OffsetDateTime) -> String {
    let (what, ext) = match mime {
        "image/jpeg" => ("photo", "jpg"),
        "image/png" => ("photo", "png"),
        "image/webp" => ("photo", "webp"),
        "image/gif" => ("photo", "gif"),
        "image/heic" => ("photo", "heic"),
        "video/mp4" => ("video", "mp4"),
        "video/quicktime" => ("video", "mov"),
        "audio/ogg" => ("audio", "ogg"),
        "audio/mpeg" => ("audio", "mp3"),
        "audio/mp4" => ("audio", "m4a"),
        "audio/wav" => ("audio", "wav"),
        "application/pdf" => ("document", "pdf"),
        "text/plain" => ("document", "txt"),
        _ => ("file", "bin"),
    };
    format!(
        "{what}-{:04}{:02}{:02}-{:02}{:02}{:02}.{ext}",
        at.year(),
        u8::from(at.month()),
        at.day(),
        at.hour(),
        at.minute(),
        at.second()
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_picture_without_a_name_gets_one() {
        let at = OffsetDateTime::from_unix_timestamp(1_798_209_000).unwrap_or(OffsetDateTime::UNIX_EPOCH);
        assert_eq!(name_for("image/jpeg", at), "photo-20261225-143000.jpg");
        assert_eq!(name_for("application/x-thing", at), "file-20261225-143000.bin");
    }
}
