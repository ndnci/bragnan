//! Linux. On X11 the picture and the windows come from the display itself. On Wayland the picture comes from the
//! system's own door (its portal, which asks the person once), and no program is told where the windows are.
//! The words of a window come from the bus that screen readers use (AT-SPI), on both.

use std::future::Future;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use ashpd::desktop::screenshot::Screenshot;
use ashpd::zbus::wire::{DynamicType, OwnedObjectPath, OwnedVariant, Type};
use ashpd::zbus::{self, Connection, names::BusName};
use bragnan_computer::answer::Failed;
use image::RgbImage;
use x11rb::connection::Connection as _;
use x11rb::protocol::randr::ConnectionExt as _;
use x11rb::protocol::xproto::{
    Atom, AtomEnum, ConnectionExt as _, GrabMode, GrabStatus, ImageFormat, ImageOrder, MapState, Window,
    WindowClass,
};
use x11rb::rust_connection::RustConnection;

use super::hands::{Hands, Target, typed_in, writes};
use super::{Area, Last, Seen, Shown, THINGS, Thing, WORDS, keeps_passwords};

/// A window with thousands of things does not hold the look longer than this.
const LONG: Duration = Duration::from_secs(3);
/// One program that does not answer the bus is left aside after this.
const ANSWERS: Duration = Duration::from_millis(400);
const DEEP: usize = 40;

fn system(e: impl std::fmt::Display) -> Failed {
    Failed::System { said: e.to_string() }
}

pub async fn look() -> Result<Seen, Failed> {
    if locked().await {
        return Err(Failed::Locked);
    }
    if std::env::var_os("WAYLAND_DISPLAY").is_some() {
        return on_wayland().await;
    }
    let mut seen = tokio::task::spawn_blocking(on_x11).await.map_err(system)??;
    // Locked while the picture was taken: what follows is read behind the lock.
    if locked().await {
        return Err(Failed::Locked);
    }
    let front = super::front(&seen.windows)
        .filter(|w| !w.secret())
        .map(|w| w.title.clone());
    if let Some(title) = front {
        let told = words(Some(&title)).await;
        (seen.things, seen.more) = (told.things, told.more);
        if locked().await {
            return Err(Failed::Locked);
        }
    }
    Ok(seen)
}

/// Whether the session is locked. Each desktop says it in its own way; a program that only covers the screen says it
/// to nobody, and is known by what it does.
async fn locked() -> bool {
    let hint = async {
        let bus = Connection::system().await?;
        let session = zbus::Proxy::new(
            &bus,
            "org.freedesktop.login1",
            "/org/freedesktop/login1/session/auto",
            "org.freedesktop.login1.Session",
        )
        .await?;
        session.get_property::<bool>("LockedHint").await
    };
    let savers = async {
        let bus = Connection::session().await?;
        // cspell:ignore cinnamon xfce
        for desktop in ["freedesktop", "gnome", "cinnamon", "mate", "xfce"] {
            let asks = async {
                let answer = bus
                    .call_method(
                        Some(format!("org.{desktop}.ScreenSaver").as_str()),
                        format!("/org/{desktop}/ScreenSaver").as_str(),
                        Some(format!("org.{desktop}.ScreenSaver").as_str()),
                        "GetActive",
                        &(),
                    )
                    .await?;
                answer.body().deserialize::<bool>()
            };
            // One that is not there answers at once that it is not.
            if within(asks).await == Some(true) {
                return Ok(true);
            }
        }
        Ok(false)
    };
    let covered = tokio::task::spawn_blocking(|| std::env::var_os("WAYLAND_DISPLAY").is_none() && covered());
    let savers = tokio::time::timeout(LONG, savers);
    let (hint, savers, covered) = tokio::join!(within(hint), savers, covered);
    hint == Some(true)
        || matches!(savers, Ok(Ok::<bool, zbus::Error>(true)))
        || covered.is_ok_and(|covered| covered)
}

