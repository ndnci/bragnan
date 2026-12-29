//! Dictation in any program (ADR-0206). The keys chosen in the options open a band that listens; what was said is written
//! by the voice service of the person, on their instance, then typed where the cursor is. The band never takes the
//! keyboard: the program that had it keeps it. Where no program may type for another, the band shows the words to copy.

use std::sync::Mutex;
use std::time::{Duration, Instant};

use bragnan_paired::http::{Client, Refused};
use serde::Serialize;
use serde_json::Value;
use tauri::ipc::{InvokeBody, Request};
use tauri::utils::config::Color;
use tauri::webview::{NewWindowResponse, PermissionKind, PermissionResponse};
use tauri::{
    AppHandle, LogicalPosition, LogicalSize, Manager as _, WebviewUrl, WebviewWindow, WebviewWindowBuilder,
};

use crate::desk::{Desk, held};
use crate::{here, typing, window};

pub const BAND: &str = "dictation";
/// Held for longer than this, the keys are let go to end. Pressed for less, they are pressed again to end.
const HELD: Duration = Duration::from_millis(600);
/// It ends by itself after this: somebody forgot it.
const LONGEST: Duration = Duration::from_secs(5 * 60);
/// What was said is written in less than this, or it is said that it was not.
const WRITTEN: Duration = Duration::from_secs(150);
/// The voice service takes no more.
const MOST: usize = 20 * 1024 * 1024;
const SMALL: (f64, f64) = (560.0, 60.0);
const LARGE: (f64, f64) = (560.0, 220.0);

/// What the page of the band can say went wrong.
const TROUBLES: [&str; 3] = ["denied", "no_microphone", "nothing"];

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
enum Phase {
    #[default]
    Rest,
    /// The microphone is being opened: nothing is heard yet.
    Opens,
    Listens,
    /// The service writes what was said.
    Writes,
    /// Words to copy, or what went wrong.
    Shows,
}

#[derive(Default)]
struct Now {
    phase: Phase,
    /// One more for each dictation: what comes late from the one before is left aside.
    turn: u32,
    since: Option<Instant>,
    /// The keys are held.
    down: bool,
    /// The instance that writes it.
    id: String,
    words: Option<String>,
    trouble: Option<&'static str>,
}

#[derive(Default)]
pub struct Dictation(Mutex<Now>);

fn now(app: &AppHandle) -> &Mutex<Now> {
    &app.state::<Dictation>().inner().0
}

#[derive(Debug, PartialEq, Eq)]
enum Does {
    Begins,
    Ends,
}

/// What the keys do, pressed or let go.
fn does(phase: Phase, down: bool, since: Option<Duration>) -> Option<Does> {
    match (phase, down) {
        (Phase::Rest | Phase::Shows, true) => Some(Does::Begins),
        (Phase::Opens | Phase::Listens, true) => Some(Does::Ends),
        (Phase::Opens | Phase::Listens, false) if since.is_some_and(|s| s >= HELD) => Some(Does::Ends),
        _ => None,
    }
}

pub fn key(app: &AppHandle, down: bool) {
    let does = {
        let mut now = held(now(app));
        now.down = down;
        does(now.phase, down, now.since.map(|s| s.elapsed()))
    };
    match does {
        Some(Does::Begins) => begins(app),
        Some(Does::Ends) => ends(app),
        None => {}
    }
}

fn begins(app: &AppHandle) {
    let Some(id) = app.state::<Desk>().favorite() else {
        window::home(app).ok();
        return;
    };
    let turn = {
        let mut now = held(now(app));
        *now = Now {
            phase: Phase::Opens,
            turn: now.turn.wrapping_add(1),
            since: Some(Instant::now()),
            down: now.down,
            id,
            ..Now::default()
        };
        now.turn
    };
    // Not here: what listens to the keyboard waits for this to end, and a window waits for it.
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        if show(&app, SMALL).is_err() {
            rest(&app);
            return;
        }
        window::tell_page(&app, BAND);
        tokio::time::sleep(LONGEST).await;
        if is(&app, turn, &[Phase::Opens, Phase::Listens]) {
            ends(&app);
        }
    });
}

fn is(app: &AppHandle, turn: u32, phases: &[Phase]) -> bool {
    let now = held(now(app));
    now.turn == turn && phases.contains(&now.phase)
}

fn ends(app: &AppHandle) {
    let turn = {
        let mut now = held(now(app));
        if now.phase != Phase::Listens {
            // Nothing was heard yet.
            drop(now);
            return rest(app);
        }
        now.phase = Phase::Writes;
        now.turn
    };
    window::tell_page(app, BAND);
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(WRITTEN).await;
        if is(&app, turn, &[Phase::Writes]) {
            shows(&app, turn, None, Some("unreachable"));
        }
    });
}

