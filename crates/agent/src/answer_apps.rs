//! An app made from an answer (ADR-0139): from its button in the apps, from the terminal, or asked in a
//! conversation. The page of the app is the answer, word for word; what it needs of APIs is found in it.

use std::collections::BTreeMap;

use bragnan_apis::store;
use bragnan_apps::drafts::{self, Draft};
use bragnan_apps::from_answer::{self, Answer, Used};
use bragnan_core::error::Error;
use bragnan_db::{Db, Scope, db_err, sqlx};
use bragnan_views::page;
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

use crate::app_build::{self, Builder};

/// The longest name somebody gives an app.
pub const MAX_TITLE: usize = 60;

/// Makes a draft of the last answer to a request of the person, and builds it: it can be installed at
/// once. Without a `title`, the first the answer has, or what was asked. What cannot be built is a
/// draft all the same, with the reason.
pub async fn make(
    db: &Db,
    scope: Scope,
    builder: &Builder,
    run: Uuid,
    title: Option<&str>,
    cancel: &CancellationToken,
) -> Result<Draft, Error> {
    let title = title.map(str::trim).filter(|t| !t.is_empty());
    if title.is_some_and(|t| t.chars().count() > MAX_TITLE || t.chars().any(char::is_control)) {
        return Err(Error::field("title", "invalid"));
    }
    let mut tx = db.scoped(scope).await?;
    let found: Option<(String, String, String, String)> = sqlx::query_as(
        "SELECT a.content, q.content, u.display_name, u.locale
         FROM runs r
         JOIN messages q ON q.id = r.input_message_id
         JOIN messages a ON a.run_id = r.id AND a.role = 'agent'
         JOIN users u ON u.id = r.user_id
         WHERE r.id = $1 AND r.user_id = app_user()
         ORDER BY a.created_at DESC, a.id DESC LIMIT 1",
    )
    .bind(run)
    .fetch_optional(&mut *tx)
    .await
    .map_err(db_err)?;
    let (answer, question, author, locale) = found.ok_or_else(Error::not_found)?;
    if !page::can_be_app(&answer) {
        return Err(Error::field("answer", "nothing_to_keep"));
    }
    let mut connections = Vec::new();
    for api in page::apis(&answer) {
        let found = store::by_slug(&mut tx, &api).await?;
        // One that is gone since, or was never approved: there is nothing to say of it to anybody.
        let Some((c, setup)) = found.and_then(|c| c.setup.clone().map(|s| (c, s.0))) else {
            return Err(Error::field("answer", "api_gone"));
        };
        connections.push((c, setup));
    }
    let taken: Vec<String> = sqlx::query_scalar(
        "SELECT app_id FROM app_drafts WHERE app_id IS NOT NULL
         UNION SELECT app_id FROM app_installs WHERE user_id = app_user()",
    )
    .fetch_all(&mut *tx)
    .await
    .map_err(db_err)?;
    tx.commit().await.map_err(db_err)?;

    let title = match title {
        Some(t) => t.to_owned(),
        None => page::title(&answer).unwrap_or_else(|| bragnan_memory::contexts::title_from(&question)),
    };
    let id = (0..)
        .map(|n| from_answer::app_id(&title, n))
        .find(|id| !taken.contains(id))
        .unwrap_or_default();
    let used: Vec<Used<'_>> = connections
        .iter()
        .map(|(c, setup)| Used {
            slug: &c.slug,
            name: &c.name,
            setup,
        })
        .collect();
    let made = Answer {
        title: &title,
        locale: &locale,
        markdown: &answer,
        author: &author,
    };
    let files: BTreeMap<String, Option<String>> = from_answer::files(&id, &made, &used)
        .into_iter()
        .map(|(path, text)| (path, Some(text)))
        .collect();
    let draft = drafts::write(db, scope, None, files).await?;
    app_build::build(db, scope, builder, draft.id, cancel).await?;
    drafts::get(db, scope, draft.id).await
}
