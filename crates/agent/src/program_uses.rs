//! The program of an automation uses Bragnan by itself (ADR-0290).
//!
//! It calls the assistant's own tools, without a model and without a key: whoever runs it answers its questions
//! ([`bragnan_sandbox::asking`]). What it may use was declared by its version and approved by its person; everything else is refused,
//! and so is what a rule of the person, their role or a check they wrote refuses. Nothing can be asked from there: what would ask runs
//! because it was approved with the version, or does not run.
//!
//! What it did is one request of the person's Activity, with a step for each use. A test reads for real and changes nothing: what it
//! would have done is told instead.

use std::sync::PoisonError;

use bragnan_apis::store as apis;
use bragnan_automations::uses::{self, Does, On, Use};
use bragnan_core::error::{Error, ErrorKind};
use bragnan_core::ids::new_id;
use bragnan_db::{Db, Scope, Tx, db_err, sqlx};
use bragnan_memory::embed::SharedEmbedder;
use bragnan_providers::BoxFuture;
use bragnan_sandbox::asking::{Answers, Ask};
use bragnan_vault::Envelope;
use serde::Serialize;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use uuid::Uuid;

use crate::mcp_server::Outside;
use crate::policy::{self, Decision};
use crate::runs::{self, Outcome};
use crate::tools::{Plain, Registry, Risk, Tool, ToolCtx, ToolDef, ToolError, tasks};

/// How its requests started.
pub const TRIGGER: &str = "program";

/// Puts the id of the table or of the API in each use, and its name for the person. The error is for the assistant.
pub async fn resolve(tx: &mut Tx, uses: &mut [Use]) -> Result<(), ToolError> {
    for u in uses {
        let Some(said) = u.on.clone().filter(|s| !s.trim().is_empty()) else {
            continue;
        };
        match uses::find(&u.tool).map(|k| k.on) {
            Some(On::Table) => {
                let t = crate::tools::tables::table(tx, &json!({ "table": said })).await?;
                (u.on, u.name) = (Some(t.id.to_string()), Some(t.name));
            }
            Some(On::Api | On::Operation) => {
                let all = apis::list(tx).await?;
                let found = all
                    .iter()
                    .find(|c| c.id.to_string() == said)
                    .or_else(|| apis::meant(&all, &said));
                let Some(c) = found else {
                    let names: Vec<&str> = all.iter().map(|c| c.slug.as_str()).collect();
                    return Err(ToolError::Invalid(format!(
                        "uses: no connected API is named {said}; there are: {}",
                        names.join(", ")
                    )));
                };
                if u.tool == crate::tools::apis::WRITE && !c.allow_changes {
                    return Err(ToolError::Invalid(format!(
                        "uses: the person lets you read from {} but not change anything. They can turn on changes for it in My \
                         Bragnan → APIs.",
                        c.name
                    )));
                }
                (u.on, u.name) = (Some(c.id.to_string()), Some(c.name.clone()));
            }
            _ => {}
        }
    }
    Ok(())
}

/// What a version uses, in words for the assistant: `find_rows on “Books”, api_write on “Blog” (POST /posts, 5 a day)`.
pub fn told(uses: &[Use]) -> String {
    let one = |u: &Use| {
        let on = u.name.as_ref().map(|n| format!(" on “{n}”")).unwrap_or_default();
        let more: Vec<String> = u
            .operation
            .clone()
            .into_iter()
            .chain(u.per_day.map(|n| format!("{n} a day")))
            .collect();
        let more = if more.is_empty() {
            String::new()
        } else {
            format!(" ({})", more.join(", "))
        };
        format!("{}{on}{more}", u.tool)
    };
    uses.iter().map(one).collect::<Vec<_>>().join(", ")
}

/// In a test, something that was not done.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Would {
    #[serde(flatten)]
    pub what: Use,
    /// With what, one thing a line, cut when it is long. What the use says already is left out.
    pub with: String,
}

/// What the program did, once it ended.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Did {
    /// The request that shows it, when it used something.
    pub run: Option<Uuid>,
    /// It read something that others wrote: what it hands on is outside content (ADR-0039).
    pub outside: bool,
    /// In a test: what it would have changed or sent, in order.
    pub would: Vec<Would>,
}

#[derive(Default)]
struct State {
    did: Did,
    calls: u32,
    failed: bool,
}

