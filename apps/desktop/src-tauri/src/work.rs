//! Bragnan working on this computer (ADR-0144): what the person allows is chosen in the app's own window, a
//! question of its own asks them, and everything stops from the icon by the clock. The page of the instance
//! reaches none of this.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use anyhow::Result;
use bragnan_computer::agents;
use bragnan_computer::answer::{Failed, Screen};
use bragnan_computer::choose::runs_anything;
use bragnan_computer::follow::{self, Computer, Person, QUESTION};
use bragnan_computer::journal;
use bragnan_computer::link::{self, Ended};
use bragnan_computer::order::{Act, Order, What, kind};
use bragnan_computer::rights::{Ask, HOLDS, Rights};
use bragnan_computer::said::{Said, on_a_line, path};
use bragnan_paired::Program;
use bragnan_paired::http::Client;
use bragnan_paired::store::Store;
use serde::Serialize;
use tauri::async_runtime::JoinHandle;
use tauri::{AppHandle, LogicalSize, Manager as _, WebviewUrl, WebviewWindowBuilder, WindowEvent};
use tauri_plugin_dialog::DialogExt as _;
use time::format_description::well_known::Rfc3339;
use tokio::sync::oneshot;
use uuid::Uuid;

use crate::desk::{Desk, held};
use crate::home::{Trouble, computer_name};
use crate::texts::{filled, text};
use crate::{band, here, notes, screen, tray, window};

pub static COMPUTER: Program = Program {
    agent: concat!("bragnan-desktop-computer/", env!("CARGO_PKG_VERSION")),
    kind: "computer",
    other_kind: "this code is for another kind of device",
    pair_first: "turn it on in the app",
    pair_again: "turn it on again in the app",
};

/// The window that asks.
pub const QUESTIONS: &str = "question";
/// It is said once that Bragnan works here, then not again until it was quiet for this long.
const QUIET: Duration = Duration::from_secs(600);
/// Lines of the journal shown in the window.
const LINES: usize = 50;
/// The window that asked takes this long to leave the screen.
const LEAVES: Duration = Duration::from_millis(400);
/// A window shows what became of it after this.
const SETTLES: Duration = Duration::from_millis(600);

/// Bragnan working for one instance.
struct Served {
    task: JoinHandle<()>,
    /// Its rights and its journal; also those of an instance that does not answer yet.
    folder: PathBuf,
    computer: Option<Arc<Computer<Here>>>,
}

struct Waiting {
    number: u64,
    question: Question,
    answer: oneshot::Sender<bool>,
}

#[derive(Default)]
pub struct Works {
    served: Mutex<HashMap<String, Served>>,
    /// Why it does not work for an instance, as the page's texts name it.
    trouble: Mutex<HashMap<String, Trouble>>,
    /// One choice at a time: what is kept is what was shown.
    choosing: Mutex<()>,
    /// A program that runs whatever it is given: the person is told before it is allowed.
    doubt: Mutex<Option<(String, PathBuf)>>,
    waiting: Mutex<Vec<Waiting>>,
    /// There is one mouse and one keyboard, for every instance.
    hands: tokio::sync::Mutex<()>,
    asked: AtomicU64,
    /// What is being done now, by instance.
    now: Mutex<HashMap<String, String>>,
    told: Mutex<Option<Instant>>,
}

fn works(app: &AppHandle) -> &Works {
    app.state::<Works>().inner()
}

/// The session of this computer for its orders, its rights and its journal: a folder of their own.
fn own(desk: &Desk, id: &str) -> Result<(Store, PathBuf)> {
    let folder = desk.store(id)?.beside("computer");
    Ok((Store::new(folder.clone(), &COMPUTER), folder))
}

// ── The person at this computer ────────────────────────────────────────────

pub struct Here {
    app: AppHandle,
    id: String,
    host: String,
    /// What a request saw last, for what it does next.
    last: Mutex<Option<(Uuid, screen::Last)>>,
}

