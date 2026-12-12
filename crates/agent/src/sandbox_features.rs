//! The code sandbox's optional features (ADR-0045): programs with internet access, the browser and
//! building apps in Rust (JavaScript apps need no build, ADR-0046). An instance administrator turns them on or off in the interface; until they
//! choose, the environment's initial values apply (`BRAGNAN_SANDBOX_INTERNET`, `_BROWSER`,
//! `_APP_BUILDS`). A request is not offered the tools of a feature that is off.

use bragnan_core::error::{Error, ErrorKind};
use bragnan_db::{AuditEntry, Db, Scope, Tx, audit, db_err, sqlx};
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::tools::{browser, code};

/// Which optional features of the code sandbox are on.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[schema(as = SandboxFeatures)]
pub struct Features {
    /// Programs may reach the hosts the sandbox allows (`run_code_online`, MCP programs).
    pub internet: bool,
    /// The browser tools. They reach pages through the same proxy, so they need `internet`.
    pub browser: bool,
    /// The assistant may also write apps in Rust, compiled in the sandbox. Apps in JavaScript
    /// need no build and are always offered.
    pub app_builds: bool,
}

const BROWSER_TOOLS: [&str; 8] = [
    browser::OPEN,
    browser::READ,
    browser::ACT,
    browser::TABS,
    browser::SCREENSHOT,
    browser::DOWNLOADS,
    browser::CLOSE,
    browser::HANDOVER,
];

impl Features {
    /// The environment's values, which apply until an administrator chooses.
    pub fn from_config(cfg: &bragnan_core::config::Config) -> Self {
        match &cfg.sandbox {
            Some(s) => Self {
                internet: s.internet,
                browser: s.browser,
                app_builds: s.app_builds,
            },
            None => Self::default(),
        }
    }

    /// No internet, no browser: pages are reached through the sandbox's egress proxy.
    fn consistent(self) -> Self {
        Self {
            browser: self.browser && self.internet,
            ..self
        }
    }

    /// The tools of the features that are off.
    pub fn off_tools(self) -> Vec<&'static str> {
        let mut off = Vec::new();
        if !self.internet {
            off.push(code::RUN_ONLINE);
        }
        if !self.browser {
            off.extend(BROWSER_TOOLS);
        }
        // Rust apps off: app_draft_build refuses a Rust draft, and writing JavaScript apps stays.
        off
    }
}

type Row = (Option<bool>, Option<bool>, Option<bool>);
const READ: &str = "SELECT sandbox_internet, sandbox_browser, sandbox_app_builds FROM instance_settings";

async fn load<'e, E>(e: E, initial: Features) -> Result<Features, Error>
where
    E: sqlx::Executor<'e, Database = sqlx::Postgres>,
{
    let row: Option<Row> = sqlx::query_as(READ).fetch_optional(e).await.map_err(db_err)?;
    let (internet, browser, app_builds) = row.unwrap_or_default();
    let f = Features {
        internet: internet.unwrap_or(initial.internet),
        browser: browser.unwrap_or(initial.browser),
        app_builds: app_builds.unwrap_or(initial.app_builds),
    };
    Ok(f.consistent())
}

/// The features on now: the administrator's choice, else `initial`.
pub async fn current(tx: &mut Tx, initial: Features) -> Result<Features, Error> {
    load(&mut **tx, initial).await
}

/// [`current`] for the instance's own checks, which act for no one.
pub async fn for_instance(pool: &sqlx::PgPool, initial: Features) -> Result<Features, Error> {
    load(pool, initial).await
}

/// The job that keeps the app build image in step with the switch (ADR-0045): queued when an
/// administrator changes the features, and every hour.
pub const BUILD_IMAGE_KIND: &str = "sandbox.build_image";

/// Has the sandbox's controller pull the app build image when apps in Rust are on, and remove it
/// when they are off. Nothing to do without a sandbox, or when its controller has no build image.
pub async fn reconcile_build_image(
    pool: &sqlx::PgPool,
    initial: Features,
    sandbox: Option<&bragnan_sandbox::client::SandboxClient>,
) -> Result<(), Error> {
    let Some(sandbox) = sandbox else {
        return Ok(());
    };
    let on = for_instance(pool, initial).await?.app_builds;
    match sandbox.want_build_image(on).await {
        Ok(s) => {
            tracing::info!(on, state = ?s.state, "app build image");
            Ok(())
        }
        // The controller has no build image configured: apps in Rust cannot be built there.
        Err(e) if e.kind == ErrorKind::NotFound => Ok(()),
        Err(e) => Err(e),
    }
}

