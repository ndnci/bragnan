//! The settings of the instance an administrator changes in the app (ADR-0083): the services
//! people sign in to, single sign-on, chat apps, limits, and what Bragnan may reach and trust.
//!
//! A setting stands for a variable of the environment ([`catalog`]), and the configuration is read
//! as it always was, from a lookup by name: first the environment, then what was saved here. The
//! same checks apply to both, and nothing else in Bragnan has to know where a value comes from.
//!
//! - The environment always wins: whoever runs the server decides, and the app then shows the
//!   setting without letting anyone change it. A variable holding its own default does not count,
//!   because the compose files used to pass one for every setting.
//! - A change needs no restart: the database tells the API and the workers ([`watch`]), which read
//!   their configuration again.
//! - A saved setting that became invalid never keeps Bragnan from starting: it is left out, and
//!   the log says so.

pub mod catalog;
mod input;
mod store;
pub mod texts;

use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::Duration;

use bragnan_core::config::{Config, ConfigError};
use bragnan_core::error::Error;
use bragnan_db::db_err;
use bragnan_vault::Envelope;
use sqlx::PgPool;
use sqlx::postgres::PgListener;
use tokio_util::sync::CancellationToken;

pub use catalog::{Accept, Field, Group, Kind, UNITS, Unit};
pub use input::{proposed, read};
pub use store::{PURPOSE, Stored, Values, clear, load, save};

/// The channel the database announces changes on.
const CHANNEL: &str = "bragnan_settings";

type Lookup = dyn Fn(&str) -> Option<String> + Send + Sync;

/// What whoever runs the server set.
#[derive(Clone)]
pub struct Environment(Arc<Lookup>);

impl Default for Environment {
    fn default() -> Self {
        Self::new(|k| std::env::var(k).ok())
    }
}

impl std::fmt::Debug for Environment {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Environment")
    }
}

/// Where the value in use comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
#[schema(as = InstanceSettingSource)]
pub enum Source {
    /// Set by whoever runs the server; read-only in the app.
    Environment,
    /// Set by an administrator in the app.
    App,
    /// Nobody set it.
    Default,
}

impl Environment {
    /// From any lookup by name (tests).
    pub fn new(get: impl Fn(&str) -> Option<String> + Send + Sync + 'static) -> Self {
        Self(Arc::new(get))
    }

    pub fn get(&self, variable: &str) -> Option<String> {
        (self.0)(variable).filter(|v| !v.trim().is_empty())
    }