impl Here {
    async fn seen(&self, request: Uuid) -> Result<Screen, Failed> {
        held(&self.last).take();
        let (seen, last) = screen::look().await?;
        *held(&self.last) = Some((request, last));
        Ok(seen)
    }
}

/// What an instance asks, as the window shows it.
#[derive(Debug, Clone, Serialize)]
pub struct Question {
    host: String,
    #[serde(flatten)]
    said: Said,
    /// The request has read something from outside.
    outside: bool,
    minutes: u64,
    /// The minutes a yes holds for the rest of the request.
    holds: Option<u64>,
}

impl Question {
    fn new(host: &str, order: &Order) -> Self {
        Self {
            holds: order.what.holds().then(|| HOLDS.as_secs() / 60),
            ..Self::about(host, Said::new(&order.what), order.outside)
        }
    }

    /// One thing on the way of an order that was accepted.
    fn about(host: &str, said: Said, outside: bool) -> Self {
        Self {
            host: host.to_owned(),
            said,
            outside,
            minutes: QUESTION.as_secs() / 60,
            holds: None,
        }
    }
}

/// Takes the question away, answered or not: the request was stopped, or nobody came.
struct Asks<'a> {
    app: &'a AppHandle,
    number: u64,
}

impl Drop for Asks<'_> {
    fn drop(&mut self) {
        held(&works(self.app).waiting).retain(|w| w.number != self.number);
        questions(self.app);
    }
}

impl Here {
    /// Shows a question and waits for its answer. No answer is no.
    async fn asks(&self, question: Question) -> bool {
        let works = works(&self.app);
        let (answer, said) = oneshot::channel();
        let number = works.asked.fetch_add(1, Ordering::Relaxed);
        held(&works.waiting).push(Waiting {
            number,
            question,
            answer,
        });
        let _asks = Asks {
            app: &self.app,
            number,
        };
        questions(&self.app);
        said.await.unwrap_or(false)
    }
}

impl Person for Here {
    async fn accepts(&self, order: &Order) -> bool {
        self.asks(Question::new(&self.host, order)).await
    }

    async fn allows(&self, said: Said, outside: bool) -> bool {
        self.asks(Question::about(&self.host, said, outside)).await
    }

    fn sees(&self, what: Option<&What>) {
        let works = works(&self.app);
        match what {
            Some(what) => {
                held(&works.now).insert(self.id.clone(), what.line());
                let quiet = held(&works.told)
                    .replace(Instant::now())
                    .is_none_or(|last| last.elapsed() > QUIET);
                if quiet {
                    notes::show(
                        &self.app,
                        None,
                        &text("notes.works"),
                        &filled("notes.worksBody", "host", &self.host),
                    );
                }
            }
            None => {
                held(&works.now).remove(&self.id);
            }
        }
        tray::refresh(&self.app);
        window::changed(&self.app);
    }

    async fn look(&self, request: Uuid) -> Result<Screen, Failed> {
        tokio::time::sleep(LEAVES).await;
        self.seen(request).await
    }

    async fn act(&self, request: Uuid, act: &Act) -> Result<Screen, Failed> {
        let works = works(&self.app);
        let _one = works.hands.lock().await;
        // A question is there for the person: nothing moves or types while they read it.
        if !held(&works.waiting).is_empty() {
            return Err(Failed::Changed);
        }
        let last = held(&self.last)
            .clone()
            .filter(|(of, _)| *of == request)
            .ok_or(Failed::Changed)?
            .1;
        band::shows(&self.app, &self.id, &self.host, last.place())
            .map_err(|e| Failed::System { said: e.to_string() })?;
        tokio::time::sleep(LEAVES).await;
        band::there(&self.app).await?;
        screen::act(last, act).await?;
        tokio::time::sleep(SETTLES).await;
        // It was done, whatever can be seen of it.
        Ok(self.seen(request).await.unwrap_or_default())
    }

