// The test vectors of RFC 5802 and RFC 7677. cspell:ignore fyko qkxdaw biws Afux QSXCR fffe
//! XMPP (RFC 6120, RFC 6121): an account of any XMPP server, kept connected by the worker that
//! reads the chats ([`ChatChannel::held`]). The connection is encrypted before the password is
//! sent (STARTTLS, or TLS from the first byte, XEP-0368), the account signs in with SCRAM
//! (SHA-256, else SHA-1; PLAIN only inside TLS), binds a resource and says it is available, so
//! that the server delivers what is written to it.
//!
//! The server stamps who sent each message (RFC 6120 §8.1.2.1): people are known by their bare
//! address (`name@domain`). Answers use XEP-0393's styling; typing is shown only to clients that
//! send chat states themselves (XEP-0085). XMPP clients have no buttons everyone shows: answers
//! are numbered ([`crate::ask`]).
//!
//! The server's address is the account's domain on port 5222 (5223 with direct TLS) unless the
//! administrator gives another one: SRV records are not read.

use std::collections::HashSet;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use base64::Engine;
use base64::engine::general_purpose::STANDARD as BASE64;
use bragnan_core::config::{Config, XmppConfig};
use bragnan_core::error::{Error, ErrorKind};
use bragnan_net::Policy;
use bragnan_net::ws::Io;
use quick_xml::Reader;
use quick_xml::events::{BytesStart, Event};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::sync::Mutex;
use zeroize::Zeroizing;

use crate::channel::{About, Channel, ChatChannel, Fut};
use crate::{Inbound, Kind, Outgoing, unavailable};

pub static ABOUT: About = About {
    id: "xmpp",
    title: "XMPP",
    two_way: true,
    confirmed: false,
    setting: "xmpp",
    secret_field: "password",
    link: "link {code}",
    stop: "stop",
    window_hours: None,
    batches: false,
    buttons: false,
    callback: false,
    build,
};

fn build(cfg: &Config) -> Result<Option<Arc<dyn ChatChannel>>, Error> {
    Ok(cfg
        .xmpp
        .as_ref()
        .map(|c| Arc::new(Xmpp::new(c)) as Arc<dyn ChatChannel>))
}

const NS_TLS: &str = "urn:ietf:params:xml:ns:xmpp-tls";
const NS_SASL: &str = "urn:ietf:params:xml:ns:xmpp-sasl";
const NS_BIND: &str = "urn:ietf:params:xml:ns:xmpp-bind";
const NS_SESSION: &str = "urn:ietf:params:xml:ns:xmpp-session";
const NS_PING: &str = "urn:xmpp:ping";
const NS_STATES: &str = "http://jabber.org/protocol/chatstates";

/// How long one poll reads: messages left by other workers wait at most this long.
const WAIT: Duration = Duration::from_secs(2);

/// Signing in may take this long.
const SIGN_IN: Duration = Duration::from_secs(30);

/// A quiet connection is pinged after this long, and given up after twice as long.
const QUIET: Duration = Duration::from_secs(90);

/// One stanza at most: servers cap them near this size.
const MAX_STANZA: usize = 256 * 1024;

/// Longest answer; the rest is in the app.
const MAX_TEXT: usize = 10_000;

/// An element read from the stream: its local name (without prefix), attributes, children and
/// text.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct El {
    pub name: String,
    pub attrs: Vec<(String, String)>,
    pub children: Vec<El>,
    pub text: String,
}

impl El {
    pub fn attr(&self, name: &str) -> Option<&str> {
        self.attrs
            .iter()
            .find(|(k, _)| k == name)
            .map(|(_, v)| v.as_str())
    }

    pub fn child(&self, name: &str) -> Option<&El> {
        self.children.iter().find(|c| c.name == name)
    }

    fn child_in(&self, name: &str, ns: &str) -> Option<&El> {
        self.children
            .iter()
            .find(|c| c.name == name && c.attr("xmlns") == Some(ns))
    }

    /// Parses one complete element.
    pub fn parse(xml: &[u8]) -> Option<El> {
        let mut reader = Reader::from_reader(xml);
        reader.config_mut().check_end_names = false;
        let mut stack: Vec<El> = Vec::new();
        let mut buf = Vec::new();
        loop {
            match reader.read_event_into(&mut buf).ok()? {
                Event::Start(e) => stack.push(element(&e)),
                Event::Empty(e) => {
                    let el = element(&e);
                    match stack.last_mut() {
                        Some(parent) => parent.children.push(el),
                        None => return Some(el),
                    }
                }
                Event::End(_) => {
                    let el = stack.pop()?;
                    match stack.last_mut() {
                        Some(parent) => parent.children.push(el),
                        None => return Some(el),
                    }
                }
                Event::Text(t) => {
                    if let Some(top) = stack.last_mut() {
                        top.text.push_str(&t.xml10_content().ok()?);
                    }
                }
                Event::CData(t) => {
                    if let Some(top) = stack.last_mut() {
                        top.text.push_str(&String::from_utf8_lossy(&t));
                    }
                }
                Event::GeneralRef(r) => {
                    let c = match r.resolve_char_ref() {
                        Ok(Some(c)) => Some(c.to_string()),
                        _ => r
                            .decode()
                            .ok()
                            .and_then(|n| quick_xml::escape::resolve_predefined_entity(&n))
                            .map(str::to_owned),
                    };
                    if let Some(top) = stack.last_mut() {
                        top.text.push_str(&c?);
                    }
                }
                // XMPP forbids DTDs (RFC 6120 §11.1).
                Event::DocType(_) | Event::Eof => return None,
                _ => {}
            }
            buf.clear();
        }
    }
}

