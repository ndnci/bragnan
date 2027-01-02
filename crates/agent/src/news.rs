//! What sites publish, for the pages people arrange (ADR-0305): their RSS or Atom feeds, read by the server so that the device of
//! the person asks no other service.
//!
//! - The address of a site is enough: when what it answers is a page, the feed it names is read.
//! - What was read is kept in memory for half an hour, for everyone: a page open all day, or on ten screens, asks a site twice an
//!   hour. One that does not answer is left alone, longer each time.
//! - Only words, dates and addresses are taken. Nothing of a feed is shown as it came, and its pictures are not loaded: the
//!   site would learn who reads it.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use bragnan_core::error::{Error, ErrorKind};
use bragnan_net::{Policy, Url};
use quick_xml::events::{BytesStart, Event};
use quick_xml::reader::Reader as Xml;
use serde::Serialize;
use time::OffsetDateTime;
use time::format_description::well_known::{Rfc2822, Rfc3339};
use tokio::sync::{Mutex as Turn, Semaphore};
use utoipa::ToSchema;

use crate::link_previews::{character, plain};
use crate::tools::web::attribute;

/// The switch of the instance (`contracts/features.json`).
pub const FEATURE: &str = "news";

const TIMEOUT: Duration = Duration::from_secs(10);
const KEPT: Duration = Duration::from_secs(30 * 60);
/// After a failure, doubled each time, up to some hours.
const LATER: Duration = Duration::from_secs(5 * 60);
const DOUBLED: u32 = 6;
/// Feeds kept at once, and read at once.
const MOST_KEPT: usize = 500;
static WORKING: Semaphore = Semaphore::const_new(6);
/// Some feeds hold everything a site ever wrote, whole.
const MOST_BYTES: usize = 4 * 1024 * 1024;
const MOST_ITEMS: usize = 40;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, ToSchema)]
#[schema(as = News)]
pub struct News {
    /// The name the site gives its feed, or its host.
    pub name: String,
    /// What it published last, the last one first when it says its dates.
    pub items: Vec<Item>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, ToSchema)]
#[schema(as = NewsItem)]
pub struct Item {
    pub title: String,
    /// Where it can be read whole.
    pub url: Option<String>,
    /// Its first words.
    pub about: Option<String>,
    #[serde(with = "time::serde::rfc3339::option")]
    pub at: Option<OffsetDateTime>,
}

/// Why there is nothing to show.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Lack {
    /// The site did not answer, or refused.
    Answer,
    /// It answers, and has no feed.
    Feed,
}

impl From<Lack> for Error {
    fn from(lack: Lack) -> Self {
        match lack {
            Lack::Answer => Error::new(
                ErrorKind::Unavailable,
                "This site did not answer. It is asked again in a few minutes.",
            ),
            Lack::Feed => Error::field("url", "no_feed"),
        }
    }
}

#[derive(Default)]
struct Kept {
    asked: Option<Instant>,
    /// How many times in a row it failed, and why the last time.
    failed: u32,
    lack: Option<Lack>,
    last: Option<News>,
}

impl Kept {
    fn is_fresh(&self) -> bool {
        let long = match self.failed {
            0 => KEPT,
            n => LATER * 2_u32.pow(n.min(DOUBLED) - 1),
        };
        self.asked.is_some_and(|at| at.elapsed() < long)
    }

    fn take(&mut self, read: Result<News, Lack>) {
        self.asked = Some(Instant::now());
        match read {
            Ok(news) => {
                (self.failed, self.lack, self.last) = (0, None, Some(news));
            }
            Err(lack) => {
                (self.failed, self.lack) = (self.failed.saturating_add(1), Some(lack));
            }
        }
    }

    /// What it published before is shown while it does not answer.
    fn given(&self) -> Result<News, Error> {
        self.last
            .clone()
            .ok_or_else(|| self.lack.unwrap_or(Lack::Answer).into())
    }
}

/// What was read, by address.
#[derive(Default)]
pub struct Reader(Mutex<HashMap<String, Arc<Turn<Kept>>>>);

impl Reader {
    pub async fn of(&self, address: &str) -> Result<News, Error> {
        let url = address_of(address).ok_or_else(|| Error::field("url", "invalid"))?;
        let kept = self.place(url.as_str());
        // Ten pages opened together ask once: the others wait for what the first one reads.
        let mut kept = kept.lock().await;
        if !kept.is_fresh() {
            kept.take(read(&url).await);
        }
        kept.given()
    }

