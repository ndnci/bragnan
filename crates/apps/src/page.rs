//! The page of an app made from an answer (ADR-0139): the answer and its views, drawn by Bragnan, and the
//! APIs they read or send to.
//!
//! A package names an API and says what it asks of it; it never holds a key nor somebody's connection.
//! Who installs the app chooses one of their own, so that a package cannot decide where a key goes.

use std::collections::BTreeSet;

use bragnan_apis::{Custom, Setup};
use bragnan_core::error::{Error, ErrorKind};
use bragnan_db::{Db, Scope, Tx, db_err, sqlx};
use bragnan_views::page::{Asked, asked};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use uuid::Uuid;

use crate::{
    AppError, catalog,
    manifest::{Localized, Manifest, Page, check_localized},
    package::Package,
};

/// The largest page.
pub const MAX_PAGE: usize = 200 * 1024;
/// APIs one page may use.
pub const MAX_CONNECTIONS: usize = 6;

/// An API a page needs.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Connection {
    /// How the views name it: `[a-z0-9_-]{1,16}`.
    pub name: String,
    pub title: Localized,
    /// Where it is and how it is signed in to, to propose the right connection or to prepare a new one.
    /// The part of an address that is the author's own is left out.
    pub setup: Setup,
    /// What the views read, as people read it: `GET /orders`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub reads: Vec<String>,
    /// What the buttons send.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sends: Vec<String>,
}

fn bad(msg: impl Into<String>) -> AppError {
    AppError::Manifest(msg.into())
}

pub(crate) fn check(connections: &[Connection]) -> Result<(), AppError> {
    if connections.len() > MAX_CONNECTIONS {
        return Err(bad(format!("a page uses at most {MAX_CONNECTIONS} APIs")));
    }
    let mut seen = BTreeSet::new();
    for c in connections {
        let ok = (1..=16).contains(&c.name.len())
            && c.name
                .chars()
                .all(|l| l.is_ascii_lowercase() || l.is_ascii_digit() || l == '_' || l == '-');
        if !ok || !seen.insert(&c.name) {
            return Err(bad(format!(
                "connection name \"{}\" is invalid or repeated",
                c.name
            )));
        }
        check_localized(&format!("connection {} title", c.name), &c.title, 60)?;
        // A service whose address is the person's own is complete once they gave theirs.
        let whole = match &c.setup {
            Setup::Service { service, .. } => bragnan_apis::services::find(service).is_some(),
            // An API at home is fine in an app for oneself: `check_public` stands before a catalog.
            Setup::Custom(custom) => c.setup.target(&[origin(&custom.base_url)]).is_ok(),
        };
        if !whole {
            return Err(bad(format!(
                "connection {}: \"setup\" names a service Bragnan knows, or describes an API without any key",
                c.name
            )));
        }
    }
    Ok(())
}

fn origin(url: &str) -> String {
    bragnan_net::Url::parse(url)
        .map(|u| u.origin().ascii_serialization())
        .unwrap_or_default()
}

/// Whether the APIs of a page can be reached by anybody, for a catalog.
pub(crate) fn check_public(connections: &[Connection]) -> Result<(), AppError> {
    match connections
        .iter()
        .find(|c| matches!(c.setup, Setup::Custom(_)) && c.setup.target(&[]).is_err())
    {
        Some(c) => Err(bad(format!(
            "connection {}: only a public https:// address can be published",
            c.name
        ))),
        None => Ok(()),
    }
}

/// What a page asks, API by API, put in its manifest: the build does it, nobody writes it by hand.
pub fn fill(connections: &mut [Value], markdown: &str) {
    let all = asked(markdown);
    let of = |api: &str, sends: bool| -> Vec<&str> {
        all.iter()
            .filter(|a| a.api == api && a.sends == sends)
            .map(|a| a.asks.as_str())
            .collect()
    };
    for c in connections.iter_mut().filter(|c| c.is_object()) {
        let name = c["name"].as_str().unwrap_or_default().to_owned();
        c["reads"] = json!(of(&name, false));
        c["sends"] = json!(of(&name, true));
    }
}