fn local(name: &[u8]) -> String {
    let name = String::from_utf8_lossy(name);
    name.rsplit(':').next().unwrap_or_default().to_owned()
}

fn element(e: &BytesStart<'_>) -> El {
    El {
        name: local(e.name().as_ref()),
        attrs: e
            .attributes()
            .flatten()
            .map(|a| {
                let raw = String::from_utf8_lossy(&a.value).into_owned();
                let value = quick_xml::escape::unescape(&raw).map_or(raw.clone(), |v| v.into_owned());
                (String::from_utf8_lossy(a.key.as_ref()).into_owned(), value)
            })
            .collect(),
        ..El::default()
    }
}

/// What the start of the buffer holds.
#[derive(Debug, PartialEq, Eq)]
enum Scan {
    /// The stream's own opening tag, that many bytes long.
    Header(usize),
    /// A whole element.
    Element(usize),
    /// Bytes to drop (spaces between stanzas, the XML declaration).
    Skip(usize),
    /// The stream's end.
    Closed,
    /// More bytes are needed.
    Incomplete,
}

fn scan(buf: &[u8]) -> Scan {
    let mut reader = Reader::from_reader(buf);
    reader.config_mut().check_end_names = false;
    // The stream's end closes a tag opened in an earlier read.
    reader.config_mut().allow_unmatched_ends = true;
    let mut depth = 0usize;
    let mut scratch = Vec::new();
    loop {
        let event = reader.read_event_into(&mut scratch);
        let at = usize::try_from(reader.buffer_position()).unwrap_or(usize::MAX);
        match event {
            Err(_) => return Scan::Incomplete,
            Ok(Event::Eof) => {
                return if depth == 0 && at > 0 {
                    Scan::Skip(at)
                } else {
                    Scan::Incomplete
                };
            }
            Ok(Event::Start(e)) => {
                if depth == 0 && local(e.name().as_ref()) == "stream" {
                    return Scan::Header(at);
                }
                depth += 1;
            }
            Ok(Event::Empty(_)) if depth == 0 => return Scan::Element(at),
            Ok(Event::End(_)) => {
                if depth == 0 {
                    return Scan::Closed;
                }
                depth -= 1;
                if depth == 0 {
                    return Scan::Element(at);
                }
            }
            Ok(Event::DocType(_)) => return Scan::Closed,
            Ok(Event::Decl(_) | Event::Text(_) | Event::Comment(_) | Event::PI(_)) if depth == 0 => {
                return Scan::Skip(at);
            }
            Ok(_) => {}
        }
        scratch.clear();
    }
}

/// Text or an attribute's value, escaped; characters XML cannot hold are dropped.
fn escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            '\t' | '\n' | '\r' => out.push(c),
            c if (c as u32) < 0x20 || c == '\u{fffe}' || c == '\u{ffff}' => {}
            c => out.push(c),
        }
    }
    out
}

fn bare(jid: &str) -> &str {
    jid.split('/').next().unwrap_or_default()
}

/// A connection, before or after TLS.
struct Conn<S> {
    stream: S,
    buf: Vec<u8>,
    last_read: Instant,
}

impl<S: AsyncRead + AsyncWrite + Unpin> Conn<S> {
    fn new(stream: S) -> Self {
        Self {
            stream,
            buf: Vec::new(),
            last_read: Instant::now(),
        }
    }

    async fn write(&mut self, xml: &str) -> Result<(), Error> {
        self.stream
            .write_all(xml.as_bytes())
            .await
            .map_err(|_| unavailable("The XMPP server"))
    }

    async fn open_stream(&mut self, domain: &str) -> Result<(), Error> {
        self.write(&format!(
            "<?xml version='1.0'?><stream:stream to='{}' version='1.0' xml:lang='en' xmlns='jabber:client' xmlns:stream='http://etherx.jabber.org/streams'>",
            escape(domain)
        ))
        .await
    }

