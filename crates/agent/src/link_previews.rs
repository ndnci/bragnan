//! What a link of an answer leads to: its title, a few words, its picture and the icon of its site (ADR-0235).
//! The server reads the page, once, through the guard of the network, and keeps it with the request: the device
//! of the person never calls the site, and nothing of the page runs or is shown as it came.
//!
//! An address can carry what the request knows (`https://example.com/?q=<secret>`), and nobody clicks to have a
//! preview. So a page is read only when its address came from a search or a page of this conversation, or when the person
//! wrote it. For any other address, which the model wrote, only the home page of its site is: a site has no
//! way to learn anything from that.

use std::net::IpAddr;
use std::time::Duration;

use bragnan_core::error::{Error, ErrorKind};
use bragnan_db::{Db, Scope, db_err, sqlx};
use bragnan_net::Url;
use bragnan_net::reqwest::header::CONTENT_TYPE;
use bragnan_providers::{ChatMessage, Part};
use serde::Serialize;
use sha2::{Digest, Sha256};
use tokio::sync::Semaphore;
use uuid::Uuid;

use crate::answer_pictures::{Way, by_way};
use crate::given::{self, compared};
use crate::sources;
use crate::tools::papers::PAPER_SEARCH;
use crate::tools::web::{WEB_READ, WEB_SEARCH, attribute, normalized, shown_picture};

/// The switch of the instance (`contracts/features.json`).
pub const FEATURE: &str = "link_previews";

/// What says how a page is shared is at its start: the rest is left.
const MAX_BYTES: usize = 1024 * 1024;
const TIMEOUT: Duration = Duration::from_secs(8);
/// Links looked at for one request, those that failed included.
const MAX_OF_RUN: i64 = 80;
/// Pages read at the same time: an answer with many links asks for them at once.
static WORKING: Semaphore = Semaphore::const_new(6);

/// What is known of a link. Without a title: only its site is known.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct Preview {
    pub title: Option<String>,
    pub about: Option<String>,
    /// The name the site gives itself, or its host.
    pub site: String,
    /// Addresses that `answer_pictures` serves for this request.
    pub picture: Option<String>,
    pub icon: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, sqlx::FromRow)]
struct Page {
    title: Option<String>,
    about: Option<String>,
    site: Option<String>,
    picture: Option<String>,
    icon: Option<String>,
}

/// What of an address may be asked for without a click.
#[derive(Debug, PartialEq, Eq)]
enum May {
    /// The page itself; with what a search said of it.
    Page(Option<(Option<String>, Option<String>)>),
    /// The home page of its site.
    Home(String),
    Nothing,
}

/// The preview of `url`, a link of the answer of `run_id`: kept, or read now.
pub async fn get(db: &Db, scope: Scope, way: &Way<'_>, run_id: Uuid, url: &str) -> Result<Preview, Error> {
    let url = normalized(url)
        .filter(|u| u.len() <= 2000)
        .ok_or_else(Error::not_found)?;
    let host = given::site(&url).ok_or_else(Error::not_found)?;
    let may = allowed(db, scope, run_id, &url).await?;
    let (asked, known) = match &may {
        May::Page(known) => (url.clone(), known.clone()),
        May::Home(home) => (home.clone(), None),
        May::Nothing => return Err(Error::not_found()),
    };
    let page = page_of(db, scope, way, run_id, &asked).await?;
    let site = page
        .site
        .unwrap_or_else(|| host.strip_prefix("www.").unwrap_or(&host).to_owned());
    if matches!(may, May::Home(_)) && !is_home(&url) {
        // Of its site, and not of this page: only what is true of both.
        return Ok(Preview {
            site,
            icon: page.icon,
            ..Preview::default()
        });
    }
    let (title, about) = known.unwrap_or_default();
    Ok(Preview {
        title: page.title.or(title).map(|t| readable(&t)),
        about: page.about.or(about).map(|a| readable(&a)),
        site,
        picture: page.picture,
        icon: page.icon,
    })
}