    fn place(&self, url: &str) -> Arc<Turn<Kept>> {
        let mut all = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        if all.len() >= MOST_KEPT && !all.contains_key(url) {
            all.retain(|_, k| k.try_lock().map_or(true, |k| k.is_fresh()));
            // All of them are fresh: one makes room.
            if all.len() >= MOST_KEPT
                && let Some(one) = all.keys().next().cloned()
            {
                all.remove(&one);
            }
        }
        all.entry(url.to_owned()).or_default().clone()
    }
}

/// The address somebody typed, when it is one that the server may ask.
fn address_of(typed: &str) -> Option<Url> {
    bragnan_net::validate_url(bragnan_pages::feed_address(typed)?.as_str()).ok()
}

async fn read(url: &Url) -> Result<News, Lack> {
    let _turn = WORKING.acquire().await.map_err(|_| Lack::Answer)?;
    let first = text(&body(url).await?);
    if let Some(news) = feed(&first, url) {
        return Ok(news);
    }
    let named = feed_named(&first, url).ok_or(Lack::Feed)?;
    feed(&text(&body(&named).await?), &named).ok_or(Lack::Feed)
}

async fn body(url: &Url) -> Result<Vec<u8>, Lack> {
    bragnan_net::download(url.as_str(), Policy::PublicOnly, TIMEOUT, MOST_BYTES)
        .await
        .map_err(|e| {
            tracing::info!(host = url.host_str(), error = %e, "a feed was not read");
            Lack::Answer
        })
}

/// The characters of a feed, in the encoding it says at its beginning.
fn text(bytes: &[u8]) -> String {
    let start = String::from_utf8_lossy(&bytes[..bytes.len().min(200)]);
    let said = start
        .split_once("encoding=")
        .filter(|(before, _)| before.contains("<?xml"))
        .and_then(|(_, after)| after.get(1..)?.split(['"', '\'']).next().map(str::to_owned));
    let encoding = said
        .and_then(|label| encoding_rs::Encoding::for_label(label.as_bytes()))
        .unwrap_or(encoding_rs::UTF_8);
    encoding.decode(bytes).0.into_owned()
}

/// The feed that a page names in its head, where browsers look for it too.
fn feed_named(page: &str, at: &Url) -> Option<Url> {
    let lower = page.to_ascii_lowercase();
    let mut from = 0;
    while let Some(start) = lower[from..].find("<link").map(|i| i + from) {
        let end = lower[start..].find('>').map(|i| i + start)?;
        from = end;
        let (tag, low) = (&page[start..end], &lower[start..end]);
        let is = |name: &str, one: &[&str]| {
            attribute(tag, low, name).is_some_and(|v| {
                let v = v.to_ascii_lowercase();
                v.split_whitespace().any(|w| one.contains(&w))
            })
        };
        if is("rel", &["alternate"]) && is("type", &["application/rss+xml", "application/atom+xml"]) {
            let address = at.join(&words(attribute(tag, low, "href")?, 2000)?).ok()?;
            return address_of(address.as_str());
        }
    }
    None
}

/// What is being read of an item, or of the feed itself.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Part {
    Title,
    Link,
    /// A name for the item, which is often its address.
    Id,
    About,
    /// The whole text: its beginning serves when there is no summary.
    Whole,
    At,
    /// When it was changed: only without the day it was published.
    Changed,
}

fn part(name: &str) -> Option<Part> {
    Some(match name {
        "title" => Part::Title,
        "link" => Part::Link,
        "guid" | "id" => Part::Id,
        "description" | "summary" => Part::About,
        "content" | "content:encoded" => Part::Whole,
        "pubDate" | "published" | "dc:date" | "issued" => Part::At,
        "updated" | "modified" => Part::Changed,
        _ => return None,
    })
}

#[derive(Default)]
struct Raw {
    title: String,
    link: String,
    id: String,
    about: String,
    whole: String,
    at: String,
    changed: String,
}

impl Raw {
    fn put(&mut self, part: Part, said: &str) {
        let place = match part {
            Part::Title => &mut self.title,
            Part::Link => &mut self.link,
            Part::Id => &mut self.id,
            Part::About => &mut self.about,
            Part::Whole => &mut self.whole,
            Part::At => &mut self.at,
            Part::Changed => &mut self.changed,
        };
        if place.trim().is_empty() {
            said.clone_into(place);
        }
    }