/// Whether a window that no desktop manages is over a whole screen and holds the keyboard: what a program that locks
/// an X11 screen does, whichever it is.
fn covered() -> bool {
    let Ok(display) = Display::open() else {
        return false;
    };
    let whole = display.monitors();
    let over = |w: &Shown| {
        whole.iter().any(|m| {
            let (right, bottom) = (m.x + m.width.cast_signed(), m.y + m.height.cast_signed());
            w.area.holds((m.x, m.y)) && w.area.holds((right - 1, bottom - 1))
        })
    };
    display.loose().iter().any(over) && display.keyboard_held()
}

async fn within<T>(asks: impl Future<Output = zbus::Result<T>>) -> Option<T> {
    tokio::time::timeout(ANSWERS, asks).await.ok()?.ok()
}

// ── X11 ─────────────────────────────────────────────────────────────────────

struct Display {
    x: RustConnection,
    root: Window,
}

impl Display {
    fn open() -> Result<Self, Failed> {
        let (x, screen) = x11rb::connect(None).map_err(system)?;
        let root = x
            .setup()
            .roots
            .get(screen)
            .ok_or_else(|| system("no screen"))?
            .root;
        Ok(Self { x, root })
    }

    fn atom(&self, name: &str) -> Option<Atom> {
        let reply = self.x.intern_atom(true, name.as_bytes()).ok()?.reply().ok()?;
        (reply.atom != x11rb::NONE).then_some(reply.atom)
    }

    fn numbers(&self, of: Window, name: &str) -> Vec<u32> {
        let read = || {
            let cookie = self
                .x
                .get_property(false, of, self.atom(name)?, AtomEnum::ANY, 0, 4096);
            let reply = cookie.ok()?.reply().ok()?;
            Some(reply.value32()?.collect())
        };
        read().unwrap_or_default()
    }

    fn text(&self, of: Window, atom: Atom) -> Option<String> {
        let cookie = self.x.get_property(false, of, atom, AtomEnum::ANY, 0, 1024);
        let reply = cookie.ok()?.reply().ok()?;
        let text = String::from_utf8_lossy(&reply.value).into_owned();
        (!text.trim_matches('\0').trim().is_empty()).then_some(text)
    }

    /// The windows from the back to the front.
    fn stack(&self) -> Vec<Window> {
        let told = self.numbers(self.root, "_NET_CLIENT_LIST_STACKING");
        if !told.is_empty() {
            return told;
        }
        // Without a window manager.
        let tree = self.x.query_tree(self.root).ok().and_then(|c| c.reply().ok());
        tree.map(|t| t.children).unwrap_or_default()
    }

    /// The windows that the desktop does not manage, and tells to nobody: menus, hints, panels, what locks the screen.
    /// One that says nothing of itself says it by the program it belongs to.
    fn loose(&self) -> Vec<Shown> {
        let tree = self.x.query_tree(self.root).ok().and_then(|c| c.reply().ok());
        let all = tree.map(|t| t.children).unwrap_or_default();
        all.into_iter()
            .filter(|w| {
                let state = self.x.get_window_attributes(*w).ok().and_then(|c| c.reply().ok());
                state.is_some_and(|s| s.override_redirect && s.class == WindowClass::INPUT_OUTPUT)
            })
            .filter_map(|w| {
                let mut shown = self.shown(w)?;
                shown.loose = true;
                let over = self.numbers(w, "WM_TRANSIENT_FOR").first().copied();
                if shown.app.is_empty()
                    && let Some(over) = over.and_then(|o| self.shown(o))
                {
                    shown.app = over.app;
                    shown.file = over.file;
                }
                Some(shown)
            })
            .collect()
    }

    /// Whether a program keeps the keyboard for itself: another one that asks for it is refused. It is given back at
    /// once when it is not.
    fn keyboard_held(&self) -> bool {
        let asked = self
            .x
            .grab_keyboard(
                false,
                self.root,
                x11rb::CURRENT_TIME,
                GrabMode::ASYNC,
                GrabMode::ASYNC,
            )
            .ok()
            .and_then(|c| c.reply().ok());
        // cspell:ignore ungrab
        self.x.ungrab_keyboard(x11rb::CURRENT_TIME).ok();
        self.x.flush().ok();
        asked.is_some_and(|a| a.status != GrabStatus::SUCCESS)
    }

