//! Reminder tools (ADR-0068): "remind me Thursday at 9 to call the bank" in one sentence. A
//! reminder only ever sends the person their own text at the time they asked, so setting and
//! cancelling one do not ask first; it is an automation with the `reminder` purpose underneath,
//! delivered under the Reminders subject. A run started by an automation cannot set reminders
//! (automations never multiply themselves).

use std::sync::{Arc, LazyLock};
use std::time::Duration;

use bragnan_automations::reminders::{self, NewReminder, Reminder, Repeat};
use bragnan_core::error::{Error, ErrorKind};
use bragnan_db::{db_err, sqlx};
use bragnan_providers::BoxFuture;
use serde_json::{Value, json};
use time::OffsetDateTime;
use uuid::Uuid;

use super::{Effect, Risk, Tool, ToolCtx, ToolDef, ToolError, ToolOutput};

pub const CREATE_REMINDER: &str = "create_reminder";
pub const LIST_REMINDERS: &str = "list_reminders";
pub const CANCEL_REMINDER: &str = "cancel_reminder";

pub fn all() -> Vec<Arc<dyn Tool>> {
    vec![
        Arc::new(CreateReminder),
        Arc::new(ListReminders),
        Arc::new(CancelReminder),
    ]
}

fn tool_error(e: Error) -> ToolError {
    if e.kind == ErrorKind::Validation && !e.fields.is_empty() {
        let fields: Vec<String> = e
            .fields
            .iter()
            .map(|f| format!("{}: {}", f.field, f.code))
            .collect();
        ToolError::Invalid(format!("invalid reminder ({})", fields.join(", ")))
    } else if e.kind == ErrorKind::NotFound {
        ToolError::Invalid("no such reminder".into())
    } else {
        ToolError::Failed(e.message)
    }
}

fn repeat_word(r: Repeat) -> &'static str {
    match r {
        Repeat::Never => "once",
        Repeat::Daily => "every day",
        Repeat::Weekdays => "every weekday",
        Repeat::Weekly => "every week",
        Repeat::Monthly => "every month",
    }
}

fn describe(r: &Reminder) -> String {
    let next = r
        .next_at
        .and_then(|t| t.format(&time::format_description::well_known::Rfc3339).ok())
        .unwrap_or_else(|| "done".into());
    format!(
        "- [{}] “{}” · {} · next {next} ({})",
        r.id,
        r.text,
        repeat_word(r.repeat),
        r.timezone
    )
}

// ── create_reminder ─────────────────────────────────────────────────────────

struct CreateReminder;

static CREATE: LazyLock<ToolDef> = LazyLock::new(|| ToolDef {
    name: CREATE_REMINDER,
    title: "Set a reminder",
    description: "Reminds the user of something at a time they give (\"remind me Thursday at 9 to call the \
                  bank\"), once or every day, weekday, week or month at that time. The reminder arrives as a \
                  message under Reminders, on their phone and chats too. `at` is RFC 3339 with the user's \
                  offset; for a repeat it is the first time. For something to watch (a price, a stock), \
                  write an alert program with create_automation_script instead.",
    parameters: json!({
        "type": "object",
        "properties": {
            "text": { "type": "string", "minLength": 1, "maxLength": reminders::MAX_TEXT,
                      "description": "What to remind, in the user's words, e.g. Call the bank" },
            "at": { "type": "string", "maxLength": 40, "description": "RFC 3339 with offset" },
            "repeat": { "type": "string", "enum": ["never", "daily", "weekdays", "weekly", "monthly"] },
            "timezone": { "type": "string", "maxLength": 64, "description": "IANA zone; the user's by default" }
        },
        "required": ["text", "at"],
        "additionalProperties": false
    }),
    effect: Effect::Write,
    risk: Risk::Low,
    timeout: Duration::from_secs(15),
    internal: false,
    core: false,
});

async fn refuse_in_automation(tx: &mut bragnan_db::Tx, run_id: Uuid) -> Result<(), ToolError> {
    let from_automation: Option<Uuid> = sqlx::query_scalar("SELECT automation_id FROM runs WHERE id = $1")
        .bind(run_id)
        .fetch_optional(&mut **tx)
        .await
        .map_err(db_err)?
        .flatten();
    if from_automation.is_some() {
        return Err(ToolError::Failed(
            "an automation's run cannot set reminders; suggest it to the user instead. The rest of this same work can wait for \
             another time with finish_later"
                .into(),
        ));
    }
    Ok(())
}

impl Tool for CreateReminder {
    fn def(&self) -> &ToolDef {
        &CREATE
    }

