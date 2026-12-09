//! IMAP: sign in, find the special folders, search, read, keep drafts and mark messages read.

use std::pin::Pin;
use std::task::{Context, Poll};

use async_imap::types::NameAttribute;
use bragnan_core::error::Error;
use futures_util::TryStreamExt;
use time::OffsetDateTime;
use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};
use tokio::net::TcpStream;
use tokio_rustls::client::TlsStream;
use zeroize::Zeroizing;

use crate::parse::{self, Summary};
use crate::{Credentials, MAX_MESSAGE, Security, Server, Settings, TIMEOUT, fail};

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

/// Where drafts and sent messages go on this server.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Folders {
    pub all: Vec<String>,
    pub drafts: Option<String>,
    pub sent: Option<String>,
}

pub struct Session {
    inner: async_imap::Session<Conn>,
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

/// A quoted IMAP string; line breaks are refused (they would end the command).
fn quoted(v: &str) -> Result<String, Error> {
    if v.contains(['\r', '\n']) || v.len() > 200 {
        return Err(Error::field("query", "invalid"));
    }
    Ok(format!("\"{}\"", v.replace('\\', "\\\\").replace('"', "\\\"")))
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

/// The SEARCH criteria for a query (a `CHARSET UTF-8` prefix when a value is not ASCII).
pub fn criteria(q: &Query) -> Result<String, Error> {
    let mut parts = Vec::new();
    let mut utf8 = false;
    for (key, value) in [("FROM", &q.from), ("SUBJECT", &q.subject), ("TEXT", &q.text)] {
        if let Some(v) = value.as_deref().map(str::trim).filter(|v| !v.is_empty()) {
            utf8 |= !v.is_ascii();
            parts.push(format!("{key} {}", quoted(v)?));
        }
    }
    if let Some(d) = q.since {
        parts.push(format!("SINCE {}", imap_date(d)));
    }
    if q.unread_only {
        parts.push("UNSEEN".into());
    }
    if let Some((name, value)) = &q.header {
        if !name.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') || name.is_empty() {
            return Err(Error::field("query", "invalid"));
        }
        parts.push(format!("HEADER {name} {}", quoted(value)?));
    }
    if parts.is_empty() {
        parts.push("ALL".into());
    }
    let body = parts.join(" ");
    Ok(if utf8 {
        format!("CHARSET UTF-8 {body}")
    } else {
        body
    })
}

/// The SASL XOAUTH2 initial response: `user=…^Aauth=Bearer …^A^A` (base64-encoded by the client).
pub(crate) fn xoauth2_response(user: &str, token: &str) -> Zeroizing<String> {
    Zeroizing::new(format!("user={user}\x01auth=Bearer {token}\x01\x01"))
}

/// Answers the server's first (empty) challenge with the token; a later challenge carries the
/// server's error, answered with an empty line so that it can end the exchange with NO.
struct XOAuth2 {
    response: Option<Zeroizing<String>>,
}

impl async_imap::Authenticator for XOAuth2 {
    type Response = Zeroizing<String>;

    fn process(&mut self, _challenge: &[u8]) -> Self::Response {
        self.response.take().unwrap_or_default()
    }
}

impl Session {
    /// Connects and signs in.
    pub async fn open(server: &Server, creds: &Credentials, settings: &Settings) -> Result<Self, Error> {
        let addrs = crate::resolve(server, settings).await?;
        let tcp = crate::connect(&addrs).await?;
        let conn = match server.security {
            Security::Tls => tls(tcp, &server.host).await?,
            Security::None => Conn::Plain(tcp),
            Security::StartTls => {
                let mut client = async_imap::Client::new(Conn::Plain(tcp));
                timed(client.read_response()).await?;
                timed(client.run_command_and_check_ok("STARTTLS", None)).await?;
                let Conn::Plain(tcp) = client.into_inner() else {
                    return Err(fail("protocol"));
                };
                tls(tcp, &server.host).await?
            }
        };
        let mut client = async_imap::Client::new(conn);
        if server.security != Security::StartTls {
            // The greeting; after STARTTLS there is none.
            timed(client.read_response()).await?;
        }
        let login = if creds.xoauth2 {
            let auth = XOAuth2 {
                response: Some(xoauth2_response(&creds.username, &creds.password)),
            };
            tokio::time::timeout(TIMEOUT, client.authenticate("XOAUTH2", auth)).await
        } else {
            tokio::time::timeout(TIMEOUT, client.login(&creds.username, creds.password.as_str())).await
        };
        match login {
            Ok(Ok(inner)) => Ok(Self { inner }),
            Ok(Err(_)) => Err(fail("auth_failed")),
            Err(_) => Err(fail("unreachable")),
        }
    }