    fn shown(&self, window: Window) -> Option<Shown> {
        let state = self.x.get_window_attributes(window).ok()?.reply().ok()?;
        if state.map_state != MapState::VIEWABLE {
            return None;
        }
        let hidden = self.atom("_NET_WM_STATE_HIDDEN");
        if hidden.is_some_and(|h| self.numbers(window, "_NET_WM_STATE").contains(&h)) {
            return None;
        }
        let size = self.x.get_geometry(window).ok()?.reply().ok()?;
        let at = self
            .x
            .translate_coordinates(window, self.root, 0, 0)
            .ok()?
            .reply()
            .ok()?;
        // The bar that the desktop puts around it says its title too.
        let around = self.numbers(window, "_NET_FRAME_EXTENTS");
        let edge = |n: usize| around.get(n).copied().unwrap_or(0).min(200);
        let class = self.text(window, AtomEnum::WM_CLASS.into()).unwrap_or_default();
        let title = self
            .atom("_NET_WM_NAME")
            .and_then(|a| self.text(window, a))
            .or_else(|| self.text(window, AtomEnum::WM_NAME.into()));
        Some(Shown {
            id: window.into(),
            app: class.trim_matches('\0').replace('\0', " "),
            file: self
                .numbers(window, "_NET_WM_PID")
                .first()
                .map(|pid| program(&PathBuf::from(format!("/proc/{pid}"))))
                .unwrap_or_default(),
            title: title.unwrap_or_default(),
            area: Area {
                x: i32::from(at.dst_x) - edge(0).cast_signed(),
                y: i32::from(at.dst_y) - edge(2).cast_signed(),
                width: u32::from(size.width) + edge(0) + edge(1),
                height: u32::from(size.height) + edge(2) + edge(3),
            },
            ..Shown::default()
        })
    }

    /// Those that show, from the highest to the lowest.
    fn windows(&self) -> Vec<Shown> {
        let active = self.numbers(self.root, "_NET_ACTIVE_WINDOW").first().copied();
        let active = active.map(u64::from);
        let all = self.stack().into_iter().rev();
        all.filter_map(|w| {
            let shown = self.shown(w)?;
            Some(Shown {
                active: Some(shown.id) == active,
                ..shown
            })
        })
        .collect()
    }

    /// With the menus and panels that are above them. One that is over a whole screen is the picture of the desktop
    /// itself, or what locks it, which is looked for apart.
    fn everything(&self) -> Vec<Shown> {
        let monitors = self.monitors();
        let whole = |w: &Shown| {
            let over = |m: &Area| w.area.width >= m.width && w.area.height >= m.height;
            monitors.iter().any(over)
        };
        let mut all: Vec<Shown> = self.loose().into_iter().rev().filter(|w| !whole(w)).collect();
        all.extend(self.windows());
        all
    }

    fn monitors(&self) -> Vec<Area> {
        let monitors = self
            .x
            .randr_get_monitors(self.root, true)
            .ok()
            .and_then(|c| c.reply().ok());
        monitors
            .iter()
            .flat_map(|m| &m.monitors)
            .map(|m| Area {
                x: i32::from(m.x),
                y: i32::from(m.y),
                width: u32::from(m.width),
                height: u32::from(m.height),
            })
            .collect()
    }

    /// The screen that the front window is on: several of them side by side would be too small to read.
    fn screen(&self, front: Option<&Shown>) -> Result<Area, Failed> {
        let whole = self
            .x
            .get_geometry(self.root)
            .map_err(system)?
            .reply()
            .map_err(system)?;
        let whole = Area {
            x: 0,
            y: 0,
            width: u32::from(whole.width),
            height: u32::from(whole.height),
        };
        let areas: Vec<Area> = self
            .monitors()
            .into_iter()
            // The display gives nothing outside of itself.
            .filter(|a| a.x >= 0 && a.y >= 0 && a.width > 0 && a.height > 0)
            .filter(|a| {
                a.x.cast_unsigned() + a.width <= whole.width && a.y.cast_unsigned() + a.height <= whole.height
            })
            .collect();
        let under = front.and_then(|f| areas.iter().find(|a| a.holds(f.area.middle())));
        Ok(under.or(areas.first()).copied().unwrap_or(whole))
    }