    fn item(self, base: &Url, now: OffsetDateTime) -> Option<Item> {
        let about = words(&self.about, 240).or_else(|| words(&self.whole, 240));
        // Short messages have no title: their first words are one.
        let (title, about) = match words(&self.title, 200) {
            Some(title) => (title, about),
            None => (about?, None),
        };
        let url = [&self.link, &self.id]
            .into_iter()
            .filter(|a| !a.trim().is_empty())
            .find_map(|a| {
                // An identifier that is not an address (`tag:example.org,2027:12`) leads nowhere.
                let url = match a.contains("://") || std::ptr::eq(a, &raw const self.link) {
                    true => base.join(a.trim()).ok()?,
                    false => return None,
                };
                matches!(url.scheme(), "https" | "http").then(|| url.to_string())
            });
        let at = day(&self.at).or_else(|| day(&self.changed));
        Some(Item {
            about: about.filter(|a| *a != title),
            title,
            url,
            // Nothing is published tomorrow: it would stay first until then.
            at: at.map(|at| at.min(now)),
        })
    }
}

fn day(said: &str) -> Option<OffsetDateTime> {
    let said = said.trim();
    OffsetDateTime::parse(said, &Rfc3339)
        .or_else(|_| OffsetDateTime::parse(said, &Rfc2822))
        .or_else(|_| OffsetDateTime::parse(&format!("{said}T00:00:00Z"), &Rfc3339))
        .ok()
}

/// The words of a text that may be written in HTML, `most` characters at most.
fn words(said: &str, most: usize) -> Option<String> {
    let mut out = String::with_capacity(said.len().min(4096));
    let mut rest = said;
    while let Some(at) = rest.find('<') {
        out.push_str(&rest[..at]);
        rest = &rest[at..];
        let tag = rest[1..].starts_with(|c: char| c.is_ascii_alphabetic() || matches!(c, '/' | '!'));
        // `a < b` is not the beginning of anything.
        let Some(end) = rest.find('>').filter(|_| tag) else {
            out.push('<');
            rest = &rest[1..];
            continue;
        };
        let name = rest[1..end].to_ascii_lowercase();
        rest = &rest[end + 1..];
        for alone in ["script", "style"] {
            if name.starts_with(alone) {
                rest = rest.find(&format!("</{alone}")).map_or("", |i| &rest[i..]);
            }
        }
        // `<b>two</b>s` is one word, two paragraphs are not.
        let inside = [
            "a", "b", "i", "em", "strong", "span", "code", "sup", "sub", "u", "s",
        ];
        let bare = name.trim_start_matches('/').split([' ', '/']).next();
        if !bare.is_some_and(|n| inside.contains(&n)) {
            out.push(' ');
        }
    }
    out.push_str(rest);
    plain(&out, most)
}

/// The items of a feed: RSS 0.9 to 2.0, or Atom. Nothing when it is not one. What is badly written is read as far as it can be.
fn feed(said: &str, base: &Url) -> Option<News> {
    let mut xml = Xml::from_str(said);
    let config = xml.config_mut();
    config.check_end_names = false;
    config.allow_dangling_amp = true;
    let now = OffsetDateTime::now_utc();
    let mut known = false;
    let (mut whole, mut item) = (Raw::default(), None::<Raw>);
    let mut items = Vec::new();
    // How deep the reader is, where the item began, and the part whose words are being read, with where it began.
    let (mut deep, mut of_item) = (0_usize, 0_usize);
    let mut reading: Option<(Part, usize, String)> = None;
    while items.len() < MOST_ITEMS * 4 {
        let Ok(event) = xml.read_event() else { break };
        let (tag, empty) = match &event {
            Event::Start(tag) => (Some(tag), false),
            Event::Empty(tag) => (Some(tag), true),
            _ => (None, false),
        };
        if let Some(tag) = tag {
            deep += 1;
            let name = tag.name();
            let name: &str = name.as_ref();
            if !known {
                // The first element says what this is.
                known = matches!(name, "rss" | "feed" | "rdf:RDF");
                if !known {
                    return None;
                }
            } else if reading.is_some() {
                // Written in XHTML: its words are read, whatever they are in.
            } else if matches!(name, "item" | "entry") && item.is_none() {
                (item, of_item) = (Some(Raw::default()), deep);
            } else if let Some(part) = part(name) {
                // Of the item itself, or of the feed: not of a picture or a source in it.
                let direct = match item {
                    Some(_) => deep == of_item + 1,
                    None => deep <= 3,
                };
                let to = item.as_mut().unwrap_or(&mut whole);
                match (part, linked(tag)) {
                    _ if !direct => {}
                    (Part::Link, Some((true, href))) => to.put(Part::Link, &href),
                    // To itself, to a sound, to its comments.
                    (Part::Link, Some((false, _))) => {}
                    _ if empty => {}
                    _ => reading = Some((part, deep, String::new())),
                }
            }
            if empty {
                deep -= 1;
            }
            continue;
        }
        match event {
            Event::Text(t) => {
                if let Some((_, _, words)) = reading.as_mut() {
                    words.push_str(&t.xml10_content());
                }
            }
            Event::CData(t) => {
                if let Some((_, _, words)) = reading.as_mut() {
                    words.push_str(&t.xml10_content());
                }
            }
            Event::GeneralRef(name) => {
                if let (Some((_, _, words)), Some(c)) = (reading.as_mut(), character(&name)) {
                    words.push(c);
                }
            }
            Event::End(_) => {
                if let Some((part, _, words)) = reading.take_if(|(_, began, _)| *began == deep) {
                    item.as_mut().unwrap_or(&mut whole).put(part, &words);
                }
                if let Some(done) = item.take_if(|_| of_item == deep) {
                    items.extend(done.item(base, now));
                }
                deep = deep.saturating_sub(1);
            }
            Event::Eof => break,
            _ => {}
        }
    }
    if !known {
        return None;
    }
    // Stable: those of a feed without dates stay as it gives them.
    items.sort_by_key(|i| std::cmp::Reverse(i.at));
    items.truncate(MOST_ITEMS);
    let host = base.host_str().unwrap_or_default();
    Some(News {
        name: words(&whole.title, 80).unwrap_or_else(|| host.trim_start_matches("www.").to_owned()),
        items,
    })
}

