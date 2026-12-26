//! Questions in chat apps without buttons (ADR-0102): the answers are numbered under the
//! question, and a reply of only one of these numbers is taken as a press of that button. Only the
//! last question of a chat can be answered so, for a day.

use bragnan_core::error::Error;
use bragnan_db::{Db, db_err, sqlx};

use crate::links::Link;
use crate::{Clients, Outgoing};

/// Sends a message with buttons, numbered in its text where the app has no buttons; `reply` says
/// how to answer, in the person's language. Returns the reference of the message sent.
pub async fn ask(
    db: &Db,
    clients: &Clients,
    link: &Link,
    out: &Outgoing,
    reply: &str,
) -> Result<String, Error> {
    if out.buttons.is_empty() || link.channel.about().buttons {
        return clients.send(link, out).await;
    }
    let buttons = &out.buttons[..out.buttons.len().min(10)];
    let mut text = out.text.trim_end().to_owned();
    text.push_str("\n\n");
    for (i, b) in buttons.iter().enumerate() {
        text.push_str(&format!("{}. {}\n", i + 1, b.label));
    }
    text.push('\n');
    text.push_str(reply);
    let numbered = Outgoing {
        text,
        buttons: Vec::new(),
        markdown: false,
        ..out.clone()
    };
    let sent = clients.send(link, &numbered).await?;
    let answers: Vec<&str> = buttons.iter().map(|b| b.data.as_str()).collect();
    let mut tx = db.scoped(link.scope()).await?;
    sqlx::query(
        "INSERT INTO chat_choices (link_id, tenant_id, user_id, answers, message_ref, place_id)
         VALUES ($1, $2, $3, $4, $5, $6)
         ON CONFLICT (link_id, place_id) DO UPDATE SET answers = $4, message_ref = $5, sent_at = now()",
    )
    .bind(link.id)
    .bind(link.tenant_id)
    .bind(link.user_id)
    .bind(&answers)
    .bind((!sent.is_empty()).then_some(&sent))
    .bind(link.place_id())
    .execute(&mut *tx)
    .await
    .map_err(db_err)?;
    tx.commit().await.map_err(db_err)?;
    Ok(sent)
}

/// The number a reply is, when it is only one.
fn number(text: &str) -> Option<i32> {
    let t = text.trim().trim_end_matches(['.', ')']);
    (!t.is_empty() && t.len() <= 2 && t.bytes().all(|b| b.is_ascii_digit()))
        .then(|| t.parse().ok())
        .flatten()
        .filter(|n| *n >= 1)
}

/// What the button numbered by `text` would have sent, and the message that asked; the question is
/// then answered. `None` when the text is not such a number.
pub async fn take(db: &Db, link: &Link, text: &str) -> Result<Option<(String, Option<String>)>, Error> {
    let Some(n) = number(text) else {
        return Ok(None);
    };
    let mut tx = db.scoped(link.scope()).await?;
    let found: Option<(String, Option<String>)> = sqlx::query_as(
        "DELETE FROM chat_choices WHERE link_id = $1 AND place_id IS NOT DISTINCT FROM $3 AND cardinality(answers) >= $2
           AND sent_at > now() - interval '1 day'
         RETURNING answers[$2], message_ref",
    )
    .bind(link.id)
    .bind(n)
    .bind(link.place_id())
    .fetch_optional(&mut *tx)
    .await
    .map_err(db_err)?;
    tx.commit().await.map_err(db_err)?;
    Ok(found)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_number_is_an_answer() {
        for (text, n) in [
            ("1", Some(1)),
            (" 2. ", Some(2)),
            ("3)", Some(3)),
            ("10", Some(10)),
        ] {
            assert_eq!(number(text), n, "{text}");
        }
        for text in ["0", "", "1 please", "100", "one", "-1", "1.5"] {
            assert_eq!(number(text), None, "{text}");
        }
    }
}