    fn pointer(&self) -> Option<(i32, i32)> {
        let at = self.x.query_pointer(self.root).ok()?.reply().ok()?;
        Some((at.root_x.into(), at.root_y.into()))
    }

    fn picture(&self, area: Area) -> Result<RgbImage, Failed> {
        let short = |v: i32| i16::try_from(v).map_err(system);
        let long = |v: u32| u16::try_from(v).map_err(system);
        let image = self
            .x
            .get_image(
                ImageFormat::Z_PIXMAP,
                self.root,
                short(area.x)?,
                short(area.y)?,
                long(area.width)?,
                long(area.height)?,
                !0,
            )
            .map_err(system)?
            .reply()
            .map_err(system)?;
        let setup = self.x.setup();
        let bits = setup
            .pixmap_formats
            .iter()
            .find(|f| f.depth == image.depth)
            .map(|f| f.bits_per_pixel);
        if bits != Some(32) || image.depth < 24 {
            return Err(system("the colours of this display are not known"));
        }
        let first = setup.image_byte_order == ImageOrder::LSB_FIRST;
        let rgb = image
            .data
            .as_chunks::<4>()
            .0
            .iter()
            .flat_map(|p| {
                if first {
                    [p[2], p[1], p[0]]
                } else {
                    [p[1], p[2], p[3]]
                }
            })
            .collect();
        RgbImage::from_raw(area.width, area.height, rgb).ok_or_else(|| system("the picture is not whole"))
    }
}

fn on_x11() -> Result<Seen, Failed> {
    let display = Display::open()?;
    let windows = display.windows();
    let mut also = display.loose();
    let area = display.screen(super::front(&windows))?;
    let picture = display.picture(area)?;
    also.extend(display.windows());
    also.extend(display.loose());
    Ok(Seen {
        picture,
        area,
        windows,
        also,
        things: Vec::new(),
        more: false,
        pointer: display.pointer(),
    })
}

// ── Wayland ─────────────────────────────────────────────────────────────────

/// The picture the system took: deleted whatever happens next.
struct Taken(PathBuf);

impl Drop for Taken {
    fn drop(&mut self) {
        std::fs::remove_file(&self.0).ok();
    }
}

async fn on_wayland() -> Result<Seen, Failed> {
    // Nothing says where a window is: a password manager could be anywhere in the picture.
    if tokio::task::spawn_blocking(keeper_runs).await.unwrap_or(true) {
        return Err(Failed::Secret);
    }
    let told = words(None).await;
    if told.windows.iter().any(Shown::secret) {
        return Err(Failed::Secret);
    }
    // On its own: stopped meanwhile, the system still writes its file, and it is deleted all the same.
    let taken = tokio::spawn(async {
        let answer = Screenshot::request()
            .interactive(false)
            .send()
            .await
            .map_err(system)?
            .response()
            .map_err(system)?;
        let uri = tauri::Url::parse(answer.uri().as_str()).map_err(system)?;
        let file = uri.to_file_path();
        file.map(Taken).map_err(|()| system("the system gave no picture"))
    })
    .await
    .map_err(system)??;
    // The system may have asked the person first, and waited for them.
    if tokio::task::spawn_blocking(keeper_runs).await.unwrap_or(true) {
        return Err(Failed::Secret);
    }
    if locked().await {
        return Err(Failed::Locked);
    }
    let picture = tokio::task::spawn_blocking(move || image::open(&taken.0))
        .await
        .map_err(system)?
        .map_err(system)?
        .to_rgb8();
    let area = Area {
        x: 0,
        y: 0,
        width: picture.width(),
        height: picture.height(),
    };
    Ok(Seen {
        picture,
        area,
        windows: told.windows,
        also: Vec::new(),
        // Where things are is told from the corner of their window, which nobody knows.
        things: told
            .things
            .into_iter()
            .map(|t| Thing { middle: None, ..t })
            .collect(),
        more: told.more,
        // No program is told where it is.
        pointer: None,
    })
}

