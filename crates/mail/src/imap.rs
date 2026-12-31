//! IMAP: sign in, find the special folders, search, read, keep drafts, mark messages read and put them in
//! another folder. Nothing here deletes a message for good.

mod wire;

use std::pin::Pin;
use std::task::{Context, Poll};

use bragnan_core::error::Error;
use imap_proto::{
    AttributeValue, Capability, MailboxDatum, MessageSection, NameAttribute, Response, SectionPath,
};
use time::OffsetDateTime;
use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};
use tokio::net::TcpStream;
use tokio_rustls::client::TlsStream;
use zeroize::Zeroizing;

use crate::parse::{self, Summary};
use crate::{Credentials, MAX_MESSAGE, Security, Server, Settings, TIMEOUT, fail};
use wire::{Client, Command, Fault, Frame};

/// The socket under the IMAP session: plain (allowed private hosts only) or TLS.
#[derive(Debug)]
pub enum Conn {
    Plain(TcpStream),
    Tls(Box<TlsStream<TcpStream>>),
}

impl AsyncRead for Conn {
    fn poll_read(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<std::io::Result<()>> {
        match self.get_mut() {
            Conn::Plain(s) => Pin::new(s).poll_read(cx, buf),
            Conn::Tls(s) => Pin::new(s.as_mut()).poll_read(cx, buf),
        }
    }
}

impl AsyncWrite for Conn {
    fn poll_write(self: Pin<&mut Self>, cx: &mut Context<'_>, buf: &[u8]) -> Poll<std::io::Result<usize>> {
        match self.get_mut() {
            Conn::Plain(s) => Pin::new(s).poll_write(cx, buf),
            Conn::Tls(s) => Pin::new(s.as_mut()).poll_write(cx, buf),
        }
    }
    fn poll_flush(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        match self.get_mut() {
            Conn::Plain(s) => Pin::new(s).poll_flush(cx),
            Conn::Tls(s) => Pin::new(s.as_mut()).poll_flush(cx),
        }
    }
    fn poll_shutdown(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        match self.get_mut() {
            Conn::Plain(s) => Pin::new(s).poll_shutdown(cx),
            Conn::Tls(s) => Pin::new(s.as_mut()).poll_shutdown(cx),
        }
    }
}

async fn tls(tcp: TcpStream, host: &str) -> Result<Conn, Error> {
    let stream = crate::tls_connector()?
        .connect(crate::server_name(host)?, tcp)
        .await
        .map_err(|_| fail("tls"))?;
    Ok(Conn::Tls(Box::new(stream)))
}

async fn timed<T, E>(f: impl Future<Output = Result<T, E>>) -> Result<T, Error> {
    match tokio::time::timeout(TIMEOUT, f).await {
        Ok(Ok(v)) => Ok(v),
        Ok(Err(_)) => Err(fail("protocol")),
        Err(_) => Err(fail("unreachable")),
    }
}

/// The folders of a mailbox, and those the server keeps for a purpose.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Folders {
    pub all: Vec<String>,
    pub drafts: Option<String>,
    pub sent: Option<String>,
    pub trash: Option<String>,
    /// Where an archived message goes. Gmail has no such folder: a message out of the inbox stays in "All Mail".
    pub archive: Option<String>,
}

pub struct Session {
    inner: Client<Conn>,
}

/// What to look for. Empty fields are ignored; with none, the most recent messages are listed.
#[derive(Debug, Clone, Default)]
pub struct Query {
    pub folder: Option<String>,
    pub from: Option<String>,
    pub subject: Option<String>,
    pub text: Option<String>,
    pub since: Option<time::Date>,
    pub unread_only: bool,
    /// A header that must contain a value (`Message-ID`, `X-Bragnan-Key`).
    pub header: Option<(String, String)>,
}

fn imap_date(d: time::Date) -> String {
    const MONTHS: [&str; 12] = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    format!(
        "{}-{}-{}",
        d.day(),
        MONTHS[usize::from(u8::from(d.month())) - 1],
        d.year()
    )
}

