//! Pictures of web pages in an answer (ADR-0122). A card may show the picture of a page the assistant
//! read. The server fetches it, once, through the guard of the network, encodes it again and keeps it
//! with the request: the device of the person never calls the site.
//!
//! An address can carry what the request knows. So only one that `web_read` or `web_search` gave, in
//! the same conversation and word for word, or that the preview of a link holds ([`crate::link_previews`]), is ever
//! fetched: never one the model wrote.

use std::time::Duration;

use bragnan_core::error::{Error, ErrorKind};
use bragnan_db::{Db, Scope, db_err, sqlx};
use bragnan_files::picture::{self, Picture};
use bragnan_net::reqwest::Response;
use bragnan_net::{Policy, download, way_out};
use bragnan_providers::{ChatMessage, Part};
use bragnan_vault::Envelope;
use bragnan_ways_out::{Tunnels, Use};
use sha2::{Digest, Sha256};
use tokio::sync::Semaphore;
use uuid::Uuid;

use crate::tools::web::{WEB_READ, WEB_SEARCH, bounded, pictures_shown};
use crate::{given, link_previews, ways};

/// The largest side kept, in pixels: sharp across a card on a dense screen.
const SIDE: u32 = 720;
const MAX_BYTES: usize = 8 * 1024 * 1024;
const MAX_KEPT_BYTES: usize = 2 * 1024 * 1024;
const TIMEOUT: Duration = Duration::from_secs(12);
/// Pictures kept for one request, those that failed included.
const MAX_OF_RUN: i64 = 200;
/// Fetched and decoded at the same time: a page of cards asks for many at once.
static WORKING: Semaphore = Semaphore::const_new(4);

/// By what the server goes out for a person: what an answer shows of a page takes the way out of the pages they have
/// read for them (ADR-0137).
pub struct Way<'a> {
    pub envelope: &'a Envelope,
    pub tunnels: Option<&'a Tunnels>,
}

/// What `url` answers, by the way out of this person when they have one for it. None when nothing answers, or when that
/// way out lets nothing through: never by the address of the server instead.
pub(crate) async fn by_way(
    db: &Db,
    scope: Scope,
    way: &Way<'_>,
    url: &str,
    timeout: Duration,
) -> Option<Response> {
    let host = given::site(url)?;
    let picked = ways::of_person(db, scope, way.envelope, Use::Pages)
        .await
        .ok()?
        .filter(|p| p.sites.hold(&host));
    let by = async |out: Option<&way_out::Out>| {
        download::fetch_by(url, Policy::PublicOnly, timeout, out)
            .await
            .ok()
    };
    let Some(picked) = picked else {
        return by(None).await;
    };
    if picked.only_when_refused {
        let answer = by(None).await;
        if !matches!(
            answer.as_ref().map(|r| r.status().as_u16()),
            Some(403 | 429 | 451)
        ) {
            return answer;
        }
    }
    let taken = ways::open(&picked, way.tunnels).await.ok()?;
    by(Some(&taken.out)).await
}

/// The picture at `url` for the request `run_id` of the person: kept, or fetched now.
pub async fn get(db: &Db, scope: Scope, way: &Way<'_>, run_id: Uuid, url: &str) -> Result<Picture, Error> {
    let address = Sha256::digest(url.as_bytes()).to_vec();
    if let Some(known) = kept(db, scope, run_id, &address).await? {
        return known.ok_or_else(Error::not_found);
    }
    if !was_shown(db, scope, run_id, url).await?
        && !link_previews::holds_picture(db, scope, run_id, url).await?
    {
        return Err(Error::not_found());
    }
    let _permit = WORKING
        .acquire()
        .await
        .map_err(|_| Error::new(ErrorKind::Unavailable, "Try again in a moment."))?;
    // Asked twice at once, it may have come in the meantime.
    if let Some(known) = kept(db, scope, run_id, &address).await? {
        return known.ok_or_else(Error::not_found);
    }
    let found = fetch(db, scope, way, url).await;
    keep(db, scope, run_id, &address, found.as_ref()).await?;
    found.ok_or_else(Error::not_found)
}

/// `Some(None)`: it could not be fetched, not long ago.
async fn kept(db: &Db, scope: Scope, run_id: Uuid, address: &[u8]) -> Result<Option<Option<Picture>>, Error> {
    let mut tx = db.scoped(scope).await?;
    let row: Option<(Option<String>, Option<Vec<u8>>)> = sqlx::query_as(
        "SELECT content_type, bytes FROM answer_pictures
         WHERE run_id = $1 AND address = $2
           AND (bytes IS NOT NULL OR created_at > now() - interval '1 hour')",
    )
    .bind(run_id)
    .bind(address)
    .fetch_optional(&mut *tx)
    .await
    .map_err(db_err)?;
    tx.commit().await.map_err(db_err)?;
    Ok(row.map(|(content_type, bytes)| {
        let content_type = match content_type.as_deref()? {
            "image/png" => "image/png",
            _ => "image/jpeg",
        };
        Some(Picture {
            content_type,
            bytes: bytes?,
        })
    }))
}