/// Whether a program that keeps passwords runs. What cannot be read counts as none: it belongs to someone else.
fn keeper_runs() -> bool {
    let Ok(all) = std::fs::read_dir("/proc") else {
        return true;
    };
    all.flatten()
        .filter(|p| {
            p.file_name()
                .to_string_lossy()
                .bytes()
                .all(|b| b.is_ascii_digit())
        })
        .any(|p| {
            let name = std::fs::read_to_string(p.path().join("comm")).unwrap_or_default();
            keeps_passwords(&name) || keeps_passwords(&program(&p.path()))
        })
}

/// The file of a program, from its folder in /proc.
fn program(folder: &Path) -> String {
    let file = std::fs::read_link(folder.join("exe")).unwrap_or_default();
    file.file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned()
}

// ── The words of a window ───────────────────────────────────────────────────

#[derive(Default)]
struct Told {
    windows: Vec<Shown>,
    front: Option<At>,
    things: Vec<Thing>,
    more: bool,
}

/// Something on the bus: the program, and what it calls it.
pub type At = (String, OwnedObjectPath);

const ACCESSIBLE: &str = "org.a11y.atspi.Accessible";
const COMPONENT: &str = "org.a11y.atspi.Component";
const TEXT: &str = "org.a11y.atspi.Text";
const EDITS: &str = "org.a11y.atspi.EditableText";
const ACTION: &str = "org.a11y.atspi.Action";

/// Places in the set of states of AT-SPI.
const ACTIVE: u32 = 1;
const EDITABLE: u32 = 7;
const FOCUSED: u32 = 12;
const SHOWING: u32 = 25;

struct Bus(Connection);

impl Bus {
    async fn open() -> zbus::Result<Self> {
        let session = Connection::session().await?;
        // Programs only say what they show when something reads it.
        let status = zbus::Proxy::new(&session, "org.a11y.Bus", "/org/a11y/bus", "org.a11y.Status").await?;
        status.set_property("IsEnabled", true).await.ok();
        let answer = session
            .call_method(
                Some("org.a11y.Bus"),
                "/org/a11y/bus",
                Some("org.a11y.Bus"),
                "GetAddress",
                &(),
            )
            .await?;
        let address: String = answer.body().deserialize()?;
        zbus::connection::Builder::address(address.as_str())
            .build()
            .await
            .map(Self)
    }

    async fn ask<B, T>(&self, at: &At, interface: &str, method: &str, body: &B) -> Option<T>
    where
        B: serde::Serialize + DynamicType + Sync,
        T: serde::de::DeserializeOwned + Type,
    {
        within(async {
            let to = BusName::try_from(at.0.as_str())?;
            let answer = self
                .0
                .call_method(Some(to), &at.1, Some(interface), method, body)
                .await?;
            answer.body().deserialize::<T>()
        })
        .await
    }

    async fn name(&self, at: &At) -> String {
        within(async {
            let answer = self
                .0
                .call_method(
                    Some(BusName::try_from(at.0.as_str())?),
                    &at.1,
                    Some("org.freedesktop.DBus.Properties"),
                    "Get",
                    &(ACCESSIBLE, "Name"),
                )
                .await?;
            let value: OwnedVariant = answer.body().deserialize()?;
            Ok(String::try_from(value).unwrap_or_default())
        })
        .await
        .unwrap_or_default()
    }

    async fn children(&self, at: &At) -> Vec<At> {
        self.ask(at, ACCESSIBLE, "GetChildren", &())
            .await
            .unwrap_or_default()
    }

    async fn is(&self, at: &At) -> States {
        States(
            self.ask(at, ACCESSIBLE, "GetState", &())
                .await
                .unwrap_or_default(),
        )
    }

    async fn area(&self, at: &At) -> Option<Area> {
        // From the corner of the screen.
        let (x, y, width, height): (i32, i32, i32, i32) =
            self.ask(at, COMPONENT, "GetExtents", &0_u32).await?;
        let (width, height) = (u32::try_from(width).ok()?, u32::try_from(height).ok()?);
        (width > 0 && height > 0).then_some(Area { x, y, width, height })
    }

