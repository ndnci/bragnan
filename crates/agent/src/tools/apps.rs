//! Tools from installed apps (ADR-0018). Each run gets the built-in tools plus the tools of the
//! user's enabled, unblocked apps; calls run in the WebAssembly sandbox with only the capabilities
//! the user accepted, and go through the same policy and approvals as built-in tools.

use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

use bragnan_apps::{
    catalog,
    manifest::{self, Manifest},
    runtime::{self, CallError, HttpRequest, HttpResponse, LoadedApp, Runtime, Services},
    store::AppDb,
};
use bragnan_db::{Db, Scope};
use bragnan_providers::BoxFuture;
use bragnan_vault::Envelope;
use serde_json::{Value, json};
use zeroize::Zeroizing;

use super::{Effect, Registry, Risk, Tool, ToolCtx, ToolDef, ToolError, ToolOutput};

/// What app tools need from the process: the sandbox and where app data lives.
pub struct AppHost {
    pub runtime: Arc<Runtime>,
    pub data_dir: PathBuf,
}

/// Tool definitions hold `&'static str`: app texts are interned once per distinct string, so a
/// long-running worker keeps one copy per app version it has seen.
pub(crate) fn intern(s: &str) -> &'static str {
    static POOL: OnceLock<Mutex<HashSet<&'static str>>> = OnceLock::new();
    let pool = POOL.get_or_init(|| Mutex::new(HashSet::new()));
    let Ok(mut set) = pool.lock() else {
        return "";
    };
    if let Some(found) = set.get(s) {
        return found;
    }
    let leaked: &'static str = Box::leak(s.to_owned().into_boxed_str());
    set.insert(leaked);
    leaked
}

fn def_for(m: &Manifest, t: &manifest::ToolManifest) -> ToolDef {
    let name = intern(&m.tool_name(&t.name));
    let app = manifest::localized(&m.name, "en");
    ToolDef {
        name,
        description: intern(&format!("{} (app: {app})", t.description.trim())),
        title: intern(&format!("{app}: {}", manifest::localized(&t.title, "en"))),
        parameters: t.parameters.clone(),
        effect: match t.effect {
            manifest::Effect::Read => Effect::Read,
            manifest::Effect::Write => Effect::Write,
            manifest::Effect::External => Effect::External,
        },
        risk: match t.effective_risk() {
            manifest::Risk::Low => Risk::Low,
            manifest::Risk::Sensitive => Risk::Sensitive,
            manifest::Risk::Critical => Risk::Critical,
        },
        // The sandbox enforces the app's own limit; this one only bounds a stuck host.
        timeout: Duration::from_millis(u64::from(m.limits.timeout_ms) + 5_000),
        internal: false,
        core: false,
    }
}

struct AppTool {
    def: ToolDef,
    tool: String,
    app: Arc<LoadedApp>,
    host: Arc<AppHost>,
}

/// The broker's link to the rest of Bragnan for one call.
struct RunServices {
    db: Db,
    envelope: Envelope,
    scope: Scope,
    app_id: String,
    dedup: String,
    sent: Mutex<u32>,
}

impl Services for RunServices {
    fn fetch(&self, req: HttpRequest) -> BoxFuture<'_, Result<HttpResponse, String>> {
        // Apps are third-party code: public internet only, whatever the instance mode.
        Box::pin(runtime::guarded_fetch(req, bragnan_net::Policy::PublicOnly))
    }

    fn secret(&self, name: &str) -> BoxFuture<'_, Option<Zeroizing<String>>> {
        let name = name.to_string();
        Box::pin(async move {
            catalog::open_secret(&self.db, &self.envelope, self.scope, &self.app_id, &name)
                .await
                .ok()
                .flatten()
        })
    }

    fn notify(&self, title: String, body: String) -> BoxFuture<'_, Result<(), String>> {
        Box::pin(async move {
            let n = {
                let mut sent = self.sent.lock().map_err(|_| "unavailable".to_string())?;
                *sent += 1;
                *sent
            };
            bragnan_notify::notify_system(
                self.db.system(),
                bragnan_notify::New {
                    user_id: self.scope.user_id,
                    kind: "app.notification",
                    title,
                    body: (!body.trim().is_empty()).then_some(body),
                    subject: json!({"kind": "app", "id": self.app_id}),
                    priority: bragnan_notify::Priority::Normal,
                    group_key: Some(format!("app:{}", self.app_id)),
                    dedup_key: Some(format!("app:{}:{n}", self.dedup)),
                },
            )
            .await
            .map(|_| ())
            .map_err(|e| e.message)
        })
    }
}

