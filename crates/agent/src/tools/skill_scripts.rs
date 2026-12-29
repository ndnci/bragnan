//! Running a skill's script (ADR-0053): a file under `scripts/` of an active skill runs in the
//! code sandbox exactly like `run_code`, without network and without the person's files, secrets
//! or the host (ADR-0025). It is code from elsewhere, so every run is asked: the tool is critical,
//! its approval cannot be remembered, and helpers cannot run it.

use std::sync::{Arc, LazyLock};
use std::time::Duration;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use bragnan_db::db_err;
use bragnan_providers::BoxFuture;
use bragnan_sandbox::client::SandboxClient;
use bragnan_sandbox::{InputFile, Language, Outcome, RunRequest};
use serde_json::{Value, json};

use super::{Effect, Risk, Tool, ToolCtx, ToolDef, ToolError, ToolOutput};
use crate::skill_files::{self, SkillFile};
use crate::skills;

pub const RUN_SKILL_SCRIPT: &str = "run_skill_script";
/// Text files the call itself passes, at most (the skill's files and the arguments come first).
pub const MAX_CALL_FILES: usize = bragnan_sandbox::MAX_INPUT_FILES - skill_files::MAX_FILES - 1;
const MAX_ARGS: usize = 20;
const MAX_ARG: usize = 1000;

pub fn all(client: SandboxClient) -> Vec<Arc<dyn Tool>> {
    vec![Arc::new(RunSkillScript { client })]
}

static DEF: LazyLock<ToolDef> = LazyLock::new(|| ToolDef {
    name: RUN_SKILL_SCRIPT,
    title: "Run a skill's script",
    description: "Runs a script of one of the user's skills (a file under scripts/, listed by use_skill) \
                  in the isolated sandbox, without network, with `args` as its command-line arguments. \
                  The skill's files are in in/skill/ and the text files you pass in `files` in in/. The \
                  person approves each run. Returns what it printed and the files it wrote in out/.",
    parameters: json!({
        "type": "object",
        "properties": {
            "skill": { "type": "string", "maxLength": 64 },
            "script": { "type": "string", "maxLength": 90, "description": "e.g. scripts/report.py" },
            "args": { "type": "array", "maxItems": MAX_ARGS, "items": { "type": "string", "maxLength": MAX_ARG } },
            "files": {
                "type": "array",
                "maxItems": MAX_CALL_FILES,
                "description": "Text files for the script, at in/<name>.",
                "items": {
                    "type": "object",
                    "properties": {
                        "name": { "type": "string", "pattern": "^[A-Za-z0-9][A-Za-z0-9._-]{0,99}$" },
                        "content": { "type": "string" }
                    },
                    "required": ["name", "content"],
                    "additionalProperties": false
                }
            },
            "timeout_seconds": { "type": "integer", "minimum": 1, "maximum": bragnan_sandbox::MAX_TIMEOUT }
        },
        "required": ["skill", "script"],
        "additionalProperties": false
    }),
    // Nothing leaves the sandbox but the output; the risk is the code itself.
    effect: Effect::Read,
    risk: Risk::Critical,
    timeout: Duration::from_secs(u64::from(bragnan_sandbox::MAX_TIMEOUT) + 120),
    internal: false,
    core: false,
});

struct RunSkillScript {
    client: SandboxClient,
}