    fn lends(&self, until: Option<Instant>) {
        match until {
            Some(_) => {
                // They answered here, or in their browser: the pointer moved for that.
                if let Some((_, last)) = held(&self.last).as_mut() {
                    last.answered();
                }
            }
            None => band::leaves_for(&self.app, &self.id),
        }
    }
}

/// As high as the question needs: a yes is given on what was seen whole.
fn room(question: &Question) -> LogicalSize<f64> {
    let height = match (&question.said.act, &question.said.text) {
        (_, Some(_)) => 660.0,
        (Some(_), None) => 580.0,
        (None, None) => 480.0,
    };
    LogicalSize::new(520.0, height)
}

/// Shows the first question, or closes the window when there is none.
fn questions(app: &AppHandle) {
    let first = held(&works(app).waiting).first().map(|w| room(&w.question));
    let shown = app.get_webview_window(QUESTIONS);
    match (first, shown) {
        (None, Some(window)) => {
            window.destroy().ok();
        }
        (Some(size), Some(window)) => {
            window.set_size(size).ok();
            window::tell_page(app, QUESTIONS);
            window.show().ok();
        }
        (Some(size), None) => {
            let Ok(window) =
                WebviewWindowBuilder::new(app, QUESTIONS, WebviewUrl::App("question.html".into()))
                    .title("Bragnan")
                    .inner_size(size.width, size.height)
                    .min_inner_size(360.0, 400.0)
                    .prevent_overflow()
                    .always_on_top(true)
                    .center()
                    .on_new_window(|_, _| tauri::webview::NewWindowResponse::Deny)
                    .build()
            else {
                // Nobody can answer what cannot be shown: it is no.
                held(&works(app).waiting).clear();
                return;
            };
            let here = app.clone();
            window.on_window_event(move |event| {
                // Closing the window is an answer.
                if matches!(event, WindowEvent::CloseRequested { .. }) {
                    held(&works(&here).waiting).clear();
                }
            });
        }
        (None, None) => {}
    }
}

#[derive(Serialize)]
pub struct Asked {
    locale: &'static str,
    texts: &'static serde_json::Value,
    number: u64,
    others: usize,
    question: Question,
}

#[tauri::command]
pub fn question(app: AppHandle) -> Option<Asked> {
    let waiting = held(&works(&app).waiting);
    waiting.first().map(|w| Asked {
        locale: crate::texts::TEXTS.locale,
        texts: &crate::texts::TEXTS.all,
        number: w.number,
        others: waiting.len() - 1,
        question: w.question.clone(),
    })
}

/// The answer to the question that was on the screen, and to no other.
#[tauri::command]
pub fn answer(app: AppHandle, number: u64, yes: bool) {
    let mut waiting = held(&works(&app).waiting);
    if let Some(at) = waiting.iter().position(|w| w.number == number) {
        waiting.remove(at).answer.send(yes).ok();
    }
}

// ── The connection ─────────────────────────────────────────────────────────

/// Follows the orders of an instance, when this computer was turned on for it.
pub fn start(app: &AppHandle, id: &str) {
    let desk = app.state::<Desk>();
    let Ok((store, folder)) = own(&desk, id) else {
        return;
    };
    let mut served = held(&works(app).served);
    if store.load().is_err() || served.contains_key(id) {
        return;
    }
    let task = tauri::async_runtime::spawn(serve(app.clone(), id.to_owned(), store, folder.clone()));
    let computer = None;
    served.insert(
        id.to_owned(),
        Served {
            task,
            folder,
            computer,
        },
    );
}

