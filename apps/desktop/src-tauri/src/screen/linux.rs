//! Linux. On X11 the picture and the windows come from the display itself. On Wayland the picture comes from the
//! system's own door (its portal, which asks the person once), and no program is told where the windows are.
//! The words of a window come from the bus that screen readers use (AT-SPI), on both.

use std::future::Future;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::time::{Duration, Instant};

use ashpd::desktop::screenshot::Screenshot;
use ashpd::zbus::wire::{DynamicType, OwnedObjectPath, OwnedVariant, Type};
use ashpd::zbus::{self, Connection, names::BusName};
use bragnan_computer::answer::Failed;
use image::RgbImage;
use x11rb::connection::Connection as _;
use x11rb::protocol::randr::ConnectionExt as _;
use x11rb::protocol::xproto::{
    Atom, AtomEnum, ConnectionExt as _, ImageFormat, ImageOrder, MapState, Window,
};
use x11rb::rust_connection::RustConnection;

use super::hands::{Hands, Target, typed_in};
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
<<<<<<< HEAD
    let front = super::front(&seen.windows)
=======
    let front = seen
        .windows
        .first()
>>>>>>> feat/computer-screen
        .filter(|w| !w.secret())
        .map(|w| w.title.clone());
    if let Some(title) = front {
        let told = words(Some(&title)).await;
        (seen.things, seen.more) = (told.things, told.more);
    }
    Ok(seen)
}

/// Whether the session is locked, as far as the system says it.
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
    let saver = async {
        let bus = Connection::session().await?;
        let answer = bus
            .call_method(
                Some("org.freedesktop.ScreenSaver"),
                "/org/freedesktop/ScreenSaver",
                Some("org.freedesktop.ScreenSaver"),
                "GetActive",
                &(),
            )
            .await?;
        answer.body().deserialize::<bool>()
    };
    let (hint, saver) = tokio::join!(within(hint), within(saver));
    hint == Some(true) || saver == Some(true)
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
            app: class.trim_matches('\0').replace('\0', " "),
            title: title.unwrap_or_default(),
            area: Area {
                x: i32::from(at.dst_x) - edge(0).cast_signed(),
                y: i32::from(at.dst_y) - edge(2).cast_signed(),
                width: u32::from(size.width) + edge(0) + edge(1),
                height: u32::from(size.height) + edge(2) + edge(3),
            },
        })
    }

    /// Those that show, the front one first.
    fn windows(&self) -> Vec<Shown> {
        let mut all: Vec<(Window, Shown)> = self
            .stack()
            .into_iter()
            .rev()
            .filter_map(|w| Some((w, self.shown(w)?)))
            .collect();
        let active = self.numbers(self.root, "_NET_ACTIVE_WINDOW").first().copied();
        if let Some(at) = all.iter().position(|(w, _)| Some(*w) == active) {
            let front = all.remove(at);
            all.insert(0, front);
        }
        all.into_iter().map(|(_, s)| s).collect()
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
        let monitors = self
            .x
            .randr_get_monitors(self.root, true)
            .ok()
            .and_then(|c| c.reply().ok());
        let areas: Vec<Area> = monitors
            .iter()
            .flat_map(|m| &m.monitors)
            .map(|m| Area {
                x: i32::from(m.x),
                y: i32::from(m.y),
                width: u32::from(m.width),
                height: u32::from(m.height),
            })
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
            .chunks_exact(4)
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

fn display() -> Result<Display, Failed> {
    let (x, screen) = x11rb::connect(None).map_err(system)?;
    let root = x
        .setup()
        .roots
        .get(screen)
        .ok_or_else(|| system("no screen"))?
        .root;
<<<<<<< HEAD
    Ok(Display { x, root })
}

fn on_x11() -> Result<Seen, Failed> {
    let display = display()?;
=======
    let display = Display { x, root };
>>>>>>> feat/computer-screen
    let windows = display.windows();
    let area = display.screen(super::front(&windows))?;
    let picture = display.picture(area)?;
    Ok(Seen {
        picture,
        area,
        windows,
        also: display.windows(),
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
    let answer = Screenshot::request()
        .interactive(false)
        .send()
        .await
        .map_err(system)?
        .response()
        .map_err(system)?;
    let uri = tauri::Url::parse(answer.uri().as_str()).map_err(system)?;
    let taken = Taken(
        uri.to_file_path()
            .map_err(|()| system("the system gave no picture"))?,
    );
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
            let program = std::fs::read_link(p.path().join("exe")).unwrap_or_default();
            let program = program.file_name().unwrap_or_default().to_string_lossy();
            keeps_passwords(&name) || keeps_passwords(&program)
        })
}

// ── The words of a window ───────────────────────────────────────────────────

#[derive(Default)]
struct Told {
    windows: Vec<Shown>,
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
            focused: states.has(FOCUSED),
            reach: Some(at.clone()),
        })
    }

    /// Whether it is still there, and still what it was.
    async fn still(&self, at: &At, thing: &Thing) -> Result<States, Failed> {
        let states = self.is(at).await;
        let now = self.thing(at, &states).await.ok_or(Failed::Changed)?;
        if now.secret {
            return Err(Failed::Password);
        }
        if !states.has(SHOWING) || now.name != thing.name || now.kind != thing.kind {
            return Err(Failed::Changed);
        }
        Ok(states)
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
    let mut told = Told::default();
    let Ok(Ok(bus)) = tokio::time::timeout(LONG, Bus::open()).await else {
        return told;
    };
    let began = Instant::now();
    let Ok(root) = OwnedObjectPath::try_from("/org/a11y/atspi/accessible/root") else {
        return told;
    };
    let mut front = None;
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
                area: Area {
                    x: 0,
                    y: 0,
                    width: 0,
                    height: 0,
                },
            };
            let same = title.is_some_and(|t| t == shown.title);
            if (states.has(ACTIVE) && title.is_none()) || same {
                front = Some(window);
                told.windows.insert(0, shown);
            } else {
                told.windows.push(shown);
            }
        }
    }
    let Some(front) = front.filter(|_| !told.windows[0].secret()) else {
        return told;
    };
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