/// `UID SEARCH` with the criteria for a query (`CHARSET UTF-8` when a value is not ASCII, and then
/// that value goes as a literal).
pub(crate) fn criteria(q: &Query) -> Result<Command<'_>, Error> {
    let mut cmd = Command::new("UID SEARCH");
    let values: Vec<(&str, &str)> = [("FROM", &q.from), ("SUBJECT", &q.subject), ("TEXT", &q.text)]
        .into_iter()
        .filter_map(|(key, value)| {
            value
                .as_deref()
                .map(str::trim)
                .filter(|v| !v.is_empty())
                .map(|v| (key, v))
        })
        .collect();
    let header = match &q.header {
        Some((name, value)) => {
            if !name.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') || name.is_empty() {
                return Err(Error::field("query", "invalid"));
            }
            Some((name.as_str(), value.as_str()))
        }
        None => None,
    };
    let all = values.iter().map(|(_, v)| *v).chain(header.map(|(_, v)| v));
    for v in all.clone() {
        if v.contains(['\r', '\n']) || v.len() > 200 {
            return Err(Error::field("query", "invalid"));
        }
    }
    if all.into_iter().any(|v| !v.is_ascii()) {
        cmd = cmd.atom("CHARSET").atom("UTF-8");
    }
    let mut empty = true;
    for (key, v) in values {
        cmd = cmd.atom(key).string(v);
        empty = false;
    }
    if let Some(d) = q.since {
        cmd = cmd.atom("SINCE").atom(&imap_date(d));
        empty = false;
    }
    if q.unread_only {
        cmd = cmd.atom("UNSEEN");
        empty = false;
    }
    if let Some((name, value)) = header {
        cmd = cmd.atom("HEADER").atom(name).string(value);
        empty = false;
    }
    if empty {
        cmd = cmd.atom("ALL");
    }
    if !cmd.is_valid() {
        return Err(Error::field("query", "invalid"));
    }
    Ok(cmd)
}

/// The SASL XOAUTH2 initial response: `user=…^Aauth=Bearer …^A^A` (base64-encoded by the client).
pub(crate) fn xoauth2_response(user: &str, token: &str) -> Zeroizing<String> {
    Zeroizing::new(format!("user={user}\x01auth=Bearer {token}\x01\x01"))
}

/// The parsed untagged responses of a command (those `imap-proto` does not know are skipped).
fn parsed(frames: &[Frame]) -> impl Iterator<Item = Response<'_>> {
    frames.iter().filter_map(Frame::parse)
}

fn fetched<'a>(frames: &'a [Frame]) -> impl Iterator<Item = Vec<AttributeValue<'a>>> {
    parsed(frames).filter_map(|r| match r {
        Response::Fetch(_, attrs) => Some(attrs),
        _ => None,
    })
}

