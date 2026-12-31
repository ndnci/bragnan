//! Models that a service is about to stop (ADR-0168).
//!
//! OpenAI, Anthropic, Mistral and OpenRouter write in their list of models the day one ends; the others take it
//! out of the list. So the lists are read again every day, a model about to end is never the one Bragnan picks
//! by itself ([`ProviderRow::listed_for`]), and whoever chose one is told while there is time to change.

use std::collections::{HashMap, HashSet};
use std::time::Duration;

use bragnan_core::access::Capability;
use bragnan_core::config::Mode;
use bragnan_core::error::Error;
use bragnan_db::{Db, Scope, db_err, sqlx};
use bragnan_notify::text::{fill, texts};
use bragnan_notify::{New, Priority};
use bragnan_providers::{ModelInfo, ModelUse, ProviderKind, build, in_service};
use bragnan_vault::Envelope;
use serde_json::json;
use time::macros::format_description;
use time::{Date, OffsetDateTime};
use uuid::Uuid;

use crate::providers::{self, ProviderRow};

/// The job that reads the lists again, once a day.
pub const REFRESH_KIND: &str = "models.refresh";
/// A model that ends within these days is not picked by itself.
const NOT_PICKED_DAYS: i64 = 60;
/// People are told a first time, then a last time.
const TOLD_DAYS: [i64; 2] = [7, 45];
const PATIENCE: Duration = Duration::from_secs(20);

/// The days left before `model` ends, when its service said when: none or less once it is over.
fn days_left(model: &ModelInfo, today: Date) -> Option<i64> {
    let ends = Date::parse(
        model.ends.as_deref()?,
        format_description!("[year]-[month]-[day]"),
    )
    .ok()?;
    Some((ends - today).whole_days())
}

/// Whether `model` ends too soon to be picked for someone.
pub fn ending(model: &ModelInfo, today: Date) -> bool {
    days_left(model, today).is_some_and(|left| left <= NOT_PICKED_DAYS)
}

/// `usual` for this use when the service still has it, else the first model of its list that does it.
pub fn usual(row: &ProviderRow, wanted: ModelUse, usual: Option<&str>) -> Option<String> {
    let today = OffsetDateTime::now_utc().date();
    let listed: Vec<ModelInfo> = row
        .listed()
        .into_iter()
        .filter(|m| m.uses.contains(&wanted) && !ending(m, today))
        .collect();
    let first = || listed.first().map(|m| m.id.clone());
    match usual {
        Some(u) if listed.is_empty() || listed.iter().any(|m| m.id == u) => Some(u.to_owned()),
        // Some lists do not say what a model is for.
        Some(u) if row.listed().iter().any(|m| m.id == u && !ending(m, today)) => Some(u.to_owned()),
        _ => first(),
    }
}

/// A model that someone chose, and the screen where they change it.
#[derive(Debug, sqlx::FromRow)]
struct Used {
    provider_id: Uuid,
    model: String,
    user_id: Uuid,
    locale: String,
    screen: String,
}

