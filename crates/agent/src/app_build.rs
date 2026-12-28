//! Building an app draft (ADR-0032): a JavaScript (or Python, ADR-0049) draft is checked and tested in the app runtime
//! itself, in seconds (ADR-0046); a Rust draft is compiled and tested in the sandbox's build
//! image, when the instance allows Rust apps. The interface is captured offline in the sandbox's
//! browser with the draft's sample tool outputs, then the package is assembled, loaded and put
//! through the checks a registry runs. The outcome is kept with the draft revision it was built
//! from.

use std::sync::Arc;
use std::time::Duration;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use bragnan_apps::{
    answer_picture,
    drafts::{self, BuildReport, Draft, Screen, ScriptTest},
    manifest::Manifest,
    package::Package,
    publish::{self, Check, CheckStatus},
    runtime::{CallError, HttpRequest, HttpResponse, LoadedApp, Runtime, Services},
    store::AppDb,
};
use bragnan_core::error::{Error, ErrorKind};
use bragnan_db::{Db, Scope};
use bragnan_providers::BoxFuture;
use bragnan_sandbox::client::SandboxClient;
use bragnan_sandbox::session::SessionRequest;
use bragnan_sandbox::{InputFile, Language, Outcome, RunRequest};
use serde_json::{Value, json};
use time::OffsetDateTime;
use tokio_util::sync::CancellationToken;
use uuid::Uuid;
use zeroize::Zeroizing;

use crate::browser_sessions::{self, DriverError};

/// Longest build (tests included), in seconds.
pub const BUILD_TIMEOUT: u32 = 240;
/// Longest wait for one screenshot.
const RENDER_WAIT: Duration = Duration::from_secs(60);
/// Output kept in a report: the end of the tests' and the compiler's messages.
const KEPT: usize = 12_000;

/// What building needs: the app runtime, and the sandbox for Rust apps and screenshots (absent
/// when the server has none: JavaScript apps still build).
#[derive(Clone)]
pub struct Builder {
    pub sandbox: Option<SandboxClient>,
    pub runtime: Arc<Runtime>,
}

impl Builder {
    /// Whether this server can build Rust apps at all (the sandbox has the build image): the
    /// initial value of the instance's switch (ADR-0045).
    pub fn rust_builds(&self) -> bool {
        self.sandbox.as_ref().is_some_and(SandboxClient::builds)
    }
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
    let initial = crate::sandbox_features::Features {
        app_builds: b.rust_builds(),
        ..Default::default()
    };
    let rust = crate::sandbox_features::read(db, scope, initial)
        .await?
        .app_builds;
    let (report, package) = run(db, b, &d, rust, cancel).await?;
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
    rust: bool,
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
    let health = match &b.sandbox {
        Some(s) => s.health().await.ok(),
        None => None,
    };
    let mut notes = Vec::new();