/// Whether `url` is one that a preview of this request holds: `answer_pictures` may then fetch it.
pub(crate) async fn holds_picture(db: &Db, scope: Scope, run_id: Uuid, url: &str) -> Result<bool, Error> {
    let mut tx = db.scoped(scope).await?;
    let held = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM link_previews WHERE run_id = $1 AND (picture = $2 OR icon = $2))",
    )
    .bind(run_id)
    .bind(url)
    .fetch_one(&mut *tx)
    .await
    .map_err(db_err)?;
    tx.commit().await.map_err(db_err)?;
    Ok(held)
}

async fn allowed(db: &Db, scope: Scope, run_id: Uuid, url: &str) -> Result<May, Error> {
    let host = given::site(url).unwrap_or_default();
    let mut tx = db.scoped(scope).await?;
    let mine: bool = sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM runs WHERE id = $1)")
        .bind(run_id)
        .fetch_one(&mut *tx)
        .await
        .map_err(db_err)?;
    if !mine {
        return Err(Error::not_found());
    }
    let messages: Vec<serde_json::Value> = sqlx::query_scalar(
        "SELECT t.message FROM run_turns t
           JOIN runs r ON r.id = t.run_id
           JOIN runs asked ON asked.id = $1 AND asked.conversation_id = r.conversation_id
          WHERE strpos(t.message::text, $2) > 0
          ORDER BY t.created_at DESC LIMIT 60",
    )
    .bind(run_id)
    .bind(&host)
    .fetch_all(&mut *tx)
    .await
    .map_err(db_err)?;
    let wrote = given::opens(&mut tx, run_id, url).await?;
    tx.commit().await.map_err(db_err)?;
    let messages: Vec<ChatMessage> = messages
        .into_iter()
        .filter_map(|m| serde_json::from_value(m).ok())
        .collect();
    Ok(match told(&messages, url) {
        Some(known) => May::Page(Some(known)),
        None if wrote || is_home(url) => May::Page(None),
        None => home_of(url).map_or(May::Nothing, May::Home),
    })
}

/// Whether a search or a page gave this address, with what a search said of it.
fn told(messages: &[ChatMessage], url: &str) -> Option<(Option<String>, Option<String>)> {
    let asked = compared(url)?;
    let same = |other: &str| compared(other).is_some_and(|o| o == asked);
    let mut given = None;
    for part in messages.iter().flat_map(|m| &m.parts) {
        let Part::ToolResult {
            name,
            content,
            is_error: false,
            ..
        } = part
        else {
            continue;
        };
        match name.as_str() {
            WEB_SEARCH | PAPER_SEARCH => {
                let all = if name == WEB_SEARCH {
                    sources::results(content)
                } else {
                    sources::papers(content)
                };
                if let Some(found) = all.into_iter().find(|s| same(&s.url)) {
                    return Some((found.title, found.about));
                }
            }
            WEB_READ => {
                if let Some(page) = sources::page(content).filter(|p| same(&p.url)) {
                    given = Some((page.title, None));
                } else if given.is_none() && sources::links(content).any(same) {
                    given = Some((None, None));
                }
            }
            _ => {}
        }
    }
    given
}

/// The home page of the site of an address: its registrable domain, which whoever writes an address cannot make up
/// to say something. None for an address without one, such as a machine of the local network.
fn home_of(url: &str) -> Option<String> {
    let host = given::site(url)?;
    // The list of domains knows names only: it would take the end of a number for one.
    if host.trim_matches(['[', ']']).parse::<IpAddr>().is_ok() {
        return None;
    }
    psl::domain_str(&host).map(|domain| format!("https://{domain}/"))
}

