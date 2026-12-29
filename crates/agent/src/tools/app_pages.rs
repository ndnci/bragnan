//! Apps made from an answer (ADR-0139), asked in a conversation: keeping an answer as an app, seeing which
//! APIs the page of an app needs, and choosing which connection of the person each goes through.

use std::sync::{Arc, LazyLock};
use std::time::Duration;

use bragnan_apis::store;
use bragnan_apps::{catalog, manifest::localized, page};
use bragnan_core::ErrorKind;
use bragnan_db::{db_err, sqlx};
use bragnan_providers::BoxFuture;
use serde_json::{Value, json};
use uuid::Uuid;

use super::app_drafts::AppAuthoring;
use super::{Effect, Risk, Subject, Tool, ToolCtx, ToolDef, ToolError, ToolOutput};
use crate::answer_apps;

pub const MAKE: &str = "app_from_answer";
pub const APIS: &str = "app_page_apis";
pub const CONNECT: &str = "app_page_connect";

pub fn all(access: Arc<AppAuthoring>) -> Vec<Arc<dyn Tool>> {
    vec![Arc::new(Make(access)), Arc::new(Apis), Arc::new(Connect)]
}

struct Make(Arc<AppAuthoring>);

static MAKE_DEF: LazyLock<ToolDef> = LazyLock::new(|| ToolDef {
    name: MAKE,
    title: "Make an app from an answer",
    description: "Keeps an earlier answer of this conversation as an app when the person asks for it: the last \
                  one with sliders, fields, quantities, or views that read or send to an API. The page of the \
                  app is that answer, word for word, so there is nothing to write. It is a draft: offer to \
                  install it (app_draft_install) with the permissions given back. For an app that does \
                  something else, use app_draft_write.",
    parameters: json!({
        "type": "object",
        "properties": {
            "title": { "type": "string", "maxLength": answer_apps::MAX_TITLE,
                       "description": "A short name, in the person's language" }
        },
        "additionalProperties": false
    }),
    effect: Effect::Write,
    risk: Risk::Low,
    timeout: Duration::from_secs(120),
    internal: false,
    core: false,
});

/// The last answer before this request, in the same topic or conversation, that can be an app.
async fn last_answer(ctx: &ToolCtx) -> Result<Option<Uuid>, bragnan_core::Error> {
    let mut tx = ctx.db.scoped(ctx.scope).await?;
    let answers: Vec<(Uuid, String)> = sqlx::query_as(
        "SELECT r.id, m.content
         FROM runs now
         JOIN runs r ON r.user_id = now.user_id AND r.id <> now.id AND r.created_at <= now.created_at
              AND (r.conversation_id = now.conversation_id OR r.context_id = now.context_id)
         JOIN messages m ON m.run_id = r.id AND m.role = 'agent'
         WHERE now.id = $1 AND now.user_id = app_user() AND m.content LIKE '%view:%'
         ORDER BY m.created_at DESC LIMIT 20",
    )
    .bind(ctx.run_id)
    .fetch_all(&mut *tx)
    .await
    .map_err(db_err)?;
    tx.commit().await.map_err(db_err)?;
    Ok(answers
        .into_iter()
        .find(|(_, text)| bragnan_views::page::can_be_app(text))
        .map(|(id, _)| id))
}

impl Tool for Make {
    fn def(&self) -> &ToolDef {
        &MAKE_DEF
    }