/// Every model that was chosen, by whom. What is for everyone is told to those who look after the models, what is
/// for a space to those who look after it.
const USED: &str = "
    WITH chosen (provider_id, model, user_id, workspace_id, screen) AS (
        SELECT id, default_model, owner_user_id, NULL::uuid, 'models' FROM model_providers
         WHERE default_model IS NOT NULL AND NOT managed
        UNION SELECT provider_id, model, user_id, NULL::uuid, 'models' FROM model_choices
        UNION SELECT provider_id, model, user_id, workspace_id, 'models' FROM model_routes
        UNION SELECT provider_id, model, user_id, workspace_id, 'models' FROM media_routes
        UNION SELECT provider_id, stt_model, user_id, NULL::uuid, 'voice' FROM voice_settings
               WHERE mode = 'provider' AND stt_model IS NOT NULL
        UNION SELECT speak_provider_id, tts_model, user_id, NULL::uuid, 'voice' FROM voice_settings
               WHERE speak_mode = 'provider' AND tts_model IS NOT NULL
        UNION SELECT embedding_provider_id, embedding_model, NULL::uuid, NULL::uuid, 'memory' FROM instance_settings
               WHERE embedding_provider_id IS NOT NULL AND embedding_model IS NOT NULL
    ), told AS (
        SELECT c.provider_id, c.model, c.screen, c.user_id FROM chosen c WHERE c.user_id IS NOT NULL
        UNION SELECT c.provider_id, c.model, c.screen, m.user_id FROM chosen c
               JOIN memberships m ON m.workspace_id = c.workspace_id AND m.role::text IN ('owner', 'admin')
        UNION SELECT c.provider_id, c.model, CASE c.screen WHEN 'models' THEN 'providers' ELSE c.screen END, w.id
                FROM chosen c JOIN model_providers p ON p.id = c.provider_id
                JOIN users_who_can($1) w ON w.tenant_id = p.tenant_id
               WHERE c.user_id IS NULL AND c.workspace_id IS NULL
    )
    SELECT DISTINCT ON (t.provider_id, t.model, t.user_id) t.provider_id, t.model, t.user_id, u.locale, t.screen
      FROM told t JOIN users u ON u.id = t.user_id AND u.disabled_at IS NULL
      JOIN model_providers p ON p.id = t.provider_id AND p.enabled
     ORDER BY t.provider_id, t.model, t.user_id, t.screen";

#[derive(sqlx::FromRow)]
struct Due {
    id: Uuid,
    tenant_id: Uuid,
    user_id: Uuid,
}

/// Reads the list of every service again, then tells people about the models they chose that end or are gone. One
/// light request a day for each, and none is asked twice: a service that does not answer keeps the list it had.
pub async fn refresh(db: &Db, env: &Envelope, mode: Mode) -> Result<(), Error> {
    let due: Vec<Due> = sqlx::query_as(
        "SELECT p.id, p.tenant_id, coalesce(p.owner_user_id, w.id) AS user_id
         FROM model_providers p
         LEFT JOIN LATERAL (SELECT id FROM users_who_can($1) u WHERE u.tenant_id = p.tenant_id
                            ORDER BY u.created_at, u.id LIMIT 1) w ON p.owner_user_id IS NULL
         WHERE p.enabled AND coalesce(p.owner_user_id, w.id) IS NOT NULL
           AND (p.models_fetched_at IS NULL OR p.models_fetched_at < now() - interval '20 hours')
         ORDER BY p.id",
    )
    .bind(Capability::Models.as_str())
    .fetch_all(db.system())
    .await
    .map_err(db_err)?;
    let mut gone: HashMap<Uuid, HashSet<String>> = HashMap::new();
    for d in due {
        let scope = Scope {
            tenant_id: d.tenant_id,
            user_id: d.user_id,
        };
        match read(db, env, mode, scope, d.id).await {
            Ok(Some(lost)) => {
                gone.insert(d.id, lost);
            }
            Ok(None) => {}
            Err(e) => tracing::debug!(provider = %d.id, error = %e.message, "its models could not be listed"),
        }
    }
    tell(db, &gone, OffsetDateTime::now_utc().date()).await
}

/// Reads one list again and keeps it: the models that are no longer in it.
async fn read(
    db: &Db,
    env: &Envelope,
    mode: Mode,
    scope: Scope,
    id: Uuid,
) -> Result<Option<HashSet<String>>, Error> {
    let mut tx = db.scoped(scope).await?;
    let (row, mut cfg) = providers::config(&mut tx, env, scope, id).await?;
    tx.commit().await.map_err(db_err)?;
    if row.built_in() || cfg.kind == ProviderKind::Fake {
        return Ok(None);
    }
    providers::attach_token(&mut cfg, &row, db, env, &providers::sign_in_clients(), scope);
    let unavailable = |m: String| Error::new(bragnan_core::error::ErrorKind::Unavailable, m);
    let service = build(cfg, mode).map_err(|e| unavailable(e.message))?;
    let models = tokio::time::timeout(PATIENCE, service.models())
        .await
        .map_err(|_| unavailable("it did not answer in time".into()))?
        .map_err(|e| unavailable(e.message))?;
    // An empty list says nothing: the one it had stays.
    if models.is_empty() {
        return Ok(None);
    }
    sqlx::query("UPDATE model_providers SET models = $2, models_fetched_at = now() WHERE id = $1")
        .bind(id)
        .bind(serde_json::to_value(&models).map_err(Error::internal)?)
        .execute(db.system())
        .await
        .map_err(db_err)?;
    let now: HashSet<String> = models.into_iter().map(|m| m.id).collect();
    Ok(Some(
        row.listed()
            .into_iter()
            .map(|m| m.id)
            .filter(|m| !now.contains(m))
            .collect(),
    ))
}