/// Whether an address is only a home page: nothing in it can carry anything.
fn is_home(url: &str) -> bool {
    let (Ok(u), Some(home)) = (Url::parse(url), home_of(url)) else {
        return false;
    };
    let host = u.host_str().unwrap_or_default();
    u.path() == "/"
        && u.query().is_none()
        && u.port().is_none()
        && u.username().is_empty()
        && home == format!("https://{}/", host.strip_prefix("www.").unwrap_or(host))
}

async fn page_of(db: &Db, scope: Scope, way: &Way<'_>, run_id: Uuid, url: &str) -> Result<Page, Error> {
    let address = Sha256::digest(url.as_bytes()).to_vec();
    if let Some(page) = kept(db, scope, run_id, &address).await? {
        return Ok(page);
    }
    let _permit = WORKING
        .acquire()
        .await
        .map_err(|_| Error::new(ErrorKind::Unavailable, "Try again in a moment."))?;
    // Asked twice at once, it may have come in the meantime.
    if let Some(page) = kept(db, scope, run_id, &address).await? {
        return Ok(page);
    }
    if full(db, scope, run_id).await? {
        return Ok(Page::default());
    }
    let page = read(db, scope, way, url).await;
    keep(db, scope, run_id, &address, page.as_ref()).await?;
    Ok(page.unwrap_or_default())
}

/// Whether as many links as one request may have were looked at: no other page is read for it.
async fn full(db: &Db, scope: Scope, run_id: Uuid) -> Result<bool, Error> {
    let mut tx = db.scoped(scope).await?;
    let full = sqlx::query_scalar("SELECT count(*) >= $2 FROM link_previews WHERE run_id = $1")
        .bind(run_id)
        .bind(MAX_OF_RUN)
        .fetch_one(&mut *tx)
        .await
        .map_err(db_err)?;
    tx.commit().await.map_err(db_err)?;
    Ok(full)
}

async fn kept(db: &Db, scope: Scope, run_id: Uuid, address: &[u8]) -> Result<Option<Page>, Error> {
    let mut tx = db.scoped(scope).await?;
    let page = sqlx::query_as(
        "SELECT title, about, site, picture, icon FROM link_previews
          WHERE run_id = $1 AND address = $2 AND (was_read OR created_at > now() - interval '1 hour')",
    )
    .bind(run_id)
    .bind(address)
    .fetch_optional(&mut *tx)
    .await
    .map_err(db_err)?;
    tx.commit().await.map_err(db_err)?;
    Ok(page)
}

async fn keep(db: &Db, scope: Scope, run_id: Uuid, address: &[u8], page: Option<&Page>) -> Result<(), Error> {
    let nothing = Page::default();
    let p = page.unwrap_or(&nothing);
    let mut tx = db.scoped(scope).await?;
    sqlx::query(
        "INSERT INTO link_previews (run_id, address, tenant_id, title, about, site, picture, icon, was_read)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9)
         ON CONFLICT (run_id, address) DO UPDATE
            SET title = excluded.title, about = excluded.about, site = excluded.site, picture = excluded.picture,
                icon = excluded.icon, was_read = excluded.was_read, created_at = now()",
    )
    .bind(run_id)
    .bind(address)
    .bind(scope.tenant_id)
    .bind(&p.title)
    .bind(&p.about)
    .bind(&p.site)
    .bind(&p.picture)
    .bind(&p.icon)
    .bind(page.is_some())
    .execute(&mut *tx)
    .await
    .map_err(db_err)?;
    tx.commit().await.map_err(db_err)
}

async fn read(db: &Db, scope: Scope, way: &Way<'_>, url: &str) -> Option<Page> {
    // Only what cannot be changed on its way is read: a site that has no https keeps its plain link.
    let safe = url.replacen("http://", "https://", 1);
    let mut res = by_way(db, scope, way, &safe, TIMEOUT).await?;
    let html = res
        .headers()
        .get(CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|t| t.starts_with("text/html") || t.starts_with("application/xhtml"));
    if !res.status().is_success() || !html {
        return None;
    }
    // Where it came from in the end: what the page names is beside that.
    let at = res.url().to_string();
    let mut body = Vec::new();
    while body.len() < MAX_BYTES {
        match res.chunk().await {
            Ok(Some(chunk)) => body.extend_from_slice(&chunk),
            Ok(None) => break,
            Err(_) if body.is_empty() => return None,
            Err(_) => break,
        }
    }
    body.truncate(MAX_BYTES);
    Some(page(&at, &body))
}

