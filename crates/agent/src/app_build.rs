//! Building an app draft (ADR-0032): its Rust code compiled and tested in the sandbox's build
//! image, its interface captured offline in the sandbox's browser with the draft's sample tool
//! outputs, then the package assembled, loaded in the WebAssembly runtime and put through the
//! checks a registry runs. The outcome is kept with the draft revision it was built from.

use std::sync::Arc;
use std::time::Duration;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use bragnan_apps::{
    drafts::{self, BuildReport, Draft, Screen},
    publish::{self, Check, CheckStatus},
    runtime::Runtime,
};
use bragnan_core::error::{Error, ErrorKind};
use bragnan_db::{Db, Scope};
use bragnan_sandbox::client::SandboxClient;
use bragnan_sandbox::session::SessionRequest;
use bragnan_sandbox::{InputFile, Language, Outcome, RunRequest};
use serde_json::{Value, json};
use time::OffsetDateTime;
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

use crate::browser_sessions::{self, DriverError};

/// Longest build (tests included), in seconds.
pub const BUILD_TIMEOUT: u32 = 240;
/// Longest wait for one screenshot.
const RENDER_WAIT: Duration = Duration::from_secs(60);
/// Output kept in a report: the end of the tests' and the compiler's messages.
const KEPT: usize = 12_000;

/// What building needs: the sandbox (build image, browser) and the WebAssembly runtime.
#[derive(Clone)]
pub struct Builder {
    pub sandbox: SandboxClient,
    pub runtime: Arc<Runtime>,
}

fn tail(s: &str) -> String {
    if s.len() <= KEPT {
        return s.trim_end().to_string();
    }
    let mut start = s.len() - KEPT;
    while !s.is_char_boundary(start) {
        start += 1;
    }
    format!("…{}", s[start..].trim_end())
}

/// Builds the current revision of a draft and keeps the outcome. A draft that does not build is
/// a report (`failed`, with where and why), not an error; errors are for a missing draft, an
/// unavailable sandbox or a cancelled call.
pub async fn build(
    db: &Db,
    scope: Scope,
    b: &Builder,
    id: Uuid,
    cancel: &CancellationToken,
) -> Result<BuildReport, Error> {
    let d = drafts::get(db, scope, id).await?;
    let (report, package) = run(db, b, &d, cancel).await?;
    if !drafts::save_build(db, scope, id, &report, package.as_deref()).await? {
        return Err(Error::new(
            ErrorKind::Conflict,
            "The draft changed while it was being built; build it again.",
        ));
    }
    Ok(report)
}

