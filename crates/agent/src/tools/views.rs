//! `view_help` (ADR-0093): how the views of an answer are written, in full. Their short form is in the
//! instructions; this is for the details (limits, formulas) and an example.

use std::sync::{Arc, LazyLock};
use std::time::Duration;

use bragnan_providers::BoxFuture;
use serde_json::{Value, json};

use super::{Effect, Risk, Tool, ToolCtx, ToolDef, ToolError, ToolOutput};

pub const VIEW_HELP: &str = "view_help";

pub fn all() -> Vec<Arc<dyn Tool>> {
    vec![Arc::new(ViewHelp)]
}

struct ViewHelp;

static DEF: LazyLock<ToolDef> = LazyLock::new(|| ToolDef {
    name: VIEW_HELP,
    title: "Look up how to show something",
    description: "Says exactly how one or more views of an answer (chart, controls, diagram…) are written: \
                  their full schema and an example. Use it when the short form in your instructions is not \
                  enough, and “live” before you show data of a connected API or send a form to one.",
    parameters: json!({
        "type": "object",
        "properties": {
            "views": {
                "type": "array", "minItems": 1, "maxItems": 5,
                "items": { "type": "string", "enum": bragnan_views::names().map(|(n, _)| n).chain([bragnan_views::LIVE]).collect::<Vec<_>>() }
            }
        },
        "required": ["views"],
        "additionalProperties": false
    }),
    effect: Effect::Read,
    risk: Risk::Low,
    timeout: Duration::from_secs(5),
    internal: false,
    core: true,
});

impl Tool for ViewHelp {
    fn def(&self) -> &ToolDef {
        &DEF
    }

    fn call(&self, _: ToolCtx, args: Value) -> BoxFuture<'_, Result<ToolOutput, ToolError>> {
        Box::pin(async move {
            let asked: Vec<&str> = args["views"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
                .collect();
            let found: Vec<String> = asked
                .iter()
                .filter_map(|name| Some(format!("## {name}\n{}", bragnan_views::help(name)?)))
                .collect();
            if found.is_empty() {
                return Err(ToolError::Invalid(
                    "name at least one view of your instructions".into(),
                ));
            }
            Ok(ToolOutput {
                content: found.join("\n\n"),
                summary: said!("Read how to write: {asked}.", asked = asked.join(", ")),
                subject: None,
            })
        })
    }
}