/// On Wayland, only what a program does when it is asked by the bus of screen readers: no program may move the pointer
/// or press keys for others there.
pub async fn act(last: Last, target: Target, stopped: Arc<AtomicBool>) -> Result<(), Failed> {
    if locked().await {
        return Err(Failed::Locked);
    }
    let wayland = std::env::var_os("WAYLAND_DISPLAY").is_some();
    let title = last.front.as_ref().map(|(_, title)| title.clone());
    if wayland {
        let told = words(None).await;
        last.same(&told.windows, None, None)?;
    } else {
        let at = target.at();
        let seen = last.clone();
        tokio::task::spawn_blocking(move || {
            let display = display()?;
            seen.same(&display.windows(), display.pointer(), at)
        })
        .await
        .map_err(system)??;
    }
    if let Target::Thing(thing, text) = &target {
        let bus = tokio::time::timeout(LONG, Bus::open())
            .await
            .map_err(system)?
            .map_err(system)?;
        let at = thing.reach.as_ref().ok_or(Failed::Changed)?;
        let states = bus.still(at, thing).await?;
        let done = match text {
            None => bus.press(at, &states).await,
            Some(text) if states.has(EDITABLE) => {
                if bus.fill(at, text).await {
                    true
                } else if wayland || !bus.focus(at).await {
                    return Err(Failed::OnlyItems);
                } else {
                    return hands(stopped, Target::Thing(thing.clone(), Some(text.clone()))).await;
                }
            }
            Some(_) => return Err(Failed::Content),
        };
        if done {
            return Ok(());
        }
    }
    if wayland {
        return Err(Failed::OnlyItems);
    }
    if matches!(target, Target::Text(_) | Target::Keys(_)) {
        typed_in(&words(title.as_deref()).await.things)?;
    }
    hands(stopped, target).await
}

async fn hands(stopped: Arc<AtomicBool>, target: Target) -> Result<(), Failed> {
    tokio::task::spawn_blocking(move || {
        let mut hands = Hands::new(stopped)?;
        match target {
            Target::Thing(_, Some(text)) => hands.replace(&text),
            Target::Thing(thing, None) => hands.click(thing.middle.ok_or(Failed::Changed)?, false, false),
            Target::Point { at, double, right } => hands.click(at, double, right),
            Target::Text(text) => hands.write(&text),
            Target::Keys(keys) => hands.keys(&keys),
            Target::Wheel { at, turns } => hands.wheel(at, turns),
        }
    })
    .await
    .map_err(system)?
}