    /// The next element, `None` when nothing came before `until`. The server's stream header is
    /// passed over; its end or an error of the stream ends the connection.
    async fn next(&mut self, until: tokio::time::Instant) -> Result<Option<El>, Error> {
        loop {
            match scan(&self.buf) {
                Scan::Header(n) | Scan::Skip(n) => {
                    self.buf.drain(..n);
                    continue;
                }
                Scan::Element(n) => {
                    let raw: Vec<u8> = self.buf.drain(..n).collect();
                    let Some(el) = El::parse(&raw) else {
                        return Err(unavailable("The XMPP server"));
                    };
                    if el.name == "error" && el.attrs.iter().all(|(k, _)| k != "type") {
                        // A stream error (`<stream:error>`).
                        return Err(unavailable("The XMPP server"));
                    }
                    return Ok(Some(el));
                }
                Scan::Closed => return Err(unavailable("The XMPP server")),
                Scan::Incomplete => {}
            }
            if self.buf.len() > MAX_STANZA {
                return Err(unavailable("The XMPP server"));
            }
            let mut chunk = [0u8; 8192];
            let n = match tokio::time::timeout_at(until, self.stream.read(&mut chunk)).await {
                Err(_) => return Ok(None),
                Ok(Ok(0) | Err(_)) => return Err(unavailable("The XMPP server")),
                Ok(Ok(n)) => n,
            };
            self.last_read = Instant::now();
            self.buf.extend_from_slice(&chunk[..n]);
        }
    }

    /// The next element before `until`, or an error.
    async fn expect(&mut self, until: tokio::time::Instant) -> Result<El, Error> {
        self.next(until)
            .await?
            .ok_or_else(|| unavailable("The XMPP server"))
    }
}

/// SCRAM (RFC 5802; SHA-256 by RFC 7677), the client's side, without channel binding.
mod scram {
    use aws_lc_rs::{digest, hmac};
    use base64::Engine;
    use base64::engine::general_purpose::STANDARD as BASE64;
    use zeroize::Zeroizing;

    #[derive(Clone, Copy)]
    pub enum Hash {
        Sha1,
        Sha256,
    }

    impl Hash {
        pub fn mechanism(self) -> &'static str {
            match self {
                Hash::Sha1 => "SCRAM-SHA-1",
                Hash::Sha256 => "SCRAM-SHA-256",
            }
        }

        fn hmac(self) -> hmac::Algorithm {
            match self {
                Hash::Sha1 => hmac::HMAC_SHA1_FOR_LEGACY_USE_ONLY,
                Hash::Sha256 => hmac::HMAC_SHA256,
            }
        }

        fn digest(self) -> &'static digest::Algorithm {
            match self {
                Hash::Sha1 => &digest::SHA1_FOR_LEGACY_USE_ONLY,
                Hash::Sha256 => &digest::SHA256,
            }
        }
    }

    fn mac(hash: Hash, key: &[u8], data: &[u8]) -> Vec<u8> {
        hmac::sign(&hmac::Key::new(hash.hmac(), key), data)
            .as_ref()
            .to_vec()
    }

    /// `Hi()` of RFC 5802: PBKDF2 with HMAC, one block.
    fn hi(hash: Hash, password: &[u8], salt: &[u8], rounds: u32) -> Zeroizing<Vec<u8>> {
        let key = hmac::Key::new(hash.hmac(), password);
        let mut first = salt.to_vec();
        first.extend_from_slice(&1u32.to_be_bytes());
        let mut u = hmac::sign(&key, &first).as_ref().to_vec();
        let mut out = Zeroizing::new(u.clone());
        for _ in 1..rounds {
            u = hmac::sign(&key, &u).as_ref().to_vec();
            for (o, x) in out.iter_mut().zip(&u) {
                *o ^= x;
            }
        }
        out
    }

    /// A user name as SCRAM writes it.
    fn sasl_name(user: &str) -> String {
        user.replace('=', "=3D").replace(',', "=2C")
    }

    pub struct Client {
        hash: Hash,
        first_bare: String,
        nonce: String,
        password: Zeroizing<String>,
        server_signature: Option<Vec<u8>>,
    }

    impl Client {
        pub fn new(hash: Hash, user: &str, password: &str, nonce: &str) -> Self {
            Self {
                hash,
                first_bare: format!("n={},r={nonce}", sasl_name(user)),
                nonce: nonce.to_owned(),
                password: Zeroizing::new(password.to_owned()),
                server_signature: None,
            }
        }

        /// The client's first message.
        pub fn first(&self) -> String {
            format!("n,,{}", self.first_bare)
        }

        /// The client's final message, from the server's first; `None` when the server's is
        /// not acceptable.
        pub fn answer(&mut self, server_first: &str) -> Option<String> {
            let mut nonce = None;
            let mut salt = None;
            let mut rounds = None;
            for part in server_first.split(',') {
                match part.split_at_checked(2)? {
                    ("r=", v) => nonce = Some(v),
                    ("s=", v) => salt = BASE64.decode(v).ok(),
                    ("i=", v) => rounds = v.parse::<u32>().ok(),
                    ("m=", _) => return None,
                    _ => {}
                }
            }
            let (nonce, salt, rounds) = (nonce?, salt?, rounds?);
            // The server's nonce continues the client's; fewer rounds than RFC 7677 asks for, or
            // more than a moment's work, are refused.
            if !nonce.starts_with(&self.nonce) || nonce.len() == self.nonce.len() {
                return None;
            }
            if !(4096..=1_000_000).contains(&rounds) || salt.is_empty() {
                return None;
            }
            let salted = hi(self.hash, self.password.as_bytes(), &salt, rounds);
            let client_key = mac(self.hash, &salted, b"Client Key");
            let stored_key = aws_lc_rs::digest::digest(self.hash.digest(), &client_key);
            let without_proof = format!("c=biws,r={nonce}");
            let auth = format!("{},{server_first},{without_proof}", self.first_bare);
            let signature = mac(self.hash, stored_key.as_ref(), auth.as_bytes());
            let proof: Vec<u8> = client_key.iter().zip(&signature).map(|(a, b)| a ^ b).collect();
            let server_key = mac(self.hash, &salted, b"Server Key");
            self.server_signature = Some(mac(self.hash, &server_key, auth.as_bytes()));
            Some(format!("{without_proof},p={}", BASE64.encode(proof)))
        }

        /// Whether the server's final message proves it knows the password too.
        pub fn verify(&self, server_final: &str) -> bool {
            let Some(expected) = &self.server_signature else {
                return false;
            };
            server_final
                .split(',')
                .find_map(|p| p.strip_prefix("v="))
                .and_then(|v| BASE64.decode(v).ok())
                .is_some_and(|v| aws_lc_rs::constant_time::verify_slices_are_equal(&v, expected).is_ok())
        }
    }
}