/// Answers one run of a program.
pub struct Desk<'a> {
    pub db: &'a Db,
    pub envelope: &'a Envelope,
    pub embedder: Option<SharedEmbedder>,
    pub registry: &'a Registry,
    pub scope: Scope,
    pub automation_id: Uuid,
    /// The run of the automation, whose history leads to what the program did.
    pub of: Option<Uuid>,
    pub uses: Vec<Use>,
    /// A test: the call that asked for it. Nothing is changed nor sent.
    pub test: Option<ToolCtx>,
    state: std::sync::Mutex<State>,
}

/// What cannot be done is told to the program.
enum No {
    Refused(String),
    Broken(Error),
}

impl From<Error> for No {
    fn from(e: Error) -> Self {
        No::Broken(e)
    }
}

impl From<String> for No {
    fn from(why: String) -> Self {
        No::Refused(why)
    }
}

impl<'a> Desk<'a> {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        db: &'a Db,
        envelope: &'a Envelope,
        embedder: Option<SharedEmbedder>,
        registry: &'a Registry,
        scope: Scope,
        automation_id: Uuid,
        uses: Vec<Use>,
        test: Option<ToolCtx>,
    ) -> Self {
        Self {
            db,
            envelope,
            embedder,
            registry,
            scope,
            automation_id,
            of: None,
            uses,
            test,
            state: std::sync::Mutex::default(),
        }
    }

    pub fn of(mut self, automation_run: Uuid) -> Self {
        self.of = Some(automation_run);
        self
    }

    fn state(&self) -> std::sync::MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The program ended: its request does too.
    pub async fn end(&self) -> Result<Did, Error> {
        let (did, failed) = {
            let s = self.state();
            (s.did.clone(), s.failed)
        };
        if let Some(run) = did.run {
            let outcome = if failed {
                Outcome::Failed {
                    code: "tool_failed".into(),
                    message: "Something this program asked for was not done.".into(),
                }
            } else {
                Outcome::Succeeded
            };
            runs::finish(self.db, self.scope, run, outcome).await?;
        }
        if did.outside {
            sqlx::query("UPDATE automation_runs SET outside_content = true WHERE id = $1")
                .bind(self.of)
                .execute(self.db.system())
                .await
                .map_err(db_err)?;
        }
        Ok(did)
    }

    /// The declared use a call is, with its arguments as the tool wants them.
    async fn declared(&self, tx: &mut Tx, ask: &Ask) -> Result<(Use, Value), No> {
        let known = uses::find(&ask.tool)
            .ok_or_else(|| format!("{} is not something a program may use.", ask.tool))?;
        let mut args = match &ask.args {
            Value::Null => json!({}),
            Value::Object(_) => ask.args.clone(),
            _ => return Err("The arguments are named.".to_owned().into()),
        };
        let mine = self.uses.iter().filter(|u| u.tool == ask.tool);
        let undeclared = || {
            No::Refused(format!(
                "This version does not declare {} on that. It uses: {}.",
                ask.tool,
                told(&self.uses)
            ))
        };
        let text = |k: &str| ask.args.get(k).and_then(Value::as_str).unwrap_or_default().trim();
        match known.on {
            On::All => {
                let u = mine.cloned().next().ok_or_else(undeclared)?;
                Ok((u, args))
            }
            On::Table => {
                // By the name it had: a table that was renamed since is still the same one.
                let said = text("table").to_lowercase();
                let is = |u: &&Use| {
                    u.on.as_deref() == Some(said.as_str())
                        || u.name.as_ref().is_some_and(|n| n.to_lowercase() == said)
                };
                let u = mine.cloned().find(|u| is(&u)).ok_or_else(undeclared)?;
                args["table"] = json!(u.on);
                Ok((u, args))
            }
            On::Api | On::Operation => {
                let all = apis::list(tx).await?;
                let (method, path) = (text("method").to_ascii_uppercase(), text("path"));
                for u in mine {
                    let Some(c) = all.iter().find(|c| Some(c.id.to_string()) == u.on) else {
                        continue;
                    };
                    let named = apis::meant(std::slice::from_ref(c), text("api")).is_some()
                        || u.name.as_deref() == Some(text("api"));
                    let does = u
                        .operation
                        .as_ref()
                        .is_none_or(|o| uses::is_operation(o, &method, path));
                    if named && does {
                        args["api"] = json!(c.slug);
                        return Ok((u.clone(), args));
                    }
                }
                Err(undeclared())
            }
        }
    }

    /// Counts one more of something that leaves Bragnan, unless it did as many today as was approved. Counted before it is tried: what
    /// may have been sent counts.
    async fn counted(&self, tx: &mut Tx, u: &Use, run: Uuid) -> Result<(), No> {
        let Some(per_day) = u.per_day else {
            return Ok(());
        };
        let of = format!(
            "{}|{}",
            u.on.as_deref().unwrap_or(""),
            u.operation.as_deref().unwrap_or("")
        );
        let short: String = Sha256::digest(of.as_bytes())
            .iter()
            .take(8)
            .map(|b| format!("{b:02x}"))
            .collect();
        let key = format!("use:{}:{short}", u.tool);
        let added = sqlx::query(
            "INSERT INTO automation_permission_uses (id, tenant_id, user_id, automation_id, tool, run_id, used_at)
             SELECT $1, app_tenant(), app_user(), a.id, $3, $4, now() FROM automations a
              WHERE a.id = $2 AND a.user_id = app_user() AND (
                SELECT count(*) FROM automation_permission_uses p WHERE p.automation_id = a.id AND p.tool = $3
                   AND p.used_at >= (date_trunc('day', now() AT TIME ZONE a.timezone) AT TIME ZONE a.timezone)) < $5",
        )
        .bind(new_id())
        .bind(self.automation_id)
        .bind(&key)
        .bind(run)
        .bind(per_day)
        .execute(&mut **tx)
        .await
        .map_err(db_err)?
        .rows_affected();
        if added == 0 {
            return Err(No::Refused(format!(
                "{} was done {per_day} times today, as many as the person approved. Tomorrow it can be done again.",
                told(std::slice::from_ref(u))
            )));
        }
        Ok(())
    }

    /// The request that shows what the program does, made with its first use.
    async fn run(&self) -> Result<Uuid, Error> {
        if let Some(run) = self.state().did.run {
            return Ok(run);
        }
        let run = runs::start_program(self.db, self.scope, self.automation_id).await?;
        self.state().did.run = Some(run);
        // At once: a program that is cut in the middle leaves the way to what it did.
        sqlx::query("UPDATE automation_runs SET used_run_id = $2 WHERE id = $1")
            .bind(self.of)
            .bind(run)
            .execute(self.db.system())
            .await
            .map_err(db_err)?;
        Ok(run)
    }

    /// Whether the person, their role or a stop refuses it. What would ask was approved with the version.
    async fn allowed(&self, tx: &mut Tx, def: &ToolDef) -> Result<(), No> {
        if def.risk == Risk::Critical {
            return Err(No::Refused(format!(
                "“{}” like this is never for a program.",
                def.title
            )));
        }
        match policy::decide(tx, self.scope, def).await? {
            Decision::Allow | Decision::Ask => Ok(()),
            Decision::Deny(why) => Err(No::Refused(format!("Not allowed: {why}"))),
        }
    }

    async fn act(&self, ask: Ask) -> Result<Value, No> {
        let tool = self
            .registry
            .get(&ask.tool)
            .cloned()
            .ok_or_else(|| format!("This instance has no {}.", ask.tool))?;
        let mut tx = self.db.scoped(self.scope).await?;
        let (declared, mut args) = self.declared(&mut tx, &ask).await?;
        if ask.tool == tasks::CREATE_TASK {
            // The person approved that it makes tasks: they do not wait in the inbox to be accepted.
            args["user_requested"] = json!(true);
        }
        let def = crate::tools::for_call(tool.as_ref(), &args);
        crate::tools::validate(&def, &args)?;
        self.allowed(&mut tx, &def).await?;
        let does = uses::find(&ask.tool).map_or(Does::Sends, |k| k.does);
        if tool.outside_content() {
            self.state().did.outside = true;
        }
        if let Some(ctx) = &self.test {
            tx.commit().await.map_err(db_err)?;
            return self.tried(ctx, tool.as_ref(), &declared, does, args).await;
        }
        tx.commit().await.map_err(db_err)?;
        let who = Outside {
            db: self.db,
            envelope: self.envelope,
            embedder: self.embedder.clone(),
            registry: self.registry,
            scope: self.scope,
        };
        if let Some(why) = who.held_back(&def, &args).await? {
            return Err(No::Refused(why));
        }
        let run = self.run().await?;
        let mut tx = self.db.scoped(self.scope).await?;
        self.counted(&mut tx, &declared, run).await?;
        tx.commit().await.map_err(db_err)?;
        let n = {
            let mut s = self.state();
            s.calls += 1;
            s.calls
        };
        let plain = Plain::wanted();
        let done = who
            .carry_out(
                run,
                &format!("program:{n}"),
                tool.as_ref(),
                &def,
                args,
                plain.clone(),
            )
            .await?;
        if done.record.is_error {
            self.state().failed = true;
            return Err(No::Refused(done.record.content));
        }
        Ok(plain
            .take()
            .unwrap_or_else(|| answer(done.subject.as_ref().map(|s| s.id.as_str()), &done.record.content)))
    }

    /// In a test, reading is real; the rest is told, and answered as if it were done.
    async fn tried(
        &self,
        ctx: &ToolCtx,
        tool: &dyn Tool,
        u: &Use,
        does: Does,
        args: Value,
    ) -> Result<Value, No> {
        if does != Does::Reads {
            self.state().did.would.push(Would {
                what: u.clone(),
                with: with_what(u, &args),
            });
            return Ok(match u.tool.as_str() {
                crate::tools::tables::SAVE => {
                    json!({ "created": [], "updated": [], "unchanged": [], "test": true })
                }
                crate::tools::apis::WRITE => {
                    json!({ "status": 200, "body": {}, "cut": false, "retry_after": null, "test": true })
                }
                _ => json!({ "id": Uuid::nil(), "test": true }),
            });
        }
        let plain = Plain::wanted();
        let ctx = ToolCtx {
            plain: plain.clone(),
            ..ctx.clone()
        };
        match tokio::time::timeout(tool.def().timeout, tool.call(ctx, args)).await {
            Ok(Ok(out)) => Ok(plain
                .take()
                .unwrap_or_else(|| answer(out.subject.as_ref().map(|s| s.id.as_str()), &out.content))),
            Ok(Err(e)) => Err(No::Refused(e.told())),
            Err(_) => Err(No::Refused("It took too long.".into())),
        }
    }
}

