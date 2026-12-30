//! Whether the data of an outside service can come too (ADR-0243), known before the person ticks anything: a connection they have
//! here, or a key found in what they import, is tried on the service it is of, with the lightest call there is.
//!
//! The key goes to its own service and nowhere else: only ready-made services whose address is the same for everyone are
//! tried, and only with a key that has the name of that service. The model names the service, and never sees the key.

use std::path::PathBuf;

use bragnan_apis::connect::{self, Checked};
use bragnan_apis::http::{Key, Net};
use bragnan_apis::services::{self, Asks, Service};
use bragnan_apis::{Setup, Target, store};
use bragnan_core::error::Error;
use bragnan_db::{Db, Scope, Tx, db_err};
use bragnan_ways_out::Use;
use serde::{Deserialize, Serialize};

use super::better::{Proposal, State};
use super::scan::{Secret, SecretKind};
use super::text;
use crate::ways;

/// Keys of one service that are tried, at most.
const TRIED: usize = 3;

/// What is known of the key that would bring the data.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
#[schema(as = AgentImportDataKey)]
pub enum KeyState {
    /// The service takes it: the data comes too.
    Works,
    /// There is one, and the service refuses it.
    Refused,
    /// The service did not answer: not known yet.
    Unanswered,
    /// There is none: the person adds one for the data to come.
    Missing,
}

/// The outside service that holds the data of a card.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[schema(as = AgentImportData)]
pub struct Data {
    /// Its id among the ready-made APIs.
    pub service: String,
    pub name: String,
    pub key: KeyState,
    /// The person has it connected here; otherwise the key is the one of the import, and is kept with it.
    pub connected: bool,
}

fn is_of(setup: &Setup, service: &Service) -> bool {
    match setup {
        Setup::Service { service: id, .. } => *id == service.id,
        Setup::Custom(c) => services::at(&c.base_url).is_some_and(|(s, _)| s.id == service.id),
    }
}

/// What a connection the person has says of it, as it was last checked.
async fn connected(tx: &mut Tx, service: &Service) -> Result<Option<KeyState>, Error> {
    let states: Vec<KeyState> = store::list(tx)
        .await?
        .into_iter()
        .filter(|c| c.enabled && c.setup.as_ref().is_some_and(|s| is_of(&s.0, service)))
        .map(|c| match c.status.as_str() {
            "ok" | "answers" => KeyState::Works,
            "unauthorized" => KeyState::Refused,
            _ => KeyState::Unanswered,
        })
        .collect();
    Ok([KeyState::Works, KeyState::Unanswered, KeyState::Refused]
        .into_iter()
        .find(|k| states.contains(k)))
}

/// The keys of an import that have the name of a service: `NOTION_API_KEY`, or `token` under `notion` in a settings file.
fn keys_of<'a>(secrets: &'a [Secret], service: &Service) -> Vec<&'a Secret> {
    let id = service.id.to_lowercase();
    secrets
        .iter()
        .filter(|s| s.kind == SecretKind::ApiKey)
        .filter(|s| {
            let words = text::words(&s.name);
            words.iter().any(|w| w.to_lowercase() == id) || words.concat().to_lowercase().contains(&id)
        })
        .take(TRIED)
        .collect()
}

async fn tried(
    db: &Db,
    env: &bragnan_vault::Envelope,
    scope: Scope,
    service: &Service,
    secrets: &[Secret],
) -> KeyState {
    let keys = keys_of(secrets, service);
    if keys.is_empty() || service.asks() != Asks::Nothing {
        return KeyState::Missing;
    }
    let Ok(target) = service.target(None) else {
        return KeyState::Missing;
    };
    // The person signs in there themselves: no key of the archive replaces it.
    if target.auth.sign_in_page().is_some() {
        return KeyState::Missing;
    }
    // By the way out the person chose for APIs, as every call to one.
    let host = target.host();
    let way = match ways::of_person(db, scope, env, Use::Apis).await {
        Ok(p) => p.filter(|p| p.sites.hold(&host) && !p.only_when_refused),
        Err(_) => return KeyState::Unanswered,
    };
    let way = match &way {
        Some(p) => match ways::open(p, None).await {
            Ok(open) => Some(open),
            Err(_) => return KeyState::Unanswered,
        },
        None => None,
    };
    let net = Net {
        private: &[],
        out: way.as_ref().map(|w| &w.out),
    };
    taken(&target, &keys, net).await
}