async fn serve(app: AppHandle, id: String, store: Store, folder: PathBuf) {
    // One light question, less and less often, with nothing started and nothing left behind: it needs no end
    // (ADR-0127), and an instance that does not answer now may answer later.
    let mut pause = Duration::from_secs(2);
    let trouble = loop {
        let Ok(session) = store.load() else { break None };
        match link::known(&store).await {
            Ok(known) => {
                let here = Here {
                    app: app.clone(),
                    id: id.clone(),
                    host: here::name(&app, &session.url),
                    last: Mutex::default(),
                };
                let computer = match Computer::open(&folder, known, here) {
                    Ok(computer) => Arc::new(computer),
                    Err(_) if follow::never_as_administrator().is_err() => break Some("administrator"),
                    Err(_) => break Some("unknown"),
                };
                if let Some(served) = held(&works(&app).served).get_mut(&id) {
                    served.computer = Some(computer.clone());
                }
                tray::refresh(&app);
                window::changed(&app);
                match link::serve(&store, computer, env!("CARGO_PKG_VERSION")).await {
                    Ended::Closed(_) => {
                        store.forget().ok();
                        notes::show(
                            &app,
                            None,
                            &text("notes.workClosed"),
                            &filled("notes.workClosedBody", "host", &here::name(&app, &session.url)),
                        );
                        break None;
                    }
                    Ended::Busy => break Some("busy"),
                    Ended::Other(_) => {}
                }
            }
            // The server that answers is not the one this computer was connected to.
            Err(e) if crate::home::code_of(&e) == "impostor" => break Some("impostor"),
            Err(_) => {}
        }
        tokio::time::sleep(pause).await;
        pause = (pause * 2).min(Duration::from_secs(300));
    };
    let works = works(&app);
    if let Some(code) = trouble {
        held(&works.trouble).insert(id.clone(), code);
    }
    held(&works.now).remove(&id);
    held(&works.served).remove(&id);
    tray::refresh(&app);
    window::changed(&app);
}

/// Ends what is done for an instance, now.
pub fn end(app: &AppHandle, id: &str) {
    let works = works(app);
    if let Some(served) = held(&works.served).remove(id) {
        if let Some(computer) = served.computer {
            computer.close();
        }
        served.task.abort();
    }
    held(&works.now).remove(id);
    held(&works.trouble).remove(id);
}

/// What the icon by the clock says: whether Bragnan may work here, and what it does now.
pub struct State {
    pub paused: bool,
    pub now: Option<&'static str>,
}

pub fn state(app: &AppHandle) -> Option<State> {
    let works = works(app);
    let served = held(&works.served);
    if served.is_empty() {
        return None;
    }
    let paused = |s: &Served| {
        s.computer
            .as_ref()
            .map_or_else(|| follow::paused(&s.folder), |c| c.paused())
    };
    Some(State {
        paused: served.values().all(paused),
        now: held(&works.now).values().next().map(|line| kind(line).0),
    })
}

/// Stops everything Bragnan does on this computer, for every instance: also one that does not answer yet, whose
/// orders would come later.
pub fn stop(app: &AppHandle) {
    each(app, Computer::stop, follow::pause);
}

pub fn start_again(app: &AppHandle) {
    each(app, Computer::start_again, follow::unpause);
}

/// Takes the mouse and the keyboard back: more is asked again, and all the rest goes on.
pub fn take_back(app: &AppHandle) {
    let all: Vec<_> = held(&works(app).served)
        .values()
        .filter_map(|s| s.computer.clone())
        .collect();
    for computer in all {
        computer.take_back();
    }
    band::leaves(app);
}

fn each(app: &AppHandle, there: impl Fn(&Computer<Here>) -> Result<()>, away: impl Fn(&Path) -> Result<()>) {
    let all: Vec<_> = held(&works(app).served)
        .values()
        .map(|s| (s.computer.clone(), s.folder.clone()))
        .collect();
    // Every one of them, whatever became of the one before.
    let failed: Vec<_> = all
        .iter()
        .map(|(computer, folder)| match computer {
            Some(computer) => there(computer),
            None => away(folder),
        })
        .filter(Result::is_err)
        .collect();
    tray::refresh(app);
    window::changed(app);
    if !failed.is_empty() {
        window::trouble(app, "unknown");
    }
}

// ── The app's own page ─────────────────────────────────────────────────────

