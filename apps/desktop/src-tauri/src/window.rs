//! The windows. The one of an instance shows the instance itself and nothing of the computer is in its reach
//! (ADR-0143): it is in no capability, stays on its origin, and only this side ever speaks first.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use anyhow::{Context as _, Result};
use bragnan_paired::http::Client;
use tauri::webview::{
    Cookie, DownloadEvent, NewWindowResponse, PageLoadEvent, PermissionKind, PermissionResponse,
};
use tauri::{
    AppHandle, Emitter as _, Manager as _, Url, WebviewUrl, WebviewWindow, WebviewWindowBuilder, WindowEvent,
};

use crate::desk::{Desk, held, host};
use crate::texts::{TEXTS, text};
use crate::{here, notes, phrase};

pub const HOME: &str = "home";
/// The app's own page, shown until the window has its session.
const WAITING: &str = "waiting.html";
/// A window that finds itself signed out asks for a session again, no more than once in this time.
const AGAIN: Duration = Duration::from_secs(60);

fn label(id: &str) -> String {
    format!("instance-{id}")
}

pub fn of_instance(app: &AppHandle, id: &str) -> Option<WebviewWindow> {
    app.get_webview_window(&label(id))
}

fn show(window: &WebviewWindow) -> Result<()> {
    aside(window, false);
    window.unminimize().ok();
    window.show()?;
    window.set_focus()?;
    Ok(())
}

/// WebKit opens the microphone only for a page that is on a screen. That of a hidden window is put on one that nobody
/// sees for that moment, then back in its place: open, the microphone stays open.
#[cfg(target_os = "linux")]
pub fn aside(window: &WebviewWindow, yes: bool) {
    use std::cell::RefCell;
    use std::collections::HashMap;

    use gtk::prelude::*;

    thread_local! {
        /// For each window, the screen that nobody sees and the place of its page.
        static ASIDE: RefCell<HashMap<String, (gtk::OffscreenWindow, gtk::Box)>> = RefCell::default();
    }
    let (label, seen) = (window.label().to_owned(), window.is_visible().unwrap_or(true));
    let moved = move |view: tauri::webview::PlatformWebview| {
        let page = view.inner();
        ASIDE.with_borrow_mut(|all| match (yes && !seen, all.remove(&label)) {
            (true, None) => {
                let Some(place) = page.parent().and_then(|p| p.downcast::<gtk::Box>().ok()) else {
                    return;
                };
                let screen = gtk::OffscreenWindow::new();
                screen.set_default_size(page.allocated_width().max(360), page.allocated_height().max(480));
                place.remove(&page);
                screen.add(&page);
                screen.show_all();
                all.insert(label, (screen, place));
            }
            (false, Some((screen, place))) => {
                screen.remove(&page);
                screen.close();
                place.pack_start(&page, true, true, 0);
                page.show();
            }
            (_, kept) => drop(kept.map(|k| all.insert(label, k))),
        });
    };
    window.with_webview(moved).ok();
}

/// Windows opens it for a hidden page too. On macOS, it opens when the window is shown.
#[cfg(not(target_os = "linux"))]
pub fn aside(_: &WebviewWindow, _: bool) {}

/// The app's own window: connections and options.
pub fn home(app: &AppHandle) -> Result<()> {
    if let Some(window) = app.get_webview_window(HOME) {
        changed(app);
        return show(&window);
    }
    WebviewWindowBuilder::new(app, HOME, WebviewUrl::App("index.html".into()))
        .title("Bragnan")
        .inner_size(520.0, 720.0)
        .min_inner_size(360.0, 480.0)
        .on_new_window(|_, _| NewWindowResponse::Deny)
        .build()?;
    Ok(())
}

/// The app's own page reads everything again.
pub fn changed(app: &AppHandle) {
    tell_page(app, HOME);
}

pub fn tell_page(app: &AppHandle, label: &str) {
    app.emit_to(label, "changed", ()).ok();
}

/// Shows what went wrong in the app's own window.
pub fn trouble(app: &AppHandle, code: &'static str) {
    *held(&app.state::<Desk>().trouble) = Some(code);
    home(app).ok();
    changed(app);
}