    fn call(&self, ctx: ToolCtx, args: Value) -> BoxFuture<'_, Result<ToolOutput, ToolError>> {
        Box::pin(async move {
            let r: NewReminder = serde_json::from_value(args)
                .map_err(|e| ToolError::Invalid(format!("invalid reminder: {e}")))?;
            if bragnan_core::redact::looks_like_secret(&r.text) {
                return Err(ToolError::Invalid("reminders must not contain secrets".into()));
            }
            let mut tx = ctx.db.scoped(ctx.scope).await?;
            refuse_in_automation(&mut tx, ctx.run_id).await?;
            let made = reminders::create(&mut tx, &r, true, OffsetDateTime::now_utc())
                .await
                .map_err(tool_error)?;
            tx.commit().await.map_err(db_err)?;
            Ok(ToolOutput {
                content: format!("Reminder set. {}", describe(&made).trim_start_matches("- ")),
                summary: said!("Set the reminder “{made}”.", made = made.text),
                subject: None,
            })
        })
    }
}

// ── list_reminders ──────────────────────────────────────────────────────────

struct ListReminders;

static LIST: LazyLock<ToolDef> = LazyLock::new(|| ToolDef {
    name: LIST_REMINDERS,
    title: "List reminders",
    description: "Lists the user's coming reminders, the next first, with how often they repeat.",
    parameters: json!({ "type": "object", "properties": {}, "additionalProperties": false }),
    effect: Effect::Read,
    risk: Risk::Low,
    timeout: Duration::from_secs(15),
    internal: false,
    core: false,
});

impl Tool for ListReminders {
    fn def(&self) -> &ToolDef {
        &LIST
    }

    fn call(&self, ctx: ToolCtx, _args: Value) -> BoxFuture<'_, Result<ToolOutput, ToolError>> {
        Box::pin(async move {
            let mut tx = ctx.db.scoped(ctx.scope).await?;
            let all = reminders::list(&mut tx).await.map_err(tool_error)?;
            tx.commit().await.map_err(db_err)?;
            if all.is_empty() {
                return Ok(ToolOutput {
                    content: "The user has no coming reminders.".into(),
                    summary: said!("Looked at reminders: none."),
                    subject: None,
                });
            }
            Ok(ToolOutput {
                content: all.iter().map(describe).collect::<Vec<_>>().join("\n"),
                summary: said!("Looked at {n} reminder(s).", n = all.len()),
                subject: None,
            })
        })
    }
}

// ── cancel_reminder ─────────────────────────────────────────────────────────

struct CancelReminder;

static CANCEL: LazyLock<ToolDef> = LazyLock::new(|| ToolDef {
    name: CANCEL_REMINDER,
    title: "Cancel a reminder",
    description: "Cancels one of the user's reminders, by its id from list_reminders.",
    parameters: json!({
        "type": "object",
        "properties": { "id": { "type": "string", "format": "uuid" } },
        "required": ["id"],
        "additionalProperties": false
    }),
    effect: Effect::Write,
    risk: Risk::Low,
    timeout: Duration::from_secs(15),
    internal: false,
    core: false,
});

impl Tool for CancelReminder {
    fn def(&self) -> &ToolDef {
        &CANCEL
    }

    fn call(&self, ctx: ToolCtx, args: Value) -> BoxFuture<'_, Result<ToolOutput, ToolError>> {
        Box::pin(async move {
            let id = args["id"]
                .as_str()
                .and_then(|s| Uuid::parse_str(s).ok())
                .ok_or_else(|| ToolError::Invalid("id must be a reminder id".into()))?;
            let mut tx = ctx.db.scoped(ctx.scope).await?;
            refuse_in_automation(&mut tx, ctx.run_id).await?;
            let r = reminders::get(&mut tx, id).await.map_err(tool_error)?;
            reminders::delete(&mut tx, id).await.map_err(tool_error)?;
            tx.commit().await.map_err(db_err)?;
            Ok(ToolOutput {
                content: format!("Cancelled the reminder “{}”.", r.text),
                summary: said!("Cancelled the reminder “{r}”.", r = r.text),
                subject: None,
            })
        })
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    #[test]
    fn arguments_follow_the_schema() {
        let ok = json!({"text": "Call the bank", "at": "2027-07-01T09:00:00+02:00", "repeat": "weekdays"});
        assert!(super::super::validate(&CREATE, &ok).is_ok());
        let r: NewReminder = serde_json::from_value(ok).unwrap();
        assert_eq!(r.repeat, Repeat::Weekdays);
        let mut extra = json!({"text": "x", "at": "2027-07-01T09:00:00Z"});
        extra["workspace_id"] = json!(Uuid::nil());
        assert!(super::super::validate(&CREATE, &extra).is_err());
        assert_eq!(CREATE.risk, Risk::Low);
    }
}