/// Whether the service takes one of the keys.
async fn taken(target: &Target, keys: &[&Secret], net: Net<'_>) -> KeyState {
    let mut said = KeyState::Refused;
    for secret in keys {
        let key = Key::new(None, &secret.value);
        match connect::check(target, None, Some(key), None, net).await {
            Checked::Works => return KeyState::Works,
            Checked::Failed("unauthorized") => {}
            _ => said = KeyState::Unanswered,
        }
    }
    said
}

/// What can bring the data of each service, for the cards that name one. `dir`: the archive, while it is there.
pub async fn look(
    db: &Db,
    env: &bragnan_vault::Envelope,
    scope: Scope,
    dir: Option<PathBuf>,
    asked: &[String],
) -> Result<Vec<Data>, Error> {
    let mut out: Vec<Data> = Vec::new();
    let mut secrets: Option<Vec<Secret>> = None;
    for id in asked {
        let Some(service) = services::find(id) else {
            continue;
        };
        if out.iter().any(|d| d.service == service.id) {
            continue;
        }
        let mut tx = db.scoped(scope).await?;
        let here = connected(&mut tx, service).await?;
        tx.commit().await.map_err(db_err)?;
        let key = match here {
            Some(k) => k,
            None => {
                if secrets.is_none() {
                    secrets = Some(match &dir {
                        Some(dir) => super::scan_dir(dir.clone(), true)
                            .await?
                            .map(|s| s.secrets)
                            .unwrap_or_default(),
                        None => Vec::new(),
                    });
                }
                tried(db, env, scope, service, secrets.as_deref().unwrap_or_default()).await
            }
        };
        out.push(Data {
            service: service.id.clone(),
            name: service.name.clone(),
            key,
            connected: here.is_some(),
        });
    }
    Ok(out)
}

/// What the person connected since: a card says at once that the data comes.
pub async fn now(tx: &mut Tx, proposals: &mut [Proposal]) -> Result<(), Error> {
    for p in proposals {
        if !matches!(p.state, State::Proposed | State::Chosen) {
            continue;
        }
        let Some(data) = p
            .data
            .as_mut()
            .filter(|d| d.key != KeyState::Works || d.connected)
        else {
            continue;
        };
        let Some(service) = services::find(&data.service) else {
            continue;
        };
        match connected(tx, service).await? {
            Some(key) => (data.key, data.connected) = (key, true),
            // Taken away since: the key of the archive is not tried at each look.
            None if data.connected => (data.key, data.connected) = (KeyState::Missing, false),
            None => {}
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use zeroize::Zeroizing;

    fn secret(name: &str, kind: SecretKind) -> Secret {
        Secret {
            id: "s1".into(),
            name: name.into(),
            source: ".env".into(),
            kind,
            value: Zeroizing::new("x".into()),
            provider: None,
            channel: None,
        }
    }

    #[test]
    fn only_a_key_with_the_name_of_the_service_is_tried_on_it() {
        let all = [
            secret("NOTION_API_KEY", SecretKind::ApiKey),
            secret("NOTION_PASSWORD", SecretKind::Login),
            secret("OPENAI_API_KEY", SecretKind::ApiKey),
            secret("API_KEY", SecretKind::ApiKey),
            secret("mcp notion token", SecretKind::ApiKey),
        ];
        let names = |id: &str| -> Vec<&str> {
            keys_of(&all, services::find(id).unwrap())
                .into_iter()
                .map(|s| s.name.as_str())
                .collect()
        };
        assert_eq!(names("notion"), ["NOTION_API_KEY", "mcp notion token"]);
        assert!(names("airtable").is_empty());
    }
}