/// The arguments of a use as a person reads them: `title: Water the ferns`.
fn with_what(u: &Use, args: &Value) -> String {
    let plain = |v: &Value| v.as_str().map_or_else(|| v.to_string(), str::to_owned);
    let named = |of: &Value| {
        let all = of.as_object().into_iter().flatten();
        let said = all.filter(|(k, v)| match k.as_str() {
            "table" | "api" | "method" | "user_requested" => false,
            // Of `/pages/{id}`, which page.
            "path" => !u
                .operation
                .as_deref()
                .is_some_and(|o| o.ends_with(v.as_str().unwrap_or_default())),
            _ => true,
        });
        said.map(|(k, v)| format!("{k}: {}", plain(v)))
            .collect::<Vec<_>>()
            .join("\n")
    };
    let words = match (u.tool.as_str(), args["rows"].as_array()) {
        (crate::tools::tables::SAVE, Some(rows)) => {
            let cells = |r: &Value| {
                match r.get("cells") {
                    Some(cells) => cells.as_object().into_iter().flatten(),
                    None => r.as_object().into_iter().flatten(),
                }
                .map(|(k, v)| format!("{k}: {}", plain(v)))
                .collect::<Vec<_>>()
                .join(", ")
            };
            rows.iter().map(cells).collect::<Vec<_>>().join("\n")
        }
        _ => named(args),
    };
    let mut cut: String = words.chars().take(300).collect();
    if cut.len() < words.len() {
        cut.push('…');
    }
    cut
}

/// For a tool that gives no fields: what it made, and its words.
fn answer(id: Option<&str>, text: &str) -> Value {
    json!({ "id": id, "text": text })
}

impl Answers for Desk<'_> {
    fn answer<'a>(&'a self, ask: Ask) -> BoxFuture<'a, Result<Value, String>> {
        Box::pin(async move {
            self.act(ask).await.map_err(|no| match no {
                No::Refused(why) => why,
                No::Broken(e) if e.kind == ErrorKind::Internal => {
                    tracing::error!(error = %e, "what a program asked for could not be done");
                    "Bragnan could not do it.".into()
                }
                No::Broken(e) => e.message,
            })
        })
    }
}