    let mut module = None;
    let mut tests = None;
    if let Some((lib, others)) = drafts::sources(d) {
        let Some(sandbox) = b.sandbox.as_ref().filter(|_| rust) else {
            return Err(Error::new(
                ErrorKind::Unavailable,
                "Rust apps are not built on this instance. Write the app in JavaScript instead \
                 (app_authoring_guide, topic javascript).",
            ));
        };
        if !health.as_ref().is_some_and(|h| h.builds) {
            use bragnan_sandbox::images::ImageState;
            let why = match health
                .as_ref()
                .and_then(|h| h.build_image.as_ref())
                .map(|i| i.state)
            {
                Some(ImageState::Downloading | ImageState::Absent) => {
                    "The sandbox is still downloading its Rust build image (about 1.2 GB, a few \
                     minutes). Try again later, or write the app in JavaScript."
                }
                Some(ImageState::Failed) => {
                    "The sandbox could not download its Rust build image; an administrator sees \
                     why in Administration → Instance. Write the app in JavaScript instead."
                }
                _ => {
                    "The sandbox cannot build Rust apps (it has no build image). Write the app in \
                      JavaScript instead."
                }
            };
            return Err(Error::new(ErrorKind::Unavailable, why));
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
            out: None,
        };
        let r = tokio::select! {
            r = sandbox.run(&req) => r?,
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
    } else if m.is_python() && !b.runtime.python_available() {
        return Err(Error::new(
            ErrorKind::Unavailable,
            "Python apps are not turned on on this instance. Write the app in JavaScript instead \
             (app_authoring_guide, topic javascript).",
        ));
    } else if !m.tools.is_empty() && m.script.is_none() {
        return failed(
            "manifest",
            "The manifest declares tools but has no \"script\" (app.js) and there is no src/lib.rs.".into(),
        );
    }

    let mut shots = Vec::new();
    // An app without an interface is seen through an answer that uses it.
    if screens.is_empty() {
        notes.push("No preview.json, so no screenshots: registries ask for at least one (an app without an interface shows an \"answer\").".to_string());
    } else if let Some(sandbox) = b
        .sandbox
        .as_ref()
        .filter(|s| health.as_ref().is_some_and(|h| h.draws(s.engine())))
    {
        let engine = health
            .as_ref()
            .and_then(|h| h.engine_that_draws(sandbox.engine()))
            .map(|e| e.id.clone());
        match capture(sandbox, engine, d, &m, &screens, cancel).await {
            Ok(s) => shots = s,
            Err(e) => notes.push(format!("No screenshots: {e}")),
        }
    } else {
        notes.push(
            "No screenshots: they need the sandbox's browser, which is off or still being downloaded.".into(),
        );
    }

    let (bytes, pkg) = match drafts::assemble(d, module.as_deref(), &shots) {
        Ok(p) => p,
        Err(e) => return failed("package", e),
    };
    if pkg.manifest.script.is_some() {
        let app = match b.runtime.verify(&pkg).await {
            Ok(app) => app,
            Err(e) => return failed("module", e.to_string()),
        };
        let list = match drafts::script_tests(d) {
            Ok(l) => l,
            Err(e) => return failed("tests", e),
        };
        if list.is_empty() {
            notes.push(format!(
                "No {}: add a few calls and what their answers hold, so the next change is checked.",
                drafts::TESTS
            ));
        } else {
            let (passed, text) = run_script_tests(&b.runtime, &pkg, &app, &list, cancel).await;
            if !passed {
                let mut report = BuildReport::failed(rev, "tests", String::new());
                report.log = None;
                report.tests = Some(text);
                return Ok((report, None));
            }
            tests = Some(text);
        }
    } else if pkg.manifest.has_code()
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

/// What a script app's tests get from the host: its own empty database, and nothing else.
struct TestServices;

impl Services for TestServices {
    fn fetch(&self, _req: HttpRequest) -> BoxFuture<'_, Result<HttpResponse, String>> {
        Box::pin(async { Err("tests have no network: test the logic around requests".to_string()) })
    }
    fn secret(&self, _name: &str) -> BoxFuture<'_, Option<Zeroizing<String>>> {
        Box::pin(async { None })
    }
    fn notify(&self, _title: String, _body: String) -> BoxFuture<'_, Result<(), String>> {
        Box::pin(async { Ok(()) })
    }
}

/// Longest answer quoted in a failed test.
const QUOTED: usize = 400;

fn quoted(s: &str) -> String {
    if s.chars().count() <= QUOTED {
        return s.to_owned();
    }
    let cut: String = s.chars().take(QUOTED).collect();
    format!("{cut}…")
}

