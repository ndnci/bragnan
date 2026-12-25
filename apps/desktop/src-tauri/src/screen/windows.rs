//! Windows: the screen with xcap, the words of a window with UI Automation. Both may wait for another program:
//! never on a thread that serves the app.

use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::time::{Duration, Instant};

use bragnan_computer::answer::Failed;
use sysinfo::{Pid, ProcessRefreshKind, ProcessesToUpdate, System};
use uiautomation::inputs::Mouse;
use uiautomation::patterns::{UIInvokePattern, UITextPattern, UITogglePattern, UIValuePattern};
use uiautomation::types::{ControlType, Handle, Point};
use uiautomation::{UIAutomation, UIElement, UITreeWalker};

use super::hands::{Hands, Target, typed_in, writes};
use super::{Area, Last, Seen, Shown, THINGS, Thing, WORDS};

/// A window with thousands of things does not hold the look longer than this.
const LONG: Duration = Duration::from_secs(3);
const DEEP: usize = 40;

fn system(e: impl std::fmt::Display) -> Failed {
    Failed::System { said: e.to_string() }
}

/// The programs that run, by their file: what a window calls its program may be another name, or be translated.
struct Programs(System);

impl Programs {
    /// When they cannot be read, nothing says which windows keep passwords: nothing is shown then.
    fn now() -> Result<Self, Failed> {
        let mut all = System::new().map_err(system)?;
        all.refresh_processes_specifics(ProcessesToUpdate::All, true, ProcessRefreshKind::nothing());
        Ok(Self(all))
    }

    fn file(&self, pid: u32) -> String {
        let program = self.0.process(Pid::from_u32(pid));
        program
            .map(|p| p.name().to_string_lossy().into_owned())
            .unwrap_or_default()
    }

    /// While a session is locked, Windows shows its sign-in screen on a desktop that no window tells of: the program
    /// that draws it runs then, and not otherwise.
    fn locked(&self) -> bool {
        let own = sysinfo::get_current_pid().ok().and_then(|p| self.0.process(p));
        let own = own.and_then(sysinfo::Process::session_id);
        self.0.processes().values().any(|p| {
            // cspell:ignore logonui
            p.name().eq_ignore_ascii_case("logonui.exe")
                && (own.is_none() || p.session_id().is_none() || p.session_id() == own)
        })
    }
}

/// Everything that is over the desktop, menus and panels without a title included: only to cover what belongs to a
/// program that keeps passwords.
fn everything(programs: &Programs) -> uiautomation::Result<Vec<Shown>> {
    let automation = UIAutomation::new()?;
    let walker = automation.get_raw_view_walker()?;
    let began = Instant::now();
    let mut all = Vec::new();
    let mut next = walker.get_first_child(&automation.get_root_element()?).ok();
    while let Some(w) = next.filter(|_| began.elapsed() < LONG) {
        if let Ok(area) = w.get_bounding_rectangle()
            && let (Ok(width), Ok(height)) = (area.get_width().try_into(), area.get_height().try_into())
        {
            let file = w
                .get_process_id()
                .map(|pid| programs.file(pid))
                .unwrap_or_default();
            all.push(Shown {
                app: file.clone(),
                file,
                title: w.get_name().unwrap_or_default(),
                area: Area {
                    x: area.get_left(),
                    y: area.get_top(),
                    width,
                    height,
                },
                loose: true,
                ..Shown::default()
            });
        }
        next = walker.get_next_sibling(&w).ok();
    }
    Ok(all)
}