async fn keep(
    db: &Db,
    scope: Scope,
    run_id: Uuid,
    address: &[u8],
    found: Option<&Picture>,
) -> Result<(), Error> {
    let mut tx = db.scoped(scope).await?;
    sqlx::query(
        "INSERT INTO answer_pictures (run_id, address, tenant_id, content_type, bytes)
         SELECT $1, $2, $3, $4, $5
         WHERE (SELECT count(*) FROM answer_pictures WHERE run_id = $1) < $6
         ON CONFLICT (run_id, address) DO UPDATE
            SET content_type = excluded.content_type, bytes = excluded.bytes, created_at = now()",
    )
    .bind(run_id)
    .bind(address)
    .bind(scope.tenant_id)
    .bind(found.map(|p| p.content_type))
    .bind(found.map(|p| p.bytes.as_slice()))
    .bind(MAX_OF_RUN)
    .execute(&mut *tx)
    .await
    .map_err(db_err)?;
    tx.commit().await.map_err(db_err)
}

/// Whether a page or a search gave this address in the conversation of the request.
async fn was_shown(db: &Db, scope: Scope, run_id: Uuid, url: &str) -> Result<bool, Error> {
    let mut tx = db.scoped(scope).await?;
    let messages: Vec<serde_json::Value> = sqlx::query_scalar(
        "SELECT t.message FROM run_turns t
           JOIN runs r ON r.id = t.run_id
           JOIN runs asked ON asked.id = $1 AND asked.conversation_id = r.conversation_id
          WHERE strpos(t.message::text, $2) > 0
          ORDER BY t.created_at DESC LIMIT 50",
    )
    .bind(run_id)
    .bind(url)
    .fetch_all(&mut *tx)
    .await
    .map_err(db_err)?;
    // Or an API the person connected gave it, for a live view of this answer (ADR-0138).
    let live: Vec<serde_json::Value> =
        sqlx::query_scalar("SELECT data FROM answer_live WHERE run_id = $1 AND strpos(data::text, $2) > 0")
            .bind(run_id)
            .bind(url)
            .fetch_all(&mut *tx)
            .await
            .map_err(db_err)?;
    tx.commit().await.map_err(db_err)?;
    if live.iter().any(|data| holds(data, url)) {
        return Ok(true);
    }
    Ok(messages
        .into_iter()
        .filter_map(|m| serde_json::from_value::<ChatMessage>(m).ok())
        .any(|m| gives(&m, url)))
}

fn holds(data: &serde_json::Value, url: &str) -> bool {
    match data {
        serde_json::Value::String(s) => s == url,
        serde_json::Value::Array(all) => all.iter().any(|v| holds(v, url)),
        serde_json::Value::Object(all) => all.values().any(|v| holds(v, url)),
        _ => false,
    }
}

fn gives(message: &ChatMessage, url: &str) -> bool {
    message.parts.iter().any(|part| match part {
        Part::ToolResult {
            name,
            content,
            is_error: false,
            ..
        } if name == WEB_READ || name == WEB_SEARCH => pictures_shown(content).any(|shown| shown == url),
        _ => false,
    })
}

async fn fetch(db: &Db, scope: Scope, way: &Way<'_>, url: &str) -> Option<Picture> {
    let res = by_way(db, scope, way, url, TIMEOUT).await?;
    if !res.status().is_success() {
        return None;
    }
    let raw = bounded(res, MAX_BYTES).await?;
    tokio::task::spawn_blocking(move || picture::fitted_or_icon(&raw, SIDE).ok())
        .await
        .ok()?
        .filter(|p| p.bytes.len() <= MAX_KEPT_BYTES)
}

#[cfg(test)]
mod tests {
    use super::*;
    use bragnan_providers::Role;

    fn result(name: &str, content: &str) -> ChatMessage {
        ChatMessage {
            role: Role::User,
            parts: vec![Part::ToolResult {
                call_id: "1".into(),
                name: name.into(),
                content: content.into(),
                is_error: false,
            }],
        }
    }

    #[test]
    fn only_an_address_a_page_or_a_search_gave_is_fetched() {
        let said = "1. Milk\n   https://a.test/\n   Picture: https://i.test/m.jpg\n";
        assert!(gives(&result(WEB_SEARCH, said), "https://i.test/m.jpg"));
        // A piece of it, more than it, an address of the text, or the output of a program: no.
        assert!(!gives(&result(WEB_SEARCH, said), "https://i.test/m"));
        assert!(!gives(&result(WEB_SEARCH, said), "https://i.test/m.jpg?secret=1"));
        assert!(!gives(&result(WEB_SEARCH, said), "https://a.test/"));
        assert!(!gives(&result("run_code", said), "https://i.test/m.jpg"));
        assert!(!gives(
            &ChatMessage::text(Role::Assistant, said),
            "https://i.test/m.jpg"
        ));
    }
}