/// What a page holds is what its manifest says: views that can be drawn, and nothing asked of an API
/// that the person would not read before they install it.
pub fn matches(page: &Page, markdown: &str) -> Result<(), AppError> {
    if markdown.len() > MAX_PAGE {
        return Err(bad(format!(
            "{} is larger than {} KB",
            page.entry,
            MAX_PAGE / 1024
        )));
    }
    if let Some(p) = bragnan_views::problems(markdown).into_iter().next() {
        return Err(bad(format!(
            "{}: the view {} does not fit: {}",
            page.entry, p.name, p.why
        )));
    }
    for a in asked(markdown) {
        let Asked { api, asks, sends } = &a;
        let Some(c) = page.connections.iter().find(|c| c.name == *api) else {
            return Err(bad(format!(
                "{}: a view uses the API \"{api}\", which is not in \"page.connections\"",
                page.entry
            )));
        };
        let said = if *sends { &c.sends } else { &c.reads };
        if !said.contains(asks) {
            let what = if *sends { "sends" } else { "reads" };
            return Err(bad(format!(
                "{}: \"{asks}\" is missing from the \"{what}\" of the connection {api}",
                page.entry
            )));
        }
    }
    Ok(())
}

/// The page of a package, checked against its manifest.
pub(crate) fn check_package(m: &Manifest, file: impl Fn(&str) -> Option<String>) -> Result<(), AppError> {
    let Some(page) = &m.page else {
        return Ok(());
    };
    let text = file(&page.entry).ok_or_else(|| bad(format!("{} is not text", page.entry)))?;
    matches(page, &text)
}

/// A header that says how to talk to an API, the same for everybody: any other may hold an account.
fn for_everyone(header: &str) -> bool {
    let header = header.to_ascii_lowercase();
    header.contains("version") || matches!(&*header, "accept" | "content-type")
}

/// The setup of somebody's connection as an app may carry it: without what is theirs.
pub fn without_owner(setup: &Setup) -> Setup {
    match setup {
        Setup::Service { service, .. } => Setup::Service {
            service: service.clone(),
            address: None,
        },
        Setup::Custom(c) => Setup::Custom(Custom {
            headers: c
                .headers
                .iter()
                .filter(|(name, _)| for_everyone(name))
                .map(|(name, value)| (name.clone(), value.clone()))
                .collect(),
            secret_headers: Default::default(),
            ..c.clone()
        }),
    }
}

/// Whether two setups are the same API, whoever uses it.
pub fn same_api(needed: &Setup, have: &Setup) -> bool {
    match (needed, have) {
        (Setup::Service { service: a, .. }, Setup::Service { service: b, .. }) => a == b,
        (Setup::Custom(a), Setup::Custom(b)) => {
            let at = |url: &str| url.trim().trim_end_matches('/').to_ascii_lowercase();
            at(&a.base_url) == at(&b.base_url)
        }
        _ => false,
    }
}

/// An app its author installs for themselves goes on with the connections its answer used.
pub(crate) async fn keep_own(tx: &mut Tx, scope: Scope, app_id: &str, page: &Page) -> Result<(), Error> {
    for c in &page.connections {
        let Some(mine) = bragnan_apis::store::by_slug(tx, &c.name).await? else {
            continue;
        };
        if !mine.setup.as_ref().is_some_and(|s| same_api(&c.setup, s)) {
            continue;
        }
        sqlx::query(
            "INSERT INTO app_connections (tenant_id, user_id, app_id, name, connection_id)
             VALUES ($1, $2, $3, $4, $5) ON CONFLICT DO NOTHING",
        )
        .bind(scope.tenant_id)
        .bind(scope.user_id)
        .bind(app_id)
        .bind(&c.name)
        .bind(mine.id)
        .execute(&mut **tx)
        .await
        .map_err(db_err)?;
    }
    Ok(())
}

/// The page of an installed app, with the connections its person chose.
#[derive(Debug, Clone)]
pub struct Installed {
    pub checksum: String,
    pub name: Localized,
    pub markdown: String,
    pub connections: Vec<(Connection, Option<Uuid>)>,
}

impl Installed {
    /// The connection the person chose for an API of the page.
    pub fn chosen(&self, api: &str) -> Option<Uuid> {
        self.connections.iter().find(|(c, _)| c.name == api)?.1
    }
}

fn text_of(pkg: &Package, entry: &str) -> Option<String> {
    pkg.file(entry)
        .and_then(|b| std::str::from_utf8(b).ok())
        .map(str::to_owned)
}