/// Those that show, from the highest to the lowest, with the one the person works in.
fn windows(programs: &Programs) -> Result<(Vec<Shown>, Option<xcap::Window>), Failed> {
    let mut all: Vec<(i32, Shown, xcap::Window)> = Vec::new();
    for w in xcap::Window::all().map_err(system)? {
        if w.is_minimized().unwrap_or(false) {
            continue;
        }
        // One that cannot be known is not left out: its place is covered or not by what it says of itself.
        let app = w.app_name().unwrap_or_default();
        let title = w.title().unwrap_or_default();
        let (Ok(x), Ok(y), Ok(width), Ok(height)) = (w.x(), w.y(), w.width(), w.height()) else {
            continue;
        };
        let area = Area { x, y, width, height };
        let file = w.pid().map(|pid| programs.file(pid)).unwrap_or_default();
        all.push((
            w.z().unwrap_or(0),
            Shown {
                id: w.id().map(u64::from).unwrap_or_default(),
                app,
                file,
                title,
                area,
                ..Shown::default()
            },
            w,
        ));
    }
    all.sort_by_key(|(z, _, _)| std::cmp::Reverse(*z));
    // Parts of the system that are always above everything are not what the person works in.
    let front = all
        .iter()
        .position(|(_, _, w)| w.is_focused().unwrap_or(false))
        .or_else(|| all.iter().position(|(_, s, _)| !s.title.is_empty()));
    let first = front.and_then(|at| all.get_mut(at)).map(|(_, shown, w)| {
        shown.active = true;
        w.clone()
    });
    Ok((all.into_iter().map(|(_, s, _)| s).collect(), first))
}

fn locked(programs: &Programs, windows: &[Shown]) -> bool {
    // cspell:ignore lockapp
    let curtain = |w: &Shown| w.file.eq_ignore_ascii_case("lockapp.exe");
    programs.locked() || windows.iter().any(curtain)
}

pub fn look() -> Result<Seen, Failed> {
    let programs = Programs::now()?;
    let (before, front) = windows(&programs)?;
    if locked(&programs, &before) {
        return Err(Failed::Locked);
    }
    let monitor = match &front {
        Some(w) => w.current_monitor(),
        None => xcap::Monitor::from_point(0, 0),
    }
    .map_err(system)?;
    let mut also = everything(&programs).map_err(system)?;
    let picture = monitor.capture_image().map_err(system)?;
    let area = Area {
        x: monitor.x().map_err(system)?,
        y: monitor.y().map_err(system)?,
        width: picture.width(),
        height: picture.height(),
    };
    let programs = Programs::now()?;
    let (after, _) = windows(&programs)?;
    also.extend(after);
    also.extend(everything(&programs).map_err(system)?);
    let (things, more) = match front.as_ref().and_then(|w| w.id().ok()) {
        Some(id) if !before.iter().any(|w| w.active && w.secret()) => things(id).unwrap_or_default(),
        _ => Default::default(),
    };
    // Locked meanwhile: what was read may be behind the lock.
    if locked(&Programs::now()?, &also) {
        return Err(Failed::Locked);
    }
    Ok(Seen {
        picture: image::DynamicImage::ImageRgba8(picture).to_rgb8(),
        area,
        windows: before,
        also,
        things,
        more,
        pointer: pointer(),
    })
}

struct Walk {
    walker: UITreeWalker,
    began: Instant,
    things: Vec<Thing>,
    more: bool,
}

impl Walk {
    fn walk(&mut self, element: &UIElement, deep: usize) {
        if self.things.len() >= THINGS || self.began.elapsed() > LONG || deep > DEEP {
            self.more = true;
            return;
        }
        if element.is_offscreen().unwrap_or(false) {
            return;
        }
        self.things.extend(thing(element));
        let mut child = self.walker.get_first_child(element).ok();
        while let Some(c) = child {
            self.walk(&c, deep + 1);
            if self.more {
                return;
            }
            child = self.walker.get_next_sibling(&c).ok();
        }
    }
}