struct Session {
    conn: Conn<Box<dyn Io>>,
    /// The full address the server bound.
    jid: String,
    pinged: bool,
}

pub struct Xmpp {
    cfg: XmppConfig,
    domain: String,
    local: String,
    session: Mutex<Option<Session>>,
    holding: AtomicBool,
    /// Who sends chat states, and so may get them (XEP-0085).
    states: std::sync::Mutex<HashSet<String>>,
}

impl Xmpp {
    pub fn new(cfg: &XmppConfig) -> Self {
        let (local, domain) = cfg.jid.split_once('@').unwrap_or((&cfg.jid, ""));
        Self {
            domain: domain.to_ascii_lowercase(),
            local: local.to_owned(),
            cfg: cfg.clone(),
            session: Mutex::new(None),
            holding: AtomicBool::new(false),
            states: std::sync::Mutex::new(HashSet::new()),
        }
    }

    /// The host and port to connect to.
    fn target(&self) -> (String, u16) {
        let port = if self.cfg.direct_tls { 5223 } else { 5222 };
        match &self.cfg.server {
            Some(s) => match s.rsplit_once(':') {
                Some((h, p)) if !p.contains(']') && !h.ends_with(':') => {
                    (h.to_owned(), p.parse().unwrap_or(port))
                }
                _ => (s.clone(), port),
            },
            None => (self.domain.clone(), port),
        }
    }