/// Whether the window of an instance may go there by itself.
fn stays(base: &Url, to: &Url) -> bool {
    match to.scheme() {
        "blob" => Url::parse(to.path()).is_ok_and(|inner| inner.origin() == base.origin()),
        "about" => matches!(to.path(), "blank" | "srcdoc"),
        _ => to.origin() == base.origin(),
    }
}

/// Anything else opens where the person reads the web. Never a program of the computer: only these kinds
/// of links.
fn elsewhere(to: &Url) {
    if matches!(to.scheme(), "https" | "http" | "mailto" | "tel") {
        open::that_detached(to.as_str()).ok();
    }
}

/// `path` on the instance, or its first page: never another address, whoever wrote it.
fn address(base: &Url, path: Option<&str>) -> Url {
    path.and_then(|p| base.join(p).ok())
        .filter(|to| to.origin() == base.origin())
        .unwrap_or_else(|| base.clone())
}

/// A cookie of the instance, as the window's engine wants it: with the name of its server.
fn cookie(header: &str, base: &Url) -> Option<Cookie<'static>> {
    let mut read = Cookie::parse(header.to_owned()).ok()?;
    read.set_domain(base.host_str()?.to_owned());
    // The Bragnan of this computer is opened without encryption (`pair::address` allows that for this computer
    // alone), also once it has an address of its own on the internet: it then keeps its cookies for encrypted
    // pages, and WebKit would not give them back to it here.
    if base.scheme() == "http" {
        read.set_secure(false);
    }
    Some(read)
}

/// The session of the window: what the instance would have given to a browser that signs in.
async fn session(desk: &Desk, id: &str, base: &Url) -> Result<Vec<Cookie<'static>>, Failed> {
    let mut client = Client::open(desk.store(id)?)?;
    let answer = client
        .send(reqwest::Method::POST, "/api/v1/auth/window", None)
        .await;
    match answer {
        Ok(answer) => Ok(answer
            .headers()
            .get_all(reqwest::header::SET_COOKIE)
            .iter()
            .filter_map(|h| cookie(h.to_str().ok()?, base))
            .collect()),
        Err(_) if client.gone() => Err(Failed::Gone),
        Err(e) => Err(Failed::Other(e)),
    }
}

#[derive(Debug)]
enum Failed {
    /// The instance closed the session of this computer.
    Gone,
    Other(anyhow::Error),
}

impl From<anyhow::Error> for Failed {
    fn from(e: anyhow::Error) -> Self {
        Self::Other(e)
    }
}

/// Why the waiting page stays: it can ask nothing of this side, so that it is told.
fn waiting_words() -> String {
    let words = serde_json::Value::from(text("here.starting"));
    let locale = serde_json::Value::from(TEXTS.locale);
    let dir = if TEXTS.locale == "ar" { "rtl" } else { "ltr" };
    format!(
        "document.documentElement.lang = {locale}; document.documentElement.dir = '{dir}'; \
         document.querySelector('[role=status]').textContent = {words};"
    )
}

/// Gives the window its session, then sends it to `path`.
async fn enter(
    app: &AppHandle,
    id: &str,
    window: &WebviewWindow,
    base: &Url,
    path: Option<&str>,
) -> Result<()> {
    let desk = app.state::<Desk>();
    let there = || of_instance(app, id).is_some();
    here::awaited(app, base, there).await;
    if !there() {
        // Closed while it was starting: nothing went wrong.
        return Ok(());
    }
    held(&desk.entered).insert(id.to_owned(), Instant::now());
    match session(&desk, id, base).await {
        Ok(cookies) => {
            for cookie in cookies {
                window.set_cookie(cookie)?;
            }
            window.navigate(address(base, path))?;
            Ok(())
        }
        Err(Failed::Gone) => {
            signed_out(app, id);
            Ok(())
        }
        Err(Failed::Other(e)) => Err(e),
    }
}

/// Opens an instance, at `path` when there is one.
pub async fn open(app: &AppHandle, id: &str, path: Option<&str>) -> Result<()> {
    let desk = app.state::<Desk>();
    let base = Url::parse(&desk.store(id)?.load()?.url).context("not an address")?;
    *held(&desk.fresh) = None;
    desk.change(|o| o.last = Some(id.to_owned())).ok();
    here::wanted(app, &base);
    if let Some(window) = of_instance(app, id) {
        if let Some(path) = path {
            tell(&window, &serde_json::json!({ "open": path }));
        }
        return show(&window);
    }
    let window = build(app, id, &base, true)?;
    if let Err(e) = enter(app, id, &window, &base, path).await {
        window.destroy().ok();
        // The app's own window says that it is off, and puts it on: no address nor connection to check.
        return if here::off(app, &base) { home(app) } else { Err(e) };
    }
    if let Some(home) = app.get_webview_window(HOME) {
        home.close().ok();
    }
    Ok(())
}

