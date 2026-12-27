//! The pages of the person's own browser (ADR-0169): the sites they allow there, and what is done in a page.
//! The extension follows these orders, with the same rules written again in
//! `apps/extension/src/lib/orders.ts`; `contracts/browser-orders.json` holds the cases both are tested with.

use serde::{Deserialize, Serialize};

/// The longest address of an order.
const LONGEST: usize = 4096;
/// The longest name of a site, with its port.
const SITE: usize = 260;
/// The longest name of something in a page, as an order repeats it.
const NAMED: usize = 400;
/// The longest text that is written at once.
pub const WRITTEN: usize = 5000;

/// One thing done in a page, on what the last look at it told. Each one names what it is done on: the browser
/// compares, and does nothing when what is there is not that any more.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "act", rename_all = "snake_case", deny_unknown_fields)]
pub enum PageAct {
    /// A button, a link, a box.
    Press { item: u32, name: String },
    /// Writes in a field, in the place of what it holds; `send` presses Enter after it.
    Fill {
        item: u32,
        name: String,
        text: String,
        #[serde(default)]
        send: bool,
    },
    /// One of the choices of a list, by its name.
    Choose { item: u32, name: String, choice: String },
    /// One screen down, or up.
    Scroll {
        #[serde(default)]
        up: bool,
    },
    /// The page before.
    Back {},
}

fn one_line(text: &str) -> bool {
    text.len() <= NAMED && !text.chars().any(char::is_control)
}

impl PageAct {
    pub(crate) fn sound(&self) -> bool {
        match self {
            Self::Press { name, .. } => one_line(name),
            Self::Fill { name, text, .. } => {
                one_line(name)
                    && text.chars().count() <= WRITTEN
                    && !text.chars().any(|c| c.is_control() && c != '\n')
            }
            Self::Choose { name, choice, .. } => one_line(name) && one_line(choice) && !choice.is_empty(),
            Self::Scroll { .. } | Self::Back {} => true,
        }
    }

    /// One word for it, that each program has a text for.
    pub fn word(&self) -> &'static str {
        match self {
            Self::Press { .. } => "press",
            Self::Fill { .. } => "fill",
            Self::Choose { .. } => "choose",
            Self::Scroll { .. } => "scroll",
            Self::Back {} => "back",
        }
    }

    /// What it is done on.
    pub fn on(&self) -> &str {
        match self {
            Self::Press { name, .. } | Self::Fill { name, .. } | Self::Choose { name, .. } => name,
            Self::Scroll { up: true } => "↑",
            Self::Scroll { up: false } => "↓",
            Self::Back {} => "",
        }
    }

    /// What it writes, or chooses.
    pub fn text(&self) -> Option<&str> {
        match self {
            Self::Fill { text, .. } => Some(text),
            Self::Choose { choice, .. } => Some(choice),
            _ => None,
        }
    }

    /// What is done, never the text that is written.
    pub(crate) fn line(&self) -> String {
        match self {
            Self::Press { name, .. } => format!("press {name:?}"),
            Self::Fill { name, text, send, .. } => {
                let sent = if *send { ", then Enter" } else { "" };
                format!("write {} characters in {name:?}{sent}", text.chars().count())
            }
            Self::Choose { name, choice, .. } => format!("choose {choice:?} in {name:?}"),
            Self::Scroll { up } => format!("scroll {}", if *up { "up" } else { "down" }),
            Self::Back {} => "go back".to_owned(),
        }
    }
}

/// Whether this can be the name of a site: a host in small letters, without `www.`, with its port when it is not
/// the usual one.
pub fn is_site(name: &str) -> bool {
    let (host, port) = name.split_once(':').map_or((name, None), |(h, p)| (h, Some(p)));
    name.len() <= SITE
        && !host.is_empty()
        && !host.starts_with(['.', '-'])
        && !host.starts_with("www.")
        && !host.ends_with(['.', '-'])
        && !host.contains("..")
        && host
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'.' | b'-'))
        && port.is_none_or(|p| p.parse::<u16>().is_ok_and(|n| n != 0 && n.to_string() == p))
}

/// The site of an address, as the person allows it. None for what is not a page of the web: another protocol, a
/// name and a password in the address, a character that cannot be shown.
pub fn site_of(address: &str) -> Option<String> {
    if address.len() > LONGEST || !address.bytes().all(|b| b.is_ascii_graphic()) {
        return None;
    }
    let (scheme, rest) = address.split_once("://")?;
    if !matches!(scheme, "https" | "http") {
        return None;
    }
    // A backslash is a slash for a browser.
    let host = rest.split(['/', '?', '#', '\\']).next().unwrap_or_default();
    if host.contains('@') {
        return None;
    }
    let host = host.to_ascii_lowercase();
    let host = host.strip_prefix("www.").unwrap_or(&host);
    let host = host
        .strip_suffix(if scheme == "https" { ":443" } else { ":80" })
        .unwrap_or(host);
    is_site(host).then(|| host.to_owned())
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn the_site_of_an_address_is_the_one_the_browser_goes_to() {
        #[derive(Deserialize)]
        struct Case {
            address: String,
            site: Option<String>,
        }
        #[derive(Deserialize)]
        struct Contract {
            sites: Vec<Case>,
        }
        let contract: Contract =
            serde_json::from_str(include_str!("../../../contracts/browser-orders.json")).unwrap();
        for case in contract.sites {
            assert_eq!(site_of(&case.address), case.site, "{}", case.address);
        }
        for wrong in [
            "",
            "www.example.com",
            "Example.com",
            "example.com:0",
            "example.com:080",
            "a/b",
            ".com",
        ] {
            assert!(!is_site(wrong), "{wrong}");
        }
    }

    #[test]
    fn an_act_says_what_it_is_done_on_and_never_what_it_writes() {
        let fill = PageAct::Fill {
            item: 2,
            name: "Message".into(),
            text: "a secret".into(),
            send: true,
        };
        assert_eq!(fill.line(), "write 8 characters in \"Message\", then Enter");
        assert!(fill.sound());
        let two_lines = PageAct::Press {
            item: 1,
            name: "Send\nmoney".into(),
        };
        assert!(!two_lines.sound());
    }
}