    /// What an element says of itself, when it says something. What a password field holds is never read.
    async fn thing(&self, at: &At, states: &States) -> Option<Thing> {
        let (name, kind, area) = tokio::join!(
            self.name(at),
            self.ask::<_, String>(at, ACCESSIBLE, "GetRoleName", &()),
            self.area(at),
        );
        let kind = kind?;
        let secret = kind.contains("password");
        let holds = if states.has(EDITABLE) && !secret {
            let most = i32::try_from(WORDS).unwrap_or(i32::MAX);
            self.ask::<_, String>(at, TEXT, "GetText", &(0_i32, most))
                .await
                .filter(|t| !t.trim().is_empty())
        } else {
            None
        };
        (!name.trim().is_empty() || holds.is_some() || states.has(EDITABLE) || secret).then_some(Thing {
            kind,
            name,
            holds,
            middle: area.map(Area::middle),
            secret,
            reach: Some(at.clone()),
        })
    }

    /// What has the focus in a window: what is typed goes there. Nothing when its program does not say, or has too many
    /// things to be asked in time.
    async fn focused(&self, window: &At) -> Option<At> {
        let began = Instant::now();
        let mut found = None;
        let mut next = vec![(window.clone(), 0)];
        while let Some((at, deep)) = next.pop() {
            if began.elapsed() > LONG {
                return None;
            }
            let states = self.is(&at).await;
            if !states.has(SHOWING) {
                continue;
            }
            if deep < DEEP {
                next.extend(self.children(&at).await.into_iter().map(|c| (c, deep + 1)));
            }
            // A page has it with the field inside it: the deepest one gets what is typed.
            if deep > 0 && states.has(FOCUSED) && found.as_ref().is_none_or(|(_, d)| deep > *d) {
                found = Some((at, deep));
            }
        }
        found.map(|(at, _)| at)
    }

    /// What it is, for something that may say no name.
    async fn kind(&self, at: &At) -> Option<Thing> {
        let kind: String = self.ask(at, ACCESSIBLE, "GetRoleName", &()).await?;
        Some(Thing {
            secret: kind.contains("password"),
            kind,
            ..Thing::default()
        })
    }

    /// Whether it is still there, and still what it was.
    async fn still(&self, at: &At, thing: &Thing) -> Result<(States, Thing), Failed> {
        let states = self.is(at).await;
        let now = self.thing(at, &states).await.ok_or(Failed::Changed)?;
        if now.secret {
            return Err(Failed::Password);
        }
        if !states.has(SHOWING) || now.name != thing.name || now.kind != thing.kind {
            return Err(Failed::Changed);
        }
        Ok((states, now))
    }

    async fn press(&self, at: &At, states: &States) -> bool {
        // The action of a field sends what it holds: only the focus is given to it.
        if states.has(EDITABLE) {
            return self.focus(at).await;
        }
        let name: Option<String> = self.ask(at, ACTION, "GetName", &0_i32).await;
        let presses = name.is_some_and(|n| {
            [
                "click", "press", "activate", "jump", "toggle", "open", "select", "push",
            ]
            .iter()
            .any(|a| n.to_lowercase().contains(a))
        });
        presses && self.ask(at, ACTION, "DoAction", &0_i32).await == Some(true)
    }

    async fn focus(&self, at: &At) -> bool {
        self.ask(at, COMPONENT, "GrabFocus", &()).await == Some(true)
    }

    async fn fill(&self, at: &At, text: &str) -> bool {
        self.ask(at, EDITS, "SetTextContents", &text).await == Some(true)
    }
}

#[derive(Default)]
struct States(Vec<u32>);

impl States {
    fn has(&self, state: u32) -> bool {
        self.0
            .get((state / 32) as usize)
            .is_some_and(|set| set & (1 << (state % 32)) != 0)
    }
}

/// What the front window says of itself: the one that is active, or the one of this title. Without a bus, or with
/// programs that say nothing, there is nothing to give, and the picture goes alone.
async fn words(title: Option<&str>) -> Told {
    match tokio::time::timeout(LONG, Bus::open()).await {
        Ok(Ok(bus)) => told(&bus, title, true).await,
        _ => Told::default(),
    }
}