/// Opens an instance with words in its message box, not sent, for the person to ask about them (ADR-0206).
pub async fn about(app: &AppHandle, id: &str, text: String) -> Result<()> {
    let desk = app.state::<Desk>();
    let there = of_instance(app, id).is_some();
    *held(&desk.about) = Some((id.to_owned(), text));
    open(app, id, None).await?;
    if there && let Some(window) = of_instance(app, id) {
        tell_about(&window, id);
    }
    Ok(())
}

/// The page takes the words when it is ready: they also wait for it under a name of their own.
fn tell_about(window: &WebviewWindow, id: &str) {
    let words = held(&window.app_handle().state::<Desk>().about).take_if(|(whose, _)| whose == id);
    if let Some((_, words)) = words {
        let words = serde_json::Value::from(words);
        window.eval(format!("window.bragnanAbout = {words}")).ok();
        tell(window, &serde_json::json!({ "about": true }));
    }
}

/// Opens it without showing it: its page listens for the person's phrase.
pub async fn hidden(app: &AppHandle, id: &str) -> Result<()> {
    let base = Url::parse(&app.state::<Desk>().store(id)?.load()?.url).context("not an address")?;
    let window = build(app, id, &base, false)?;
    if let Err(e) = enter(app, id, &window, &base, None).await {
        // The person may have asked for it meanwhile: then they see what is wrong.
        if !window.is_visible().unwrap_or(false) {
            window.destroy().ok();
        }
        return Err(e);
    }
    Ok(())
}

pub fn front(app: &AppHandle, id: &str) {
    if let Some(window) = of_instance(app, id) {
        show(&window).ok();
    }
}

fn build(app: &AppHandle, id: &str, base: &Url, shown: bool) -> Result<WebviewWindow> {
    let (secret, _) = bragnan_paired::pair::secret()?;
    let (word, whose) = (secret.clone(), id.to_owned());
    let (here, links) = (base.clone(), app.clone());
    let builder = WebviewWindowBuilder::new(app, label(id), WebviewUrl::App(WAITING.into()))
        .title(format!("Bragnan, {}", host(base.as_str())))
        .inner_size(1200.0, 820.0)
        .min_inner_size(360.0, 480.0)
        .visible(shown)
        .initialization_script(phrase::script(&secret))
        .data_directory(app.state::<Desk>().window_data(id)?)
        .on_navigation(move |to| {
            // The app's own page comes first, before the window has a session.
            let first = matches!(to.host_str(), Some("localhost" | "tauri.localhost"))
                && to.path().trim_start_matches('/') == WAITING;
            if first || stays(&here, to) {
                return true;
            }
            if let Some(said) = phrase::read(to, &word) {
                phrase::said(&links, &whose, said);
                return false;
            }
            elsewhere(to);
            false
        })
        .on_new_window(|to, _| {
            elsewhere(&to);
            NewWindowResponse::Deny
        })
        .on_permission_request(|_, kind| match kind {
            // The page asks for the microphone when the person presses its button.
            PermissionKind::Microphone => PermissionResponse::Allow,
            _ => PermissionResponse::Default,
        })
        .on_download(|webview, event| {
            match event {
                DownloadEvent::Requested { destination, .. } => {
                    // A desktop that names no folder for downloads: never where the app was started from.
                    let folder = webview
                        .path()
                        .download_dir()
                        .or_else(|_| webview.path().home_dir().map(|home| home.join("Downloads")));
                    if let Ok(folder) = folder {
                        std::fs::create_dir_all(&folder).ok();
                        *destination = free(&folder, destination);
                    }
                }
                DownloadEvent::Finished { path, success, .. } => {
                    let title = text(if success { "notes.saved" } else { "notes.notSaved" });
                    let name = path.and_then(|p| Some(p.file_name()?.to_string_lossy().into_owned()));
                    notes::show(
                        webview.app_handle(),
                        None,
                        &title,
                        name.as_deref().unwrap_or_default(),
                    );
                }
                _ => {}
            }
            true
        })
        .on_page_load({
            let (id, base) = (id.to_owned(), base.clone());
            move |window, page| {
                if page.event() == PageLoadEvent::Finished && page.url().path() == "/login" {
                    again(&window, &id, &base, page.url());
                } else if page.event() == PageLoadEvent::Finished && page.url().origin() == base.origin() {
                    tell_about(&window, &id);
                } else if page.event() == PageLoadEvent::Finished
                    && page.url().path().trim_start_matches('/') == WAITING
                    && here::starting(window.app_handle(), &base)
                {
                    window.eval(waiting_words()).ok();
                }
            }
        });
    // macOS keeps what a window stores under a name, not in a folder.
    #[cfg(target_os = "macos")]
    let builder = builder
        .profile_identifier(name_of_store(id))
        // Hidden, it may be listening.
        .background_throttling(tauri::utils::config::BackgroundThrottlingPolicy::Disabled);
    let window = builder.build()?;
    let (app, seen) = (app.clone(), window.clone());
    window.on_window_event(move |event| {
        if let WindowEvent::CloseRequested { api, .. } = event
            && app.state::<Desk>().keeps()
        {
            api.prevent_close();
            seen.hide().ok();
            notes::stays(&app);
        }
    });
    Ok(window)
}