impl Tool for AppTool {
    fn def(&self) -> &ToolDef {
        &self.def
    }

    /// An app that may call the internet may return what it found there.
    fn outside_content(&self) -> bool {
        !self.app.manifest.permissions.network.is_empty()
    }

    fn call(&self, ctx: ToolCtx, args: Value) -> BoxFuture<'_, Result<ToolOutput, ToolError>> {
        Box::pin(async move {
            let m = &self.app.manifest;
            let data = match &m.permissions.storage {
                Some(s) => Some(
                    AppDb::new(
                        &self.host.data_dir,
                        &ctx.scope.tenant_id.to_string(),
                        &ctx.scope.user_id.to_string(),
                        &m.id,
                        s.max_mb,
                    )
                    .map_err(ToolError::Failed)?,
                ),
                None => None,
            };
            let services = Arc::new(RunServices {
                db: ctx.db.clone(),
                envelope: ctx.envelope.clone(),
                scope: ctx.scope,
                app_id: m.id.clone(),
                dedup: ctx.idempotency_key.clone(),
                sent: Mutex::new(0),
            });
            let call = self
                .host
                .runtime
                .call(&self.app, services, data, &self.tool, args);
            let outcome = tokio::select! {
                o = call => o,
                () = ctx.cancel.cancelled() => return Err(ToolError::Failed("cancelled".into())),
            };
            for line in &outcome.logs {
                tracing::debug!(app = %m.id, tool = %self.tool, "{line}");
            }
            match outcome.result {
                Ok(r) => Ok(ToolOutput {
                    content: r.content,
                    summary: r.summary.into(),
                    subject: None,
                }),
                Err(CallError::Invalid(msg)) => Err(ToolError::Invalid(msg)),
                Err(e) => Err(ToolError::Failed(e.to_string())),
            }
        })
    }
}

/// The run's tools: `base` plus those of the user's apps. An app that cannot load is skipped
/// (and logged); it never stops the run.
pub async fn registry_for(db: &Db, scope: Scope, base: &Registry, host: &Arc<AppHost>) -> Registry {
    let mut registry = base.clone();
    let apps = match catalog::runnable(db, scope).await {
        Ok(a) => a,
        Err(e) => {
            tracing::warn!(error = %e.message, "could not list the user's apps");
            return registry;
        }
    };
    for p in apps {
        let loaded = match host.runtime.cached(&p.checksum) {
            Some(app) => Ok(app),
            None => match catalog::package_bytes(db, &p.checksum).await {
                Ok(pkg) => host.runtime.load(&pkg).map_err(|e| e.to_string()),
                Err(e) => Err(e.message),
            },
        };
        let app = match loaded {
            Ok(app) => app,
            Err(e) => {
                tracing::warn!(app = %p.app_id, error = %e, "app skipped");
                continue;
            }
        };
        for t in &app.manifest.tools {
            let tool = Arc::new(AppTool {
                def: def_for(&app.manifest, t),
                tool: t.name.clone(),
                app: app.clone(),
                host: host.clone(),
            });
            if let Err(e) = registry.register(tool) {
                tracing::warn!(app = %p.app_id, error = %e, "app tool skipped");
            }
        }
    }
    registry
}

/// What a direct call from an app's interface came to.
#[derive(Debug, Clone, PartialEq)]
pub enum DirectCall {
    Done(ToolOutput),
    /// The user's policy asks before this tool runs: show `title` and call again, confirmed.
    NeedsConfirmation {
        title: String,
    },
}