/// The sandbox request that runs `script` of a skill with `files`: a short launcher in the
/// script's language that sets the arguments and runs the script from `in/skill/`.
pub fn script_request(
    files: &[SkillFile],
    script: &str,
    args: &[String],
    call_files: Vec<InputFile>,
    timeout_secs: Option<u32>,
) -> Result<RunRequest, ToolError> {
    let language = skill_files::language(script).ok_or_else(|| {
        ToolError::Invalid("Only scripts/ files ending in .py, .js, .mjs, .cjs or .sh can run.".into())
    })?;
    if !files.iter().any(|f| f.path == script) {
        return Err(ToolError::Invalid(format!(
            "The skill has no {script}: read the skill to see its files."
        )));
    }
    if args.iter().any(|a| a.contains('\0')) {
        return Err(ToolError::Invalid(
            "Arguments cannot contain NUL characters.".into(),
        ));
    }
    let path = format!("in/skill/{script}");
    let quoted = serde_json::to_string(&path).map_err(|e| ToolError::Failed(e.to_string()))?;
    let (code, args_file) = match language {
        Language::Python => (
            format!(
                "import json, os, runpy, sys\nscript = {quoted}\n\
                 sys.argv = [script] + json.load(open(\"in/skill-args.json\", encoding=\"utf-8\"))\n\
                 sys.path.insert(0, os.path.dirname(script))\n\
                 runpy.run_path(script, run_name=\"__main__\")\n"
            ),
            InputFile {
                name: "skill-args.json".into(),
                content_base64: STANDARD.encode(serde_json::to_vec(args).unwrap_or_default()),
            },
        ),
        Language::Node => (
            format!(
                "const fs = require(\"node:fs\");\nconst path = require(\"node:path\");\n\
                 const {{ pathToFileURL }} = require(\"node:url\");\nconst script = path.resolve({quoted});\n\
                 process.argv = [process.argv[0], script, ...JSON.parse(fs.readFileSync(\"in/skill-args.json\", \"utf8\"))];\n\
                 import(pathToFileURL(script).href).catch((e) => {{ console.error(e); process.exit(1); }});\n"
            ),
            InputFile {
                name: "skill-args.json".into(),
                content_base64: STANDARD.encode(serde_json::to_vec(args).unwrap_or_default()),
            },
        ),
        Language::Bash => (
            format!(
                "args=()\nwhile IFS= read -r -d '' a; do args+=(\"$a\"); done < in/skill-args.bin\n\
                 exec bash {quoted} \"${{args[@]}}\"\n"
            ),
            InputFile {
                name: "skill-args.bin".into(),
                content_base64: STANDARD.encode(
                    args.iter()
                        .flat_map(|a| a.bytes().chain([0]))
                        .collect::<Vec<u8>>(),
                ),
            },
        ),
        Language::App => return Err(ToolError::Invalid("This script cannot run.".into())),
    };
    if call_files.len() > MAX_CALL_FILES {
        return Err(ToolError::Invalid(format!(
            "Pass at most {MAX_CALL_FILES} files."
        )));
    }
    let mut input: Vec<InputFile> = files
        .iter()
        .map(|f| InputFile {
            name: format!("skill/{}", f.path),
            content_base64: STANDARD.encode(&f.content),
        })
        .collect();
    input.push(args_file);
    input.extend(call_files);
    Ok(RunRequest {
        language,
        code,
        files: input,
        timeout_secs: timeout_secs.map(|t| t.min(bragnan_sandbox::MAX_TIMEOUT)),
        network: false,
        allow: None,
        out: None,
    })
}

impl Tool for RunSkillScript {
    fn def(&self) -> &ToolDef {
        &DEF
    }

    fn shown_code(&self, _args: &Value) -> Option<crate::steps::StepCode> {
        None
    }