    /// Connects, encrypts, signs in and binds; `presence` says the account is available.
    async fn open(&self, presence: bool) -> Result<Session, Error> {
        let (host, port) = self.target();
        let until = tokio::time::Instant::now() + SIGN_IN;
        // The administrator chose the server: it may be on their own network.
        let tcp = bragnan_net::tcp::connect(&host, port, Policy::AllowPrivate, self.cfg.tls)
            .await
            .map_err(|_| unavailable("The XMPP server"))?;
        // The certificate is the domain's (RFC 6120 §13.7.2), wherever the server is.
        let encrypt = |tcp: TcpStream, alpn: Option<&'static [u8]>| async move {
            bragnan_net::tcp::tls(tcp, &self.domain, alpn)
                .await
                .map_err(|_| unavailable("The XMPP server"))
        };
        let mut conn: Conn<Box<dyn Io>> = if !self.cfg.tls {
            Conn::new(Box::new(tcp))
        } else if self.cfg.direct_tls {
            Conn::new(Box::new(encrypt(tcp, Some(b"xmpp-client")).await?))
        } else {
            let mut plain = Conn::new(tcp);
            plain.open_stream(&self.domain).await?;
            let features = plain.expect(until).await?;
            if features.child_in("starttls", NS_TLS).is_none() {
                return Err(Error::new(
                    ErrorKind::Conflict,
                    "This XMPP server does not offer encryption (STARTTLS).",
                ));
            }
            plain.write(&format!("<starttls xmlns='{NS_TLS}'/>")).await?;
            if plain.expect(until).await?.name != "proceed" {
                return Err(unavailable("The XMPP server"));
            }
            Conn::new(Box::new(encrypt(plain.stream, None).await?))
        };
        conn.open_stream(&self.domain).await?;
        let features = conn.expect(until).await?;
        self.sign_in(&mut conn, &features, until).await?;
        conn.open_stream(&self.domain).await?;
        let features = conn.expect(until).await?;
        if features.child_in("bind", NS_BIND).is_none() {
            return Err(unavailable("The XMPP server"));
        }
        conn.write(&format!(
            "<iq type='set' id='bind1'><bind xmlns='{NS_BIND}'><resource>bragnan</resource></bind></iq>"
        ))
        .await?;
        let jid = loop {
            let el = conn.expect(until).await?;
            if el.name == "iq" && el.attr("id") == Some("bind1") {
                match el.child("bind").and_then(|b| b.child("jid")) {
                    Some(j) if el.attr("type") == Some("result") => break j.text.trim().to_owned(),
                    _ => return Err(unavailable("The XMPP server")),
                }
            }
        };
        // Older servers still ask for a session (RFC 3921), unless it is optional.
        if let Some(s) = features.child_in("session", NS_SESSION)
            && s.child("optional").is_none()
        {
            conn.write(&format!(
                "<iq type='set' id='session1'><session xmlns='{NS_SESSION}'/></iq>"
            ))
            .await?;
        }
        if presence {
            conn.write("<presence/>").await?;
        }
        Ok(Session {
            conn,
            jid,
            pinged: false,
        })
    }

    async fn sign_in(
        &self,
        conn: &mut Conn<Box<dyn Io>>,
        features: &El,
        until: tokio::time::Instant,
    ) -> Result<(), Error> {
        let offered: Vec<String> = features
            .child_in("mechanisms", NS_SASL)
            .map(|m| m.children.iter().map(|c| c.text.trim().to_owned()).collect())
            .unwrap_or_default();
        let has = |m: &str| offered.iter().any(|o| o == m);
        let refused = || {
            Error::new(
                ErrorKind::Unauthenticated,
                "The XMPP server refused the account's address or password.",
            )
        };
        let password = self.cfg.password.expose();
        let hash = if has("SCRAM-SHA-256") {
            Some(scram::Hash::Sha256)
        } else if has("SCRAM-SHA-1") {
            Some(scram::Hash::Sha1)
        } else {
            None
        };
        let Some(hash) = hash else {
            // PLAIN only inside TLS (or with a test server, which has none).
            if !has("PLAIN") {
                return Err(Error::new(
                    ErrorKind::Conflict,
                    "This XMPP server offers no way to sign in that the assistant accepts (SCRAM).",
                ));
            }
            let plain = Zeroizing::new(format!("\0{}\0{password}", self.local));
            let encoded = Zeroizing::new(BASE64.encode(plain.as_bytes()));
            conn.write(&format!(
                "<auth xmlns='{NS_SASL}' mechanism='PLAIN'>{}</auth>",
                encoded.as_str()
            ))
            .await?;
            return match conn.expect(until).await?.name.as_str() {
                "success" => Ok(()),
                _ => Err(refused()),
            };
        };
        let nonce = format!(
            "{}{}",
            uuid::Uuid::new_v4().simple(),
            uuid::Uuid::new_v4().simple()
        );
        let mut client = scram::Client::new(hash, &self.local, password, &nonce);
        conn.write(&format!(
            "<auth xmlns='{NS_SASL}' mechanism='{}'>{}</auth>",
            hash.mechanism(),
            BASE64.encode(client.first())
        ))
        .await?;
        let decode = |el: &El| {
            BASE64
                .decode(el.text.trim())
                .ok()
                .and_then(|b| String::from_utf8(b).ok())
        };
        let challenge = conn.expect(until).await?;
        if challenge.name != "challenge" {
            return Err(refused());
        }
        let answer = decode(&challenge)
            .and_then(|first| client.answer(&first))
            .ok_or_else(|| unavailable("The XMPP server"))?;
        conn.write(&format!(
            "<response xmlns='{NS_SASL}'>{}</response>",
            BASE64.encode(answer)
        ))
        .await?;
        loop {
            let el = conn.expect(until).await?;
            match el.name.as_str() {
                // The server's proof may come in a last challenge, answered with nothing.
                "challenge" => {
                    if !decode(&el).is_some_and(|f| client.verify(&f)) {
                        return Err(unavailable("The XMPP server"));
                    }
                    conn.write(&format!("<response xmlns='{NS_SASL}'/>")).await?;
                }
                "success" => {
                    let proof = decode(&el).unwrap_or_default();
                    if !proof.is_empty() && !client.verify(&proof) {
                        return Err(unavailable("The XMPP server"));
                    }
                    return Ok(());
                }
                _ => return Err(refused()),
            }
        }
    }

    fn me(&self) -> String {
        self.cfg.jid.to_ascii_lowercase()
    }

    /// What an element read once signed in means; answers what the protocol asks by itself.
    async fn take(&self, s: &mut Session, el: El) -> Result<Option<Inbound>, Error> {
        match el.name.as_str() {
            "iq" => {
                let kind = el.attr("type").unwrap_or_default();
                if kind != "get" && kind != "set" {
                    return Ok(None);
                }
                let id = escape(el.attr("id").unwrap_or_default());
                let to = el
                    .attr("from")
                    .map(|f| format!(" to='{}'", escape(f)))
                    .unwrap_or_default();
                // Every request is answered (RFC 6120 §8.2.3): a ping, or "not here".
                let reply = if el.child_in("ping", NS_PING).is_some() {
                    format!("<iq type='result' id='{id}'{to}/>")
                } else {
                    format!(
                        "<iq type='error' id='{id}'{to}><error type='cancel'><service-unavailable xmlns='urn:ietf:params:xml:ns:xmpp-stanzas'/></error></iq>"
                    )
                };
                s.conn.write(&reply).await?;
                Ok(None)
            }
            "presence" if el.attr("type") == Some("subscribe") => {
                // Being a contact lets the person see the assistant is there.
                if let Some(from) = el.attr("from") {
                    s.conn
                        .write(&format!(
                            "<presence type='subscribed' to='{}'/>",
                            escape(bare(from))
                        ))
                        .await?;
                }
                Ok(None)
            }
            "message" => {
                let found = parse(&el, &self.me());
                if found.is_some()
                    && el.children.iter().any(|c| c.attr("xmlns") == Some(NS_STATES))
                    && let (Some(from), Ok(mut states)) = (el.attr("from"), self.states.lock())
                    && states.len() < 10_000
                {
                    states.insert(bare(from).to_ascii_lowercase());
                }
                Ok(found)
            }
            _ => Ok(None),
        }
    }

    async fn session<'a>(&self, slot: &'a mut Option<Session>) -> Result<&'a mut Session, Error> {
        if slot.is_none() {
            *slot = Some(self.open(true).await?);
            self.holding.store(true, Ordering::Release);
        }
        slot.as_mut().ok_or_else(|| unavailable("The XMPP server"))
    }

    fn drop_session(&self, slot: &mut Option<Session>) {
        *slot = None;
        self.holding.store(false, Ordering::Release);
    }

    async fn listen(&self) -> Result<Vec<Inbound>, Error> {
        let mut slot = self.session.lock().await;
        let result = self.listen_on(&mut slot).await;
        if result.is_err() {
            self.drop_session(&mut slot);
        }
        result
    }

    async fn listen_on(&self, slot: &mut Option<Session>) -> Result<Vec<Inbound>, Error> {
        let s = self.session(slot).await?;
        if s.conn.last_read.elapsed() > QUIET * 2 {
            return Err(unavailable("The XMPP server"));
        }
        if s.conn.last_read.elapsed() > QUIET && !s.pinged {
            let domain = escape(&self.domain);
            s.conn
                .write(&format!(
                    "<iq type='get' id='ping1' to='{domain}'><ping xmlns='{NS_PING}'/></iq>"
                ))
                .await?;
            s.pinged = true;
        }
        let until = tokio::time::Instant::now() + WAIT;
        let mut out = Vec::new();
        while out.is_empty() {
            let Some(el) = s.conn.next(until).await? else {
                break;
            };
            s.pinged = false;
            out.extend(self.take(s, el).await?);
        }
        Ok(out)
    }

    async fn write_on(&self, slot: &mut Option<Session>, xml: &str) -> Result<(), Error> {
        let s = self.session(slot).await?;
        s.conn.write(xml).await
    }
}