    /// What a field is when nobody chose. The search installed on this server is used without having
    /// to be chosen: an administrator can still choose another one, or none.
    pub fn default_of(&self, field: &Field) -> Option<&'static str> {
        if field.variable == "BRAGNAN_WEB_SEARCH" && self.get("BRAGNAN_SEARCH_URL").is_some() {
            return Some("searxng");
        }
        // The hosting service updates the instances it runs.
        if field.variable == "BRAGNAN_AUTO_UPDATES" && self.get("BRAGNAN_CLOUD_DOMAINS_URL").is_some() {
            return Some("none");
        }
        // What was answered when Bragnan was installed, which an administrator may change (ADR-0125).
        if field.variable == "BRAGNAN_INSTALL_COUNT" {
            let said = self.get(field.variable);
            return ["on", "off"]
                .into_iter()
                .find(|v| said.as_deref().map(str::trim) == Some(v));
        }
        field.default
    }

    /// The variables of a unit that are set. Its own default does not count.
    pub fn sets(&self, unit: &Unit) -> Vec<&'static str> {
        unit.fields
            .iter()
            .flat_map(|f| {
                let value = self
                    .get(f.variable)
                    .filter(|v| Some(v.trim()) != self.default_of(f));
                let file = f.file.filter(|file| self.get(file).is_some());
                [value.map(|_| f.variable), file]
            })
            .flatten()
            .collect()
    }

    /// A hosting service runs this instance: it answers for its backups or its domains.
    fn hosted(&self) -> bool {
        self.get("BRAGNAN_CLOUD_DOMAINS_URL").is_some()
            || self
                .get("BRAGNAN_BACKUPS_BY_HOST")
                .is_some_and(|v| v.trim() == "true")
    }

    /// Whether the settings of a group are not the administrator's to change: those of the host.
    pub fn locks(&self, group: Group) -> bool {
        group.of_the_host() && self.hosted()
    }

    pub fn source(&self, unit: &Unit, stored: &Stored) -> Source {
        if !self.sets(unit).is_empty() {
            Source::Environment
        } else if stored.has(unit.id) && !self.locks(unit.group) {
            Source::App
        } else {
            Source::Default
        }
    }

    /// Whether an administrator may change a setting here: not one the host answers for, nor one the
    /// environment sets. The error's field is `setting`, its code `by_host` or `managed`.
    pub fn editable(&self, unit: &Unit) -> Result<(), Error> {
        if self.locks(unit.group) {
            return Err(Error::field("setting", "by_host"));
        }
        if !self.sets(unit).is_empty() {
            return Err(Error::field("setting", "managed"));
        }
        Ok(())
    }

    /// The configuration with a change to `unit`, or which of its fields is not right.
    pub fn checked(&self, changed: &Stored, unit: &Unit) -> Result<Config, Error> {
        let cfg = self.config(changed).map_err(|e| {
            let variable = variable_of(&e);
            match unit
                .fields
                .iter()
                .find(|f| f.variable == variable || f.file == Some(variable))
            {
                Some(f) => Error::field(f.name, "invalid"),
                // Another saved setting is broken: this one cannot be judged, and it is not its fault.
                None => Error::internal(e),
            }
        })?;
        // SearXNG chosen with nowhere to find it: none is installed on this server either.
        if unit.id == "web_search"
            && changed.value(unit.id, "service") == Some("searxng")
            && cfg.research_sources.web.is_none()
        {
            return Err(Error::field("searxng_url", "required"));
        }
        Ok(cfg)
    }

    /// The value in use of a field, or its default. Never a secret.
    pub fn value(&self, unit: &Unit, field: &Field, stored: &Stored) -> Option<String> {
        if field.kind == Kind::Secret {
            return None;
        }
        match self.source(unit, stored) {
            Source::Environment => self.get(field.variable),
            Source::App => stored.value(unit.id, field.name).map(str::to_owned),
            Source::Default => None,
        }
        .or_else(|| self.default_of(field).map(str::to_owned))
    }

    /// The configuration the environment and the saved settings make together, checked like any
    /// other.
    pub fn config(&self, stored: &Stored) -> Result<Config, ConfigError> {
        self.config_without(stored, &HashSet::new())
    }

    fn config_without(&self, stored: &Stored, left_out: &HashSet<&str>) -> Result<Config, ConfigError> {
        let saved: HashMap<&str, &str> = UNITS
            .iter()
            .filter(|u| !left_out.contains(u.id) && self.source(u, stored) == Source::App)
            .flat_map(|u| u.fields.iter().map(move |f| (u, f)))
            .filter_map(|(u, f)| Some((f.variable, stored.value(u.id, f.name)?)))
            .collect();
        Config::from_lookup(|k| match saved.get(k) {
            Some(v) => Some((*v).to_owned()),
            None => (self.0)(k),
        })
    }

    /// Like [`Environment::config`], leaving out the saved settings that are not valid any more
    /// (a newer version may be stricter). Fails only when the environment itself is not valid.
    pub fn config_that_starts(&self, stored: &Stored) -> Result<Config, ConfigError> {
        let mut left_out = HashSet::new();
        loop {
            let e = match self.config_without(stored, &left_out) {
                Ok(cfg) => return Ok(cfg),
                Err(e) => e,
            };
            match catalog::of_variable(variable_of(&e)) {
                Some((unit, _)) if self.source(unit, stored) == Source::App && left_out.insert(unit.id) => {
                    tracing::error!(error = %e, setting = unit.id, "a saved setting is not valid and is left out");
                }
                _ => return Err(e),
            }
        }
    }

    /// The configuration in use: the environment, and what is saved in the database.
    pub async fn load(&self, pool: &PgPool, env: &Envelope) -> Result<Config, Error> {
        let stored = load(pool, env).await?;
        self.config_that_starts(&stored).map_err(Error::internal)
    }
}

/// The variable a configuration error is about.
pub fn variable_of(e: &ConfigError) -> &'static str {
    match e {
        ConfigError::Missing(key) | ConfigError::Invalid { key, .. } => key,
    }
}

/// Tells two states of the saved settings apart: every save gives its values new IDs.
pub type Version = String;

/// The version of what is saved now, to read before [`Environment::load`] and give to [`watch`].
pub async fn version(pool: &PgPool) -> Result<Version, Error> {
    sqlx::query_scalar("SELECT coalesce(md5(string_agg(id::text, '' ORDER BY id)), '') FROM instance_options")
        .fetch_one(pool)
        .await
        .map_err(db_err)
}

/// Calls `changed` each time settings are saved, by any process, until `stop`. The connection may
/// drop (a database restart): it is made again, and what was saved since `version` without being
/// heard is noticed then.
pub async fn watch<F>(pool: PgPool, mut seen: Version, stop: CancellationToken, changed: impl Fn() -> F)
where
    F: Future<Output = ()>,
{
    loop {
        let listening = async {
            let mut l = PgListener::connect_with(&pool).await.map_err(db_err)?;
            l.listen(CHANNEL).await.map_err(db_err)?;
            Ok::<_, Error>(l)
        };
        let listener = tokio::select! {
            _ = stop.cancelled() => return,
            l = listening => l,
        };
        if let Ok(mut l) = listener {
            loop {
                let now = version(&pool).await.unwrap_or_else(|_| seen.clone());
                if now != seen {
                    seen = now;
                    changed().await;
                }
                let heard = tokio::select! {
                    _ = stop.cancelled() => return,
                    n = l.try_recv() => n,
                };
                if !matches!(heard, Ok(Some(_))) {
                    break;
                }
            }
        }
        tokio::select! {
            _ = stop.cancelled() => return,
            _ = tokio::time::sleep(Duration::from_secs(5)) => {}
        }
    }
}

#[cfg(test)]
mod tests;
