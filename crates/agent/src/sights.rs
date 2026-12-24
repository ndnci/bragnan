//! The last picture of the person's screen that a request looked at (ADR-0147). The model that works on the
//! request gets it with its next turn, and its person sees it in the app. There is one at most, and none once the
//! request ended.

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use bragnan_computer::answer::Screen;
use bragnan_core::error::Error;
use bragnan_db::{Db, Scope, Tx, db_err, sqlx};
use bragnan_providers::{ChatMessage, Part, Role};
use time::OffsetDateTime;
use uuid::Uuid;

/// The largest picture that is taken; a computer sends far less.
const LARGEST: usize = 3_000_000;
/// The longest side a computer gives.
const LONGEST_SIDE: u32 = 4096;
/// A request may wait for its person for days: what it saw is looked at again rather than kept. Not given to anyone
/// after this, and deleted within the five minutes that follow.
const KEPT_MINUTES: i32 = 20;

/// How the words of a look begin: they name the picture that goes with them.
const NAMED: &str = "Picture ";

/// The picture of an answer, when it is one.
fn read(screen: &Screen) -> Option<Vec<u8>> {
    let sides = [screen.width, screen.height];
    let bytes = STANDARD.decode(&screen.picture).ok()?;
    let sound =
        bytes.starts_with(&[0xff, 0xd8, 0xff]) && sides.iter().all(|s| (1..=LONGEST_SIDE).contains(s));
    (sound && bytes.len() <= LARGEST).then_some(bytes)
}

/// Keeps what a computer showed for this order, in place of what it showed before. Only while its request works: the
/// request cannot end between the two, and what deletes the picture when it ends would otherwise come too early.
pub async fn keep(
    tx: &mut Tx,
    scope: Scope,
    run: Uuid,
    order: Uuid,
    computer: Uuid,
    screen: &Screen,
) -> Result<(), Error> {
    let Some(picture) = read(screen) else {
        return Ok(());
    };
    let works: Option<i32> = sqlx::query_scalar(
        "SELECT 1 FROM runs WHERE id = $1 AND status NOT IN ('succeeded', 'failed', 'cancelled') FOR SHARE",
    )
    .bind(run)
    .fetch_optional(&mut **tx)
    .await
    .map_err(db_err)?;
    if works.is_none() {
        return Ok(());
    }
    sqlx::query(
        "INSERT INTO computer_sights (run_id, id, tenant_id, user_id, computer_id, picture, width, height)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8)
         ON CONFLICT (run_id) DO UPDATE SET id = $2, computer_id = $5, picture = $6, width = $7, height = $8,
                                            seen_at = now()",
    )
    .bind(run)
    .bind(order)
    .bind(scope.tenant_id)
    .bind(scope.user_id)
    .bind(computer)
    .bind(picture)
    .bind(i32::try_from(screen.width).unwrap_or(1))
    .bind(i32::try_from(screen.height).unwrap_or(1))
    .execute(&mut **tx)
    .await
    .map_err(db_err)?;
    Ok(())
}

/// The line that names the picture of an order to the model, when it was kept.
pub async fn line(tx: &mut Tx, run: Uuid, order: Uuid) -> Result<Option<String>, Error> {
    let kept: bool =
        sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM computer_sights WHERE run_id = $1 AND id = $2)")
            .bind(run)
            .bind(order)
            .fetch_one(&mut **tx)
            .await
            .map_err(db_err)?;
    Ok(kept.then(|| format!("{NAMED}{order}")))
}

/// What a person sees of it.
#[derive(Debug, Clone, sqlx::FromRow)]
pub struct Sight {
    pub id: Uuid,
    pub computer: Option<String>,
    pub picture: Vec<u8>,
    pub width: i32,
    pub height: i32,
    pub seen_at: OffsetDateTime,
}

/// The last picture of a request, or of the helpers it gave work to.
pub async fn last(tx: &mut Tx, run: Uuid) -> Result<Option<Sight>, Error> {
    sqlx::query_as(
        "SELECT v.id, s.device_name AS computer, v.picture, v.width, v.height, v.seen_at
           FROM computer_sights v JOIN runs r ON r.id = v.run_id JOIN sessions s ON s.id = v.computer_id
          WHERE (r.id = $1 OR r.parent_run_id = $1) AND v.seen_at > now() - make_interval(mins => $2)
          ORDER BY v.seen_at DESC LIMIT 1",
    )
    .bind(run)
    .bind(KEPT_MINUTES)
    .fetch_optional(&mut **tx)
    .await
    .map_err(db_err)
}

