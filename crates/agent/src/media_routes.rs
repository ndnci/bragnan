//! Which model creates what (ADR-0086).
//!
//! For each kind of creation (images, videos, music, sound effects, speech) a person or a space
//! keeps an ordered list of models, as for the profiles ([`crate::routing`]): the first is used,
//! the next ones when it fails. Without a list, the first connected service that makes it is used,
//! with the model Bragnan suggests for it. The local-private profile keeps its promise here too:
//! nothing is sent to a service outside the person's infrastructure.

use bragnan_core::error::Error;
use bragnan_core::ids::new_id;
use bragnan_db::{Scope, Tx, db_err, sqlx};
use bragnan_providers::{ModelUse, ProviderKind, media};
use serde::Serialize;
use time::OffsetDateTime;
use uuid::Uuid;

use crate::model_ends::ending;
use crate::providers::{self, ProviderRow};
use crate::routing::{self, Choice, Profile, RouteOwner};

#[derive(Debug, Clone, Serialize, sqlx::FromRow)]
pub struct MediaRoute {
    pub user_id: Option<Uuid>,
    pub workspace_id: Option<Uuid>,
    /// `image`, `video`, `music`, `sound` or `speech`.
    pub makes: String,
    pub position: i16,
    pub provider_id: Uuid,
    pub model: String,
}

/// The person's lists and those of their spaces.
pub async fn list(tx: &mut Tx) -> Result<Vec<MediaRoute>, Error> {
    sqlx::query_as::<_, MediaRoute>(
        "SELECT user_id, workspace_id, makes, position, provider_id, model
         FROM media_routes ORDER BY workspace_id NULLS FIRST, makes, position",
    )
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)
}

/// Whether this provider creates it, for the services that say what each model is for.
pub fn makes(row: &ProviderRow, wanted: ModelUse) -> bool {
    // The host's provider answers messages with the models the host pays for, nothing else.
    !row.managed && ProviderKind::parse(&row.kind).is_some_and(|k| media::makes(k).contains(&wanted))
}

/// Replaces the ordered models that create `wanted`; an empty list goes back to the automatic
/// choice.
pub async fn set(
    tx: &mut Tx,
    scope: Scope,
    owner: RouteOwner,
    wanted: ModelUse,
    models: &[(Uuid, String)],
) -> Result<(), Error> {
    if !wanted.creates() {
        return Err(Error::field("use", "invalid"));
    }
    routing::check_list(models)?;
    for (provider_id, _) in models {
        let row = providers::get(tx, *provider_id).await?;
        if !makes(&row, wanted) {
            return Err(Error::field("models", "cannot_make"));
        }
    }
    routing::may_choose_for(tx, owner).await?;
    let (user_id, workspace_id) = match owner {
        RouteOwner::User => (Some(scope.user_id), None),
        RouteOwner::Workspace(ws) => (None, Some(ws)),
    };
    sqlx::query(
        "DELETE FROM media_routes WHERE makes = $1
           AND user_id IS NOT DISTINCT FROM $2 AND workspace_id IS NOT DISTINCT FROM $3",
    )
    .bind(wanted.as_str())
    .bind(user_id)
    .bind(workspace_id)
    .execute(&mut **tx)
    .await
    .map_err(db_err)?;
    for (i, (provider_id, model)) in models.iter().enumerate() {
        sqlx::query(
            "INSERT INTO media_routes (id, tenant_id, user_id, workspace_id, makes, position, provider_id, model)
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8)",
        )
        .bind(new_id())
        .bind(scope.tenant_id)
        .bind(user_id)
        .bind(workspace_id)
        .bind(wanted.as_str())
        .bind(i as i16)
        .bind(provider_id)
        .bind(model.trim())
        .execute(&mut **tx)
        .await
        .map_err(db_err)?;
    }
    Ok(())
}

/// What can create something for the work of a space.
#[derive(Debug, Clone, Default)]
pub struct Makers {
    /// In order: the list of the person, else of the space, else the first service that makes it.
    pub first: Vec<Choice>,
    /// The other connected services that make it, for when those fail.
    pub others: Vec<Choice>,
    /// Services exist, and the local and private profile keeps the request from going there.
    pub kept_private: bool,
}

impl Makers {
    pub fn is_empty(&self) -> bool {
        self.first.is_empty() && self.others.is_empty()
    }
}

/// The model of a provider used when nobody chose one: the one suggested for the service, among
/// those it listed at its last test and that are not about to end, else the first it listed.
pub fn suggested(row: &ProviderRow, wanted: ModelUse) -> Option<String> {
    if !makes(row, wanted) {
        return None;
    }
    let kind = ProviderKind::parse(&row.kind)?;
    let favourites = media::favourites(kind, wanted);
    if row.models.is_none() {
        return favourites.first().map(|m| (*m).to_owned());
    }
    let today = OffsetDateTime::now_utc().date();
    let listed = row.listed();
    favourites
        .iter()
        .find(|f| listed.iter().any(|l| l.id == **f && !ending(l, today)))
        .map(|f| (*f).to_owned())
        .or_else(|| row.listed_for(wanted).into_iter().next())
}

/// The models that may create `wanted` for work in `workspace_id`.
pub async fn makers(
    tx: &mut Tx,
    scope: Scope,
    workspace_id: Uuid,
    wanted: ModelUse,
) -> Result<Makers, Error> {
    let private = routing::effective_profile(tx, scope, workspace_id).await? == Profile::LocalPrivate;
    let mut kept_private = false;
    let mut providers = Vec::new();
    // The person's own come before the shared ones, the default before the others.
    for row in providers::list(tx).await? {
        if !row.enabled || !makes(&row, wanted) {
            continue;
        }
        if private && !routing::is_local(&row) {
            kept_private = true;
            continue;
        }
        providers.push(row);
    }
    let routes = list(tx).await?;
    let of = |own: bool| -> Vec<Choice> {
        routes
            .iter()
            .filter(|r| r.makes == wanted.as_str())
            .filter(|r| {
                if own {
                    r.user_id == Some(scope.user_id)
                } else {
                    r.workspace_id == Some(workspace_id)
                }
            })
            .filter_map(|r| {
                let provider = providers.iter().find(|p| p.id == r.provider_id)?.clone();
                Some(Choice {
                    provider,
                    model: r.model.clone(),
                })
            })
            .collect()
    };
    let mut first = of(true);
    if first.is_empty() {
        first = of(false);
    }
    let mut others: Vec<Choice> = providers
        .iter()
        .filter(|p| !first.iter().any(|c| c.provider.id == p.id))
        .filter_map(|p| {
            Some(Choice {
                model: suggested(p, wanted)?,
                provider: p.clone(),
            })
        })
        .collect();
    if first.is_empty() && !others.is_empty() {
        first.push(others.remove(0));
    }
    Ok(Makers {
        first,
        others,
        kept_private,
    })
}