/// Runs a script draft's tests in order on one empty database: whether all passed, and a
/// line per test.
async fn run_script_tests(
    runtime: &Runtime,
    pkg: &Package,
    app: &Arc<LoadedApp>,
    tests: &[ScriptTest],
    cancel: &CancellationToken,
) -> (bool, String) {
    let dir = std::env::temp_dir().join(format!("bragnan-draft-tests-{}", Uuid::now_v7()));
    let data = match &pkg.manifest.permissions.storage {
        Some(s) => match AppDb::new(&dir, "draft", "tests", &pkg.manifest.id, s.max_mb) {
            Ok(db) => {
                let mut list = Vec::new();
                for name in &pkg.manifest.migrations {
                    let sql = pkg
                        .file(name)
                        .and_then(|b| std::str::from_utf8(b).ok())
                        .unwrap_or_default();
                    list.push((name.clone(), sql.to_owned()));
                }
                if let Err(e) = db.migrate(list).await {
                    let _ = std::fs::remove_dir_all(&dir);
                    return (false, format!("The migrations do not apply: {e}"));
                }
                Some(db)
            }
            Err(e) => return (false, format!("No database for the tests: {e}")),
        },
        None => None,
    };
    let services: Arc<dyn Services> = Arc::new(TestServices);
    let mut lines = Vec::new();
    let mut passed = 0;
    for (i, t) in tests.iter().enumerate() {
        if cancel.is_cancelled() {
            lines.push("Cancelled.".to_owned());
            break;
        }
        let label = t.name.clone().unwrap_or_else(|| format!("test {}", i + 1));
        let args = t.args.clone().unwrap_or_else(|| json!({}));
        let outcome = runtime
            .call(app, services.clone(), data.clone(), &t.tool, args)
            .await;
        let (failed_call, text) = match &outcome.result {
            Ok(r) => (false, r.content.clone()),
            Err(CallError::Invalid(m) | CallError::Failed(m)) => (true, m.clone()),
            Err(e) => (true, e.to_string()),
        };
        let missing: Vec<&String> = t.expect.iter().filter(|x| !text.contains(x.as_str())).collect();
        let verdict = match (t.fails, failed_call) {
            (false, true) => Some(format!("the call failed: {}", quoted(&text))),
            (true, false) => Some(format!("the call should fail but answered: {}", quoted(&text))),
            _ if !missing.is_empty() => Some(format!(
                "{} not found in: {}",
                missing
                    .iter()
                    .map(|m| format!("{m:?}"))
                    .collect::<Vec<_>>()
                    .join(", "),
                quoted(&text)
            )),
            _ => None,
        };
        match verdict {
            None => {
                passed += 1;
                lines.push(format!("ok   {label} ({})", t.tool));
            }
            Some(why) => lines.push(format!("FAIL {label} ({}): {why}", t.tool)),
        }
    }
    let _ = std::fs::remove_dir_all(&dir);
    let all = passed == tests.len();
    lines.push(format!("{passed} of {} tests passed.", tests.len()));
    (all, lines.join("\n"))
}

/// The page of an app as a picture shows it, with made-up values: never what its author read.
fn page_picture(m: &Manifest, page: &str, theme: &str, locale: &str) -> String {
    let words = &bragnan_notify::text::texts(locale).views;
    let shows = bragnan_views::Shows {
        pictures: true,
        buttons: false,
    };
    let plain = bragnan_views::plain(&bragnan_views::page::sample(page), words, locale, shows);
    let charts: Vec<(String, String)> = plain
        .pictures
        .into_iter()
        .map(|p| (STANDARD.encode(p.png), p.title))
        .collect();
    answer_picture::of_page(m, &plain.markdown, &charts, theme, locale)
}

/// Takes the screenshots in one browser session without network.
async fn capture(
    sandbox: &SandboxClient,
    engine: Option<String>,
    d: &Draft,
    m: &Manifest,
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
        out: None,
        browser: true,
        engine,
        own: None,
        call: false,
    };
    let session = sandbox.open_session(&req).await.map_err(|e| e.message)?;
    let mut out = Vec::new();
    let mut result = Ok(());
    for s in screens {
        let mut files = files.clone();
        let entry = match (&s.answer, &m.ui) {
            (Some(a), _) => {
                let page = answer_picture::page(m, a, &s.theme, &s.locale);
                files.insert(answer_picture::PAGE.into(), json!(STANDARD.encode(page)));
                answer_picture::PAGE
            }
            (None, Some(ui)) => ui.entry.as_str(),
            (None, None) => {
                let Some(page) = m.page.as_ref().and_then(|p| d.files.get(&p.entry)) else {
                    continue;
                };
                let html = page_picture(m, page, &s.theme, &s.locale);
                files.insert(answer_picture::PAGE.into(), json!(STANDARD.encode(html)));
                answer_picture::PAGE
            }
        };
        let params = json!({
            "files": files,
            "entry": entry,
            "app_id": m.id,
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