/// A message to the assistant; `None` for what is not a person's chat message with a body (a
/// group chat, an error, chat states alone, what the account itself sent).
pub fn parse(el: &El, me: &str) -> Option<Inbound> {
    if el.name != "message" || !matches!(el.attr("type").unwrap_or("normal"), "chat" | "normal") {
        return None;
    }
    let from = el.attr("from")?;
    let who = bare(from).to_ascii_lowercase();
    if who.is_empty() || !who.contains('@') || who == me {
        return None;
    }
    let body = el.child("body")?;
    let text = body.text.trim();
    let id = el.attr("id").filter(|i| !i.is_empty()).map_or_else(
        || {
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.as_nanos())
                .to_string()
        },
        str::to_owned,
    );
    let name = who.split('@').next().unwrap_or_default();
    Some(Inbound {
        update_id: format!("{who}:{}", id.chars().take(120).collect::<String>()),
        from: who.clone(),
        lang: el
            .attr("xml:lang")
            .filter(|l| !l.is_empty())
            .map(str::to_ascii_lowercase),
        kind: if text.is_empty() {
            Kind::Other
        } else {
            Kind::Text {
                name: name.chars().take(120).collect(),
                text: text.to_owned(),
            }
        },
    })
}

impl ChatChannel for Xmpp {
    fn channel(&self) -> Channel {
        Channel::XMPP
    }