#[derive(Serialize)]
pub struct Look {
    host: String,
    on: bool,
    /// The instance answers this computer.
    connected: bool,
    paused: bool,
    trouble: Option<Trouble>,
    /// The program that runs whatever it is given, until the person decides.
    doubt: Option<String>,
    folders: Vec<Folder>,
    programs: Vec<Allowed>,
    /// The coding agents that are on this computer, allowed or not.
    agents: Vec<Agent>,
    /// The names of all those Bragnan can give work to.
    known: String,
    screen: Option<Ask>,
    /// What is particular to this system, as a text of the page.
    screen_note: Option<&'static str>,
    screen_minutes: u64,
    hands: Option<Ask>,
    hands_note: Option<&'static str>,
    /// The rights cannot be read: nothing is allowed.
    broken: bool,
    lines: Vec<Line>,
    /// The journal was changed by something else than Bragnan.
    changed: bool,
    /// Older lines that were let go.
    gone: u64,
}

#[derive(Serialize)]
struct Folder {
    path: String,
    /// As it is shown.
    name: String,
    write: bool,
    ask: Ask,
}

#[derive(Serialize)]
struct Allowed {
    path: String,
    name: String,
    ask: Ask,
}

#[derive(Serialize)]
struct Agent {
    id: &'static str,
    name: &'static str,
    /// Who is asked; none while it is not allowed.
    ask: Option<Ask>,
    /// It starts commands without a question for each one.
    commands: bool,
}

/// Those that are allowed, and those that are found here.
fn coding_agents(rights: &Rights) -> Vec<Agent> {
    let found = agents::found();
    agents::KNOWN
        .iter()
        .filter_map(|known| {
            let allowed = rights.agent(known.id);
            (allowed.is_some() || found.iter().any(|(a, _)| a.id == known.id)).then(|| Agent {
                id: known.id,
                name: known.name,
                ask: allowed.map(|a| a.ask),
                commands: allowed.is_some_and(|a| a.commands),
            })
        })
        .collect()
}

#[derive(Serialize)]
struct Line {
    at: String,
    kind: &'static str,
    about: String,
    outcome: &'static str,
}

/// A text of the page for each way an order ends (`Outcome::word`).
fn outcome(word: &str) -> &'static str {
    match word {
        "done" => "done",
        "begins" => "begins",
        "allowed" => "allowed",
        "stopped in the app" => "stopped",
        w if w == format!("failed: {}", Failed::Stopped) => "stopped",
        w if w.starts_with("failed") => "failed",
        _ => "refused",
    }
}

fn screen_note() -> Option<&'static str> {
    if !screen::POSSIBLE {
        Some("screenMac")
    } else if cfg!(target_os = "linux") && std::env::var_os("WAYLAND_DISPLAY").is_some() {
        Some("screenWayland")
    } else {
        None
    }
}

fn hands_note(rights: &Rights) -> Option<&'static str> {
    if !screen::POSSIBLE {
        Some("handsMac")
    } else if rights.screen.is_none() {
        Some("handsFirst")
    } else if cfg!(target_os = "linux") && std::env::var_os("WAYLAND_DISPLAY").is_some() {
        Some("handsWayland")
    } else {
        None
    }
}