/// The page of an app the person installed and left on.
pub async fn installed(db: &Db, scope: Scope, app_id: &str) -> Result<Installed, Error> {
    let mut tx = db.scoped(scope).await?;
    let (checksum, name, page) = page_of(&mut tx, app_id).await?;
    let chosen: Vec<(String, Uuid)> =
        sqlx::query_as("SELECT name, connection_id FROM app_connections WHERE app_id = $1")
            .bind(app_id)
            .fetch_all(&mut *tx)
            .await
            .map_err(db_err)?;
    tx.commit().await.map_err(db_err)?;
    let pkg = catalog::package_bytes(db, &checksum).await?;
    let markdown = text_of(&pkg, &page.entry).ok_or_else(Error::not_found)?;
    let connections = page
        .connections
        .into_iter()
        .map(|c| {
            let id = chosen.iter().find(|(name, _)| *name == c.name).map(|(_, id)| *id);
            (c, id)
        })
        .collect();
    Ok(Installed {
        checksum,
        name,
        markdown,
        connections,
    })
}

/// The APIs the person chose a connection for: the app, and the name in its page.
pub async fn chosen(tx: &mut Tx) -> Result<BTreeSet<(String, String)>, Error> {
    let all: Vec<(String, String)> = sqlx::query_as("SELECT app_id, name FROM app_connections")
        .fetch_all(&mut **tx)
        .await
        .map_err(db_err)?;
    Ok(all.into_iter().collect())
}

async fn page_of(tx: &mut Tx, app_id: &str) -> Result<(String, Localized, Page), Error> {
    let install = catalog::installs(tx)
        .await?
        .into_iter()
        .find(|i| i.app_id == app_id)
        .ok_or_else(Error::not_found)?;
    let package = catalog::package(tx, &install.checksum).await?;
    if !install.enabled || package.blocked.is_some() {
        return Err(Error::new(ErrorKind::Forbidden, "This app is turned off."));
    }
    let page = package.manifest.page.ok_or_else(Error::not_found)?;
    Ok((install.checksum, package.manifest.name, page))
}

/// Chooses which connection of the person an API of the page uses, or none any more.
pub async fn choose(
    db: &Db,
    scope: Scope,
    app_id: &str,
    name: &str,
    connection: Option<Uuid>,
) -> Result<(), Error> {
    let mut tx = db.scoped(scope).await?;
    let (_, _, page) = page_of(&mut tx, app_id).await?;
    if !page.connections.iter().any(|c| c.name == name) {
        return Err(Error::not_found());
    }
    match connection {
        Some(id) => {
            // Row-level security: only one of their own is found.
            let theirs: bool = sqlx::query_scalar(
                "SELECT EXISTS (SELECT 1 FROM api_connections WHERE id = $1 AND user_id = $2)",
            )
            .bind(id)
            .bind(scope.user_id)
            .fetch_one(&mut *tx)
            .await
            .map_err(db_err)?;
            if !theirs {
                return Err(Error::field("connection_id", "not_found"));
            }
            sqlx::query(
                "INSERT INTO app_connections (tenant_id, user_id, app_id, name, connection_id)
                 VALUES ($1, $2, $3, $4, $5)
                 ON CONFLICT (tenant_id, user_id, app_id, name) DO UPDATE SET connection_id = EXCLUDED.connection_id",
            )
            .bind(scope.tenant_id)
            .bind(scope.user_id)
            .bind(app_id)
            .bind(name)
            .bind(id)
            .execute(&mut *tx)
            .await
            .map_err(db_err)?;
        }
        None => {
            sqlx::query("DELETE FROM app_connections WHERE app_id = $1 AND name = $2")
                .bind(app_id)
                .bind(name)
                .execute(&mut *tx)
                .await
                .map_err(db_err)?;
        }
    }
    // What was read through another connection says nothing about this one.
    sqlx::query("DELETE FROM answer_live WHERE app_id = $1")
        .bind(app_id)
        .execute(&mut *tx)
        .await
        .map_err(db_err)?;
    catalog::audit_user(
        &mut tx,
        scope,
        "app.connection_chosen",
        app_id,
        json!({ "name": name, "connection_id": connection }),
    )
    .await?;
    tx.commit().await.map_err(db_err)
}