    fn call(&self, ctx: ToolCtx, args: Value) -> BoxFuture<'_, Result<ToolOutput, ToolError>> {
        Box::pin(async move {
            let Some(run) = last_answer(&ctx).await? else {
                return Err(ToolError::Invalid(
                    "No earlier answer of this conversation can be an app: it needs sliders, fields, quantities, or \
                     a view that reads or sends to an API. Give such an answer first."
                        .into(),
                ));
            };
            let title = args["title"].as_str();
            let mut tx = ctx.db.scoped(ctx.scope).await?;
            let there = super::apis::named_as(&bragnan_apis::store::list(&mut tx).await?);
            tx.commit().await.map_err(db_err)?;
            let d = answer_apps::make(&ctx.db, ctx.scope, &self.0.builder, run, title, &ctx.cancel)
                .await
                .map_err(|e| match e.fields.first().map(|f| f.code.as_str()) {
                    Some("api_gone") => ToolError::Invalid(format!(
                        "A view of this answer uses an API that is not connected under that name. {there} If the one \
                         it needs is there, give the answer again with its name, then make the app; otherwise \
                         connect it (api_connect)."
                    )),
                    _ if e.kind == ErrorKind::Conflict => ToolError::Invalid(e.message),
                    _ => e.into(),
                })?;
            let name = d.name().unwrap_or_default();
            let state = match &d.build {
                Some(b) if b.passed() => {
                    let permissions = d.manifest().map(|m| m.permission_list()).unwrap_or_default();
                    format!(
                        "It is ready. Offer to install it (app_draft_install), permissions: [{}].",
                        permissions.join(", ")
                    )
                }
                Some(b) => format!("It could not be built: {}", b.log.as_deref().unwrap_or(&b.stage)),
                None => "It is not built yet (app_draft_build).".into(),
            };
            Ok(ToolOutput {
                content: format!("Draft {}: {name}. {state}", d.id),
                summary: said!("Made the app {name} from an answer", name = name),
                subject: Subject::new("app_draft", d.id),
            })
        })
    }
}

struct Apis;

static APIS_DEF: LazyLock<ToolDef> = LazyLock::new(|| ToolDef {
    name: APIS,
    title: "See the APIs an app needs",
    description: "For the installed apps whose page reads or sends to APIs: which APIs each needs, what it asks \
                  of them, which connection of the person each goes through now, and which of their connections \
                  fit. Use it before app_page_connect, when they ask you to set up an app.",
    parameters: json!({ "type": "object", "properties": {}, "additionalProperties": false }),
    effect: Effect::Read,
    risk: Risk::Low,
    timeout: Duration::from_secs(15),
    internal: false,
    core: false,
});

/// Where an API is, in a few words.
fn place(setup: &bragnan_apis::Setup) -> String {
    match setup {
        bragnan_apis::Setup::Service { service, .. } => bragnan_apis::services::find(service).map_or_else(
            || service.clone(),
            |s| format!("{} (ready-made service {service})", s.name),
        ),
        bragnan_apis::Setup::Custom(c) => c.base_url.clone(),
    }
}

impl Tool for Apis {
    fn def(&self) -> &ToolDef {
        &APIS_DEF
    }

    fn call(&self, ctx: ToolCtx, _: Value) -> BoxFuture<'_, Result<ToolOutput, ToolError>> {
        Box::pin(async move {
            let mut tx = ctx.db.scoped(ctx.scope).await?;
            let installs = catalog::installs(&mut tx).await?;
            let mine = store::list(&mut tx).await?;
            tx.commit().await.map_err(db_err).map_err(ToolError::from)?;
            let mut lines = Vec::new();
            let mut apps = 0;
            for i in installs.iter().filter(|i| i.enabled) {
                // Turned off by an administrator, or without a page: nothing to set up.
                let Ok(p) = page::installed(&ctx.db, ctx.scope, &i.app_id).await else {
                    continue;
                };
                if p.connections.is_empty() {
                    continue;
                }
                apps += 1;
                lines.push(format!("App {}", i.app_id));
                for (c, chosen) in &p.connections {
                    let now = mine
                        .iter()
                        .find(|m| Some(m.id) == *chosen)
                        .map_or("none yet".to_owned(), |m| m.slug.clone());
                    let fit: Vec<&str> = mine
                        .iter()
                        .filter(|m| m.setup.as_ref().is_some_and(|s| page::same_api(&c.setup, s)))
                        .map(|m| m.slug.as_str())
                        .collect();
                    lines.push(format!(
                        "- {} \"{}\", at {}; reads: {}; sends: {}; connection: {now}; connections that fit: {}",
                        c.name,
                        localized(&c.title, "en"),
                        place(&c.setup),
                        or_nothing(&c.reads.join(", ")),
                        or_nothing(&c.sends.join(", ")),
                        or_nothing(&fit.join(", ")),
                    ));
                }
            }
            if lines.is_empty() {
                lines.push("No installed app needs an API.".into());
            } else {
                lines.push(
                    "Choose one that fits with app_page_connect. When none fits, prepare the connection with \
                     api_connect: the person enters their key on its screen."
                        .into(),
                );
            }
            Ok(ToolOutput {
                content: lines.join("\n"),
                summary: said!("Looked at the APIs of {apps} app(s)", apps = apps),
                subject: None,
            })
        })
    }
}