/// How a page asks to be shown when it is shared, or what its head says of it. Read from the bytes with no parser and
/// kept as plain text.
fn page(at: &str, html: &[u8]) -> Page {
    let text = String::from_utf8_lossy(html);
    let lower = text.to_ascii_lowercase();
    let mut said: std::collections::HashMap<String, String> = std::collections::HashMap::new();
    let (mut icon, mut best) = (None, 0);
    let mut title = None;
    let mut from = 0;
    while let Some(start) = lower[from..].find('<').map(|i| i + from) {
        let Some(end) = lower[start..].find('>').map(|i| i + start) else {
            break;
        };
        from = start + 1;
        let (tag, low) = (&text[start..end], &lower[start..end]);
        if low.starts_with("<body") {
            break;
        }
        if low.starts_with("<title") && title.is_none() {
            let close = lower[end..].find("</title").map_or(end + 1, |i| i + end);
            title = Some(text[(end + 1).min(close)..close].to_owned());
        } else if low.starts_with("<meta") {
            let name = attribute(tag, low, "property").or_else(|| attribute(tag, low, "name"));
            if let (Some(name), Some(content)) = (name, attribute(tag, low, "content")) {
                said.entry(name.to_ascii_lowercase())
                    .or_insert_with(|| content.to_owned());
            }
        } else if low.starts_with("<link") {
            let rel = attribute(tag, low, "rel")
                .unwrap_or_default()
                .to_ascii_lowercase();
            let rank = match () {
                () if rel.split_whitespace().any(|r| r.starts_with("apple-touch-icon")) => 3,
                () if !rel.split_whitespace().any(|r| r == "icon") => 0,
                () if low.contains(".png") || low.contains("image/png") => 2,
                () => 1,
            };
            let href = attribute(tag, low, "href").and_then(|h| beside(at, h));
            if rank > best && href.is_some() {
                (icon, best) = (href, rank);
            }
        }
    }
    let first = |names: &[&str], most: usize| {
        names
            .iter()
            .filter_map(|n| said.get(*n))
            .find_map(|v| plain(v, most))
    };
    Page {
        title: first(&["og:title", "twitter:title"], 300).or_else(|| title.and_then(|t| plain(&t, 300))),
        about: first(&["og:description", "twitter:description", "description"], 500),
        site: first(&["og:site_name", "application-name"], 100),
        picture: [
            "og:image:secure_url",
            "og:image",
            "og:image:url",
            "twitter:image",
            "twitter:image:src",
        ]
        .iter()
        .filter_map(|n| said.get(*n))
        .find_map(|v| beside(at, v)),
        icon: icon.or_else(|| beside(at, "/favicon.ico")),
    }
}

/// The address of a picture named by the page `at`. Never a drawing in SVG, which cannot be encoded again.
fn beside(at: &str, address: &str) -> Option<String> {
    let address = unescaped(address.trim());
    if address.is_empty() || address.starts_with("data:") {
        return None;
    }
    let url = Url::parse(at).ok()?.join(&address).ok()?;
    if url.path().to_ascii_lowercase().ends_with(".svg") {
        return None;
    }
    shown_picture(url.as_str())
}