/// Tells whoever chose a model that ends soon, or that is `gone` from the list of its service.
pub async fn tell(db: &Db, gone: &HashMap<Uuid, HashSet<String>>, today: Date) -> Result<(), Error> {
    let used: Vec<Used> = sqlx::query_as(USED)
        .bind(Capability::Models.as_str())
        .fetch_all(db.system())
        .await
        .map_err(db_err)?;
    let rows: Vec<(Uuid, String, String, Option<serde_json::Value>)> =
        sqlx::query_as("SELECT id, kind, label, models FROM model_providers WHERE enabled")
            .fetch_all(db.system())
            .await
            .map_err(db_err)?;
    let services: HashMap<Uuid, (String, String, HashMap<String, ModelInfo>)> = rows
        .into_iter()
        .map(|(id, kind, label, models)| {
            let models: Vec<ModelInfo> = models
                .and_then(|m| serde_json::from_value(m).ok())
                .unwrap_or_default();
            let models = models.into_iter().map(|m| (m.id.clone(), m)).collect();
            (id, (kind, label, models))
        })
        .collect();
    for u in used {
        let Some((kind, label, models)) = services.get(&u.provider_id) else {
            continue;
        };
        // Bragnan asks for what replaces it: there is nothing to do.
        if ProviderKind::parse(kind).is_some_and(|k| in_service(k, &u.model) != u.model) {
            continue;
        }
        let t = texts(&u.locale);
        let listed = models.get(&u.model);
        let left = listed.and_then(|m| Some((m, days_left(m, today)?)));
        let (title, mut body, key) = match left {
            Some((m, left)) => {
                let Some(stage) = TOLD_DAYS.into_iter().find(|d| left <= *d) else {
                    continue;
                };
                let day = m.ends.clone().unwrap_or_default();
                (
                    fill(t.model_ending_title, &[("model", &u.model), ("date", &day)]),
                    fill(t.model_ending_body, &[("provider", label)]),
                    format!("model_ending:{}:{}:{day}:{stage}", u.provider_id, u.model),
                )
            }
            None if listed.is_none() && gone.get(&u.provider_id).is_some_and(|g| g.contains(&u.model)) => (
                fill(t.model_gone_title, &[("model", &u.model)]),
                fill(t.model_gone_body, &[("provider", label)]),
                format!("model_gone:{}:{}", u.provider_id, u.model),
            ),
            None => continue,
        };
        if let Some(instead) = listed.and_then(|m| m.instead.as_deref()) {
            body = format!(
                "{body} {}",
                fill(t.model_instead, &[("provider", label), ("model", instead)])
            );
        }
        bragnan_notify::notify_system(
            db.system(),
            New {
                user_id: u.user_id,
                kind: "models.ending",
                title,
                body: Some(body),
                subject: json!({ "kind": "settings", "id": u.screen }),
                priority: Priority::High,
                group_key: None,
                dedup_key: Some(key),
            },
        )
        .await?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use time::macros::date;

    #[test]
    fn a_model_ends_when_its_service_says_so() {
        let model = |ends: Option<&str>| ModelInfo {
            ends: ends.map(str::to_owned),
            ..ModelInfo::default()
        };
        let today = date!(2026 - 12 - 25);
        assert!(ending(&model(Some("2027-01-06")), today));
        assert!(ending(&model(Some("2026-12-01")), today));
        assert!(!ending(&model(Some("2027-06-01")), today));
        assert!(!ending(&model(None), today) && !ending(&model(Some("soon")), today));
        assert_eq!(days_left(&model(Some("2027-01-01")), today), Some(7));
    }
}