/// The web session ended before the one of the computer: another is asked for, and the page comes back.
fn again(window: &WebviewWindow, id: &str, base: &Url, at: &Url) {
    let app = window.app_handle().clone();
    if held(&app.state::<Desk>().entered)
        .get(id)
        .is_some_and(|last| last.elapsed() < AGAIN)
    {
        return;
    }
    let asked = at
        .query_pairs()
        .find(|(k, _)| k == "next")
        .map(|(_, v)| v.into_owned());
    let (window, id, base) = (window.clone(), id.to_owned(), base.clone());
    tauri::async_runtime::spawn(async move {
        // When it does not work, the page shows its own sign-in.
        enter(&app, &id, &window, &base, asked.as_deref()).await.ok();
    });
}

/// A place for a file that does not replace another.
fn free(folder: &Path, wanted: &Path) -> PathBuf {
    let name = wanted
        .file_name()
        .map(PathBuf::from)
        .unwrap_or_else(|| "bragnan".into());
    let stem = name
        .file_stem()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned();
    let end = name
        .extension()
        .map(|e| format!(".{}", e.to_string_lossy()))
        .unwrap_or_default();
    (0..1000)
        .map(|n| match n {
            0 => folder.join(&name),
            n => folder.join(format!("{stem} ({n}){end}")),
        })
        .find(|p| !p.exists())
        .unwrap_or_else(|| folder.join(&name))
}

/// The instance closed the session of this computer: nothing of it stays here.
pub fn signed_out(app: &AppHandle, id: &str) {
    let desk = app.state::<Desk>();
    let url = desk.store(id).and_then(|s| s.load()).map(|s| s.url).ok();
    let name = url.as_deref().map(host).unwrap_or_default();
    *held(&desk.closed) = url;
    leave(app, id);
    notes::signed_out(app, &name);
    trouble(app, "signed_out");
}

/// Closes the window of an instance and forgets it.
pub fn leave(app: &AppHandle, id: &str) {
    crate::work::end(app, id);
    if let Some(window) = of_instance(app, id) {
        window.clear_all_browsing_data().ok();
        window.destroy().ok();
    }
    app.state::<Desk>().forget(id).ok();
    crate::tray::refresh(app);
    changed(app);
}

/// Says something to the page. It is written as JSON, which is also JavaScript: nothing in it runs.
pub fn tell(window: &WebviewWindow, what: &serde_json::Value) {
    window
        .eval(format!(
            "window.dispatchEvent(new CustomEvent('bragnan:desktop', {{ detail: {what} }}))"
        ))
        .ok();
}