/// What an element says of itself, when it says something. What a password field holds is never read.
fn thing(element: &UIElement) -> Option<Thing> {
    let name = element.get_name().unwrap_or_default();
    let kind = element.get_control_type().ok()?;
    let secret = element.is_password().unwrap_or(kind == ControlType::Edit);
    let holds = match kind {
        ControlType::Edit | ControlType::ComboBox | ControlType::Spinner | ControlType::Document
            if !secret =>
        {
            held(element)
        }
        _ => None,
    };
    if name.trim().is_empty() && holds.is_none() && kind != ControlType::Edit {
        return None;
    }
    let area = element.get_bounding_rectangle().ok()?;
    let middle = (area.get_width() > 0 && area.get_height() > 0).then(|| {
        (
            area.get_left() + area.get_width() / 2,
            area.get_top() + area.get_height() / 2,
        )
    });
    Some(Thing {
        kind: called(element, kind),
        name,
        holds,
        middle,
        secret,
    })
}

fn called(element: &UIElement, kind: ControlType) -> String {
    element
        .get_localized_control_type()
        .unwrap_or_else(|_| format!("{kind:?}"))
}

fn held(element: &UIElement) -> Option<String> {
    let value = element
        .get_pattern::<UIValuePattern>()
        .and_then(|p| p.get_value())
        .or_else(|_| {
            let text = element.get_pattern::<UITextPattern>()?;
            text.get_document_range()?
                .get_text(i32::try_from(WORDS).unwrap_or(i32::MAX))
        });
    value.ok().filter(|v| !v.trim().is_empty())
}

fn things(window: u32) -> uiautomation::Result<(Vec<Thing>, bool)> {
    let automation = UIAutomation::new()?;
    let root = automation.element_from_handle(Handle::from(isize::try_from(window).unwrap_or_default()))?;
    let mut walk = Walk {
        walker: automation.get_control_view_walker()?,
        began: Instant::now(),
        things: Vec::new(),
        more: false,
    };
    walk.walk(&root, 0);
    Ok((walk.things, walk.more))
}

// ── The mouse and the keyboard ──────────────────────────────────────────────

fn pointer() -> Option<(i32, i32)> {
    let at = Mouse::get_cursor_pos().ok()?;
    Some((at.get_x(), at.get_y()))
}

/// What is there now, for what is done to compare it each time.
pub struct Eyes;

impl Eyes {
    /// With the menus and panels, when `all`: they are those that are not among the windows, and are smaller than a
    /// screen, which the desktop itself is not.
    pub fn windows(&self, all: bool) -> Result<Vec<Shown>, Failed> {
        let programs = Programs::now()?;
        let (there, _) = windows(&programs)?;
        if !all {
            return Ok(there);
        }
        let monitors = xcap::Monitor::all().map_err(system)?;
        let whole = |w: &Shown| {
            monitors.iter().any(|m| {
                let size = m.width().and_then(|width| Ok((width, m.height()?)));
                size.is_ok_and(|(width, height)| w.area.width >= width && w.area.height >= height)
            })
        };
        let known = |w: &Shown| there.iter().any(|t| t.title == w.title && t.file == w.file);
        let mut seen = everything(&programs).map_err(system)?;
        seen.retain(|w| !known(w) && !whole(w));
        seen.extend(there);
        Ok(seen)
    }

    pub fn pointer(&self) -> Option<(i32, i32)> {
        pointer()
    }
}

pub async fn act(last: Last, target: Target, stopped: Arc<AtomicBool>) -> Result<(), Failed> {
    tokio::task::spawn_blocking(move || done(last, target, stopped))
        .await
        .map_err(system)?
}

fn done(last: Last, target: Target, stopped: Arc<AtomicBool>) -> Result<(), Failed> {
    let programs = Programs::now()?;
    if locked(&programs, &windows(&programs)?.0) {
        return Err(Failed::Locked);
    }
    let mut hands = Hands::new(last, Eyes, stopped)?;
    let automation = UIAutomation::new().map_err(system)?;
    match target {
        Target::Thing(thing, None) => press(&automation, &mut hands, &thing)?,
        Target::Thing(thing, Some(text)) => fill(&automation, &mut hands, &thing, &text)?,
        Target::Point { at, double, right } => hands.click(at, double, right)?,
        Target::Wheel { at, turns } => hands.wheel(at, turns)?,
        Target::Text(text) => write(&automation, &mut hands, &text)?,
        Target::Keys(keys) => {
            focus(&automation, writes(&keys))?;
            hands.keys(&keys)?;
        }
    }
    hands.ends()
}