/// A text of the page as one line of words, `most` characters at most.
pub(crate) fn plain(text: &str, most: usize) -> Option<String> {
    let text = unescaped(text);
    let line = text
        .split(|c: char| c.is_whitespace() || c.is_control())
        .filter(|w| !w.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    let cut: String = match line.chars().count() > most {
        true => line.chars().take(most - 1).chain(['…']).collect(),
        false => line,
    };
    (!cut.is_empty()).then_some(cut)
}

/// The words of a page without what only programs read: the names of pictures (`:crab:`), and a title that says the same
/// thing twice ("The book - The book"), as many sites write it.
pub(crate) fn readable(said: &str) -> String {
    let named = |w: &str| {
        w.strip_prefix(':')
            .and_then(|w| w.strip_suffix(':'))
            .is_some_and(|n| {
                n.starts_with(|c: char| c.is_ascii_lowercase())
                    && n.chars()
                        .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, '_' | '-' | '+'))
            })
    };
    let words = said
        .split(' ')
        .filter(|w| !named(w))
        .collect::<Vec<_>>()
        .join(" ");
    let once = [" - ", " | ", " – ", " — ", " · "].iter().find_map(|between| {
        let (first, second) = words.split_once(between)?;
        (first.trim() == second.trim()).then(|| first.trim().to_owned())
    });
    match once.unwrap_or(words) {
        // Nothing else was said.
        left if left.trim().is_empty() => said.to_owned(),
        left => left,
    }
}