fn uid_of(attrs: &[AttributeValue<'_>]) -> Option<u32> {
    attrs.iter().find_map(|a| match a {
        AttributeValue::Uid(u) => Some(*u),
        _ => None,
    })
}

fn message_size(attrs: &[AttributeValue<'_>]) -> Option<u32> {
    attrs.iter().find_map(|a| match a {
        AttributeValue::Rfc822Size(s) => Some(*s),
        _ => None,
    })
}

/// The header section (`BODY[HEADER…]` or `RFC822.HEADER`).
fn header_of<'a>(attrs: &'a [AttributeValue<'a>]) -> Option<&'a [u8]> {
    attrs.iter().find_map(|a| match a {
        AttributeValue::BodySection {
            section: Some(SectionPath::Full(MessageSection::Header)),
            data: Some(d),
            ..
        }
        | AttributeValue::Rfc822Header(Some(d)) => Some(d.as_ref()),
        _ => None,
    })
}

/// The whole message (`BODY[]` or `RFC822`).
fn body_of<'a>(attrs: &'a [AttributeValue<'a>]) -> Option<&'a [u8]> {
    attrs.iter().find_map(|a| match a {
        AttributeValue::BodySection {
            section: None,
            data: Some(d),
            ..
        }
        | AttributeValue::Rfc822(Some(d)) => Some(d.as_ref()),
        _ => None,
    })
}

fn seen(attrs: &[AttributeValue<'_>]) -> bool {
    attrs.iter().any(|a| match a {
        AttributeValue::Flags(flags) => flags.iter().any(|f| f.eq_ignore_ascii_case("\\Seen")),
        _ => false,
    })
}

/// What was fetched of each message, one summary a message. While it answers, a server may also say that a message has just changed: a
/// line with its number and its flags only, which is news of a message and not another one.
fn summaries(folder: &str, frames: &[Frame]) -> Vec<Summary> {
    let mut out: Vec<Summary> = Vec::new();
    let mut news: Vec<(u32, bool)> = Vec::new();
    for attrs in fetched(frames) {
        let Some(uid) = uid_of(&attrs) else { continue };
        let header = header_of(&attrs);
        if header.is_none() && message_size(&attrs).is_none() {
            if attrs.iter().any(|a| matches!(a, AttributeValue::Flags(_))) {
                news.push((uid, seen(&attrs)));
            }
            continue;
        }
        if out.iter().any(|s| s.uid == uid) {
            continue;
        }
        out.extend(parse::summary(
            folder,
            uid,
            header.unwrap_or_default(),
            seen(&attrs),
            message_size(&attrs),
        ));
    }
    for (uid, seen) in news {
        if let Some(message) = out.iter_mut().find(|s| s.uid == uid) {
            message.seen = seen;
        }
    }
    out
}

impl Session {
    /// Connects and signs in.
    pub async fn open(server: &Server, creds: &Credentials, settings: &Settings) -> Result<Self, Error> {
        let addrs = crate::resolve(server, settings).await?;
        let tcp = crate::connect(server, &addrs, settings).await?;
        let conn = match server.security {
            Security::Tls => tls(tcp, &server.host).await?,
            Security::None => Conn::Plain(tcp),
            Security::StartTls => {
                let mut client = Client::new(Conn::Plain(tcp));
                timed(client.greeting()).await?;
                timed(client.run(&Command::new("STARTTLS"))).await?;
                let Conn::Plain(tcp) = client.into_inner().map_err(|_| fail("protocol"))? else {
                    return Err(fail("protocol"));
                };
                tls(tcp, &server.host).await?
            }
        };
        let mut client = Client::new(conn);
        if server.security != Security::StartTls {
            // The greeting; after STARTTLS there is none.
            timed(client.greeting()).await?;
        }
        let login = if creds.xoauth2 {
            let response = xoauth2_response(&creds.username, &creds.password);
            tokio::time::timeout(TIMEOUT, client.authenticate("XOAUTH2", response.as_bytes())).await
        } else {
            let cmd = Command::new("LOGIN")
                .string(&creds.username)
                .string(creds.password.as_str());
            tokio::time::timeout(TIMEOUT, client.run(&cmd))
                .await
                .map(|r| r.map(drop))
        };
        match login {
            Ok(Ok(())) => Ok(Self { inner: client }),
            Ok(Err(_)) => Err(fail("auth_failed")),
            Err(_) => Err(fail("unreachable")),
        }
    }

    pub async fn folders(&mut self) -> Result<Folders, Error> {
        let frames = timed(self.inner.run(&Command::new("LIST").string("").string("*"))).await?;
        let mut out = Folders::default();
        let mut everything = None;
        for r in parsed(&frames) {
            let Response::MailboxData(MailboxDatum::List(n)) = r else {
                continue;
            };
            if n.name_attributes.contains(&NameAttribute::NoSelect) {
                continue;
            }
            let name = n.name.into_owned();
            for (purpose, folder) in [
                (NameAttribute::Drafts, &mut out.drafts),
                (NameAttribute::Sent, &mut out.sent),
                (NameAttribute::Trash, &mut out.trash),
                (NameAttribute::Archive, &mut out.archive),
                (NameAttribute::All, &mut everything),
            ] {
                if n.name_attributes.contains(&purpose) {
                    *folder = Some(name.clone());
                }
            }
            out.all.push(name);
        }
        // Servers without special-use flags: the usual names.
        let by_name = |wanted: &[&str]| {
            out.all
                .iter()
                .find(|n| {
                    let leaf = n.rsplit(['/', '.']).next().unwrap_or(n);
                    wanted.iter().any(|w| leaf.eq_ignore_ascii_case(w))
                })
                .cloned()
        };
        if out.drafts.is_none() {
            out.drafts = by_name(&["Drafts", "Draft"]);
        }
        if out.sent.is_none() {
            out.sent = by_name(&["Sent", "Sent Items", "Sent Messages"]);
        }
        if out.trash.is_none() {
            out.trash = by_name(&["Trash", "Deleted Items", "Deleted Messages", "Deleted", "Bin"]);
        }
        if out.archive.is_none() {
            out.archive = by_name(&["Archive", "Archives"]).or(everything);
        }
        Ok(out)
    }

    /// The drafts folder, created when the server has none.
    pub async fn drafts_folder(&mut self) -> Result<String, Error> {
        if let Some(d) = self.folders().await?.drafts {
            return Ok(d);
        }
        self.create("Drafts").await?;
        Ok("Drafts".into())
    }

    /// Opens a folder read-only (`EXAMINE`): nothing in it is marked read.
    async fn examine(&mut self, folder: &str) -> Result<(), Error> {
        timed(self.inner.run(&Command::new("EXAMINE").string(folder)))
            .await
            .map(drop)
            .map_err(|_| Error::field("folder", "unknown"))
    }

    /// Newest first, at most `limit`.
    pub async fn search(&mut self, q: &Query, limit: usize) -> Result<Vec<Summary>, Error> {
        let folder = q.folder.clone().unwrap_or_else(|| "INBOX".into());
        let criteria = criteria(q)?;
        self.examine(&folder).await?;
        let found = timed(self.inner.run(&criteria)).await?;
        let mut uids: Vec<u32> = parsed(&found)
            .filter_map(|r| match r {
                Response::MailboxData(MailboxDatum::Search(uids)) => Some(uids),
                _ => None,
            })
            .flatten()
            .collect();
        uids.sort_unstable_by_key(|u| std::cmp::Reverse(*u));
        uids.dedup();
        uids.truncate(limit);
        self.headers(&folder, &uids).await
    }

    /// Those of `uids` that are in the folder, newest first, without marking them read.
    pub async fn these(&mut self, folder: &str, uids: &[u32]) -> Result<Vec<Summary>, Error> {
        self.examine(folder).await?;
        self.headers(folder, uids).await
    }

    async fn headers(&mut self, folder: &str, uids: &[u32]) -> Result<Vec<Summary>, Error> {
        if uids.is_empty() {
            return Ok(Vec::new());
        }
        let fetch = Command::new("UID FETCH")
            .atom(&set(uids))
            .atom("(UID FLAGS RFC822.SIZE BODY.PEEK[HEADER.FIELDS (FROM TO CC SUBJECT DATE MESSAGE-ID)])");
        let frames = timed(self.inner.run(&fetch)).await?;
        let mut out = summaries(folder, &frames);
        out.sort_by_key(|s| std::cmp::Reverse(s.uid));
        Ok(out)
    }

    /// The whole message (without marking it read).
    pub async fn fetch(&mut self, folder: &str, uid: u32) -> Result<Vec<u8>, Error> {
        self.examine(folder).await?;
        let id = uid.to_string();
        let sizes = timed(
            self.inner
                .run(&Command::new("UID FETCH").atom(&id).atom("(UID RFC822.SIZE)")),
        )
        .await?;
        let size = fetched(&sizes)
            .find(|attrs| uid_of(attrs) == Some(uid))
            .and_then(|attrs| message_size(&attrs))
            .ok_or_else(|| Error::field("uid", "unknown"))?;
        if size as usize > MAX_MESSAGE {
            return Err(Error::field("uid", "too_large"));
        }
        let cmd = Command::new("UID FETCH").atom(&id).atom("(UID BODY.PEEK[])");
        let bodies = match tokio::time::timeout(TIMEOUT, self.inner.run(&cmd)).await {
            Ok(Ok(frames)) => frames,
            // The server sent more than it announced.
            Ok(Err(Fault::TooLarge)) => return Err(Error::field("uid", "too_large")),
            Ok(Err(_)) => return Err(fail("protocol")),
            Err(_) => return Err(fail("unreachable")),
        };
        fetched(&bodies)
            .find(|attrs| uid_of(attrs) == Some(uid))
            .and_then(|attrs| body_of(&attrs).map(<[u8]>::to_vec))
            .ok_or_else(|| Error::field("uid", "unknown"))
    }

    /// Stores a message in a folder with the given flags (for example `(\Draft \Seen)`).
    pub async fn append(&mut self, folder: &str, flags: &str, raw: &[u8]) -> Result<(), Error> {
        let cmd = Command::new("APPEND").string(folder).atom(flags).literal(raw);
        timed(self.inner.run(&cmd)).await.map(drop)
    }

    /// Opens a folder to change what is in it.
    async fn select(&mut self, folder: &str) -> Result<(), Error> {
        timed(self.inner.run(&Command::new("SELECT").string(folder)))
            .await
            .map(drop)
            .map_err(|_| Error::field("folder", "unknown"))
    }

    pub async fn mark_seen(&mut self, folder: &str, uid: u32) -> Result<(), Error> {
        self.mark(folder, &[uid], true).await
    }

    /// Marks messages read, or unread.
    pub async fn mark(&mut self, folder: &str, uids: &[u32], seen: bool) -> Result<(), Error> {
        self.select(folder).await?;
        let cmd = Command::new("UID STORE")
            .atom(&set(uids))
            .atom(if seen { "+FLAGS.SILENT" } else { "-FLAGS.SILENT" })
            .atom("(\\Seen)");
        timed(self.inner.run(&cmd)).await.map(drop)
    }

    /// Puts messages in another folder. A server without `MOVE` (RFC 6851) copies them, then takes these very
    /// messages out of the first folder (`UIDPLUS`, RFC 4315). One with neither could only empty the folder of
    /// everything any program marked as deleted there: it is refused, and nothing changes.
    pub async fn put(&mut self, folder: &str, uids: &[u32], to: &str) -> Result<(), Error> {
        let known = timed(self.inner.run(&Command::new("CAPABILITY"))).await?;
        let can = |what: &str| {
            parsed(&known).any(|r| match r {
                Response::Capabilities(all) => all
                    .iter()
                    .any(|c| matches!(c, Capability::Atom(name) if name.eq_ignore_ascii_case(what))),
                _ => false,
            })
        };
        let (moves, one_by_one) = (can("MOVE"), can("UIDPLUS"));
        if !moves && !one_by_one {
            return Err(Error::field("folder", "cannot_move"));
        }
        self.select(folder).await?;
        let set = set(uids);
        if moves {
            return timed(self.inner.run(&Command::new("UID MOVE").atom(&set).string(to)))
                .await
                .map(drop);
        }
        timed(self.inner.run(&Command::new("UID COPY").atom(&set).string(to))).await?;
        let gone = Command::new("UID STORE")
            .atom(&set)
            .atom("+FLAGS.SILENT")
            .atom("(\\Deleted)");
        timed(self.inner.run(&gone)).await?;
        timed(self.inner.run(&Command::new("UID EXPUNGE").atom(&set)))
            .await
            .map(drop)
    }

    /// Makes a folder.
    pub async fn create(&mut self, folder: &str) -> Result<(), Error> {
        timed(self.inner.run(&Command::new("CREATE").string(folder)))
            .await
            .map(drop)
    }

    /// Says goodbye (LOGOUT) and closes the connection.
    pub async fn logout(self) {
        let _ = tokio::time::timeout(TIMEOUT, self.inner.logout()).await;
    }
}

/// Signs in and lists the folders: the check run when an account is added or tested.
pub async fn test(server: &Server, creds: &Credentials, settings: &Settings) -> Result<Folders, Error> {
    let mut s = Session::open(server, creds, settings).await?;
    let folders = s.folders().await;
    s.logout().await;
    folders
}

/// A set of messages as IMAP writes it.
fn set(uids: &[u32]) -> String {
    uids.iter().map(u32::to_string).collect::<Vec<_>>().join(",")
}

/// The date a search starts from, `days` ago.
pub fn days_ago(days: i64) -> time::Date {
    (OffsetDateTime::now_utc() - time::Duration::days(days)).date()
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;

    fn wire(q: &Query) -> String {
        String::from_utf8(criteria(q).unwrap().wire("A1")).unwrap()
    }

    #[test]
    fn criteria_are_quoted_and_refuse_line_breaks() {
        let q = Query {
            from: Some("ada@example.org".into()),
            subject: Some("say \"hi\"".into()),
            since: time::Date::from_calendar_date(2026, time::Month::March, 5).ok(),
            unread_only: true,
            ..Default::default()
        };
        assert_eq!(
            wire(&q),
            "A1 UID SEARCH FROM \"ada@example.org\" SUBJECT \"say \\\"hi\\\"\" SINCE 5-Mar-2026 UNSEEN\r\n"
        );
        assert_eq!(wire(&Query::default()), "A1 UID SEARCH ALL\r\n");
        // Non-ASCII text: the UTF-8 charset, and the value as a literal (quoted strings are 7-bit).
        let utf8 = Query {
            text: Some("réunion".into()),
            ..Default::default()
        };
        assert_eq!(wire(&utf8), "A1 UID SEARCH CHARSET UTF-8 TEXT {8}\r\nréunion\r\n");
        let header = Query {
            header: Some(("X-Bragnan-Key".into(), "k-1".into())),
            ..Default::default()
        };
        assert_eq!(wire(&header), "A1 UID SEARCH HEADER X-Bragnan-Key \"k-1\"\r\n");
        for bad in [
            Query {
                text: Some("x\r\nA1 LOGOUT".into()),
                ..Default::default()
            },
            Query {
                from: Some("x\ny".into()),
                ..Default::default()
            },
            Query {
                header: Some(("X-Key".into(), "a\rb".into())),
                ..Default::default()
            },
            Query {
                header: Some(("X Key".into(), "v".into())),
                ..Default::default()
            },
            Query {
                subject: Some("x".repeat(201)),
                ..Default::default()
            },
        ] {
            assert!(criteria(&bad).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn fetch_responses_give_the_uid_flags_size_header_and_body() {
        let frame = wire::tests_frame(
            b"* 3 FETCH (UID 12 FLAGS (\\Seen \\Answered) RFC822.SIZE 345 \
              BODY[HEADER.FIELDS (FROM SUBJECT)] {18}\r\nSubject: Lunch\r\n\r\n)\r\n",
        );
        let attrs: Vec<_> = fetched(std::slice::from_ref(&frame)).collect();
        assert_eq!(attrs.len(), 1);
        assert_eq!(uid_of(&attrs[0]), Some(12));
        assert_eq!(message_size(&attrs[0]), Some(345));
        assert!(seen(&attrs[0]));
        assert_eq!(header_of(&attrs[0]), Some(&b"Subject: Lunch\r\n\r\n"[..]));
        let body = wire::tests_frame(b"* 1 FETCH (UID 4 BODY[] {5}\r\nHello)\r\n");
        let attrs: Vec<_> = fetched(std::slice::from_ref(&body)).collect();
        assert_eq!(body_of(&attrs[0]), Some(&b"Hello"[..]));
        assert!(!seen(&attrs[0]));
    }

    #[test]
    fn a_message_that_changes_while_it_is_read_is_counted_once() {
        let frames = [
            wire::tests_frame(b"* 3 FETCH (UID 12 FLAGS (\\Seen))\r\n"),
            wire::tests_frame(
                b"* 3 FETCH (UID 12 FLAGS () RFC822.SIZE 345 \
                  BODY[HEADER.FIELDS (FROM SUBJECT)] {18}\r\nSubject: Lunch\r\n\r\n)\r\n",
            ),
            wire::tests_frame(b"* 4 FETCH (UID 13 FLAGS (\\Seen))\r\n"),
            wire::tests_frame(b"* 3 FETCH (UID 12 RFC822.SIZE 345)\r\n"),
        ];
        let found = summaries("INBOX", &frames);
        assert_eq!(found.len(), 1);
        assert_eq!((found[0].uid, found[0].subject.as_str()), (12, "Lunch"));
        assert!(found[0].seen, "read by another program meanwhile");
    }
}