/// What was seen, where it was: what is under a point may be the picture or the words inside a button, and the button
/// is around them. Anything else there is not what the order names.
fn again(automation: &UIAutomation, thing: &Thing) -> Result<(UIElement, (i32, i32)), Failed> {
    let (x, y) = thing.middle.ok_or(Failed::Changed)?;
    let walker = automation.get_control_view_walker().map_err(system)?;
    let mut next = automation.element_from_point(Point::new(x, y)).ok();
    for _ in 0..DEEP {
        let Some(element) = next else { break };
        if element.is_password().unwrap_or(true) {
            return Err(Failed::Password);
        }
        let same = element.get_name().unwrap_or_default() == thing.name
            && element
                .get_control_type()
                .is_ok_and(|kind| called(&element, kind) == thing.kind);
        if same {
            return Ok((element, (x, y)));
        }
        next = walker.get_parent(&element).ok();
    }
    Err(Failed::Changed)
}

fn press(automation: &UIAutomation, hands: &mut Hands, thing: &Thing) -> Result<(), Failed> {
    let (element, at) = again(automation, thing)?;
    if let Ok(button) = element.get_pattern::<UIInvokePattern>() {
        hands.go(Some(at))?;
        if button.invoke().is_ok() {
            return Ok(());
        }
    } else if let Ok(switch) = element.get_pattern::<UITogglePattern>() {
        hands.go(Some(at))?;
        if switch.toggle().is_ok() {
            return Ok(());
        }
    }
    hands.click(at, false, false)
}

fn fill(automation: &UIAutomation, hands: &mut Hands, thing: &Thing, text: &str) -> Result<(), Failed> {
    let (element, at) = again(automation, thing)?;
    hands.go(Some(at))?;
    let set = element
        .get_pattern::<UIValuePattern>()
        .and_then(|p| p.set_value(text));
    if set.is_ok() {
        return Ok(());
    }
    element.set_focus().map_err(system)?;
    focus(automation, true)?;
    hands.empty()?;
    write(automation, hands, text)
}

/// What has the focus may be written in, or gets no more than an order.
fn focus(automation: &UIAutomation, writes: bool) -> Result<Option<UIElement>, Failed> {
    // A window that has it itself does not say which of its fields will get what is typed.
    let says = |e: &UIElement| {
        e.get_control_type()
            .is_ok_and(|k| !matches!(k, ControlType::Window | ControlType::Pane))
    };
    let element = automation.get_focused_element().ok().filter(says);
    let thing = element.as_ref().map(|e| Thing {
        // Its class names a terminal in every language.
        kind: format!(
            "{} {}",
            e.get_classname().unwrap_or_default(),
            e.get_localized_control_type().unwrap_or_default()
        ),
        secret: e.is_password().unwrap_or(true),
        ..Thing::default()
    });
    typed_in(thing.as_ref(), writes)?;
    Ok(element)
}

/// Line after line: an Enter may lead to another field, or another page, where a password is asked.
fn write(automation: &UIAutomation, hands: &mut Hands, text: &str) -> Result<(), Failed> {
    let into = focus(automation, true)?.ok_or(Failed::Unsure)?;
    for (n, line) in text.split('\n').enumerate() {
        if n > 0 {
            hands.enter()?;
            let now = focus(automation, true)?.ok_or(Failed::Unsure)?;
            if !automation.compare_elements(&into, &now).unwrap_or(false) {
                return Err(Failed::Changed);
            }
        }
        hands.write(line)?;
    }
    Ok(())
}
