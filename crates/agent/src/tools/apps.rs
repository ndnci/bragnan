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
fn intern(s: &str) -> &'static str {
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
                    summary: r.summary,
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