/// Without `reads`, only the windows.
async fn told(bus: &Bus, title: Option<&str>, reads: bool) -> Told {
    let mut told = Told::default();
    let began = Instant::now();
    let Ok(root) = OwnedObjectPath::try_from("/org/a11y/atspi/accessible/root") else {
        return told;
    };
    let mut all: Vec<(At, Shown)> = Vec::new();
    for program in bus.children(&("org.a11y.atspi.Registry".to_owned(), root)).await {
        if began.elapsed() > LONG {
            break;
        }
        let app = bus.name(&program).await;
        for window in bus.children(&program).await {
            let states = bus.is(&window).await;
            if !states.has(SHOWING) {
                continue;
            }
            let shown = Shown {
                app: app.clone(),
                title: bus.name(&window).await,
                active: states.has(ACTIVE),
                ..Shown::default()
            };
            all.push((window, shown));
        }
    }
    // Several windows of the same name: the one that says it is active, or none of them.
    let named = |s: &Shown| title.is_none_or(|t| t == s.title);
    let of_that_name = all.iter().filter(|(_, s)| named(s)).count();
    let at = all
        .iter()
        .position(|(_, s)| named(s) && (s.active || (title.is_some() && of_that_name == 1)));
    let front = at.map(|at| {
        let (window, shown) = all.remove(at);
        all.insert(0, (window.clone(), shown));
        window
    });
    told.windows = all.into_iter().map(|(_, s)| s).collect();
    let Some(front) = front.filter(|_| !told.windows[0].secret()) else {
        return told;
    };
    told.front = Some(front.clone());
    if !reads {
        return told;
    }
    // In the order a person reads them: what is inside before what comes after.
    let mut next = vec![(front, 0)];
    while let Some((at, deep)) = next.pop() {
        if told.things.len() >= THINGS || began.elapsed() > LONG {
            told.more = true;
            break;
        }
        let states = bus.is(&at).await;
        if !states.has(SHOWING) {
            continue;
        }
        let (thing, children) = tokio::join!(bus.thing(&at, &states), bus.children(&at));
        told.things.extend(thing);
        if deep < DEEP {
            next.extend(children.into_iter().rev().map(|c| (c, deep + 1)));
        } else {
            told.more |= !children.is_empty();
        }
    }
    told
}

// ── The mouse and the keyboard ──────────────────────────────────────────────

/// What is there now, for what is done to compare it each time.
pub struct Eyes(Display);

impl Eyes {
    /// With the menus and panels, when `all`.
    pub fn windows(&self, all: bool) -> Result<Vec<Shown>, Failed> {
        Ok(if all {
            self.0.everything()
        } else {
            self.0.windows()
        })
    }

    pub fn pointer(&self) -> Option<(i32, i32)> {
        self.0.pointer()
    }
}

/// On Wayland, only what a program does when it is asked by the bus of screen readers: no program may move the pointer
/// or press keys for others there.
pub async fn act(last: Last, target: Target, stopped: Arc<AtomicBool>) -> Result<(), Failed> {
    if locked().await {
        return Err(Failed::Locked);
    }
    if std::env::var_os("WAYLAND_DISPLAY").is_some() {
        return on_items(&last, &target, &stopped).await;
    }
    let work = Work {
        title: last.front.as_ref().map(|w| w.title.clone()),
        hands: blocking(move || Hands::new(last, Eyes(Display::open()?), stopped)).await?,
    };
    work.does(target).await
}

async fn blocking<T: Send + 'static>(
    does: impl FnOnce() -> Result<T, Failed> + Send + 'static,
) -> Result<T, Failed> {
    tokio::task::spawn_blocking(does).await.map_err(system)?
}

async fn bus() -> Result<Bus, Failed> {
    let opens = tokio::time::timeout(LONG, Bus::open());
    opens.await.map_err(system)?.map_err(system)
}