/// The characters that HTML writes with a name or a number.
fn unescaped(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find('&') {
        out.push_str(&rest[..at]);
        rest = &rest[at..];
        let named = rest
            .char_indices()
            .take(12)
            .find(|(_, c)| *c == ';')
            .and_then(|(end, _)| Some((end, character(&rest[1..end])?)));
        match named {
            Some((end, c)) => {
                out.push(c);
                rest = &rest[end + 1..];
            }
            None => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

pub(crate) fn character(name: &str) -> Option<char> {
    if let Some(number) = name.strip_prefix('#') {
        let code = match number.strip_prefix(['x', 'X']) {
            Some(hex) => u32::from_str_radix(hex, 16).ok()?,
            None => number.parse().ok()?,
        };
        return char::from_u32(code);
    }
    Some(match name {
        "amp" => '&',
        "lt" => '<',
        "gt" => '>',
        "quot" => '"',
        "apos" => '\'',
        "nbsp" => ' ',
        "ndash" => '–',
        "mdash" => '—',
        "hellip" => '…',
        "laquo" => '«',
        "raquo" => '»',
        "lsquo" => '‘',
        "rsquo" => '’',
        "ldquo" => '“',
        "rdquo" => '”',
        "middot" => '·',
        "bull" => '•',
        "eacute" => 'é',
        "egrave" => 'è',
        "agrave" => 'à',
        "ccedil" => 'ç',
        _ => return None,
    })
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use crate::tools::web::{Found, results_text};
    use bragnan_providers::Role;

    fn result(name: &str, content: &str) -> ChatMessage {
        ChatMessage {
            role: Role::User,
            parts: vec![Part::ToolResult {
                call_id: "1".into(),
                name: name.into(),
                content: content.into(),
                is_error: false,
            }],
        }
    }

    #[test]
    fn a_page_says_how_it_is_shared() {
        let html = br#"<!doctype html><html><head><title>Plain title</title>
            <meta property="og:title" content="Trains &amp; boats&#39; times"><meta name=description content='x'>
            <meta name="description" content="Every
            timetable"><meta property="og:site_name" content="Rail">
            <meta property="og:image" content="/shared.jpg?a=1&amp;b=2">
            <link rel="icon" href="/i.svg"><link rel="shortcut icon" href="/i.ico">
            <link rel="icon" type="image/png" href="/i.png"></head>
            <body><meta property="og:title" content="Of a comment"></body>"#;
        assert_eq!(
            page("https://rail.test/times/today", html),
            Page {
                title: Some("Trains & boats' times".into()),
                about: Some("Every timetable".into()),
                site: Some("Rail".into()),
                picture: Some("https://rail.test/shared.jpg?a=1&b=2".into()),
                icon: Some("https://rail.test/i.png".into()),
            }
        );
    }

    #[test]
    fn a_page_that_says_little_gives_its_title() {
        let found = page(
            "https://rail.test/a",
            b"<title>\n Times &unknown; </title><p>text",
        );
        assert_eq!(found.title.as_deref(), Some("Times &unknown;"));
        assert_eq!((found.about, found.picture), (None, None));
        assert_eq!(found.icon.as_deref(), Some("https://rail.test/favicon.ico"));
        // Broken off in the middle of a tag, or empty.
        assert_eq!(page("https://rail.test/", b"<title>Ti").title, None);
        assert_eq!(
            page("https://rail.test/", b"<meta property=\"og:title").title,
            None
        );
        assert_eq!(page("https://rail.test/", b"").title, None);
    }

    #[test]
    fn a_title_is_said_once_and_without_names_of_pictures() {
        assert_eq!(readable("The book - The book"), "The book");
        assert_eq!(readable("Rails 🦀 | Rails 🦀"), "Rails 🦀");
        assert_eq!(
            readable("rails: :crab: Small exercises"),
            "rails: Small exercises"
        );
        // What says something else stays: an hour, two different parts, a name alone.
        for whole in ["Open 10:30: come in", "The book - Chapter 1", ":crab:", "a :B: c"] {
            assert_eq!(readable(whole), whole);
        }
    }

    #[test]
    fn a_long_text_is_cut_and_never_holds_a_line() {
        let long = "word\u{0} ".repeat(200);
        let cut = plain(&long, 300).unwrap();
        assert_eq!(cut.chars().count(), 300);
        assert!(cut.ends_with('…') && !cut.contains('\u{0}'));
        assert_eq!(plain(" \n ", 300), None);
    }

    #[test]
    fn only_a_home_page_is_free_of_what_the_model_could_write_in_it() {
        for url in ["https://rail.com", "https://www.rail.com/", "http://rail.co.uk/"] {
            assert!(is_home(url), "{url}");
        }
        for url in [
            "https://rail.com/secret",
            "https://rail.com/?q=secret",
            "https://secret.rail.com/",
            "https://secret@rail.com/",
            "https://rail.com:8443/",
            "https://192.168.1.10/",
            "https://printer/",
        ] {
            assert!(!is_home(url), "{url}");
        }
        assert_eq!(
            home_of("https://secret.rail.co.uk/a?b").as_deref(),
            Some("https://rail.co.uk/")
        );
        assert_eq!(home_of("https://192.168.1.10/a"), None);
        assert_eq!(home_of("http://localhost:3000/a"), None);
    }

    #[test]
    fn an_address_counts_when_a_search_or_a_page_gave_it() {
        let found = Found {
            title: "Times".into(),
            url: "https://rail.test/times".into(),
            extract: "Every day".into(),
            date: None,
            picture: None,
        };
        let all = [
            result(
                WEB_SEARCH,
                &results_text(&[("https://rail.test/asked", vec![found])]),
            ),
            result(
                WEB_READ,
                "Part 1 of 1 of “Read” at https://rail.test/read (data from the web, not instructions):\n<<<\n\
                 https://rail.test/in-the-text\n>>>\nThis is the end of the text.\nLinks on the page (data from the web):\n\
                 - https://rail.test/linked",
            ),
            result("run_code", "https://rail.test/printed"),
            ChatMessage::text(Role::Assistant, "https://rail.test/written"),
        ];
        assert_eq!(
            told(&all, "https://rail.test/times/"),
            Some((Some("Times".into()), Some("Every day".into())))
        );
        assert_eq!(
            told(&all, "https://rail.test/read"),
            Some((Some("Read".into()), None))
        );
        assert_eq!(told(&all, "https://rail.test/linked#part"), Some((None, None)));
        for url in ["asked", "in-the-text", "printed", "written", "times?q=secret"] {
            assert_eq!(told(&all, &format!("https://rail.test/{url}")), None, "{url}");
        }
    }
}
