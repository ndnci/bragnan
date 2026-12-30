//! A robot that learns in a simulation (ADR-0114, level 3), from a conversation. The assistant chooses what the
//! robot must do and how long it tries; Bragnan's own program has it learn and measures it.

use std::sync::{Arc, LazyLock};
use std::time::Duration;

use bragnan_core::app_links;
use bragnan_core::error::ErrorKind;
use bragnan_db::db_err;
use bragnan_providers::BoxFuture;
use serde_json::{Value, json};

use super::workshop::WorkshopAccess;
use super::{Effect, Risk, Subject, Tool, ToolCtx, ToolDef, ToolError, ToolOutput};
use crate::feature_requests::Feature;
use crate::missing::{self, What};
use crate::robots::{self, Holds, MINUTES, New, Report, Robot, Score, Task, Tries};
use crate::training::{Better, Missing, Status};

pub const TRAIN: &str = "train_robot";

pub fn all(_: &WorkshopAccess) -> Vec<Arc<dyn Tool>> {
    vec![Arc::new(Train)]
}

fn refused(e: &bragnan_core::Error) -> ToolError {
    match e.kind {
        ErrorKind::NotFound => {
            ToolError::Invalid("There is no such robot: `list` gives those there are.".into())
        }
        ErrorKind::Conflict => ToolError::Invalid(e.message.clone()),
        ErrorKind::Validation => {
            let why: Vec<String> = e
                .fields
                .iter()
                .map(|f| format!("{}: {}", f.field, f.code))
                .collect();
            ToolError::Invalid(format!("Not possible. {}.", why.join("; ")))
        }
        _ => ToolError::Failed(e.message.clone()),
    }
}

fn tries(t: &Tries, score: Score, of: u32) -> String {
    let fell = if t.fell > 0 {
        format!(", {} of {of} tries ended with a fall", t.fell)
    } else {
        String::new()
    };
    match score {
        Score::Metres => format!("{:.1} m in {:.1} s{fell}", t.metres, t.seconds),
        Score::Seconds => format!("{:.1} s{fell}", t.seconds),
    }
}

fn measured(r: &Report) -> String {
    let better = match r.better {
        Better::Yes => "It clearly does better than the same robot doing nothing.",
        Better::Unsure => "Nobody can tell whether it does better than the same robot doing nothing.",
        Better::No => {
            "It does no better than the same robot doing nothing: it did not learn. A longer training may help."
        }
    };
    let holds = match r.holds {
        Holds::Yes => "it does as well",
        Holds::Partly => "it does less well",
        Holds::No => "it no longer manages",
    };
    format!(
        "{better} Middle of {n} tries it never made: {}. Doing nothing: {}. In worlds a little different (masses, \
         friction, joints): {}, so {holds}. The longest a try may last is {:.0} s. It learned in {} tries.",
        tries(&r.trained, r.score, r.measured),
        tries(&r.nothing, r.score, r.measured),
        tries(&r.changed, r.score, r.measured),
        r.longest,
        r.tries,
        n = r.measured,
    )
}

/// Where it stands, as the model tells it.
fn described(r: &Robot) -> String {
    let link = app_links::robot(r.id);
    let state = match r.status {
        Status::Queued | Status::Training => format!(
            "It is learning: step {} of {}, about {} minutes in all. The person gets a notification at the end, and \
             can follow it on its page ({link}).",
            r.part, r.parts, r.minutes
        ),
        Status::Ready => format!(
            "{}{} Its page: {link}.",
            r.report.as_ref().map(|r| measured(r)).unwrap_or_default(),
            r.scene_file_id
                .map(|f| format!(
                    " One of its tries is the scene file {f}: show it with a `view:scene` block that names this file."
                ))
                .unwrap_or_default(),
        ),
        Status::Failed => format!(
            "It ended without a result (reason: {}).",
            r.error.as_deref().unwrap_or("unknown")
        ),
        Status::Stopped => "It was stopped.".to_owned(),
    };
    format!("“{}” (robot_id: {}). {state}", r.name, r.id)
}