    pub async fn folders(&mut self) -> Result<Folders, Error> {
        let names: Vec<async_imap::types::Name> =
            timed(async { self.inner.list(Some(""), Some("*")).await?.try_collect().await }).await?;
        let mut out = Folders {
            all: Vec::new(),
            drafts: None,
            sent: None,
        };
        for n in &names {
            if n.attributes().contains(&NameAttribute::NoSelect) {
                continue;
            }
            let name = n.name().to_owned();
            if n.attributes().contains(&NameAttribute::Drafts) {
                out.drafts = Some(name.clone());
            }
            if n.attributes().contains(&NameAttribute::Sent) {
                out.sent = Some(name.clone());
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
        Ok(out)
    }

    /// The drafts folder, created when the server has none.
    pub async fn drafts_folder(&mut self) -> Result<String, Error> {
        if let Some(d) = self.folders().await?.drafts {
            return Ok(d);
        }
        timed(self.inner.create("Drafts")).await?;
        Ok("Drafts".into())
    }

    /// Newest first, at most `limit`.
    pub async fn search(&mut self, q: &Query, limit: usize) -> Result<Vec<Summary>, Error> {
        let folder = q.folder.clone().unwrap_or_else(|| "INBOX".into());
        let criteria = criteria(q)?;
        timed(self.inner.examine(&folder))
            .await
            .map_err(|_| Error::field("folder", "unknown"))?;
        let mut uids: Vec<u32> = timed(self.inner.uid_search(&criteria))
            .await?
            .into_iter()
            .collect();
        uids.sort_unstable_by_key(|u| std::cmp::Reverse(*u));
        uids.truncate(limit);
        if uids.is_empty() {
            return Ok(Vec::new());
        }
        let set = uids.iter().map(u32::to_string).collect::<Vec<_>>().join(",");
        let fetches: Vec<async_imap::types::Fetch> = timed(async {
            self.inner
                .uid_fetch(
                    &set,
                    "(UID FLAGS RFC822.SIZE BODY.PEEK[HEADER.FIELDS (FROM TO CC SUBJECT DATE MESSAGE-ID)])",
                )
                .await?
                .try_collect()
                .await
        })
        .await?;
        let mut out: Vec<Summary> = fetches
            .iter()
            .filter_map(|f| {
                let uid = f.uid?;
                let seen = f.flags().any(|fl| matches!(fl, async_imap::types::Flag::Seen));
                parse::summary(&folder, uid, f.header().unwrap_or_default(), seen, f.size)
            })
            .collect();
        out.sort_by_key(|s| std::cmp::Reverse(s.uid));
        Ok(out)
    }

    /// The whole message (without marking it read).
    pub async fn fetch(&mut self, folder: &str, uid: u32) -> Result<Vec<u8>, Error> {
        timed(self.inner.examine(folder))
            .await
            .map_err(|_| Error::field("folder", "unknown"))?;
        let sizes: Vec<async_imap::types::Fetch> = timed(async {
            self.inner
                .uid_fetch(uid.to_string(), "(UID RFC822.SIZE)")
                .await?
                .try_collect()
                .await
        })
        .await?;
        let size = sizes
            .iter()
            .find(|f| f.uid == Some(uid))
            .and_then(|f| f.size)
            .ok_or_else(|| Error::field("uid", "unknown"))?;
        if size as usize > MAX_MESSAGE {
            return Err(Error::field("uid", "too_large"));
        }
        let bodies: Vec<async_imap::types::Fetch> = timed(async {
            self.inner
                .uid_fetch(uid.to_string(), "(UID BODY.PEEK[])")
                .await?
                .try_collect()
                .await
        })
        .await?;
        bodies
            .iter()
            .find(|f| f.uid == Some(uid))
            .and_then(|f| f.body())
            .map(<[u8]>::to_vec)
            .ok_or_else(|| Error::field("uid", "unknown"))
    }

    /// Stores a message in a folder with the given flags (for example `(\Draft \Seen)`).
    pub async fn append(&mut self, folder: &str, flags: &str, raw: &[u8]) -> Result<(), Error> {
        timed(self.inner.append(folder, Some(flags), None, raw)).await
    }

    pub async fn mark_seen(&mut self, folder: &str, uid: u32) -> Result<(), Error> {
        timed(self.inner.select(folder)).await?;
        timed(async {
            self.inner
                .uid_store(uid.to_string(), "+FLAGS.SILENT (\\Seen)")
                .await?
                .try_collect::<Vec<_>>()
                .await
        })
        .await?;
        Ok(())
    }

    pub async fn logout(mut self) {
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

/// The date a search starts from, `days` ago.
pub fn days_ago(days: i64) -> time::Date {
    (OffsetDateTime::now_utc() - time::Duration::days(days)).date()
}

#[cfg(test)]
mod tests {
    use super::*;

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
            criteria(&q).unwrap_or_default(),
            r#"FROM "ada@example.org" SUBJECT "say \"hi\"" SINCE 5-Mar-2026 UNSEEN"#
        );
        assert_eq!(criteria(&Query::default()).unwrap_or_default(), "ALL");
        let utf8 = Query {
            text: Some("réunion".into()),
            ..Default::default()
        };
        assert!(
            criteria(&utf8)
                .unwrap_or_default()
                .starts_with("CHARSET UTF-8 TEXT")
        );
        let bad = Query {
            text: Some("x\r\nA1 LOGOUT".into()),
            ..Default::default()
        };
        assert!(criteria(&bad).is_err());
    }
}