/// Nothing is heard nor shown any more. The band stays ready behind, for the next time.
fn rest(app: &AppHandle) {
    {
        let mut now = held(now(app));
        now.phase = Phase::Rest;
        (now.words, now.trouble) = (None, None);
    }
    if let Some(window) = app.get_webview_window(BAND) {
        window.hide().ok();
    }
    window::tell_page(app, BAND);
}

fn shows(app: &AppHandle, turn: u32, words: Option<String>, trouble: Option<&'static str>) {
    let large = words.is_some();
    {
        let mut now = held(now(app));
        if now.turn != turn || now.phase == Phase::Rest {
            return;
        }
        now.phase = Phase::Shows;
        (now.words, now.trouble) = (words, trouble);
    }
    show(app, if large { LARGE } else { SMALL }).ok();
    window::tell_page(app, BAND);
}

// ── The band ────────────────────────────────────────────────────────────────

/// At the bottom of the screen where the mouse is, in its middle.
fn place(app: &AppHandle, (width, height): (f64, f64)) -> Option<LogicalPosition<f64>> {
    let there = app
        .cursor_position()
        .ok()
        .and_then(|at| app.monitor_from_point(at.x, at.y).ok().flatten());
    let screen = there.or_else(|| app.primary_monitor().ok().flatten())?;
    let at = screen.position().to_logical::<f64>(screen.scale_factor());
    let size = screen.size().to_logical::<f64>(screen.scale_factor());
    Some(LogicalPosition::new(
        at.x + (size.width - width) / 2.0,
        at.y + size.height - height - 72.0,
    ))
}

fn show(app: &AppHandle, size: (f64, f64)) -> tauri::Result<()> {
    let window = match app.get_webview_window(BAND) {
        Some(window) => window,
        None => build(app)?,
    };
    let (width, height) = size;
    let size_of = Some(LogicalSize::new(width, height));
    // GTK gives a window that cannot be resized the height it likes, which is not this one.
    window.set_min_size(None::<LogicalSize<f64>>)?;
    window.set_max_size(None::<LogicalSize<f64>>)?;
    window.set_size(LogicalSize::new(width, height))?;
    window.set_min_size(size_of)?;
    window.set_max_size(size_of)?;
    if let Some(place) = place(app, size) {
        window.set_position(place)?;
    }
    window.show()
}

fn build(app: &AppHandle) -> tauri::Result<WebviewWindow> {
    WebviewWindowBuilder::new(app, BAND, WebviewUrl::App("dictate.html".into()))
        .title("Bragnan")
        .inner_size(SMALL.0, SMALL.1)
        .decorations(false)
        .always_on_top(true)
        .visible_on_all_workspaces(true)
        .skip_taskbar(true)
        .visible(false)
        .background_color(Color(20, 23, 34, 255))
        // What is typed goes to the program that is in front.
        .focused(false)
        .focusable(false)
        .on_new_window(|_, _| NewWindowResponse::Deny)
        .on_navigation(|to| matches!(to.host_str(), Some("localhost" | "tauri.localhost")))
        .on_permission_request(|_, kind| match kind {
            PermissionKind::Microphone => PermissionResponse::Allow,
            _ => PermissionResponse::Deny,
        })
        .build()
}

#[derive(Serialize)]
pub struct Says {
    locale: &'static str,
    texts: &'static Value,
    phase: Phase,
    turn: u32,
    host: String,
    words: Option<String>,
    trouble: Option<&'static str>,
}

#[tauri::command]
pub fn dictation(app: AppHandle) -> Says {
    let now = held(now(&app));
    let url = app.state::<Desk>().store(&now.id).and_then(|s| s.load());
    Says {
        locale: crate::texts::TEXTS.locale,
        texts: &crate::texts::TEXTS.all,
        phase: now.phase,
        turn: now.turn,
        host: url.map(|s| here::name(&app, &s.url)).unwrap_or_default(),
        words: now.words.clone(),
        trouble: now.trouble,
    }
}

/// The microphone is open. False when nobody waits for it any more: the page closes it.
#[tauri::command]
pub fn dictation_began(app: AppHandle, turn: u32) -> bool {
    {
        let mut now = held(now(&app));
        if now.turn != turn || now.phase != Phase::Opens {
            return false;
        }
        now.phase = Phase::Listens;
    }
    window::tell_page(&app, BAND);
    true
}

#[tauri::command]
pub fn dictation_failed(app: AppHandle, turn: u32, code: String) {
    let code = TROUBLES
        .into_iter()
        .find(|t| *t == code)
        .unwrap_or("no_microphone");
    shows(&app, turn, None, Some(code));
}