async fn on_items(last: &Last, target: &Target, stopped: &AtomicBool) -> Result<(), Failed> {
    let Target::Thing(thing, text) = target else {
        return Err(Failed::OnlyItems);
    };
    let bus = bus().await?;
    last.same(&told(&bus, None, false).await.windows, None, None)?;
    let at = thing.reach.as_ref().ok_or(Failed::Changed)?;
    let (states, _) = bus.still(at, thing).await?;
    if stopped.load(Ordering::SeqCst) {
        return Err(Failed::Stopped);
    }
    let done = match text {
        None => bus.press(at, &states).await,
        Some(text) if states.has(EDITABLE) => bus.fill(at, text).await,
        Some(_) => return Err(Failed::Content),
    };
    if done { Ok(()) } else { Err(Failed::OnlyItems) }
}

/// One act on X11. The hands wait for the display, on a thread of their own, and come back between two steps.
struct Work {
    title: Option<String>,
    hands: Hands,
}

impl Work {
    async fn step(
        self,
        does: impl FnOnce(&mut Hands) -> Result<(), Failed> + Send + 'static,
    ) -> Result<Self, Failed> {
        let Self { title, mut hands } = self;
        let hands = blocking(move || {
            does(&mut hands)?;
            Ok(hands)
        })
        .await?;
        Ok(Self { title, hands })
    }

    async fn does(self, target: Target) -> Result<(), Failed> {
        let done = match target {
            Target::Thing(thing, None) => self.press(thing).await?,
            Target::Thing(thing, Some(text)) => self.fill(thing, text).await?,
            Target::Point { at, double, right } => self.step(move |h| h.click(at, double, right)).await?,
            Target::Wheel { at, turns } => self.step(move |h| h.wheel(at, turns)).await?,
            Target::Text(text) => self.write(text).await?,
            Target::Keys(keys) => {
                let bus = bus().await?;
                self.focus(&bus, writes(&keys)).await?;
                self.step(move |h| h.keys(&keys)).await?
            }
        };
        done.hands.ends()
    }

    async fn press(self, thing: Thing) -> Result<Self, Failed> {
        let bus = bus().await?;
        let at = thing.reach.as_ref().ok_or(Failed::Changed)?;
        let (states, now) = bus.still(at, &thing).await?;
        let there = now.middle;
        let this = self.step(move |h| h.go(there)).await?;
        if bus.press(at, &states).await {
            return Ok(this);
        }
        let there = there.ok_or(Failed::Changed)?;
        this.step(move |h| h.click(there, false, false)).await
    }

    async fn fill(self, thing: Thing, text: String) -> Result<Self, Failed> {
        let bus = bus().await?;
        let at = thing.reach.as_ref().ok_or(Failed::Changed)?;
        let (states, now) = bus.still(at, &thing).await?;
        if !states.has(EDITABLE) {
            return Err(Failed::Content);
        }
        let there = now.middle;
        let this = self.step(move |h| h.go(there)).await?;
        if bus.fill(at, &text).await {
            return Ok(this);
        }
        if !bus.focus(at).await {
            return Err(Failed::OnlyItems);
        }
        this.focus(&bus, true).await?;
        this.step(Hands::empty).await?.write(text).await
    }

    /// What has the focus may be written in, or gets no more than an order.
    async fn focus(&self, bus: &Bus, writes: bool) -> Result<Option<At>, Failed> {
        let front = told(bus, self.title.as_deref(), false).await.front;
        let focused = match &front {
            Some(front) => bus.focused(front).await,
            None => None,
        };
        let thing = match &focused {
            Some(at) => bus.kind(at).await,
            None => None,
        };
        typed_in(thing.as_ref(), writes)?;
        Ok(focused)
    }

    /// Line after line: an Enter may lead to another field, or another page, where a password is asked.
    async fn write(self, text: String) -> Result<Self, Failed> {
        let bus = bus().await?;
        let into = self.focus(&bus, true).await?.ok_or(Failed::Unsure)?;
        let mut this = self;
        for (n, line) in text.split('\n').map(str::to_owned).enumerate() {
            if n > 0 {
                this = this.step(Hands::enter).await?;
                if !bus.is(&into).await.has(FOCUSED) {
                    return Err(Failed::Changed);
                }
            }
            this = this.step(move |h| h.write(&line)).await?;
        }
        Ok(this)
    }
}