#[tauri::command]
pub fn work(app: AppHandle, id: String) -> Result<Look, Trouble> {
    let desk = app.state::<Desk>();
    let session = desk.store(&id).and_then(|s| s.load()).map_err(|_| "unknown")?;
    let (store, folder) = own(&desk, &id).map_err(|_| "unknown")?;
    let works = works(&app);
    let computer = held(&works.served).get(&id).and_then(|s| s.computer.clone());
    let rights = computer.map_or_else(|| Rights::load(&folder), |c| c.rights());
    let broken = rights.is_err();
    let rights = rights.unwrap_or_default();
    let journal = journal::read(&folder).ok();
    let changed = journal.as_ref().is_none_or(|j| j.broken.is_some());
    let gone = journal.as_ref().map_or(0, |j| j.gone);
    Ok(Look {
        host: here::name(&app, &session.url),
        on: store.load().is_ok(),
        connected: held(&works.served).get(&id).is_some_and(|s| s.computer.is_some()),
        paused: follow::paused(&folder),
        trouble: held(&works.trouble).get(&id).copied(),
        doubt: held(&works.doubt)
            .as_ref()
            .filter(|(of, _)| *of == id)
            .map(|(_, program)| path(program)),
        folders: rights
            .folders
            .iter()
            .map(|f| Folder {
                path: f.path.display().to_string(),
                name: path(&f.path),
                write: f.write,
                ask: f.ask,
            })
            .collect(),
        programs: rights
            .programs
            .iter()
            .map(|p| Allowed {
                path: p.path.display().to_string(),
                name: path(&p.path),
                ask: p.ask,
            })
            .collect(),
        agents: coding_agents(&rights),
        known: agents::KNOWN
            .iter()
            .map(|a| a.name)
            .collect::<Vec<_>>()
            .join(", "),
        screen: rights.screen,
        screen_note: screen_note(),
        screen_minutes: HOLDS.as_secs() / 60,
        hands: rights.asks_for_hands(),
        hands_note: hands_note(&rights),
        broken,
        lines: journal
            .into_iter()
            .flat_map(|j| j.lines.into_iter().rev().take(LINES))
            .map(|l| {
                let (kind, about) = kind(&l.what);
                Line {
                    at: l.at.format(&Rfc3339).unwrap_or_default(),
                    kind,
                    about: on_a_line(about),
                    outcome: outcome(&l.outcome),
                }
            })
            .collect(),
        changed,
        gone,
    })
}

/// Lets an instance work on this computer. Nothing is allowed until something is chosen.
#[tauri::command]
pub async fn work_on(app: AppHandle, id: String) -> Result<(), Trouble> {
    follow::never_as_administrator().map_err(|_| "administrator")?;
    let connected = async {
        let desk = app.state::<Desk>();
        let (store, _) = own(&desk, &id)?;
        let mut person = Client::open(desk.store(&id)?)?;
        link::connect(&mut person, &store, &computer_name()).await
    }
    .await;
    connected.map_err(|e| crate::home::code_of(&e))?;
    held(&works(&app).trouble).remove(&id);
    *held(&app.state::<Desk>().fresh) = None;
    start(&app, &id);
    window::changed(&app);
    Ok(())
}

/// Turns it off: what is going on stops, and what was allowed is kept for another time.
#[tauri::command]
pub async fn work_off(app: AppHandle, id: String) -> Result<(), Trouble> {
    end(&app, &id);
    let (store, _) = own(&app.state::<Desk>(), &id).map_err(|_| "unknown")?;
    let told = link::disconnect(&store).await;
    // Forgotten here whatever the instance says.
    store.forget().map_err(|_| "unknown")?;
    tray::refresh(&app);
    window::changed(&app);
    told.map_err(|_| "left_there")
}

/// This computer was connected again: the session for its orders ended with the one it had. What was allowed is kept
/// for when it is turned on again.
pub fn renewed(app: &AppHandle, id: &str) {
    end(app, id);
    if let Ok((store, _)) = own(&app.state::<Desk>(), id) {
        store.forget().ok();
    }
}

/// Opens the page of what is allowed here, from the menu of the icon. With several instances, their list: each has
/// its button.
pub fn choose(app: &AppHandle) {
    let desk = app.state::<Desk>();
    if let [only] = desk.sessions().as_slice() {
        *held(&desk.rights_of) = Some(only.instance_id.clone());
    }
    window::home(app).ok();
}