/// Runs one of `app_id`'s tools for its own interface, as the signed-in user. The same rules as
/// agent calls apply (kill switches, the user's tool policies, blocks); a tool that would ask for
/// approval runs only once the user confirmed it in Bragnan. Every call is audited.
#[allow(clippy::too_many_arguments)]
pub async fn call_direct(
    db: &Db,
    envelope: &Envelope,
    host: &Arc<AppHost>,
    scope: Scope,
    app_id: &str,
    tool: &str,
    args: Value,
    confirmed: bool,
) -> Result<DirectCall, bragnan_core::Error> {
    use bragnan_core::error::{Error, ErrorKind};
    let not_found = || {
        Error::new(
            ErrorKind::NotFound,
            "This app has no such tool, or is not enabled.",
        )
    };
    let p = catalog::runnable(db, scope)
        .await?
        .into_iter()
        .find(|p| p.app_id == app_id)
        .ok_or_else(not_found)?;
    let app = match host.runtime.cached(&p.checksum) {
        Some(app) => app,
        None => host
            .runtime
            .load(&catalog::package_bytes(db, &p.checksum).await?)
            .map_err(|e| Error::new(ErrorKind::Unavailable, e.to_string()))?,
    };
    let t = app
        .manifest
        .tools
        .iter()
        .find(|t| t.name == tool)
        .ok_or_else(not_found)?;
    let def = def_for(&app.manifest, t);
    super::validate(&def, &args).map_err(|m| Error::new(ErrorKind::Validation, m))?;
    let mut tx = db.scoped(scope).await?;
    let decision = crate::policy::decide(&mut tx, scope, &def).await?;
    tx.commit().await.map_err(bragnan_db::db_err)?;
    match decision {
        crate::policy::Decision::Deny(reason) => return Err(Error::new(ErrorKind::Forbidden, reason)),
        crate::policy::Decision::Ask if !confirmed => {
            return Ok(DirectCall::NeedsConfirmation {
                title: def.title.to_string(),
            });
        }
        _ => {}
    }
    let data = match &app.manifest.permissions.storage {
        Some(s) => Some(
            AppDb::new(
                &host.data_dir,
                &scope.tenant_id.to_string(),
                &scope.user_id.to_string(),
                &app.manifest.id,
                s.max_mb,
            )
            .map_err(|e| Error::new(ErrorKind::Unavailable, e))?,
        ),
        None => None,
    };
    let services = Arc::new(RunServices {
        db: db.clone(),
        envelope: envelope.clone(),
        scope,
        app_id: app_id.to_string(),
        dedup: bragnan_core::ids::new_id().to_string(),
        sent: Mutex::new(0),
    });
    let outcome = host.runtime.call(&app, services, data, tool, args).await;
    for line in &outcome.logs {
        tracing::debug!(app = %app_id, tool = %tool, "{line}");
    }
    let (result, outcome_label, summary) = match outcome.result {
        Ok(r) => {
            let s = r.summary.clone();
            (
                Ok(DirectCall::Done(ToolOutput {
                    content: r.content,
                    summary: r.summary.into(),
                    subject: None,
                })),
                "success",
                s,
            )
        }
        Err(CallError::Invalid(m)) => (Err(Error::new(ErrorKind::Validation, m.clone())), "failure", m),
        Err(e) => (
            Err(Error::new(ErrorKind::Validation, e.to_string())),
            "failure",
            e.to_string(),
        ),
    };
    // Arguments are not recorded: they may hold personal data. The summary is the public line.
    let mut tx = db.scoped(scope).await?;
    bragnan_db::audit(
        &mut tx,
        bragnan_db::AuditEntry {
            tenant_id: Some(scope.tenant_id),
            actor_type: "user",
            actor_id: Some(scope.user_id),
            target_type: Some("app"),
            target_id: Some(app_id.to_string()),
            metadata: json!({"tool": tool, "version": p.version, "confirmed": confirmed, "summary": summary}),
            ..bragnan_db::AuditEntry::new("app.tool_called", outcome_label)
        },
    )
    .await?;
    tx.commit().await.map_err(bragnan_db::db_err)?;
    result
}

/// Definitions of the tools of the user's enabled, unblocked apps (from their manifests, without
/// loading the modules), so people can set rules for them in My Bragnan → Permissions.
pub async fn tool_defs(db: &Db, scope: Scope) -> Result<Vec<ToolDef>, bragnan_core::Error> {
    Ok(catalog::runnable(db, scope)
        .await?
        .iter()
        .flat_map(|p| p.manifest.tools.iter().map(|t| def_for(&p.manifest, t)))
        .collect())
}