/// The button that ends it, for whom has no hand on the keys.
#[tauri::command]
pub fn dictation_done(app: AppHandle) {
    let phase = held(now(&app)).phase;
    if matches!(phase, Phase::Opens | Phase::Listens) {
        ends(&app);
    }
}

/// Nothing is written.
#[tauri::command]
pub fn dictation_cancel(app: AppHandle) {
    rest(&app);
}

/// Opens the screen where the person chooses what writes their voice.
#[tauri::command]
pub async fn dictation_settings(app: AppHandle) {
    let id = held(now(&app)).id.clone();
    rest(&app);
    if window::open(&app, &id, Some("/account/voice")).await.is_err() {
        window::trouble(&app, "unreachable");
    }
}

/// What was said, as the page recorded it.
#[tauri::command]
pub async fn dictated(app: AppHandle, request: Request<'_>) -> Result<(), ()> {
    let turn = request
        .headers()
        .get("turn")
        .and_then(|t| t.to_str().ok()?.parse::<u32>().ok())
        .ok_or(())?;
    let InvokeBody::Raw(sound) = request.body() else {
        return Err(());
    };
    if sound.len() > MOST || !is(&app, turn, &[Phase::Writes]) {
        return Err(());
    }
    let id = held(now(&app)).id.clone();
    match written(&app, &id, sound.clone()).await {
        Ok(words) if words.is_empty() => shows(&app, turn, None, Some("nothing")),
        Ok(words) => types(&app, turn, words).await,
        Err(code) => shows(&app, turn, None, Some(code)),
    }
    Ok(())
}

async fn written(app: &AppHandle, id: &str, sound: Vec<u8>) -> Result<String, &'static str> {
    let mut client = app
        .state::<Desk>()
        .store(id)
        .and_then(Client::open)
        .map_err(|_| "unreachable")?;
    match client.give("/api/v1/voice/transcribe", "audio/wav", sound).await {
        Ok(answer) => Ok(line(answer["text"].as_str().unwrap_or_default())),
        Err(e) => Err(match e.downcast_ref::<Refused>().map(|r| r.status) {
            // Their voice settings leave it to a browser, or to a service that is not there.
            Some(409 | 503) => "no_voice",
            Some(_) => "refused",
            None => "unreachable",
        }),
    }
}

/// One line: an end of line would send a message, or start a command, before it was read.
fn line(text: &str) -> String {
    text.split(|c: char| c.is_whitespace() || c.is_control())
        .filter(|w| !w.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

async fn types(app: &AppHandle, turn: u32, words: String) {
    if typing::possible() {
        // Held, the keys of the shortcut would change what is typed.
        for _ in 0..60 {
            if !held(now(app)).down {
                break;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        if !is(app, turn, &[Phase::Writes]) || held(now(app)).down {
            return shows(app, turn, Some(words), None);
        }
        let text = words.clone();
        let done = tauri::async_runtime::spawn_blocking(move || typing::write(&text)).await;
        if matches!(done, Ok(Ok(()))) {
            if is(app, turn, &[Phase::Writes]) {
                rest(app);
            }
            return;
        }
    }
    shows(app, turn, Some(words), None);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_keys_are_held_or_pressed_twice() {
        let long = Some(Duration::from_secs(2));
        let short = Some(Duration::from_millis(120));
        assert_eq!(does(Phase::Rest, true, None), Some(Does::Begins));
        assert_eq!(does(Phase::Listens, false, short), None);
        assert_eq!(does(Phase::Listens, true, long), Some(Does::Ends));
        assert_eq!(does(Phase::Listens, false, long), Some(Does::Ends));
        // The next ones wait until what was said is written.
        assert_eq!(does(Phase::Writes, true, long), None);
        assert_eq!(does(Phase::Shows, true, long), Some(Does::Begins));
        assert_eq!(does(Phase::Rest, false, long), None);
    }

    #[test]
    fn what_is_typed_never_presses_enter() {
        assert_eq!(line(" rm -rf x\n\r\nyes\tplease\u{1b} "), "rm -rf x yes please");
        assert_eq!(line(" \n "), "");
    }

    #[test]
    fn each_trouble_has_its_text() {
        let texts: Option<Value> =
            serde_json::from_str(include_str!("../../../../packages/i18n/messages/desktop/en.json")).ok();
        for code in TROUBLES.into_iter().chain(["no_voice", "refused", "unreachable"]) {
            let said = texts
                .as_ref()
                .map(|t| t["dictation"]["troubles"][code].is_string());
            assert_eq!(said, Some(true), "{code}");
        }
    }
}