async fn run(
    db: &Db,
    b: &Builder,
    d: &Draft,
    cancel: &CancellationToken,
) -> Result<(BuildReport, Option<Vec<u8>>), Error> {
    let rev = d.revision;
    let failed = |stage: &str, log: String| Ok((BuildReport::failed(rev, stage, log), None));
    let m = match d.manifest() {
        Ok(m) => m,
        Err(e) => return failed("manifest", e),
    };
    let screens = match drafts::screens(d) {
        Ok(s) => s,
        Err(e) => return failed("manifest", e),
    };
    let health = b.sandbox.health().await.ok();
    let mut notes = Vec::new();

    let mut module = None;
    let mut tests = None;
    if let Some((lib, others)) = drafts::sources(d) {
        if !health.as_ref().is_some_and(|h| h.builds) {
            return Err(Error::new(
                ErrorKind::Unavailable,
                "The sandbox cannot build apps right now (it needs BRAGNAN_SANDBOX_BUILD_IMAGE).",
            ));
        }
        if others.len() > bragnan_sandbox::MAX_INPUT_FILES {
            return failed(
                "compile",
                format!(
                    "At most {} Rust modules besides src/lib.rs.",
                    bragnan_sandbox::MAX_INPUT_FILES
                ),
            );
        }
        let req = RunRequest {
            language: Language::App,
            code: lib,
            files: others
                .into_iter()
                .map(|(name, content)| InputFile {
                    name,
                    content_base64: STANDARD.encode(content),
                })
                .collect(),
            timeout_secs: Some(BUILD_TIMEOUT),
            network: false,
            allow: None,
        };
        let r = tokio::select! {
            r = b.sandbox.run(&req) => r?,
            () = cancel.cancelled() => return Err(Error::new(ErrorKind::Unavailable, "Cancelled.")),
        };
        match (r.outcome, r.exit_code) {
            (Outcome::Exited, Some(0)) => {
                let wasm = r
                    .files
                    .iter()
                    .find(|f| f.name == drafts::MODULE)
                    .and_then(|f| f.content_base64.as_deref())
                    .and_then(|c| STANDARD.decode(c).ok());
                let Some(wasm) = wasm else {
                    return failed("module", "The module is missing or larger than 2 MB.".into());
                };
                module = Some(wasm);
                tests = Some(tail(&r.stdout));
            }
            (Outcome::Exited, Some(3)) => {
                let mut report = BuildReport::failed(rev, "tests", String::new());
                report.log = None;
                report.tests = Some(tail(&r.stdout));
                return Ok((report, None));
            }
            (Outcome::Exited, Some(2)) => return failed("compile", tail(&r.stderr)),
            (Outcome::Exited, Some(4)) => return failed("module", tail(&r.stderr)),
            (Outcome::TimedOut, _) => {
                return failed(
                    "compile",
                    format!("The build and tests took longer than {BUILD_TIMEOUT} seconds."),
                );
            }
            (Outcome::Killed, _) => {
                return failed(
                    "compile",
                    "The build was stopped, most often for using too much memory.".into(),
                );
            }
            _ => return failed("compile", tail(&format!("{}\n{}", r.stdout, r.stderr))),
        }
    } else if !m.tools.is_empty() {
        return failed(
            "manifest",
            "The manifest declares tools but there is no src/lib.rs.".into(),
        );
    }

    let mut shots = Vec::new();
    if let Some(ui) = &m.ui {
        if screens.is_empty() {
            notes.push("No preview.json, so no screenshots: registries ask for at least one.".to_string());
        } else if !health.as_ref().is_some_and(|h| h.browser) {
            notes.push("No screenshots: the sandbox has no browser (BRAGNAN_SANDBOX_BROWSER_IMAGE).".into());
        } else {
            match capture(&b.sandbox, d, &m.id, &ui.entry, &screens, cancel).await {
                Ok(s) => shots = s,
                Err(e) => notes.push(format!("No screenshots: {e}")),
            }
        }
    }

    let (bytes, pkg) = match drafts::assemble(d, module.as_deref(), &shots) {
        Ok(p) => p,
        Err(e) => return failed("package", e),
    };
    if pkg.manifest.has_code()
        && let Err(e) = b.runtime.load(&pkg)
    {
        return failed("module", e.to_string());
    }
    let checks = publish::run_checks(db, &b.runtime, &pkg, bytes.len())
        .await?
        .into_iter()
        .map(|c| match c.code.as_str() {
            // Drafts are signed with the author's key when they submit them.
            "signature" => Check {
                code: c.code,
                status: CheckStatus::Pass,
                detail: "Signed with your publisher key when you submit it.".into(),
            },
            _ => c,
        })
        .collect();
    let report = BuildReport {
        revision: rev,
        status: "passed".into(),
        stage: "done".into(),
        tests,
        log: None,
        checks,
        screenshots: shots.iter().map(|(n, _)| n.clone()).collect(),
        notes,
        at: OffsetDateTime::now_utc(),
    };
    Ok((report, Some(bytes)))
}

/// Takes the screenshots in one browser session without network.
async fn capture(
    sandbox: &SandboxClient,
    d: &Draft,
    app_id: &str,
    entry: &str,
    screens: &[Screen],
    cancel: &CancellationToken,
) -> Result<Vec<(String, Vec<u8>)>, String> {
    let files: serde_json::Map<String, Value> = drafts::interface_files(d)
        .into_iter()
        .map(|(p, c)| (p, json!(STANDARD.encode(c))))
        .collect();
    let req = SessionRequest {
        command: Vec::new(),
        env: Default::default(),
        network: false,
        allow: None,
        browser: true,
    };
    let session = sandbox.open_session(&req).await.map_err(|e| e.message)?;
    let mut out = Vec::new();
    let mut result = Ok(());
    for s in screens {
        let params = json!({
            "files": files,
            "entry": entry,
            "app_id": app_id,
            "calls": s.calls,
            "theme": s.theme,
            "locale": s.locale,
            "width": s.width,
            "height": s.height,
        });
        let r = tokio::select! {
            r = browser_sessions::command(&session, "render", params, RENDER_WAIT) => r,
            () = cancel.cancelled() => Err(DriverError::Timeout),
        };
        match r {
            Ok(v) => match v["data"].as_str().and_then(|d| STANDARD.decode(d).ok()) {
                Some(png) => out.push((format!("screenshots/{}.png", s.name), png)),
                None => {
                    result = Err("the browser returned no picture".to_string());
                    break;
                }
            },
            Err(DriverError::Refused { message, .. }) => {
                result = Err(message);
                break;
            }
            Err(DriverError::Timeout) => {
                result = Err("the browser did not answer in time".into());
                break;
            }
            Err(DriverError::Gone) => {
                result = Err("the browser stopped".into());
                break;
            }
            Err(DriverError::Unavailable(e)) => {
                result = Err(e.message);
                break;
            }
        }
    }
    session.close().await;
    result.map(|()| out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reports_keep_the_end_of_long_output() {
        let long = "é".repeat(KEPT);
        let t = tail(&long);
        assert!(t.starts_with('…'));
        assert!(t.len() <= KEPT + 4);
        assert_eq!(tail("short\n"), "short");
    }
}