#[cfg(target_os = "macos")]
fn name_of_store(id: &str) -> [u8; 16] {
    let digits: Vec<u8> = id
        .bytes()
        .filter_map(|b| (b as char).to_digit(16))
        .map(|d| d as u8)
        .collect();
    std::array::from_fn(|i| digits.get(2 * i).unwrap_or(&0) << 4 | digits.get(2 * i + 1).unwrap_or(&0))
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    fn url(text: &str) -> Url {
        Url::parse(text).unwrap()
    }

    /// It reaches every window, and the page of an instance does not start with it.
    #[test]
    fn the_page_of_an_instance_is_not_frozen() {
        assert!(!include_str!("../tauri.conf.json").contains("freezePrototype"));
    }

    #[test]
    fn a_window_stays_on_its_instance() {
        let base = url("https://bragnan.example");
        for own in [
            "https://bragnan.example/tasks",
            "https://bragnan.example:443/",
            "blob:https://bragnan.example/0195",
            "about:blank",
        ] {
            assert!(stays(&base, &url(own)), "{own}");
        }
        for other in [
            "https://bragnan.example.evil.example/",
            "http://bragnan.example/",
            "https://bragnan.example:8443/",
            "https://user@evil.example/",
            "blob:https://evil.example/0195",
            "tauri://localhost/index.html",
            "file:///etc/passwd",
            "data:text/html,x",
            "javascript:alert(1)",
            "bragnan://pair?url=x",
        ] {
            assert!(!stays(&base, &url(other)), "{other}");
        }
    }

    #[test]
    fn the_waiting_page_has_a_place_for_its_words() {
        let page = include_str!("../../waiting.html");
        assert!(page.contains("role=\"status\""));
        assert!(waiting_words().contains(&text("here.starting")));
    }

    #[test]
    fn a_path_never_leads_elsewhere() {
        let base = url("https://bragnan.example");
        assert_eq!(
            address(&base, Some("/tasks/1?x=2")).as_str(),
            "https://bragnan.example/tasks/1?x=2"
        );
        for bad in [
            "//evil.example/x",
            "https://evil.example",
            "javascript:alert(1)",
            "\\\\evil.example",
        ] {
            assert_eq!(address(&base, Some(bad)), base, "{bad}");
        }
        assert_eq!(address(&base, None), base);
    }

    #[test]
    fn a_cookie_is_kept_for_encrypted_pages_unless_the_window_is_on_this_computer() {
        let secure = |base| {
            cookie("bragnan_session=x; Secure; Path=/", &url(base))
                .unwrap()
                .secure()
        };
        assert_eq!(secure("https://bragnan.example"), Some(true));
        assert_eq!(secure("http://localhost:3000"), Some(false));
    }

    #[test]
    fn a_cookie_belongs_to_the_server_of_the_window() {
        let base = url("https://bragnan.example:8443");
        let read = cookie(
            "bragnan_session=bgs_x; HttpOnly; SameSite=Lax; Secure; Path=/; Max-Age=60; Domain=evil.example",
            &base,
        )
        .unwrap();
        assert_eq!((read.name(), read.value()), ("bragnan_session", "bgs_x"));
        assert_eq!(read.domain(), Some("bragnan.example"));
        assert_eq!((read.http_only(), read.secure()), (Some(true), Some(true)));
    }

    #[test]
    fn a_download_never_replaces_a_file() {
        let folder = std::env::temp_dir().join(format!("bragnan-downloads-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let wanted = Path::new("/elsewhere/report.pdf");
        assert_eq!(free(&folder, wanted), folder.join("report.pdf"));
        std::fs::write(folder.join("report.pdf"), "x").unwrap();
        assert_eq!(free(&folder, wanted), folder.join("report (1).pdf"));
        std::fs::remove_dir_all(&folder).unwrap();
    }

    /// A window whose capability is not in the list is shown empty: it can ask nothing of this side.
    #[test]
    fn every_window_of_the_app_has_its_capability() {
        let conf: serde_json::Value = serde_json::from_str(include_str!("../tauri.conf.json")).unwrap();
        let mut listed: Vec<_> = conf["app"]["security"]["capabilities"]
            .as_array()
            .unwrap()
            .iter()
            .map(|c| c.as_str().unwrap().to_owned())
            .collect();
        let mut there: Vec<_> = std::fs::read_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/capabilities"))
            .unwrap()
            .map(|f| {
                f.unwrap()
                    .path()
                    .file_stem()
                    .unwrap()
                    .to_str()
                    .unwrap()
                    .to_owned()
            })
            .collect();
        listed.sort();
        there.sort();
        assert_eq!(listed, there);
    }
}
