//! The code sandbox's optional features (ADR-0045): programs with internet access, the browser,
//! building apps in Rust (JavaScript apps need no build, ADR-0046) and the workshop (ADR-0090). An
//! instance administrator turns them on or off in the interface; until they choose, the
//! environment's initial values apply (`BRAGNAN_SANDBOX_INTERNET`, `_BROWSER`, `_APP_BUILDS`,
//! `_WORKSHOP`). A request is not offered the tools of a feature that is off.

use bragnan_core::error::{Error, ErrorKind};
use bragnan_db::{AuditEntry, Db, Scope, Tx, audit, db_err, sqlx};
use bragnan_sandbox::client::Image;
use bragnan_sandbox::images::ImageState;
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::tools::{browser, code, robots, training, workshop};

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
    /// Each person has a workshop, where their assistant installs software that stays. Commands
    /// there reach the sites only when `internet` is on too.
    #[serde(default)]
    pub workshop: bool,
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
                workshop: s.workshop,
            },
            None => Self::default(),
        }
    }

    /// Once `id` is turned on or off, with what goes with it: the browser reaches pages through the internet
    /// access of programs.
    #[must_use]
    pub fn turned(self, id: &str, on: bool) -> Self {
        match id {
            "internet" => Self {
                internet: on,
                browser: on && self.browser,
                ..self
            },
            "browser" => Self {
                internet: on || self.internet,
                browser: on,
                ..self
            },
            "app_builds" => Self {
                app_builds: on,
                ..self
            },
            "workshop" => Self { workshop: on, ..self },
            _ => self,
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
        if !self.workshop {
            off.extend(workshop::ALL);
            off.extend(training::ALL);
            off.push(robots::TRAIN);
        } else if !self.internet {
            off.push(workshop::RUN_ONLINE);
        }
        // Rust apps off: app_draft_build refuses a Rust draft, and writing JavaScript apps stays.
        off
    }
}

type Row = (Option<bool>, Option<bool>, Option<bool>, Option<bool>);
const READ: &str =
    "SELECT sandbox_internet, sandbox_browser, sandbox_app_builds, sandbox_workshop FROM instance_settings";