fn change(app: &AppHandle, id: &str, change: impl FnOnce(&mut Rights) -> Result<()>) -> Result<(), Trouble> {
    let works = works(app);
    let _one = held(&works.choosing);
    let (_, folder) = own(&app.state::<Desk>(), id).map_err(|_| "unknown")?;
    let computer = held(&works.served).get(id).and_then(|s| s.computer.clone());
    let now = computer
        .as_ref()
        .map_or_else(|| Rights::load(&folder), |c| c.rights());
    let mut rights = now.map_err(|_| "rights")?;
    change(&mut rights).map_err(|_| "not_allowed")?;
    let kept = computer.map_or_else(|| rights.save(&folder), |c| c.choose(&rights));
    kept.map_err(|_| "unknown")?;
    window::changed(app);
    Ok(())
}

/// The system's own window chooses the folder: the page never names one.
#[tauri::command]
pub async fn work_folder(app: AppHandle, id: String) -> Result<(), Trouble> {
    let mut dialog = app.dialog().file().set_title(text("work.addFolder"));
    if let Some(window) = app.get_webview_window(window::HOME) {
        dialog = dialog.set_parent(&window);
    }
    let Some(folder) = dialog.blocking_pick_folder().and_then(|f| f.into_path().ok()) else {
        return Ok(());
    };
    change(&app, &id, |rights| rights.allow_folder(&folder, false, Ask::Here))
}

#[tauri::command]
pub async fn work_program(app: AppHandle, id: String) -> Result<(), Trouble> {
    let mut dialog = app.dialog().file().set_title(text("work.addProgram"));
    if cfg!(target_os = "linux") {
        dialog = dialog.set_directory("/usr/bin");
    }
    if let Some(window) = app.get_webview_window(window::HOME) {
        dialog = dialog.set_parent(&window);
    }
    let Some(program) = dialog.blocking_pick_file().and_then(|f| f.into_path().ok()) else {
        return Ok(());
    };
    if runs_anything(&program) {
        *held(&works(&app).doubt) = Some((id, program));
        window::changed(&app);
        return Ok(());
    }
    change(&app, &id, |rights| rights.allow_program(&program, Ask::Here))
}

/// The answer about a program that runs whatever it is given.
#[tauri::command]
pub fn work_sure(app: AppHandle, id: String, yes: bool) -> Result<(), Trouble> {
    let doubt = held(&works(&app).doubt).take().filter(|(of, _)| *of == id);
    window::changed(&app);
    match doubt {
        Some((_, program)) if yes => change(&app, &id, |rights| rights.allow_program(&program, Ask::Here)),
        _ => Ok(()),
    }
}

/// Changes what was chosen for a folder or a program that is allowed already.
#[tauri::command]
pub fn work_change(app: AppHandle, id: String, path: String, write: bool, ask: Ask) -> Result<(), Trouble> {
    change(&app, &id, |rights| {
        let path = PathBuf::from(path);
        if let Some(f) = rights.folders.iter_mut().find(|f| f.path == path) {
            (f.write, f.ask) = (write, ask);
        } else if let Some(p) = rights.programs.iter_mut().find(|p| p.path == path) {
            p.ask = ask;
        }
        Ok(())
    })
}

#[tauri::command]
pub fn work_remove(app: AppHandle, id: String, path: String) -> Result<(), Trouble> {
    change(&app, &id, |rights| {
        rights.take_back(Path::new(&path));
        Ok(())
    })
}

/// Whether the screen may be seen, and who is asked.
#[tauri::command]
pub fn work_screen(app: AppHandle, id: String, ask: Option<Ask>) -> Result<(), Trouble> {
    if ask.is_some() && !screen::POSSIBLE {
        return Err("not_allowed");
    }
    change(&app, &id, |rights| {
        rights.screen = ask;
        if ask.is_none() {
            // Allowed again, the eyes would bring the hands back with them.
            rights.hands = None;
        }
        Ok(())
    })
}

