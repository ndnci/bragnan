//! Windows: the screen with xcap, the words of a window with UI Automation. Both may wait for another program:
//! never on a thread that serves the app.

use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::time::{Duration, Instant};

use bragnan_computer::answer::Failed;
use uiautomation::patterns::{UIInvokePattern, UITextPattern, UITogglePattern, UIValuePattern};
use uiautomation::types::{ControlType, Handle, Point};
use uiautomation::{UIAutomation, UIElement, UITreeWalker};

use super::hands::{Hands, Target, typed_in};
use super::{Area, Last, Seen, Shown, THINGS, Thing, WORDS};

/// A window with thousands of things does not hold the look longer than this.
const LONG: Duration = Duration::from_secs(3);
const DEEP: usize = 40;

fn system(e: impl std::fmt::Display) -> Failed {
    Failed::System { said: e.to_string() }
}

/// Those that show, the front one first, with the front one itself.
fn windows() -> Result<(Vec<Shown>, Option<xcap::Window>), Failed> {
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
        all.push((w.z().unwrap_or(0), Shown { app, title, area }, w));
    }
    all.sort_by_key(|(z, _, _)| std::cmp::Reverse(*z));
    // Parts of the system that are always above everything are not what the person works in.
    let front = all
        .iter()
        .position(|(_, _, w)| w.is_focused().unwrap_or(false))
        .or_else(|| all.iter().position(|(_, s, _)| !s.title.is_empty()));
    if let Some(front) = front {
        let it = all.remove(front);
        all.insert(0, it);
    }
    let first = front.and(all.first()).map(|(_, _, w)| w.clone());
    Ok((all.into_iter().map(|(_, s, _)| s).collect(), first))
}

fn locked(windows: &[Shown]) -> bool {
    windows.iter().any(|w| {
        let app = w.app.to_lowercase();
        // cspell:ignore lockapp logonui
        ["lockapp", "logonui"].iter().any(|l| app.contains(l))
    })
}

pub fn look() -> Result<Seen, Failed> {
    let (before, front) = windows()?;
    if locked(&before) {
        return Err(Failed::Locked);
    }
    let monitor = match &front {
        Some(w) => w.current_monitor(),
        None => xcap::Monitor::from_point(0, 0),
    }
    .map_err(system)?;
    let picture = monitor.capture_image().map_err(system)?;
    let area = Area {
        x: monitor.x().map_err(system)?,
        y: monitor.y().map_err(system)?,
        width: picture.width(),
        height: picture.height(),
    };
    let (also, _) = windows()?;
    let (things, more) = match front.as_ref().and_then(|w| w.id().ok()) {
        Some(id) if !before.first().is_some_and(Shown::secret) => things(id).unwrap_or_default(),
        _ => Default::default(),
    };
    Ok(Seen {
        picture: image::DynamicImage::ImageRgba8(picture).to_rgb8(),
        area,
        windows: before,
        also,
        things,
        more,
        pointer: Hands::new(Arc::default()).ok().and_then(|h| h.pointer()),
    })
}

struct Walk {
    walker: UITreeWalker,
    began: Instant,
    things: Vec<Thing>,
    more: bool,
}

impl Walk {
    fn into(&mut self, element: &UIElement, deep: usize) {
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
            self.into(&c, deep + 1);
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
        kind: element
            .get_localized_control_type()
            .unwrap_or_else(|_| format!("{kind:?}")),
        name,
        holds,
        middle,
        secret,
        focused: element.has_keyboard_focus().unwrap_or(false),
    })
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
    walk.into(&root, 0);
    Ok((walk.things, walk.more))
}

// ── The mouse and the keyboard ──────────────────────────────────────────────

pub async fn act(last: Last, target: Target, stopped: Arc<AtomicBool>) -> Result<(), Failed> {
    tokio::task::spawn_blocking(move || done(&last, target, stopped))
        .await
        .map_err(system)?
}

fn done(last: &Last, target: Target, stopped: Arc<AtomicBool>) -> Result<(), Failed> {
    let mut hands = Hands::new(stopped)?;
    let (now, _) = windows()?;
    if locked(&now) {
        return Err(Failed::Locked);
    }
    last.same(&now, hands.pointer(), target.at())?;
    let automation = UIAutomation::new().map_err(system)?;
    match target {
        Target::Thing(thing, text) => {
            let (x, y) = thing.middle.ok_or(Failed::Changed)?;
            let element = automation
                .element_from_point(Point::new(x, y))
                .map_err(|_| Failed::Changed)?;
            if element.is_password().unwrap_or(true) {
                return Err(Failed::Password);
            }
            // What is there may be the picture or the text inside a button: then only the mouse knows.
            let same = element.get_name().is_ok_and(|n| n == thing.name);
            match text {
                None => {
                    let pressed = same
                        && (element
                            .get_pattern::<UIInvokePattern>()
                            .and_then(|p| p.invoke())
                            .is_ok()
                            || element
                                .get_pattern::<UITogglePattern>()
                                .and_then(|p| p.toggle())
                                .is_ok());
                    if pressed {
                        Ok(())
                    } else {
                        hands.click((x, y), false, false)
                    }
                }
                Some(_) if !same => Err(Failed::Changed),
                Some(text) => {
                    let set = element
                        .get_pattern::<UIValuePattern>()
                        .and_then(|p| p.set_value(&text));
                    if set.is_ok() {
                        return Ok(());
                    }
                    element.set_focus().map_err(system)?;
                    hands.replace(&text)
                }
            }
        }
        Target::Point { at, double, right } => hands.click(at, double, right),
        Target::Wheel { at, turns } => hands.wheel(at, turns),
        Target::Text(text) => {
            typed_in(&focused(&automation))?;
            hands.write(&text)
        }
        Target::Keys(keys) => {
            typed_in(&focused(&automation))?;
            hands.keys(&keys)
        }
    }
}

fn focused(automation: &UIAutomation) -> Vec<Thing> {
    let element = automation.get_focused_element().ok();
    let thing = element.map(|e| Thing {
        kind: e.get_classname().unwrap_or_default(),
        secret: e.is_password().unwrap_or(false),
        focused: true,
        ..Thing::default()
    });
    thing.into_iter().collect()
}