async fn load<'e, E>(e: E, initial: Features) -> Result<Features, Error>
where
    E: sqlx::Executor<'e, Database = sqlx::Postgres>,
{
    let row: Option<Row> = sqlx::query_as(READ).fetch_optional(e).await.map_err(db_err)?;
    let (internet, browser, app_builds, workshop) = row.unwrap_or_default();
    let f = Features {
        internet: internet.unwrap_or(initial.internet),
        browser: browser.unwrap_or(initial.browser),
        app_builds: app_builds.unwrap_or(initial.app_builds),
        workshop: workshop.unwrap_or(initial.workshop),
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

/// The job that keeps the images pulled on demand in step with the switches (ADR-0045): queued when
/// an administrator changes the features, and every hour.
pub const BUILD_IMAGE_KIND: &str = "sandbox.build_image";

/// Has the sandbox's controller pull the images of the features that are on (the browser, apps in
/// Rust, the workshop) and remove those of the features that are off. Nothing to do without a
/// sandbox, or for an image its controller does not have.
pub async fn reconcile_images(
    pool: &sqlx::PgPool,
    initial: Features,
    sandbox: Option<&bragnan_sandbox::client::SandboxClient>,
    again: bool,
) -> Result<(), Error> {
    let Some(sandbox) = sandbox else {
        return Ok(());
    };
    let on = for_instance(pool, initial).await?;
    // The other machines (ADR-0209) have the same, but for the workshops: those stay on this one. One that does not
    // answer keeps nobody waiting: it is asked again in an hour, or when it is added.
    for m in sandbox.others() {
        let on = Features {
            workshop: false,
            ..on
        };
        if let Err(e) = images_of(m, on, again).await {
            let name = m.machine().map(|m| m.name.as_str()).unwrap_or_default();
            tracing::warn!(machine = name, error = %e.message, "a sandbox machine did not get its images");
        }
    }
    images_of(sandbox, on, again).await
}

async fn images_of(
    sandbox: &bragnan_sandbox::client::SandboxClient,
    on: Features,
    again: bool,
) -> Result<(), Error> {
    let health = sandbox.health().await?;
    let one_browser = health.browsers.is_empty();
    if !one_browser {
        reconcile_browsers(sandbox, &health, on, again).await?;
    }
    for (image, on) in [
        // Apps are photographed with it too, for the catalog.
        (Image::Browser, on.browser || on.app_builds),
        (Image::Build, on.app_builds),
        (Image::Workshop, on.workshop),
    ] {
        if image == Image::Browser && !one_browser {
            continue;
        }
        match sandbox.want_image(image, on, again).await {
            Ok(s) => tracing::info!(?image, on, state = ?s.state, "sandbox image"),
            // The controller has no such image configured: the feature cannot be used there.
            Err(e) if e.kind == ErrorKind::NotFound => {}
            Err(e) => return Err(e),
        }
    }
    Ok(())
}

/// The browser that was chosen (ADR-0153), the one of helpers (ADR-0161), and one that draws to photograph apps when
/// the first one does not. The others
/// go once those are there: a download that fails does not leave the instance without a browser.
async fn reconcile_browsers(
    sandbox: &bragnan_sandbox::client::SandboxClient,
    health: &bragnan_sandbox::client::Health,
    on: Features,
    again: bool,
) -> Result<(), Error> {
    let used = on.browser.then(|| health.engine(sandbox.engine())).flatten();
    let draws = on
        .app_builds
        .then(|| health.engine_that_draws(sandbox.engine()))
        .flatten();
    let helpers = on.browser.then(|| sandbox.engine_of_helpers(health)).flatten();
    let kept: Vec<_> = [used, draws, helpers].into_iter().flatten().collect();
    // One's own browser is driven from the image of another one: that image stays for both.
    let stays = |id: &str| {
        bragnan_core::browser_engines::get(id).is_some_and(|e| kept.iter().any(|k| k.image == e.image))
    };
    let mut all_there = true;
    for id in kept.iter().map(|e| e.id.as_str()) {
        let s = sandbox.want_browser(id, true, again).await?;
        tracing::info!(browser = id, state = ?s.state, "sandbox image");
        all_there &= s.state == ImageState::Ready;
    }
    for (id, image) in &health.browsers {
        let there = !matches!(image.state, ImageState::Absent | ImageState::Downloading);
        if all_there && there && !stays(id) {
            let s = sandbox.want_browser(id, false, again).await?;
            tracing::info!(browser = id, state = ?s.state, "sandbox image removed");
        }
    }
    Ok(())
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
    Ok(row.is_some_and(|(i, b, a, w)| i.is_some() || b.is_some() || a.is_some() || w.is_some()))
}

/// Turns features on or off, for the whole instance: instance administrators only (the database
/// checks too). Audited.
pub async fn set(tx: &mut Tx, scope: Scope, f: Features) -> Result<Features, Error> {
    if f.browser && !f.internet {
        return Err(Error::field("browser", "needs_internet"));
    }
    sqlx::query("SELECT set_sandbox_features($1, $2, $3, $4)")
        .bind(f.internet)
        .bind(f.browser)
        .bind(f.app_builds)
        .bind(f.workshop)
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
        metadata: json!({
            "internet": f.internet, "browser": f.browser, "app_builds": f.app_builds, "workshop": f.workshop,
        }),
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
            workshop: true,
        };
        assert!(all.off_tools().is_empty());
        let offline = Features {
            internet: false,
            browser: false,
            ..all
        };
        assert!(offline.off_tools().contains(&workshop::RUN_ONLINE));
        assert!(!offline.off_tools().contains(&workshop::RUN));
        let off = Features::default().off_tools();
        assert!(off.contains(&code::RUN_ONLINE) && off.contains(&browser::ACT));
        assert!(workshop::ALL.iter().all(|t| off.contains(t)));
        assert!(!off.contains(&app_drafts::BUILD) && !off.contains(&code::RUN));
        // The browser needs internet access.
        let browser_only = Features {
            browser: true,
            ..Features::default()
        };
        assert!(!browser_only.consistent().browser);
    }
}
