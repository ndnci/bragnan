//! The mouse and the keyboard (ADR-0147). What an order names is compared with what was seen last and with what is
//! there now: a window that changed, a pointer that the person moved, and nothing is done.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use bragnan_computer::answer::Failed;
use bragnan_computer::order::{Act, Key, Keys, Named};
use enigo::{Axis, Button, Coordinate, Direction, Enigo, Keyboard as _, Mouse as _, Settings};

#[cfg(target_os = "linux")]
use super::linux as system;
#[cfg(windows)]
use super::windows as system;
use super::{Last, Shown, Thing, front, same_name};

/// What was seen longer ago is looked at again first.
const FRESH: Duration = Duration::from_secs(120);
/// A text is written by pieces: a stop does not wait for its end.
const PIECE: usize = 20;
/// Between what the mouse does, for the window to follow.
const FOLLOWS: Duration = Duration::from_millis(60);

/// How far from where it was sent the pointer may be.
const NEAR: u32 = 2;

/// What an act is done on, once compared with what was seen.
#[derive(Debug, Clone)]
pub enum Target {
    /// Something that has a number, and the text to put in it.
    Thing(Thing, Option<String>),
    Point {
        at: (i32, i32),
        double: bool,
        right: bool,
    },
    Text(String),
    Keys(Keys),
    Wheel {
        at: (i32, i32),
        turns: i32,
    },
}

#[cfg(test)]
impl Target {
    /// Where on the screen, when it is known.
    pub fn at(&self) -> Option<(i32, i32)> {
        match self {
            Self::Thing(thing, _) => thing.middle,
            Self::Point { at, .. } | Self::Wheel { at, .. } => Some(*at),
            Self::Text(_) | Self::Keys(_) => None,
        }
    }
}

impl Last {
    fn target(&self, act: &Act) -> Result<Target, Failed> {
        if self.at.elapsed() > FRESH {
            return Err(Failed::Changed);
        }
        let thing = |item: u32, name: &str| {
            let at = usize::try_from(item).ok().and_then(|n| n.checked_sub(1));
            let thing = at.and_then(|n| self.things.get(n)).ok_or(Failed::Changed)?;
            // The number of one and the name of another: it is not what the assistant thinks.
            if !same_name(&thing.name, name) {
                return Err(Failed::Changed);
            }
            if thing.secret {
                return Err(Failed::Password);
            }
            Ok(thing.clone())
        };
        Ok(match act {
            Act::Press { item, name } => Target::Thing(thing(*item, name)?, None),
            Act::Fill { item, name, text } => Target::Thing(thing(*item, name)?, Some(text.clone())),
            Act::Click {
                x, y, double, right, ..
            } => Target::Point {
                at: self.there(*x, *y)?,
                double: *double,
                right: *right,
            },
            Act::Scroll { x, y, turns } => Target::Wheel {
                at: self.there(*x, *y)?,
                turns: *turns,
            },
            Act::Type { text } => Target::Text(text.clone()),
            Act::Keys { keys } => Target::Keys(Keys::read(keys).ok_or(Failed::Content)?),
        })
    }

    /// A place of the picture, on the screen.
    fn there(&self, x: i32, y: i32) -> Result<(i32, i32), Failed> {
        let inside = |v: i32, most: u32| u32::try_from(v).is_ok_and(|v| v < most);
        if !inside(x, self.size.0) || !inside(y, self.size.1) {
            return Err(Failed::Content);
        }
        #[allow(clippy::cast_possible_truncation)]
        let back = |v: i32| (f64::from(v) / self.scale).round() as i32;
        Ok((self.area.x + back(x), self.area.y + back(y)))
    }

