//! The same message, answered by several models (ADR-0200). Each answer is a version of the message
//! ([`crate::versions`]): the conversation goes on from the one the person keeps, and from the first one until then.
//!
//! These answers only read and search: three models that each send the email would send it three times.

use bragnan_core::error::{Error, ErrorKind};
use bragnan_db::{Db, Scope, Tx, db_err, sqlx};
use serde::Serialize;
use uuid::Uuid;

use crate::model_choice;
use crate::runs::{self, Run, StartRun};
use crate::versions;

pub const FEATURE: &str = "compare_models";

/// Models that answer one message at once, besides the one that did.
pub const MAX_MODELS: usize = 3;

/// What a model is told when its answer is compared.
pub const GUIDE: &str = "\nYour answer to this message is compared with those of other models, and the person keeps one of them. \
You can read and search here, and nothing else: no file is written, nothing is sent, saved or changed. When the message asks for \
such an action, do not ask for a tool: give what it would hold (the text of the email, the content of the file), and say \
in one sentence that it is done once this answer is kept.\n";

/// One answer among those of a message.
#[derive(Debug, Clone, Serialize, sqlx::FromRow)]
pub struct Answer {
    pub run_id: Uuid,
    /// The model that answered, or that was asked; none when it is not known yet.
    pub model: Option<String>,
    /// Where it was asked, for its mark. None when the profile of the person chose.
    pub provider_kind: Option<String>,
    pub provider_label: Option<String>,
    pub status: String,
    pub tokens_in: i64,
    pub tokens_out: i64,
    /// In millionths of the instance currency unit.
    pub spent_micros: i64,
    pub worked_ms: i64,
    /// Asked only to be compared, and not kept so far.
    pub waits: bool,
}

/// Asks a message of the person again to these models: (provider, model). `workspace`: the space they work in, whose
/// setting says which models may be chosen.
pub async fn ask(
    db: &Db,
    scope: Scope,
    run: Uuid,
    models: Vec<(Uuid, String)>,
    workspace: Option<Uuid>,
) -> Result<Vec<Run>, Error> {
    let models: Vec<(Uuid, String)> = models
        .into_iter()
        .map(|(provider, model)| (provider, model.trim().to_owned()))
        .collect();
    if models.is_empty() {
        return Err(Error::field("models", "required"));
    }
    if models.len() > MAX_MODELS {
        return Err(Error::field("models", "too_many"));
    }
    if (1..models.len()).any(|i| models[..i].contains(&models[i])) {
        return Err(Error::field("models", "duplicate"));
    }
    let mut tx = db.scoped(scope).await?;
    let asked = versions::editable(&mut tx, run).await?;
    let text = runs::question(&mut tx, &asked)
        .await?
        .map(|m| m.content)
        .unwrap_or_default();
    let working = answers(&mut tx, run)
        .await?
        .iter()
        .filter(|a| !matches!(a.status.as_str(), "succeeded" | "failed" | "cancelled"))
        .count();
    if working + models.len() > MAX_MODELS {
        return Err(Error::new(
            ErrorKind::Conflict,
            "Other models are still answering this message.",
        ));
    }
    // All of them are looked at before the first one costs anything.
    let gate = model_choice::gate(&mut tx, workspace.unwrap_or(asked.workspace_id)).await?;
    for (provider, model) in &models {
        if let Err(refusal) = model_choice::check(&mut tx, &gate, *provider, model).await? {
            return Err(refusal.error("models"));
        }
    }
    tx.commit().await.map_err(db_err)?;
    let mut started = Vec::new();
    for model in models {
        let input = StartRun {
            text: text.clone(),
            edits: Some(run),
            compared: true,
            model: Some(model),
            workspace_id: workspace,
            ..Default::default()
        };
        match runs::start(db, scope, input).await {
            Ok((run, _)) => started.push(run),
            Err(e) if started.is_empty() => return Err(e),
            // Those that began answer: the screen shows how many there are.
            Err(e) => {
                tracing::info!(error = %e, "a compared answer was not started");
                break;
            }
        }
    }
    Ok(started)
}

/// The answers to the message of a request, in the same words, the first one first.
pub async fn answers(tx: &mut Tx, run: Uuid) -> Result<Vec<Answer>, Error> {
    runs::get(tx, run).await?;
    let among = versions::of(tx, &[run])
        .await?
        .remove(&run)
        .unwrap_or_else(|| vec![run]);
    sqlx::query_as(
        "SELECT r.id AS run_id, coalesce(r.model, r.chosen_model) AS model,
                p.kind AS provider_kind, p.label AS provider_label, r.status::text AS status,
                r.tokens_in, r.tokens_out,
                (r.cost_micros + coalesce((SELECT sum(h.cost_micros) FROM runs h WHERE h.parent_run_id = r.id), 0))::bigint
                  AS spent_micros,
                r.worked_ms, (r.compared AND r.chosen_at IS NULL) AS waits
         FROM unnest($1::uuid[]) WITH ORDINALITY AS v(id, nth)
         JOIN runs r ON r.id = v.id
         JOIN messages m ON m.id = r.input_message_id
         LEFT JOIN model_providers p ON p.id = r.chosen_provider_id
         WHERE r.user_id = app_user()
           AND m.content = (SELECT i.content FROM messages i JOIN runs a ON a.input_message_id = i.id WHERE a.id = $2)
         ORDER BY v.nth",
    )
    .bind(&among)
    .bind(run)
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)
}