    fn send<'a>(&'a self, to: &'a str, out: &'a Outgoing) -> Fut<'a, Result<String, Error>> {
        Box::pin(async move {
            let id = uuid::Uuid::new_v4().simple().to_string();
            let text = out.rich_headed().bounded(MAX_TEXT).xmpp();
            let xml = format!(
                "<message type='chat' to='{}' id='{id}'><body>{}</body><active xmlns='{NS_STATES}'/></message>",
                escape(to),
                escape(&text)
            );
            let mut slot = self.session.lock().await;
            match self.write_on(&mut slot, &xml).await {
                Ok(()) => Ok(id),
                Err(e) => {
                    self.drop_session(&mut slot);
                    Err(e)
                }
            }
        })
    }

    fn typing<'a>(&'a self, to: &'a str) -> Fut<'a, ()> {
        Box::pin(async move {
            let wants = self
                .states
                .lock()
                .is_ok_and(|s| s.contains(&to.to_ascii_lowercase()));
            if wants {
                let xml = format!(
                    "<message type='chat' to='{}'><composing xmlns='{NS_STATES}'/></message>",
                    escape(to)
                );
                let mut slot = self.session.lock().await;
                let _ = self.write_on(&mut slot, &xml).await;
            }
        })
    }

    fn check(&self) -> Fut<'_, Result<(), Error>> {
        Box::pin(async move {
            let mut s = self.open(false).await?;
            let _ = s.conn.write("</stream:stream>").await;
            if s.jid.is_empty() {
                return Err(unavailable("The XMPP server"));
            }
            Ok(())
        })
    }

    fn address(&self) -> Fut<'_, Option<String>> {
        Box::pin(async move { Some(self.cfg.jid.clone()) })
    }

    fn link_url<'a>(&'a self, code: &'a str) -> Fut<'a, Option<String>> {
        Box::pin(async move {
            Some(format!(
                "xmpp:{}?message;body=link%20{}",
                self.cfg.jid,
                crate::segment(code)
            ))
        })
    }

    fn polls(&self) -> bool {
        true
    }

    fn poll<'a>(&'a self, cursor: &'a str) -> Fut<'a, Result<(Vec<Inbound>, String), Error>> {
        Box::pin(async move { Ok((self.listen().await?, cursor.to_owned())) })
    }

    fn held(&self) -> bool {
        true
    }

    fn holding(&self) -> bool {
        self.holding.load(Ordering::Acquire)
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use bragnan_core::redact::Secret;
    use tokio::net::TcpListener;

    #[test]
    fn scram_gives_the_proofs_of_the_rfcs() {
        // RFC 5802 §5.
        let mut c = scram::Client::new(scram::Hash::Sha1, "user", "pencil", "fyko+d2lbbFgONRv9qkxdawL");
        assert_eq!(c.first(), "n,,n=user,r=fyko+d2lbbFgONRv9qkxdawL");
        assert_eq!(
            c.answer("r=fyko+d2lbbFgONRv9qkxdawL3rfcNHYJY1ZVvWVs7j,s=QSXCR+Q6sek8bf92,i=4096")
                .as_deref(),
            Some("c=biws,r=fyko+d2lbbFgONRv9qkxdawL3rfcNHYJY1ZVvWVs7j,p=v0X8v3Bz2T0CJGbJQyF0X+HI4Ts=")
        );
        assert!(c.verify("v=rmF9pqV8S7suAoZWja4dJRkFsKQ="));
        assert!(!c.verify("v=AAAA"));
        // RFC 7677 §3.
        let mut c = scram::Client::new(scram::Hash::Sha256, "user", "pencil", "rOprNGfwEbeRWgbNEkqO");
        assert_eq!(
            c.answer(
                "r=rOprNGfwEbeRWgbNEkqO%hvYDpWUa2RaTCAfuxFIlj)hNlF$k0,s=W22ZaJ0SNY7soEsUEjb6gQ==,i=4096"
            )
            .as_deref(),
            Some(
                "c=biws,r=rOprNGfwEbeRWgbNEkqO%hvYDpWUa2RaTCAfuxFIlj)hNlF$k0,p=dHzbZapWIk4jUhN+Ute9ytag9zjfMHgsqmmiz7AndVQ="
            )
        );
        assert!(c.verify("v=6rriTRBi23WpRR/wtup+mMhUZUn/dB5nLTJRsjl95G4="));
        // A server nonce that does not continue the client's, or too few rounds.
        let mut c = scram::Client::new(scram::Hash::Sha256, "user", "pencil", "abc");
        assert!(c.answer("r=xyz1,s=W22ZaJ0SNY7soEsUEjb6gQ==,i=4096").is_none());
        assert!(c.answer("r=abc1,s=W22ZaJ0SNY7soEsUEjb6gQ==,i=10").is_none());
    }

    #[test]
    fn the_stream_is_cut_into_stanzas() {
        let header = b"<?xml version='1.0'?><stream:stream xmlns='jabber:client' id='1'>";
        assert_eq!(scan(header), Scan::Skip(21));
        assert_eq!(scan(&header[21..]), Scan::Header(header.len() - 21));
        assert_eq!(scan(b"<message><body>hi</bo"), Scan::Incomplete);
        assert_eq!(
            scan(b"<message><body>hi</body></message> <iq/>"),
            Scan::Element(34)
        );
        assert_eq!(scan(b" <iq/>"), Scan::Skip(1));
        assert_eq!(scan(b"</stream:stream>"), Scan::Closed);
        let el =
            El::parse(b"<message from='a@b/c' type='chat'><body>1 &lt; 2 &amp; &#x263A;</body></message>")
                .unwrap();
        assert_eq!(el.child("body").unwrap().text, "1 < 2 & \u{263a}");
        assert!(El::parse(b"<!DOCTYPE x [<!ENTITY a 'b'>]><x>&a;</x>").is_none());
        assert_eq!(escape("a<'&'>\u{7}"), "a&lt;&apos;&amp;&apos;&gt;");
    }

    #[test]
    fn only_peoples_chat_messages_are_read() {
        let el = |xml: &str| El::parse(xml.as_bytes()).unwrap();
        let me = "assistant@example.org";
        let m = parse(
            &el("<message from='Ada@example.org/phone' type='chat' id='m1' xml:lang='fr'><body> link 1 </body></message>"),
            me,
        )
        .unwrap();
        assert_eq!(
            (m.from.as_str(), m.update_id.as_str()),
            ("ada@example.org", "ada@example.org:m1")
        );
        assert_eq!(m.lang.as_deref(), Some("fr"));
        assert!(
            parse(
                &el("<message from='room@muc.example.org/x' type='groupchat'><body>x</body></message>"),
                me
            )
            .is_none()
        );
        assert!(
            parse(
                &el("<message from='ada@example.org/p' type='chat'><composing/></message>"),
                me
            )
            .is_none()
        );
        assert!(
            parse(
                &el("<message from='assistant@example.org/other' type='chat'><body>x</body></message>"),
                me
            )
            .is_none()
        );
        assert!(
            parse(
                &el("<message from='example.org' type='chat'><body>x</body></message>"),
                me
            )
            .is_none()
        );
    }

    /// A server that signs the account in with PLAIN (no TLS: a test), then sends a message and
    /// a ping; what the client writes is kept.
    async fn server() -> (u16, Arc<std::sync::Mutex<String>>) {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let heard = Arc::new(std::sync::Mutex::new(String::new()));
        let kept = heard.clone();
        tokio::spawn(async move {
            let (mut s, _) = listener.accept().await.unwrap();
            let header = "<?xml version='1.0'?><stream:stream from='example.org' id='s1' version='1.0' xmlns='jabber:client' xmlns:stream='http://etherx.jabber.org/streams'>";
            let mut streams = 0;
            let mut chunk = [0u8; 4096];
            loop {
                let n = s.read(&mut chunk).await.unwrap_or(0);
                if n == 0 {
                    return;
                }
                let got = String::from_utf8_lossy(&chunk[..n]).into_owned();
                kept.lock().unwrap().push_str(&got);
                let mut reply = String::new();
                if got.contains("<stream:stream") {
                    streams += 1;
                    reply.push_str(header);
                    reply.push_str(if streams == 1 {
                        "<stream:features><mechanisms xmlns='urn:ietf:params:xml:ns:xmpp-sasl'><mechanism>PLAIN</mechanism></mechanisms></stream:features>"
                    } else {
                        "<stream:features><bind xmlns='urn:ietf:params:xml:ns:xmpp-bind'/></stream:features>"
                    });
                }
                if got.contains("<auth") {
                    let ok = got.contains(&BASE64.encode("\0assistant\0pw"));
                    reply.push_str(if ok {
                        "<success xmlns='urn:ietf:params:xml:ns:xmpp-sasl'/>"
                    } else {
                        "<failure xmlns='urn:ietf:params:xml:ns:xmpp-sasl'><not-authorized/></failure>"
                    });
                }
                if got.contains("id='bind1'") {
                    reply.push_str("<iq type='result' id='bind1'><bind xmlns='urn:ietf:params:xml:ns:xmpp-bind'><jid>assistant@example.org/bragnan</jid></bind></iq>");
                }
                if got.contains("<presence/>") {
                    reply.push_str("<message from='room@muc.example.org/eve' type='groupchat'><body>hi all</body></message> ");
                    reply.push_str(
                        "<iq type='get' id='p1' from='example.org'><ping xmlns='urn:xmpp:ping'/></iq>",
                    );
                    reply.push_str("<message from='ada@example.org/phone' to='assistant@example.org' type='chat' id='m1'><body>link 123456</body><active xmlns='http://jabber.org/protocol/chatstates'/></message>");
                }
                if !reply.is_empty() {
                    s.write_all(reply.as_bytes()).await.unwrap();
                }
            }
        });
        (port, heard)
    }

    fn config(port: u16, password: &str) -> XmppConfig {
        XmppConfig {
            jid: "assistant@example.org".into(),
            password: Secret::new(password.into()),
            server: Some(format!("127.0.0.1:{port}")),
            direct_tls: false,
            tls: false,
        }
    }

    #[tokio::test]
    async fn messages_are_read_and_answered_on_the_connection() {
        let (port, heard) = server().await;
        let xmpp = Xmpp::new(&config(port, "pw"));
        let mut got = Vec::new();
        for _ in 0..5 {
            got.extend(xmpp.listen().await.unwrap());
            if !got.is_empty() {
                break;
            }
        }
        assert!(xmpp.holding());
        assert_eq!(got.len(), 1);
        assert_eq!(got[0].from, "ada@example.org");
        xmpp.typing("ada@example.org").await;
        xmpp.send("ada@example.org", &Outgoing::markdown("**Linked** <ok>"))
            .await
            .unwrap();
        tokio::time::sleep(Duration::from_millis(200)).await;
        let heard = heard.lock().unwrap().clone();
        assert!(
            heard.contains("<iq type='result' id='p1' to='example.org'/>"),
            "{heard}"
        );
        assert!(heard.contains("<composing xmlns='http://jabber.org/protocol/chatstates'/>"));
        assert!(heard.contains("to='ada@example.org'"));
        assert!(heard.contains("<body>*Linked* &lt;ok&gt;</body>"), "{heard}");
    }

    #[tokio::test]
    async fn a_wrong_password_is_refused() {
        let (port, _) = server().await;
        let e = Xmpp::new(&config(port, "wrong")).check().await.unwrap_err();
        assert_eq!(e.kind, ErrorKind::Unauthenticated);
    }
}