    /// Whether the front window is still the one that was seen, where it was, and what is reached is not out of hand.
    /// `windows` are those that show now, from the highest to the lowest. Once something was done, its title may be
    /// another ([`Self::again`]): it is what was done that changed it.
    pub(super) fn same(
        &self,
        windows: &[Shown],
        pointer: Option<(i32, i32)>,
        at: Option<(i32, i32)>,
    ) -> Result<(), Failed> {
        self.again(windows, pointer, at)?;
        let title = |w: &Shown| w.title.clone();
        match front(windows).map(title) == self.front.as_ref().map(title) {
            true => Ok(()),
            false => Err(Failed::Changed),
        }
    }

    fn again(
        &self,
        windows: &[Shown],
        pointer: Option<(i32, i32)>,
        at: Option<(i32, i32)>,
    ) -> Result<(), Failed> {
        let front = front(windows).ok_or(Failed::Changed)?;
        // The band is above everything: a click there would be one on its button.
        let band = |at| windows.iter().any(|w| w.band() && w.area.holds(at));
        if front.closed() || at.is_some_and(band) {
            return Err(Failed::Closed);
        }
        let same = self
            .front
            .as_ref()
            .is_some_and(|seen| seen.id == front.id && seen.app == front.app && seen.area == front.area);
        if !same {
            return Err(Failed::Changed);
        }
        if self.pointer.is_some() && pointer.is_some() && self.pointer != pointer {
            return Err(Failed::Moved);
        }
        // Down to the window that would get it. A menu or a panel above it may be larger than what it shows.
        for w in windows.iter().filter(|w| at.is_some_and(|at| w.area.holds(at))) {
            if w.closed() {
                return Err(Failed::Closed);
            }
            if !w.loose {
                break;
            }
        }
        Ok(())
    }
}

/// What is typed goes to what has the focus: never a password, never a terminal inside another window, and nowhere
/// when nobody says where. Keys that only move or give an order may still be pressed then.
pub fn typed_in(focused: Option<&Thing>, writes: bool) -> Result<(), Failed> {
    match focused {
        None if writes => Err(Failed::Unsure),
        None => Ok(()),
        Some(thing) if thing.secret => Err(Failed::Password),
        Some(thing) if thing.kind.to_lowercase().contains("term") => Err(Failed::Closed),
        Some(_) => Ok(()),
    }
}

/// Whether these keys write something: a letter alone, or what was copied.
pub fn writes(keys: &Keys) -> bool {
    match keys.key {
        Key::Char(c) => (!keys.ctrl && !keys.alt) || (keys.ctrl && c.eq_ignore_ascii_case(&'v')),
        Key::Named(Named::Space | Named::Backspace | Named::Delete) => true,
        Key::Named(Named::Enter | Named::Tab) | Key::Named(_) | Key::Function(_) => false,
    }
}

/// Dropped with the order that is stopped: what is being written ends there.
struct Stops(Arc<AtomicBool>);

impl Drop for Stops {
    fn drop(&mut self) {
        self.0.store(true, Ordering::SeqCst);
    }
}

pub async fn act(last: Last, act: &Act) -> Result<(), Failed> {
    let target = last.target(act)?;
    let stopped = Arc::new(AtomicBool::new(false));
    let _stops = Stops(stopped.clone());
    system::act(last, target, stopped).await
}

pub struct Hands {
    enigo: Enigo,
    stopped: Arc<AtomicBool>,
    eyes: system::Eyes,
    last: Last,
    /// Something was done already.
    begun: bool,
}

fn failed(e: impl std::fmt::Display) -> Failed {
    Failed::System { said: e.to_string() }
}

impl Hands {
    pub fn new(last: Last, eyes: system::Eyes, stopped: Arc<AtomicBool>) -> Result<Self, Failed> {
        let enigo = Enigo::new(&Settings::default()).map_err(failed)?;
        Ok(Self {
            enigo,
            stopped,
            eyes,
            last,
            begun: false,
        })
    }