/// [`current`], in a transaction of its own.
pub async fn read(db: &Db, scope: Scope, initial: Features) -> Result<Features, Error> {
    let mut tx = db.scoped(scope).await?;
    let f = current(&mut tx, initial).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(f)
}

/// Whether an administrator has chosen (else the environment's values apply).
pub async fn chosen(tx: &mut Tx) -> Result<bool, Error> {
    let row: Option<Row> = sqlx::query_as(READ)
        .fetch_optional(&mut **tx)
        .await
        .map_err(db_err)?;
    Ok(row.is_some_and(|(i, b, a)| i.is_some() || b.is_some() || a.is_some()))
}

/// Turns features on or off, for the whole instance: instance administrators only (the database
/// checks too). Audited.
pub async fn set(tx: &mut Tx, scope: Scope, f: Features) -> Result<Features, Error> {
    if f.browser && !f.internet {
        return Err(Error::field("browser", "needs_internet"));
    }
    sqlx::query("SELECT set_sandbox_features($1, $2, $3)")
        .bind(f.internet)
        .bind(f.browser)
        .bind(f.app_builds)
        .execute(&mut **tx)
        .await
        .map_err(|e| match e.as_database_error().and_then(|d| d.code()) {
            Some(code) if code == "42501" => {
                Error::new(ErrorKind::Forbidden, "Only instance administrators can do this.")
            }
            _ => db_err(e),
        })?;
    let entry = AuditEntry {
        tenant_id: Some(scope.tenant_id),
        actor_type: "user",
        actor_id: Some(scope.user_id),
        target_type: Some("instance"),
        metadata: json!({ "internet": f.internet, "browser": f.browser, "app_builds": f.app_builds }),
        ..AuditEntry::new("admin.sandbox.features", "success")
    };
    audit(tx, entry).await?;
    Ok(f)
}

/// The sites programs and the browser may reach, as an administrator chose them: `None` for
/// everything the sandbox's controller allows. The controller never allows more than its own list.
pub async fn sites(tx: &mut Tx) -> Result<Option<Vec<String>>, Error> {
    let row: Option<(Option<Vec<String>>,)> = sqlx::query_as("SELECT sandbox_sites FROM instance_settings")
        .fetch_optional(&mut **tx)
        .await
        .map_err(db_err)?;
    Ok(row.and_then(|(s,)| s))
}

/// [`sites`], in a transaction of its own: what a request that uses the network sends along.
pub async fn read_sites(db: &Db, scope: Scope) -> Result<Option<Vec<String>>, Error> {
    let mut tx = db.scoped(scope).await?;
    let s = sites(&mut tx).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(s)
}

/// Sets the sites, written as the sandbox writes them: host names, `*.domain`, `*`, or
/// `host:port` for a service on the local network. Instance administrators only. Audited.
pub async fn set_sites(
    tx: &mut Tx,
    scope: Scope,
    sites: Option<Vec<String>>,
) -> Result<Option<Vec<String>>, Error> {
    let sites = match sites {
        None => None,
        Some(list) => {
            let list: Vec<String> = list
                .iter()
                .map(|s| s.trim().to_owned())
                .filter(|s| !s.is_empty())
                .collect();
            let rules =
                bragnan_net::proxy::Rules::from_sites(&list).map_err(|_| Error::field("sites", "invalid"))?;
            Some(rules.sites())
        }
    };
    sqlx::query("SELECT set_sandbox_sites($1)")
        .bind(&sites)
        .execute(&mut **tx)
        .await
        .map_err(|e| match e.as_database_error().and_then(|d| d.code()) {
            Some(code) if code == "42501" => {
                Error::new(ErrorKind::Forbidden, "Only instance administrators can do this.")
            }
            Some(code) if code == "22023" => Error::field("sites", "too_many"),
            _ => db_err(e),
        })?;
    let entry = AuditEntry {
        tenant_id: Some(scope.tenant_id),
        actor_type: "user",
        actor_id: Some(scope.user_id),
        target_type: Some("instance"),
        metadata: json!({ "sites": sites }),
        ..AuditEntry::new("admin.sandbox.sites", "success")
    };
    audit(tx, entry).await?;
    Ok(sites)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tools::app_drafts;

    #[test]
    fn features_that_are_off_take_their_tools_away() {
        let all = Features {
            internet: true,
            browser: true,
            app_builds: true,
        };
        assert!(all.off_tools().is_empty());
        let off = Features::default().off_tools();
        assert!(off.contains(&code::RUN_ONLINE) && off.contains(&browser::ACT));
        assert!(!off.contains(&app_drafts::BUILD) && !off.contains(&code::RUN));
        // The browser needs internet access.
        let browser_only = Features {
            browser: true,
            ..Features::default()
        };
        assert!(!browser_only.consistent().browser);
    }
}