    fn call(&self, ctx: ToolCtx, args: Value) -> BoxFuture<'_, Result<ToolOutput, ToolError>> {
        Box::pin(async move {
            let name = args["skill"].as_str().unwrap_or_default().trim().to_owned();
            let script = args["script"].as_str().unwrap_or_default().trim().to_owned();
            let mut tx = ctx.db.scoped(ctx.scope).await?;
            // Only an approved skill's scripts run.
            let Some(skill) = skills::active_by_name(&mut tx, &name).await? else {
                return Err(ToolError::Invalid(format!(
                    "there is no active skill called {name}; use a name from your context"
                )));
            };
            let files = skill_files::list(&mut tx, skill.id).await?;
            tx.commit().await.map_err(db_err)?;
            let call_args: Vec<String> = args["args"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|a| a.as_str().map(str::to_owned))
                .collect();
            let call_files: Vec<InputFile> = args["files"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|f| InputFile {
                    name: f["name"].as_str().unwrap_or_default().to_owned(),
                    content_base64: STANDARD.encode(f["content"].as_str().unwrap_or_default()),
                })
                .collect();
            let timeout = args["timeout_seconds"].as_u64().map(|t| t as u32);
            let req = script_request(&files, &script, &call_args, call_files, timeout)?;
            let result = tokio::select! {
                r = self.client.run(&req) => r,
                () = ctx.cancel.cancelled() => return Err(ToolError::Failed("Cancelled.".into())),
            };
            let r = match result {
                Ok(r) => r,
                Err(e) if e.kind == bragnan_core::error::ErrorKind::Validation => {
                    return Err(ToolError::Invalid(e.message));
                }
                Err(e) => return Err(e.into()),
            };
            let summary = match r.outcome {
                Outcome::Exited if r.exit_code == Some(0) => {
                    said!("Ran {script} of the skill {name}.", script = script, name = name)
                }
                Outcome::Exited => said!(
                    "{script} of the skill {name} ended with an error.",
                    script = script,
                    name = name
                ),
                Outcome::TimedOut => said!(
                    "{script} of the skill {name} stopped at the time limit.",
                    script = script,
                    name = name
                ),
                Outcome::Killed => said!(
                    "{script} of the skill {name} was stopped by the sandbox.",
                    script = script,
                    name = name
                ),
            };
            Ok(ToolOutput {
                content: format!("{script} of the skill {name}: {}", super::code::describe(&r)),
                summary,
                subject: None,
            })
        })
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    fn file(path: &str, content: &str) -> SkillFile {
        SkillFile {
            path: path.into(),
            content: content.into(),
        }
    }

    #[test]
    fn a_script_runs_from_the_skill_folder_with_its_arguments() {
        let files = vec![
            file("references/format.md", "# Format"),
            file("scripts/report.py", "print(1)"),
            file("scripts/run.sh", "echo \"$1\""),
        ];
        let args = vec!["a b".to_owned(), "--x=\"y\"".to_owned()];
        let r = script_request(&files, "scripts/report.py", &args, Vec::new(), Some(9999)).unwrap();
        assert_eq!(r.language, Language::Python);
        assert!(!r.network);
        assert_eq!(r.timeout_secs, Some(bragnan_sandbox::MAX_TIMEOUT));
        assert!(r.code.contains("\"in/skill/scripts/report.py\""), "{}", r.code);
        let names: Vec<&str> = r.files.iter().map(|f| f.name.as_str()).collect();
        assert_eq!(
            names,
            vec![
                "skill/references/format.md",
                "skill/scripts/report.py",
                "skill/scripts/run.sh",
                "skill-args.json"
            ]
        );
        let json = STANDARD.decode(&r.files[3].content_base64).unwrap();
        assert_eq!(serde_json::from_slice::<Vec<String>>(&json).unwrap(), args);
        // Bash reads NUL-separated arguments.
        let b = script_request(&files, "scripts/run.sh", &args, Vec::new(), None).unwrap();
        assert_eq!(b.language, Language::Bash);
        let bin = STANDARD.decode(&b.files[3].content_base64).unwrap();
        assert_eq!(bin, b"a b\0--x=\"y\"\0");
    }

    #[test]
    fn only_the_skills_own_scripts_run() {
        let files = vec![file("references/a.py", "x"), file("scripts/a.rb", "x")];
        for bad in ["references/a.py", "scripts/a.rb", "scripts/missing.py", "../x.py"] {
            assert!(
                script_request(&files, bad, &[], Vec::new(), None).is_err(),
                "{bad}"
            );
        }
        let files = vec![file("scripts/a.py", "x")];
        assert!(script_request(&files, "scripts/a.py", &["a\0b".into()], Vec::new(), None).is_err());
        assert_eq!(DEF.risk, Risk::Critical);
    }
}