static TRAIN_DEF: LazyLock<ToolDef> = LazyLock::new(|| ToolDef {
    name: TRAIN,
    title: "Train a robot in a simulation",
    description: "Has a simulated robot learn by trying (reinforcement learning), on this server. `start`: it \
                  learns one of the known tasks for 5, 15 or 45 minutes; do not wait for it. `list` and `look`: \
                  where each one stands, what it was measured to be worth, and the scene of one of its tries. It is \
                  for discovering and teaching: Bragnan drives no real robot, and what works in a simulation may \
                  not work outside. For another world or another machine, write the program in the workshop with \
                  its simulation kit.",
    parameters: json!({
        "type": "object",
        "properties": {
            "action": { "type": "string", "enum": ["start", "list", "look"] },
            "robot_id": { "type": "string", "format": "uuid", "description": "look: which one." },
            "name": { "type": "string", "minLength": 1, "maxLength": 120, "description": "start: a short name, in the person's language." },
            "task": { "type": "string", "enum": Task::ALL, "description": "start: balance (a cart keeps a pole upright: the easiest), swim (three links), run (two legs and a long body), hop (one leg), walk (two legs: the hardest)." },
            "minutes": { "type": "integer", "enum": MINUTES, "description": "start: how long it learns; 15 by default." },
            "varied": { "type": "boolean", "description": "start: it learns in worlds that differ a little each time, which holds better when something changes and learns more slowly." }
        },
        "required": ["action"],
        "additionalProperties": false
    }),
    effect: Effect::Write,
    risk: Risk::Low,
    timeout: Duration::from_secs(20),
    internal: false,
    core: false,
});

struct Train;

impl Tool for Train {
    fn def(&self) -> &ToolDef {
        &TRAIN_DEF
    }

    fn call(&self, ctx: ToolCtx, args: Value) -> BoxFuture<'_, Result<ToolOutput, ToolError>> {
        Box::pin(async move {
            let word = |k: &str| args[k].as_str().unwrap_or_default().to_owned();
            if args["action"] == "start" {
                // Off, the workshop's tools are not offered at all.
                if let Err(m) = robots::kit(&ctx.db, true).await? {
                    return Err(ToolError::Missing(match m {
                        Missing::Workshop => missing::Missing::new(
                            What::Feature(Feature::Workshop),
                            "Robots learn in the workshop, which is off.",
                        ),
                        Missing::Kit | Missing::KitUpdate => missing::Missing::new(
                            What::Kit("simulation"),
                            "Robots learn with the simulation kit, which is not installed.",
                        ),
                    }));
                }
                let task = serde_json::from_value(args["task"].clone())
                    .map_err(|_| ToolError::Invalid("task is needed: one of those listed.".into()))?;
                let new = New {
                    name: word("name"),
                    task,
                    minutes: args["minutes"].as_i64().and_then(|n| i32::try_from(n).ok()),
                    varied: args["varied"].as_bool().unwrap_or(false),
                };
                let r = robots::start(&ctx.db, ctx.scope, &new)
                    .await
                    .map_err(|e| refused(&e))?;
                return Ok(ToolOutput {
                    content: format!("{} Do not wait for it.", described(&r)),
                    summary: said!("“{name}” started learning.", name = r.name),
                    subject: Subject::new("robot", r.id),
                });
            }
            let mut tx = ctx.db.scoped(ctx.scope).await?;
            if args["action"] == "look" {
                let id = word("robot_id")
                    .parse()
                    .map_err(|_| ToolError::Invalid("robot_id is needed: `list` gives them.".into()))?;
                let r = robots::get(&mut tx, id).await.map_err(|e| refused(&e))?;
                tx.commit().await.map_err(db_err)?;
                return Ok(ToolOutput {
                    content: described(&r),
                    summary: said!("Looked at “{name}”.", name = r.name),
                    subject: Subject::new("robot", r.id),
                });
            }
            let all = robots::list(&mut tx).await?;
            tx.commit().await.map_err(db_err)?;
            Ok(ToolOutput {
                content: if all.is_empty() {
                    "No robot learned anything yet.".into()
                } else {
                    let lines: Vec<String> = all
                        .iter()
                        .take(30)
                        .map(|r| format!("- {}", described(r)))
                        .collect();
                    lines.join("\n")
                },
                summary: said!("Looked at the robots."),
                subject: None,
            })
        })
    }
}