    /// Asked before each thing that is done, and not once for all: a person who takes the mouse, or a window that comes
    /// in front, ends it there.
    pub fn go(&mut self, at: Option<(i32, i32)>) -> Result<(), Failed> {
        if self.stopped.load(Ordering::SeqCst) {
            return Err(Failed::Stopped);
        }
        let there = self.eyes.windows(at.is_some())?;
        let pointer = self.eyes.pointer();
        match self.begun {
            true => self.last.again(&there, pointer, at)?,
            false => self.last.same(&there, pointer, at)?,
        }
        // Read again: a stop may have come while the windows were asked.
        if self.stopped.load(Ordering::SeqCst) {
            return Err(Failed::Stopped);
        }
        self.begun = true;
        Ok(())
    }

    /// The person did not move the mouse while it was done.
    pub fn ends(&self) -> Result<(), Failed> {
        let now = self.eyes.pointer();
        match self.last.pointer.is_some() && now.is_some() && now != self.last.pointer {
            true => Err(Failed::Moved),
            false => Ok(()),
        }
    }

    /// Moves the pointer there, where it is expected from now on.
    fn point(&mut self, (x, y): (i32, i32)) -> Result<(), Failed> {
        self.go(Some((x, y)))?;
        self.enigo.move_mouse(x, y, Coordinate::Abs).map_err(failed)?;
        std::thread::sleep(FOLLOWS);
        // Windows counts places in its own way, and may be a point or two away: further, it is the person.
        let now = self.eyes.pointer();
        let near = |(a, b): (i32, i32)| a.abs_diff(x) <= NEAR && b.abs_diff(y) <= NEAR;
        if !now.is_none_or(near) {
            return Err(Failed::Moved);
        }
        self.last.pointer = now.or(Some((x, y)));
        // What is under it may have come with it.
        self.go(Some((x, y)))
    }

    pub fn click(&mut self, at: (i32, i32), double: bool, right: bool) -> Result<(), Failed> {
        self.point(at)?;
        let button = if right { Button::Right } else { Button::Left };
        for _ in 0..if double { 2 } else { 1 } {
            self.enigo.button(button, Direction::Click).map_err(failed)?;
        }
        Ok(())
    }

    pub fn wheel(&mut self, at: (i32, i32), turns: i32) -> Result<(), Failed> {
        self.point(at)?;
        self.enigo.scroll(turns, Axis::Vertical).map_err(failed)
    }

    /// One line, without its end: what comes after an Enter is another place, which is looked at first.
    pub fn write(&mut self, line: &str) -> Result<(), Failed> {
        let mut left = line;
        while !left.is_empty() {
            let end = left.char_indices().nth(PIECE).map_or(left.len(), |(at, _)| at);
            let (piece, rest) = left.split_at(end);
            self.go(None)?;
            self.enigo.text(piece).map_err(failed)?;
            left = rest;
        }
        Ok(())
    }

    pub fn enter(&mut self) -> Result<(), Failed> {
        self.go(None)?;
        self.enigo
            .key(enigo::Key::Return, Direction::Click)
            .map_err(failed)?;
        std::thread::sleep(FOLLOWS);
        Ok(())
    }

    pub fn keys(&mut self, keys: &Keys) -> Result<(), Failed> {
        self.go(None)?;
        let held = [
            (keys.ctrl, enigo::Key::Control),
            (keys.alt, enigo::Key::Alt),
            (keys.shift, enigo::Key::Shift),
        ];
        let held: Vec<enigo::Key> = held.into_iter().filter(|(on, _)| *on).map(|(_, k)| k).collect();
        let mut pressed = Ok(());
        for key in &held {
            pressed = pressed.and(self.enigo.key(*key, Direction::Press));
        }
        pressed = pressed.and_then(|()| self.enigo.key(named(keys.key), Direction::Click));
        // Whatever happened: a key that stays down would change all that the person types next.
        for key in held.iter().rev() {
            pressed = self.enigo.key(*key, Direction::Release).and(pressed);
        }
        pressed.map_err(failed)
    }