/// Of a link that holds its address as Atom writes it: whether it leads to the page of the item, and that address.
fn linked(tag: &BytesStart<'_>) -> Option<(bool, String)> {
    let of = |name: &str| {
        tag.attributes()
            .flatten()
            .find(|a| a.key.as_ref() == name)
            .and_then(|a| plain(&a.value, 2000))
    };
    let href = of("href")?;
    Some((of("rel").is_none_or(|rel| rel == "alternate"), href))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    fn at(url: &str) -> Url {
        Url::parse(url).unwrap()
    }

    #[test]
    fn what_an_rss_feed_says() {
        let said = r#"<?xml version="1.0"?>
<?xml-stylesheet href="/style.xsl"?>
<rss version="2.0" xmlns:atom="http://www.w3.org/2005/Atom" xmlns:media="http://search.yahoo.com/mrss/"><channel>
  <title>The Harbour &amp; the Hills</title><link>https://news.example.org/</link>
  <atom:link href="https://news.example.org/feed" rel="self"/>
  <image><title>A logo</title><link>https://news.example.org/logo</link></image>
  <item><title>An older one</title><link>/2027/older</link><pubDate>Thu, 01 Jan 2026 08:00:00 GMT</pubDate></item>
  <item><title><![CDATA[Boats &amp; bridges: 3 < 5]]></title><guid>https://news.example.org/2027/boats</guid>
    <media:content><media:title>Not this</media:title></media:content>
    <description>&lt;p&gt;The &lt;b&gt;bridge&lt;/b&gt;s open.&lt;/p&gt;&lt;script&gt;alert(1)&lt;/script&gt;&lt;p&gt;At noon&nbsp;again.&lt;/p&gt;</description>
    <pubDate>Fri, 02 Jan 2026 09:30:00 +0100</pubDate></item>
  <item><guid isPermaLink="false">12</guid><description>Only a few words</description></item>
  <item><title>Leads elsewhere</title><link>javascript:alert(1)</link></item>
</channel></rss>"#;
        let news = feed(said, &at("https://news.example.org/feed")).unwrap();
        assert_eq!(news.name, "The Harbour & the Hills");
        let titles: Vec<&str> = news.items.iter().map(|i| i.title.as_str()).collect();
        assert_eq!(
            titles,
            [
                "Boats & bridges: 3 < 5",
                "An older one",
                "Only a few words",
                "Leads elsewhere"
            ]
        );
        let boats = &news.items[0];
        assert_eq!(boats.url.as_deref(), Some("https://news.example.org/2027/boats"));
        assert_eq!(boats.about.as_deref(), Some("The bridges open. At noon again."));
        assert_eq!(boats.at.unwrap().unix_timestamp(), 1_767_342_600);
        assert_eq!(
            news.items[1].url.as_deref(),
            Some("https://news.example.org/2027/older")
        );
        assert_eq!((&news.items[2].url, &news.items[2].about), (&None, &None));
        assert_eq!(news.items[3].url, None);
    }

    #[test]
    fn what_an_atom_feed_says() {
        let said = r#"<feed xmlns="http://www.w3.org/2005/Atom"><title type="html">Notes</title>
  <link rel="self" href="https://a.example.org/atom.xml"/><link href="https://a.example.org/"/>
  <entry><title type="xhtml"><div xmlns="http://www.w3.org/1999/xhtml">A <i>new</i> version</div></title>
    <link rel="enclosure" href="https://a.example.org/sound.mp3"/><link rel="alternate" href="/v2"/>
    <id>tag:a.example.org,2027:2</id><author><name>Nora</name></author>
    <updated>2027-01-02T10:00:00Z</updated><published>2027-01-01T10:00:00Z</published>
    <content type="html">&lt;p&gt;What is new.&lt;/p&gt;</content>
    <source><title>Somewhere else</title></source></entry>
  <entry><title>From the year to come</title><updated>2999-01-01T00:00:00Z</updated></entry>
</feed>"#;
        let news = feed(said, &at("https://a.example.org/atom.xml")).unwrap();
        assert_eq!(news.name, "Notes");
        assert!(news.items[0].at.unwrap() <= OffsetDateTime::now_utc());
        let item = &news.items[1];
        assert_eq!(item.title, "A new version");
        assert_eq!(item.url.as_deref(), Some("https://a.example.org/v2"));
        assert_eq!(item.about.as_deref(), Some("What is new."));
        assert_eq!(item.at.unwrap().unix_timestamp(), 1_798_797_600);
    }

    #[test]
    fn a_page_says_where_its_feed_is() {
        let page = r#"<!doctype html><html><head><link rel="stylesheet" href="/a.css"><link rel="alternate" hreflang="fr" href="/fr">
            <link rel="alternate" type="application/rss+xml" title="News" href="/feed?a=1&amp;b=2"></head><body>…"#;
        let home = at("https://blog.example.org/en/");
        assert_eq!(feed(page, &home), None);
        assert_eq!(
            feed_named(page, &home).unwrap().as_str(),
            "https://blog.example.org/feed?a=1&b=2"
        );
        assert_eq!(feed_named("<html><head></head></html>", &home), None);
        assert_eq!(feed("{\"version\": 1}", &home), None);
        assert_eq!(feed("", &home), None);
    }

    #[test]
    fn an_older_encoding_is_read() {
        let said = b"<?xml version=\"1.0\" encoding=\"ISO-8859-1\"?><rss><channel><title>L'\xe9t\xe9</title></channel></rss>";
        let news = feed(&text(said), &at("https://a.example.org/")).unwrap();
        assert_eq!((news.name.as_str(), news.items.len()), ("L'été", 0));
    }

    #[test]
    fn the_address_somebody_types() {
        let of = |typed: &str| address_of(typed).map(|u| u.to_string());
        assert_eq!(
            of(" news.example.org ").as_deref(),
            Some("https://news.example.org/")
        );
        assert_eq!(
            of("http://news.example.org/rss").as_deref(),
            Some("https://news.example.org/rss")
        );
        assert_eq!(
            of("feed://news.example.org/rss").as_deref(),
            Some("https://news.example.org/rss")
        );
        for bad in [
            "",
            "the news",
            "localhost",
            "ftp://news.example.org",
            "file:///etc/passwd",
        ] {
            assert_eq!(of(bad), None, "{bad}");
        }
    }

    #[test]
    fn a_site_that_fails_is_asked_less_and_less() {
        let mut kept = Kept::default();
        assert!(!kept.is_fresh());
        let news = News {
            name: "News".into(),
            items: vec![],
        };
        kept.take(Ok(news.clone()));
        assert!(kept.is_fresh());
        let ago = |kept: &mut Kept, minutes: u64| {
            kept.asked = Instant::now().checked_sub(Duration::from_secs(minutes * 60));
            kept.is_fresh()
        };
        assert!(ago(&mut kept, 29) && !ago(&mut kept, 31));
        kept.take(Err(Lack::Answer));
        assert!(ago(&mut kept, 4) && !ago(&mut kept, 6));
        // What it said before is still shown.
        assert_eq!(kept.given().unwrap(), news);
        for _ in 0..40 {
            kept.take(Err(Lack::Answer));
        }
        assert!(ago(&mut kept, 150) && !ago(&mut kept, 170));
        let mut never = Kept::default();
        never.take(Err(Lack::Feed));
        assert_eq!(never.given().unwrap_err().fields[0].code, "no_feed");
    }
}
