// A part of a character code. cspell:ignore fffb
//! What an order does, as it is put to its person: nothing hidden, nothing that looks like something else. The
//! app, the desktop app and the terminal ask from here.

use std::path::Path;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use serde::Serialize;

use crate::agents;
use crate::order::What;

/// The text of a file to write is given up to here: beyond, how much there is.
const SHOWN: usize = 20_000;

/// Takes the place of what cannot be seen.
const MARK: char = '\u{fffd}';

/// A character that shows nothing, or that turns the text around it.
fn unseen(c: char) -> bool {
    matches!(c,
        '\u{ad}' | '\u{34f}' | '\u{61c}' | '\u{115f}' | '\u{1160}' | '\u{17b4}' | '\u{17b5}' | '\u{3164}' | '\u{feff}'
        | '\u{ffa0}'
        | '\u{180b}'..='\u{180f}'
        | '\u{200b}'..='\u{200f}'
        | '\u{2028}'..='\u{202e}'
        | '\u{2060}'..='\u{206f}'
        | '\u{fe00}'..='\u{fe0f}'
        | '\u{fff0}'..='\u{fffb}'
        | '\u{1d173}'..='\u{1d17a}'
        | '\u{e0000}'..='\u{e0fff}')
}

/// Nothing hidden: a character that shows nothing is replaced by a mark. Lines stay lines.
pub fn seen(text: &str) -> String {
    text.chars()
        .map(|c| match c {
            '\n' | '\t' => c,
            c if c.is_control() || unseen(c) => MARK,
            c => c,
        })
        .collect()
}

/// A path or an argument is one line: a new line in it must not look like another one.
pub fn on_a_line(text: &str) -> String {
    seen(text).replace(['\n', '\t'], &MARK.to_string())
}

pub fn path(path: &Path) -> String {
    on_a_line(&path.display().to_string())
}

/// An order, in the parts that a question shows.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct Said {
    /// One word, that each program has a text for.
    pub kind: &'static str,
    /// The paths, one by one.
    pub paths: Vec<String>,
    pub words: Option<String>,
    pub args: Vec<String>,
    pub starts_in: Option<String>,
    /// The text to write, when it is one that can be shown whole.
    pub text: Option<String>,
    /// The lines of that text: a window that scrolls does not show how far.
    pub lines: Option<usize>,
    /// The bytes to write.
    pub size: Option<usize>,
    /// What is done first with the mouse or the keyboard, in one word, and on what. The text it writes is in `text`.
    pub act: Option<&'static str>,
    pub first: Option<String>,
    /// The site of the page it is about.
    pub site: Option<String>,
    /// The coding agent it is about, by its name.
    pub agent: Option<String>,
}

impl Said {
    pub fn new(what: &What) -> Self {
        let mut said = Self {
            kind: what.kind(),
            ..Self::default()
        };
        match what {
            // The first of several: the question says that it holds for them too.
            What::Act { act } => {
                said.act = Some(act.word());
                said.first = Some(on_a_line(act.on())).filter(|on| !on.trim().is_empty());
                said.text = act.text().map(seen);
            }
            What::Rights {} | What::Look {} | What::Tabs {} => {}
            What::Open { address } => {
                said.site = what.site();
                said.words = Some(on_a_line(address));
            }
            What::Page { site, .. } => said.site = Some(on_a_line(site)),
            What::Use { site, act, .. } => {
                said.site = Some(on_a_line(site));
                said.act = Some(act.word());
                said.first = Some(on_a_line(act.on())).filter(|on| !on.trim().is_empty());
                said.text = act.text().map(seen);
            }
            What::List { path: p } | What::Read { path: p } | What::MakeFolder { path: p } => {
                said.paths.push(path(p));
            }
            What::Find { path: p, words } => {
                said.paths.push(path(p));
                said.words = Some(on_a_line(words));
            }
            What::Write { path: p, content, .. } => {
                said.paths.push(path(p));
                let bytes = STANDARD.decode(content).unwrap_or_default();
                said.size = Some(bytes.len());
                if let Ok(text) = String::from_utf8(bytes)
                    && text.len() <= SHOWN
                {
                    said.lines = Some(text.lines().count());
                    said.text = Some(seen(&text));
                }
            }
            What::Move { moves } => {
                said.paths = moves
                    .iter()
                    .map(|m| format!("{} → {}", path(&m.from), path(&m.to)))
                    .collect();
            }
            What::Delete { paths } => said.paths = paths.iter().map(|p| path(p)).collect(),
            What::Run {
                program,
                args,
                folder,
            } => {
                said.paths.push(path(program));
                said.args = args.iter().map(|a| on_a_line(a)).collect();
                said.starts_in = Some(path(folder));
            }
            What::Code { agent, folder, task } => {
                said.agent = agents::known(agent).map(|a| a.name.to_owned());
                said.starts_in = Some(path(folder));
                said.lines = Some(task.lines().count());
                said.text = Some(seen(task));
            }
        }
        said
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use crate::order::Move;

    #[test]
    fn a_question_hides_nothing() {
        let said = Said::new(&What::Run {
            program: "/usr/bin/git".into(),
            args: vec![
                "a\nb".into(),
                "\u{202e}txt.exe".into(),
                "\u{61c}x\u{3164}\u{e0041}".into(),
            ],
            folder: "/home/ada".into(),
        });
        assert_eq!(said.kind, "run");
        assert_eq!(
            said.args,
            ["a\u{fffd}b", "\u{fffd}txt.exe", "\u{fffd}x\u{fffd}\u{fffd}"]
        );
        assert_eq!(said.starts_in.as_deref(), Some("/home/ada"));

        let said = Said::new(&What::Write {
            path: "/home/ada/a.txt".into(),
            content: STANDARD.encode("one\ntwo\u{200b}"),
            replace: true,
        });
        assert_eq!(said.kind, "replace");
        assert_eq!(said.text.as_deref(), Some("one\ntwo\u{fffd}"));
        assert_eq!((said.lines, said.size), (Some(2), Some(10)));

        let said = Said::new(&What::Write {
            path: "/home/ada/a.bin".into(),
            content: STANDARD.encode([0xff, 0xfe]),
            replace: false,
        });
        assert_eq!((said.kind, said.text, said.size), ("write", None, Some(2)));

        let said = Said::new(&What::Move {
            moves: vec![Move {
                from: "/a".into(),
                to: "/b".into(),
            }],
        });
        assert_eq!(said.paths, ["/a → /b"]);
    }
}