    /// Takes away what the field holds, which has the focus.
    pub fn empty(&mut self) -> Result<(), Failed> {
        self.keys(&Keys {
            ctrl: true,
            alt: false,
            shift: false,
            key: Key::Char('a'),
        })?;
        self.go(None)?;
        self.enigo
            .key(enigo::Key::Delete, Direction::Click)
            .map_err(failed)
    }
}

fn named(key: Key) -> enigo::Key {
    use enigo::Key as K;
    match key {
        Key::Char(c) => K::Unicode(c),
        Key::Function(n) => {
            const ALL: [K; 12] = [
                K::F1,
                K::F2,
                K::F3,
                K::F4,
                K::F5,
                K::F6,
                K::F7,
                K::F8,
                K::F9,
                K::F10,
                K::F11,
                K::F12,
            ];
            ALL[usize::from(n.clamp(1, 12)) - 1]
        }
        Key::Named(named) => match named {
            Named::Enter => K::Return,
            Named::Tab => K::Tab,
            Named::Escape => K::Escape,
            Named::Space => K::Space,
            Named::Backspace => K::Backspace,
            Named::Delete => K::Delete,
            Named::Home => K::Home,
            Named::End => K::End,
            Named::PageUp => K::PageUp,
            Named::PageDown => K::PageDown,
            Named::Up => K::UpArrow,
            Named::Down => K::DownArrow,
            Named::Left => K::LeftArrow,
            Named::Right => K::RightArrow,
        },
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use std::time::Instant;

    use super::super::Area;
    use super::*;

    fn window(app: &str, title: &str, x: i32) -> Shown {
        Shown {
            app: app.into(),
            title: title.into(),
            area: Area {
                x,
                y: 0,
                width: 500,
                height: 500,
            },
            ..Shown::default()
        }
    }

    fn last() -> Last {
        let thing = |name: &str, secret| Thing {
            kind: "button".into(),
            name: name.into(),
            secret,
            middle: Some((1100, 40)),
            ..Thing::default()
        };
        Last {
            at: Instant::now(),
            front: Some(window("editor", "a.txt", 0)),
            area: Area {
                x: 1000,
                y: 0,
                width: 2800,
                height: 1000,
            },
            scale: 0.5,
            size: (1400, 500),
            things: vec![thing("Send", false), thing("Password", true)],
            pointer: Some((5, 5)),
        }
    }

    fn press(item: u32, name: &str) -> Act {
        Act::Press {
            item,
            name: name.into(),
        }
    }

    fn click(x: i32, y: i32) -> Act {
        Act::Click {
            x,
            y,
            name: "there".into(),
            double: false,
            right: false,
        }
    }

    #[test]
    fn an_act_is_done_on_what_was_seen_or_not_at_all() {
        let mut last = last();
        assert_eq!(last.target(&press(1, "Send")).unwrap().at(), Some((1100, 40)));
        for (act, why) in [
            (press(1, "Delete"), Failed::Changed),
            (press(3, "Send"), Failed::Changed),
            (press(0, "Send"), Failed::Changed),
            (press(2, "Password"), Failed::Password),
            (click(1400, 0), Failed::Content),
            (click(0, -1), Failed::Content),
        ] {
            assert_eq!(last.target(&act).unwrap_err(), why, "{act:?}");
        }
        assert_eq!(last.target(&click(100, 50)).unwrap().at(), Some((1200, 100)));
        last.things[0].name = format!("Send\u{200b} {}", "a".repeat(500));
        let told = format!("Send\u{fffd} {}…", "a".repeat(190));
        assert!(last.target(&press(1, &told)).is_ok(), "a name that was cut");
        assert!(last.target(&press(1, "Send")).is_err());
        last.things[0].name = "×".into();
        assert!(last.target(&press(1, "×")).is_ok());
        assert!(last.target(&press(1, "+")).is_err());
        last.things[0].name = "Send".into();
        last.at = Instant::now().checked_sub(FRESH * 2).unwrap();
        assert_eq!(last.target(&press(1, "Send")).unwrap_err(), Failed::Changed);
    }

    #[test]
    fn a_window_that_changed_or_a_person_who_moves_the_mouse_ends_it() {
        let mut last = last();
        let here = Some((5, 5));
        let there = [window("editor", "a.txt", 0), window("KeePassXC", "Vault", 400)];
        assert_eq!(last.same(&there, here, Some((450, 10))), Ok(()), "it is above");
        assert_eq!(last.same(&there, here, Some((600, 10))), Err(Failed::Closed));
        assert_eq!(last.same(&there, Some((6, 5)), None), Err(Failed::Moved));
        last.answered();
        assert_eq!(
            last.same(&there, Some((6, 5)), None),
            Ok(()),
            "they answered a question"
        );
        assert_eq!(
            last.same(&[window("editor", "b.txt", 0)], here, None),
            Err(Failed::Changed)
        );
        assert_eq!(
            last.same(&[window("xterm", "a.txt", 0)], here, None),
            Err(Failed::Closed)
        );
        assert_eq!(last.same(&[], here, None), Err(Failed::Changed));
        let band = window("bragnan-desktop", super::super::BAND, 0);
        let with = [band, window("editor", "a.txt", 0)];
        assert_eq!(last.same(&with, here, None), Ok(()), "the band is not in front");
        assert_eq!(last.same(&with, here, Some((450, 10))), Err(Failed::Closed));
    }

    #[test]
    fn what_is_above_the_window_counts() {
        let last = last();
        let here = Some((5, 5));
        // Kept above by its person, while they work in the one below.
        let mut works = window("editor", "a.txt", 0);
        works.active = true;
        let mut last_ = last.clone();
        last_.front = Some(works.clone());
        let there = [window("KeePassXC", "Vault", 400), works.clone()];
        assert_eq!(last_.same(&there, here, Some((450, 10))), Err(Failed::Closed));
        assert_eq!(last_.same(&there, here, Some((10, 10))), Ok(()));
        // A menu that says nothing does not hide what is under it.
        let mut menu = window("", "", 300);
        menu.loose = true;
        let there = [menu, window("KeePassXC", "Vault", 400), works];
        assert_eq!(last_.same(&there, here, Some((450, 10))), Err(Failed::Closed));
    }

    #[test]
    fn a_window_that_moved_or_another_of_the_same_name_is_not_the_same() {
        let last = last();
        let here = Some((5, 5));
        assert_eq!(
            last.same(&[window("editor", "a.txt", 1)], here, None),
            Err(Failed::Changed)
        );
        let mut other = window("editor", "a.txt", 0);
        other.id = 7;
        assert_eq!(last.same(&[other], here, None), Err(Failed::Changed));
        // Its title says that it was written in.
        let written = [window("editor", "a.txt •", 0)];
        assert_eq!(last.same(&written, here, None), Err(Failed::Changed));
        assert_eq!(last.again(&written, here, None), Ok(()));
    }

    #[test]
    fn nothing_is_typed_where_a_password_goes() {
        let field = |kind: &str, secret| Thing {
            kind: kind.into(),
            secret,
            ..Thing::default()
        };
        let secret = field("password text", true);
        for writes in [true, false] {
            assert_eq!(typed_in(Some(&secret), writes), Err(Failed::Password));
            assert_eq!(
                typed_in(Some(&field("terminal", false)), writes),
                Err(Failed::Closed)
            );
            assert_eq!(typed_in(Some(&field("text", false)), writes), Ok(()));
        }
        // A program that does not say where the cursor is.
        assert_eq!(typed_in(None, true), Err(Failed::Unsure));
        assert_eq!(typed_in(None, false), Ok(()));
        for (keys, does) in [
            ("backspace", true),
            ("ctrl+v", true),
            ("ctrl+s", false),
            ("tab", false),
            ("f5", false),
        ] {
            assert_eq!(writes(&Keys::read(keys).unwrap()), does, "{keys}");
        }
    }
}