/// Whether the mouse and the keyboard may be used on what the screen shows, and who is asked: somebody always is.
#[tauri::command]
pub fn work_hands(app: AppHandle, id: String, ask: Option<Ask>) -> Result<(), Trouble> {
    if ask == Some(Ask::Never) || (ask.is_some() && !screen::POSSIBLE) {
        return Err("not_allowed");
    }
    change(&app, &id, |rights| {
        rights.hands = ask.filter(|_| rights.screen.is_some());
        Ok(())
    })
}

/// Whether a coding agent of this computer may be given work, and who is asked. Its program is the one that is found:
/// the page never names one.
#[tauri::command]
pub fn work_agent(
    app: AppHandle,
    id: String,
    agent: String,
    ask: Option<Ask>,
    commands: bool,
) -> Result<(), Trouble> {
    change(&app, &id, |rights| {
        let Some(ask) = ask else {
            rights.take_agent_back(&agent);
            return Ok(());
        };
        let path = rights.agent(&agent).map(|a| a.path.clone());
        rights.allow_agent(&agent, path.as_deref(), commands, ask)
    })
}

#[tauri::command]
pub fn work_pause(app: AppHandle, on: bool) {
    if on { stop(&app) } else { start_again(&app) }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use bragnan_computer::answer::Outcome;
    use bragnan_computer::order::PROTOCOL;
    use time::OffsetDateTime;

    use super::*;

    fn order(what: What) -> Order {
        Order {
            protocol: PROTOCOL.to_owned(),
            computer: "0195a5a0-0000-7000-8000-000000000001".parse().unwrap(),
            number: 1,
            ends: OffsetDateTime::now_utc(),
            approved: false,
            request: "0195a5a0-0000-7000-8000-000000000002".parse().unwrap(),
            outside: true,
            what,
        }
    }

    #[test]
    fn the_window_is_given_the_question_in_one_piece() {
        let asked = Question::new(
            "bragnan.example",
            &order(What::Run {
                program: "/usr/bin/git".into(),
                args: vec!["a\nb".into()],
                folder: "/home/ada".into(),
            }),
        );
        let given = serde_json::to_value(&asked).unwrap();
        assert_eq!(given["kind"], "run");
        assert_eq!(given["args"][0], "a\u{fffd}b");
        assert_eq!(
            (&given["host"], &given["outside"]),
            (&"bragnan.example".into(), &true.into())
        );
    }

    #[test]
    fn what_is_asked_and_how_it_ended_have_their_texts() {
        let texts: serde_json::Value =
            serde_json::from_str(include_str!("../../../../packages/i18n/messages/desktop/en.json")).unwrap();
        for kind in [
            "list",
            "find",
            "read",
            "write",
            "replace",
            "make_folder",
            "move",
            "delete",
            "run",
            "look",
            "act",
            "code",
        ] {
            assert!(texts["work"]["did"]["put_back"].is_string());
            assert!(texts["ask"][kind].is_string(), "{kind}");
            assert!(texts["work"]["did"][kind].is_string(), "{kind}");
        }
        assert!(texts["work"]["did"]["step"].is_string());
        for kind in [
            "code_settings",
            "step_run",
            "step_change",
            "step_read",
            "step_fetch",
            "step_other",
        ] {
            assert!(texts["ask"][kind].is_string(), "{kind}");
        }
        for act in ["press", "fill", "click", "type", "keys", "scroll"] {
            assert!(texts["ask"]["first"][act].is_string(), "{act}");
        }
        for word in [
            "done",
            "begins",
            "failed: x",
            "refused: paused",
            "refused here",
            "stopped in the app",
            "allowed",
        ] {
            assert!(texts["work"]["outcomes"][outcome(word)].is_string(), "{word}");
        }
        let stopped = Outcome::Failed { why: Failed::Stopped };
        assert_eq!(
            outcome(&stopped.word()),
            "stopped",
            "by its person: nothing went wrong"
        );
        for code in [
            "administrator",
            "busy",
            "impostor",
            "rights",
            "not_allowed",
            "left_there",
        ] {
            assert!(texts["errors"][code].is_string(), "{code}");
        }
    }
}