fn or_nothing(text: &str) -> &str {
    if text.is_empty() { "nothing" } else { text }
}

struct Connect;

static CONNECT_DEF: LazyLock<ToolDef> = LazyLock::new(|| ToolDef {
    name: CONNECT,
    title: "Connect an app to an API",
    description: "Chooses which connection of the person an API of an app's page goes through, among those that \
                  fit (app_page_apis lists them). Their key stays in their vault. Another API than the one the \
                  app names is refused: the person chooses it on the app's screen.",
    parameters: json!({
        "type": "object",
        "properties": {
            "app_id": { "type": "string" },
            "api": { "type": "string", "description": "The name app_page_apis gives the API" },
            "connection": { "type": "string", "description": "The name of the connection, from the ones that fit" }
        },
        "required": ["app_id", "api", "connection"],
        "additionalProperties": false
    }),
    effect: Effect::Write,
    risk: Risk::Sensitive,
    timeout: Duration::from_secs(15),
    internal: false,
    core: false,
});

/// The API of the page and the connection a call names, when both are there and fit.
async fn named(
    ctx: &ToolCtx,
    args: &Value,
) -> Result<(String, page::Connection, store::Connection), ToolError> {
    let text = |key: &str| args[key].as_str().unwrap_or_default().trim().to_owned();
    let (app_id, api, slug) = (text("app_id"), text("api"), text("connection"));
    let unknown = || ToolError::Invalid("No installed app has this API: see app_page_apis.".into());
    let installed = page::installed(&ctx.db, ctx.scope, &app_id).await.map_err(|e| {
        if e.kind == ErrorKind::NotFound {
            unknown()
        } else {
            e.into()
        }
    })?;
    let needed = installed
        .connections
        .into_iter()
        .map(|(c, _)| c)
        .find(|c| c.name == api)
        .ok_or_else(unknown)?;
    let mut tx = ctx.db.scoped(ctx.scope).await?;
    let mine = store::by_slug(&mut tx, &slug).await?;
    tx.commit().await.map_err(db_err).map_err(ToolError::from)?;
    match mine.filter(|m| m.setup.as_ref().is_some_and(|s| page::same_api(&needed.setup, s))) {
        Some(mine) => Ok((app_id, needed, mine)),
        None => Err(ToolError::Invalid(
            "This connection is not to the API the app needs: app_page_apis lists those that fit.".into(),
        )),
    }
}

impl Tool for Connect {
    fn def(&self) -> &ToolDef {
        &CONNECT_DEF
    }

    fn approval_about<'a>(&'a self, ctx: &'a ToolCtx, args: &'a Value) -> BoxFuture<'a, Option<String>> {
        Box::pin(async move {
            let (app, needed, mine) = named(ctx, args).await.ok()?;
            Some(format!("{app}\n{} → {}", needed.name, mine.name))
        })
    }

    fn call(&self, ctx: ToolCtx, args: Value) -> BoxFuture<'_, Result<ToolOutput, ToolError>> {
        Box::pin(async move {
            let (app, needed, mine) = named(&ctx, &args).await?;
            page::choose(&ctx.db, ctx.scope, &app, &needed.name, Some(mine.id)).await?;
            let sends = !needed.sends.is_empty() && !mine.allow_changes;
            Ok(ToolOutput {
                content: format!(
                    "{app} now goes through {} for {}.{}",
                    mine.name,
                    needed.name,
                    if sends {
                        " Its buttons will not work yet: this connection only lets one read. The person can allow \
                         changes on the screen of their API connections."
                    } else {
                        ""
                    }
                ),
                summary: said!("Connected the app {app} to {name}", app = app, name = mine.name),
                subject: Subject::new("app", &app),
            })
        })
    }
}