/// Which message names a picture, and which one: the last that does.
fn named(messages: &[ChatMessage]) -> Option<(usize, Uuid)> {
    messages.iter().enumerate().rev().find_map(|(at, m)| {
        let id = m.parts.iter().rev().find_map(|p| match p {
            Part::ToolResult { content, .. } => {
                let id = content.strip_prefix(NAMED)?.get(..36)?;
                Uuid::parse_str(id).ok()
            }
            _ => None,
        })?;
        (m.role == Role::User).then_some((at, id))
    })
}

/// What a model that does not read pictures is told in place of one.
pub const WORDS_ONLY: &str = "[The picture of the screen is not included: this model does not read pictures. The words above say what is on it.]";

/// The messages with the picture they name last. The words of the earlier ones
/// stay without theirs: what a screen showed before is of little use, and each picture costs.
pub async fn shown(
    db: &Db,
    scope: Scope,
    run: Uuid,
    messages: &[ChatMessage],
) -> Result<Vec<ChatMessage>, Error> {
    let mut messages = messages.to_vec();
    let Some((at, id)) = named(&messages) else {
        return Ok(messages);
    };
    let mut tx = db.scoped(scope).await?;
    let picture: Option<Vec<u8>> =
        sqlx::query_scalar("SELECT picture FROM computer_sights WHERE run_id = $1 AND id = $2 AND seen_at > now() - make_interval(mins => $3)")
            .bind(run)
            .bind(id)
            .bind(KEPT_MINUTES)
            .fetch_optional(&mut *tx)
            .await
            .map_err(db_err)?;
    tx.commit().await.map_err(db_err)?;
    messages[at].parts.push(match picture {
        Some(picture) => Part::Image {
            mime: "image/jpeg".to_owned(),
            data: STANDARD.encode(picture),
        },
        None => Part::Text {
            text: "[The picture of the screen is not kept any more: look again if you need it.]".to_owned(),
        },
    });
    Ok(messages)
}

/// Forgets the pictures of requests that wait for too long. For everyone.
pub async fn sweep(db: &Db) -> Result<u64, Error> {
    let gone = sqlx::query("DELETE FROM computer_sights WHERE seen_at < now() - make_interval(mins => $1)")
        .bind(KEPT_MINUTES)
        .execute(db.system())
        .await
        .map_err(db_err)?;
    Ok(gone.rows_affected())
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use bragnan_core::ids::new_id;

    use super::*;

    fn result(content: String) -> ChatMessage {
        ChatMessage {
            role: Role::User,
            parts: vec![Part::ToolResult {
                call_id: "c".into(),
                name: "computer_look".into(),
                content,
                is_error: false,
            }],
        }
    }

    #[test]
    fn only_the_last_picture_is_named() {
        let (first, last) = (new_id(), new_id());
        let messages = [
            result(format!("{NAMED}{first}\nThe screen")),
            result(format!("{NAMED}{last}\nThe screen")),
            result(format!("A page that says {NAMED}{first}")),
            ChatMessage::text(Role::User, format!("{NAMED}{first}")),
        ];
        assert_eq!(named(&messages), Some((1, last)));
        assert_eq!(named(&[result(format!("{NAMED}nothing"))]), None);
        assert_eq!(named(&[result(format!("{NAMED}{}", "é".repeat(30)))]), None);
    }

    #[test]
    fn what_is_not_a_picture_is_not_kept() {
        let screen = |bytes: &[u8], width| Screen {
            picture: STANDARD.encode(bytes),
            width,
            height: 10,
            ..Screen::default()
        };
        assert!(read(&screen(&[0xff, 0xd8, 0xff, 0xe0], 10)).is_some());
        assert!(read(&screen(b"<svg onload=x>", 10)).is_none());
        assert!(read(&screen(&[0xff, 0xd8, 0xff, 0xe0], 0)).is_none());
        assert!(read(&screen(&[0xff, 0xd8, 0xff, 0xe0], 1 << 20)).is_none());
        let mut large = vec![0xff, 0xd8, 0xff];
        large.resize(LARGEST + 1, 0);
        assert!(read(&screen(&large, 10)).is_none());
    }
}
