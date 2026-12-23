//! Reading the conversations that came from another assistant (ADR-0135): the conversations a person took part
//! in, with what the other agent did beside them (other ways taken, work of its helpers) under each, and what
//! it ran by itself apart. All of them, page after page: nothing imported is out of reach.

use bragnan_core::error::Error;
use bragnan_db::{Tx, db_err, sqlx};
use serde::Serialize;
use serde_json::Value;
use time::OffsetDateTime;
use uuid::Uuid;

use super::conv::Extra;

const PAGE: i64 = 50;
const MOST: i64 = 200;

#[derive(Debug, Clone, Serialize, sqlx::FromRow, utoipa::ToSchema)]
#[schema(as = ImportedConversation)]
pub struct Conversation {
    pub id: Uuid,
    pub title: Option<String>,
    /// The assistant it came from.
    pub platform: String,
    /// `chat`, `branch`, `helper` or `automation`.
    pub kind: String,
    /// Where it took place, as the other assistant names it (`telegram`, `cli`…).
    pub channel: Option<String>,
    pub messages: i64,
    /// Other ways it took and work of helpers, to open under it.
    pub beside: i64,
    #[serde(with = "time::serde::rfc3339")]
    pub started_at: OffsetDateTime,
    #[serde(with = "time::serde::rfc3339")]
    pub last_at: OffsetDateTime,
}

#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
#[schema(as = ImportedConversations)]
pub struct Conversations {
    pub conversations: Vec<Conversation>,
    /// How many there are in all, on every page.
    pub total: i64,
    /// Ask again with `before` = the last one's id.
    pub more: bool,
}

#[derive(Debug, Clone, Default)]
pub struct Asked {
    /// Words of the title or of a message.
    pub search: Option<String>,
    /// What the other assistant ran by itself, instead of the conversations.
    pub by_itself: bool,
    /// What goes with this conversation.
    pub beside: Option<Uuid>,
    pub before: Option<Uuid>,
    pub limit: Option<i64>,
}

const COLUMNS: &str = "c.id, c.title, c.imported_from AS platform, coalesce(c.import_kind, 'chat') AS kind,
    c.import_channel AS channel, c.created_at AS started_at, c.updated_at AS last_at,
    (SELECT count(*) FROM messages m WHERE m.conversation_id = c.id) AS messages,
    (SELECT count(*) FROM conversations b WHERE b.import_parent = c.import_key) AS beside";

/// Those one asks for. One whose parent did not come is with the conversations: it is never hidden.
const ASKED: &str = "c.imported_from IS NOT NULL
    AND ($1::uuid IS NULL OR c.import_parent = (SELECT p.import_key FROM conversations p WHERE p.id = $1))
    AND ($1::uuid IS NOT NULL OR (
        ($2 = (c.import_kind = 'automation'))
        AND (c.import_kind IN ('chat', 'automation') OR NOT EXISTS (
            SELECT 1 FROM conversations p WHERE p.import_key = c.import_parent))))
    AND ($3::text IS NULL OR position(lower($3) IN lower(coalesce(c.title, ''))) > 0 OR EXISTS (
        SELECT 1 FROM messages m WHERE m.conversation_id = c.id AND position(lower($3) IN lower(m.content)) > 0))";

pub async fn conversations(tx: &mut Tx, asked: &Asked) -> Result<Conversations, Error> {
    let limit = asked.limit.unwrap_or(PAGE).clamp(1, MOST);
    let search = asked
        .search
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| s.replace('\0', ""));
    let total: i64 = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
        "SELECT count(*) FROM conversations c WHERE {ASKED}"
    )))
    .bind(asked.beside)
    .bind(asked.by_itself)
    .bind(&search)
    .fetch_one(&mut **tx)
    .await
    .map_err(db_err)?;
    let mut conversations: Vec<Conversation> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {COLUMNS} FROM conversations c
         WHERE {ASKED}
           AND ($4::uuid IS NULL OR (c.updated_at, c.id) <
                (SELECT l.updated_at, l.id FROM conversations l WHERE l.id = $4))
         ORDER BY c.updated_at DESC, c.id DESC LIMIT $5"
    )))
    .bind(asked.beside)
    .bind(asked.by_itself)
    .bind(&search)
    .bind(asked.before)
    .bind(limit + 1)
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)?;
    let more = conversations.len() as i64 > limit;
    conversations.truncate(limit as usize);
    Ok(Conversations {
        conversations,
        total,
        more,
    })
}

#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
#[schema(as = ImportedMessage)]
pub struct Message {
    pub id: Uuid,
    /// `user` or `agent`.
    pub role: String,
    /// Markdown, as it was written.
    pub content: String,
    #[serde(with = "time::serde::rfc3339")]
    pub at: OffsetDateTime,
    /// The model, the reasoning, the tools used and the files shown.
    pub extra: Option<Extra>,
}

#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
#[schema(as = ImportedMessages)]
pub struct Messages {
    pub conversation: Conversation,
    pub messages: Vec<Message>,
    /// Ask again with `after` = the last one's id.
    pub more: bool,
}

type Row = (Uuid, String, String, OffsetDateTime, Option<Value>);

/// The messages of an imported conversation, the first ones first.
pub async fn messages(
    tx: &mut Tx,
    conversation: Uuid,
    after: Option<Uuid>,
    limit: Option<i64>,
) -> Result<Messages, Error> {
    let limit = limit.unwrap_or(PAGE).clamp(1, MOST);
    let about: Conversation = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {COLUMNS} FROM conversations c WHERE c.id = $1 AND c.imported_from IS NOT NULL"
    )))
    .bind(conversation)
    .fetch_optional(&mut **tx)
    .await
    .map_err(db_err)?
    .ok_or_else(Error::not_found)?;
    let mut rows: Vec<Row> = sqlx::query_as(
        "SELECT id, role::text, content, created_at, imported FROM messages
         WHERE conversation_id = $1
           AND ($2::uuid IS NULL OR (created_at, id) > (SELECT a.created_at, a.id FROM messages a WHERE a.id = $2))
         ORDER BY created_at, id LIMIT $3",
    )
    .bind(conversation)
    .bind(after)
    .bind(limit + 1)
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)?;
    let more = rows.len() as i64 > limit;
    rows.truncate(limit as usize);
    let messages = rows
        .into_iter()
        .map(|(id, role, content, at, extra)| {
            Ok(Message {
                id,
                role,
                content,
                at,
                extra: extra
                    .map(serde_json::from_value)
                    .transpose()
                    .map_err(Error::internal)?,
            })
        })
        .collect::<Result<_, Error>>()?;
    Ok(Messages {
        conversation: about,
        messages,
        more,
    })
}
