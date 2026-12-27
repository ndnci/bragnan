//! IRC (<https://modern.ircdocs.horse/>, IRCv3 <https://ircv3.net/irc/>): the bot is a client
//! of the network, signed in to its services account with SASL, kept connected by the worker that
//! reads the chats ([`ChatChannel::held`]: the network lets the nickname in once).
//!
//! People are known by their services account, which the server puts on each of their messages
//! (IRCv3 `account-tag`), never by their nickname, which anyone may take: a message without an
//! account is answered with a request to sign in, and nothing else. An answer goes to the nickname
//! that last wrote from the account; when that is old, WHOIS checks first that it is still signed
//! in to it.
//!
//! What the assistant writes is marked as written by an AI (`[AI]`) and its real name says who
//! runs it, as networks ask of bots that use language models (Libera.Chat's policy). It never
//! joins a channel. IRC has no buttons: answers are numbered ([`crate::ask`]).

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use base64::Engine;
use base64::engine::general_purpose::STANDARD as BASE64;
use bragnan_core::config::{Config, IrcConfig};
use bragnan_core::error::{Error, ErrorKind};
use bragnan_net::Policy;
use bragnan_net::ws::Io;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::sync::Mutex;
use zeroize::Zeroizing;

use crate::channel::{About, Channel, ChatChannel, Fut};
use crate::{Inbound, Kind, Outgoing, unavailable};

pub static ABOUT: About = About {
    id: "irc",
    title: "IRC",
    two_way: true,
    confirmed: false,
    setting: "irc",
    secret_field: "password",
    link: "link {code}",
    stop: "unlink",
    slash: "",
    files: false,
    groups: false,
    topics: "",
    window_hours: None,
    batches: false,
    buttons: false,
    callback: false,
    build,
};

fn build(cfg: &Config) -> Result<Option<Arc<dyn ChatChannel>>, Error> {
    Ok(cfg
        .irc
        .as_ref()
        .map(|c| Arc::new(Irc::new(c)) as Arc<dyn ChatChannel>))
}

/// What marks each message as written by an AI.
pub const MARK: &str = "[AI] ";

/// How long one poll reads: messages left by other workers wait at most this long.
const WAIT: Duration = Duration::from_secs(2);

/// Signing in may take this long.
const SIGN_IN: Duration = Duration::from_secs(30);

/// A quiet connection is pinged after this long, and given up after twice as long.
const QUIET: Duration = Duration::from_secs(90);

/// A nickname that wrote from an account this recently still answers for it.
const FRESH: Duration = Duration::from_secs(600);

/// IRC's longest line, with its end; tags may add 8,191 bytes before it.
const MAX_LINE: usize = 512;
const MAX_READ: usize = 8191 + MAX_LINE;

/// Room left for what the server puts before a line it passes on (`:nick!user@host `).
const PREFIX_ROOM: usize = 100;

/// Lines of one answer at most: the rest is in the app.
const MAX_LINES: usize = 40;

/// Lines sent at once, then one at each pause, below the flood limits of servers.
const BURST: usize = 4;
const PAUSE: Duration = Duration::from_millis(1200);

/// How often a person writing without an account is asked to sign in.
const ASK_AGAIN: Duration = Duration::from_secs(3600);

pub struct Irc {
    cfg: IrcConfig,
    session: Mutex<Option<Session>>,
    holding: AtomicBool,
    /// The nickname that last wrote from each account, and when.
    seen: std::sync::Mutex<HashMap<String, (String, Instant)>>,
    /// Nicknames asked to sign in, and when.
    asked: std::sync::Mutex<HashMap<String, Instant>>,
}

/// A message of the protocol: `@tags :source COMMAND params… :trailing`.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Line {
    pub tags: Vec<(String, String)>,
    pub source: Option<String>,
    pub command: String,
    pub params: Vec<String>,
}

impl Line {
    pub fn parse(raw: &str) -> Option<Self> {
        let mut rest = raw.trim_end_matches(['\r', '\n']);
        let mut line = Line::default();
        if let Some(r) = rest.strip_prefix('@') {
            let (tags, after) = r.split_once(' ')?;
            for tag in tags.split(';').filter(|t| !t.is_empty()) {
                let (k, v) = tag.split_once('=').unwrap_or((tag, ""));
                line.tags.push((k.to_owned(), unescape_tag(v)));
            }
            rest = after.trim_start_matches(' ');
        }
        if let Some(r) = rest.strip_prefix(':') {
            let (source, after) = r.split_once(' ')?;
            line.source = Some(source.to_owned());
            rest = after.trim_start_matches(' ');
        }
        let (command, mut rest) = rest.split_once(' ').unwrap_or((rest, ""));
        if command.is_empty() {
            return None;
        }
        line.command = command.to_ascii_uppercase();
        loop {
            rest = rest.trim_start_matches(' ');
            if rest.is_empty() {
                break;
            }
            if let Some(trailing) = rest.strip_prefix(':') {
                line.params.push(trailing.to_owned());
                break;
            }
            let (p, after) = rest.split_once(' ').unwrap_or((rest, ""));
            line.params.push(p.to_owned());
            rest = after;
        }
        Some(line)
    }

    fn tag(&self, name: &str) -> Option<&str> {
        self.tags.iter().find(|(k, _)| k == name).map(|(_, v)| v.as_str())
    }

    fn param(&self, n: usize) -> &str {
        self.params.get(n).map_or("", String::as_str)
    }

    /// The nickname of the source (`nick!user@host`).
    fn nick(&self) -> &str {
        self.source
            .as_deref()
            .and_then(|s| s.split('!').next())
            .unwrap_or_default()
    }
}

fn unescape_tag(v: &str) -> String {
    let mut out = String::with_capacity(v.len());
    let mut chars = v.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some(':') => out.push(';'),
            Some('s') => out.push(' '),
            Some('r') => out.push('\r'),
            Some('n') => out.push('\n'),
            Some(other) => out.push(other),
            None => {}
        }
    }
    out
}

/// Names compared as servers do by default (RFC 1459 case mapping, close enough for ASCII).
fn same_name(a: &str, b: &str) -> bool {
    let fold = |s: &str| -> String {
        s.chars()
            .map(|c| match c {
                '[' => '{',
                ']' => '}',
                '\\' => '|',
                '~' => '^',
                c => c.to_ascii_lowercase(),
            })
            .collect()
    };
    fold(a) == fold(b)
}

/// The parts of `text` of at most `room` bytes each, cut between characters.
fn pieces(text: &str, room: usize) -> Vec<String> {
    let mut out = Vec::new();
    let mut current = String::new();
    for c in text.chars() {
        if current.len() + c.len_utf8() > room {
            out.push(std::mem::take(&mut current));
        }
        current.push(c);
    }
    if !current.is_empty() {
        out.push(current);
    }
    out
}

struct Session {
    stream: Box<dyn Io>,
    buf: Vec<u8>,
    /// The bot's nickname, as the server gave it.
    nick: String,
    /// Read while waiting for something else, for the next poll.
    pending: Vec<Inbound>,
    last_read: Instant,
    pinged: bool,
    /// Lines sent since the last pause.
    burst: usize,
    last_sent: Instant,
}

impl Session {
    async fn write(&mut self, line: &str) -> Result<(), Error> {
        let line = line.replace(['\r', '\n'], " ");
        let mut bytes = line.into_bytes();
        bytes.truncate(MAX_LINE - 2);
        bytes.extend_from_slice(b"\r\n");
        self.stream
            .write_all(&bytes)
            .await
            .map_err(|_| unavailable("The IRC server"))
    }

    /// A line to a person, within the flood limits.
    async fn say(&mut self, line: &str) -> Result<(), Error> {
        if self.last_sent.elapsed() > PAUSE * 4 {
            self.burst = 0;
        }
        if self.burst >= BURST {
            tokio::time::sleep(PAUSE).await;
        }
        self.burst += 1;
        self.last_sent = Instant::now();
        self.write(line).await
    }

    /// The next line, or `None` when nothing came before `until`.
    async fn read(&mut self, until: tokio::time::Instant) -> Result<Option<Line>, Error> {
        loop {
            if let Some(end) = self.buf.iter().position(|b| *b == b'\n') {
                let raw: Vec<u8> = self.buf.drain(..=end).collect();
                let text = String::from_utf8_lossy(&raw);
                if let Some(line) = Line::parse(&text) {
                    return Ok(Some(line));
                }
                continue;
            }
            if self.buf.len() > MAX_READ {
                return Err(unavailable("The IRC server"));
            }
            let mut chunk = [0u8; 4096];
            let n = match tokio::time::timeout_at(until, self.stream.read(&mut chunk)).await {
                Err(_) => return Ok(None),
                Ok(Ok(0) | Err(_)) => return Err(unavailable("The IRC server")),
                Ok(Ok(n)) => n,
            };
            self.last_read = Instant::now();
            self.pinged = false;
            self.buf.extend_from_slice(&chunk[..n]);
        }
    }
}

/// What a line read during a conversation means.
enum Seen {
    Message(Box<Inbound>),
    /// A person wrote without being signed in to an account.
    Anonymous(String),
    Nothing,
}

impl Irc {
    pub fn new(cfg: &IrcConfig) -> Self {
        Self {
            cfg: cfg.clone(),
            session: Mutex::new(None),
            holding: AtomicBool::new(false),
            seen: std::sync::Mutex::new(HashMap::new()),
            asked: std::sync::Mutex::new(HashMap::new()),
        }
    }

    fn real_name(&self) -> String {
        let name = format!("Bragnan AI assistant (bot), run by {}", self.cfg.contact);
        name.chars().take(120).collect()
    }

    /// Connects and signs in: SASL PLAIN to the services account, with `account-tag` so that
    /// each message says who wrote it. `until_sasl` stops once signed in (a check).
    async fn open(&self, until_sasl: bool) -> Result<Session, Error> {
        let server = &self.cfg.server;
        // The administrator chose the server: it may be on their own network.
        let tcp = bragnan_net::tcp::connect(server, self.cfg.port, Policy::AllowPrivate, self.cfg.tls)
            .await
            .map_err(|_| unavailable("The IRC server"))?;
        let stream: Box<dyn Io> = if self.cfg.tls {
            Box::new(
                bragnan_net::tcp::tls(tcp, server, None)
                    .await
                    .map_err(|_| unavailable("The IRC server"))?,
            )
        } else {
            Box::new(tcp)
        };
        let mut s = Session {
            stream,
            buf: Vec::new(),
            nick: self.cfg.nick.clone(),
            pending: Vec::new(),
            last_read: Instant::now(),
            pinged: false,
            burst: 0,
            last_sent: Instant::now(),
        };
        s.write("CAP LS 302").await?;
        s.write(&format!("NICK {}", self.cfg.nick)).await?;
        s.write(&format!("USER {} 0 * :{}", self.cfg.account, self.real_name()))
            .await?;
        let until = tokio::time::Instant::now() + SIGN_IN;
        let mut caps: Vec<String> = Vec::new();
        let mut signed_in = false;
        loop {
            let Some(line) = s.read(until).await? else {
                return Err(unavailable("The IRC server"));
            };
            match line.command.as_str() {
                "PING" => s.write(&format!("PONG :{}", line.param(0))).await?,
                "CAP" => match line.param(1) {
                    "LS" => {
                        // `CAP * LS * :…` says more lines follow.
                        let more = line.params.len() > 3 && line.param(2) == "*";
                        let list = line.params.last().map_or("", String::as_str);
                        caps.extend(
                            list.split(' ')
                                .map(|c| c.split('=').next().unwrap_or(c).to_owned()),
                        );
                        if !more {
                            for needed in ["sasl", "account-tag"] {
                                if !caps.iter().any(|c| c == needed) {
                                    return Err(Error::new(
                                        ErrorKind::Conflict,
                                        format!(
                                            "This IRC server does not offer {needed}, which the assistant needs to know who writes."
                                        ),
                                    ));
                                }
                            }
                            let mut want = vec!["sasl", "account-tag"];
                            if caps.iter().any(|c| c == "message-tags") {
                                want.push("message-tags");
                            }
                            s.write(&format!("CAP REQ :{}", want.join(" "))).await?;
                        }
                    }
                    "ACK" => s.write("AUTHENTICATE PLAIN").await?,
                    "NAK" => return Err(unavailable("The IRC server")),
                    _ => {}
                },
                "AUTHENTICATE" if line.param(0) == "+" => {
                    let account = &self.cfg.account;
                    let plain =
                        Zeroizing::new(format!("{account}\0{account}\0{}", self.cfg.password.expose()));
                    let encoded = Zeroizing::new(BASE64.encode(plain.as_bytes()));
                    let chunks: Vec<&str> = encoded
                        .as_bytes()
                        .chunks(400)
                        .map(|c| std::str::from_utf8(c).unwrap_or_default())
                        .collect();
                    for c in &chunks {
                        s.write(&format!("AUTHENTICATE {c}")).await?;
                    }
                    if chunks.last().is_none_or(|c| c.len() == 400) {
                        s.write("AUTHENTICATE +").await?;
                    }
                }
                // Signed in.
                "903" => {
                    signed_in = true;
                    if until_sasl {
                        let _ = s.write("QUIT :checked").await;
                        return Ok(s);
                    }
                    s.write("CAP END").await?;
                }
                "902" | "904" | "905" | "906" | "908" => {
                    return Err(Error::new(
                        ErrorKind::Unauthenticated,
                        "The IRC network refused the account's name or password.",
                    ));
                }
                // The nickname is taken (often by this bot's previous connection, not gone yet).
                "433" if !until_sasl => {
                    s.write(&format!("NICK {}_", self.cfg.nick)).await?;
                }
                "001" if signed_in => {
                    s.nick = line.param(0).to_owned();
                    if !same_name(&s.nick, &self.cfg.nick) {
                        // Services give the nickname back to its account.
                        s.write(&format!("PRIVMSG NickServ :REGAIN {}", self.cfg.nick))
                            .await?;
                    }
                    return Ok(s);
                }
                "ERROR" => return Err(unavailable("The IRC server")),
                _ => {}
            }
        }
    }

    /// What a line means once signed in; answers what the protocol asks by itself.
    async fn take(&self, s: &mut Session, line: Line) -> Result<Seen, Error> {
        match line.command.as_str() {
            "PING" => s.write(&format!("PONG :{}", line.param(0))).await?,
            "ERROR" => return Err(unavailable("The IRC server")),
            // Bot mode, where the network has one (IRCv3 bot-mode).
            "005" => {
                if let Some(mode) = line
                    .params
                    .iter()
                    .find_map(|p| p.strip_prefix("BOT="))
                    .filter(|m| m.len() == 1)
                {
                    s.write(&format!("MODE {} +{mode}", s.nick)).await?;
                }
            }
            "NICK" if same_name(line.nick(), &s.nick) => s.nick = line.param(0).to_owned(),
            "PRIVMSG" => return Ok(self.message(s, &line)),
            _ => {}
        }
        Ok(Seen::Nothing)
    }

    fn message(&self, s: &Session, line: &Line) -> Seen {
        let nick = line.nick();
        let text = line.param(1);
        // Only what is written to the bot itself; CTCP requests are not messages.
        if !same_name(line.param(0), &s.nick) || nick.is_empty() || text.starts_with('\u{1}') {
            return Seen::Nothing;
        }
        if nick.contains('.') || same_name(nick, "NickServ") {
            return Seen::Nothing;
        }
        let Some(account) = line.tag("account").filter(|a| !a.is_empty() && *a != "*") else {
            return Seen::Anonymous(nick.to_owned());
        };
        if let Ok(mut seen) = self.seen.lock() {
            if seen.len() > 10_000 {
                seen.retain(|_, (_, at)| at.elapsed() < FRESH);
            }
            seen.insert(account.to_ascii_lowercase(), (nick.to_owned(), Instant::now()));
        }
        let update_id = match line.tag("msgid") {
            Some(id) if !id.is_empty() => format!("{account}:{id}"),
            _ => format!(
                "{account}:{}",
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map_or(0, |d| d.as_nanos())
            ),
        };
        let text = text.trim();
        Seen::Message(Box::new(Inbound {
            at: crate::At::default(),
            update_id,
            from: account.to_owned(),
            lang: None,
            kind: if text.is_empty() {
                Kind::Other
            } else {
                Kind::Text {
                    name: nick.chars().take(120).collect(),
                    text: text.to_owned(),
                }
            },
        }))
    }

    /// Asks a person who wrote without an account to sign in, once an hour at most.
    async fn ask_to_sign_in(&self, s: &mut Session, nick: &str) -> Result<(), Error> {
        let due = self.asked.lock().is_ok_and(|mut asked| {
            asked.retain(|_, at| at.elapsed() < ASK_AGAIN);
            let due = !asked.contains_key(&nick.to_ascii_lowercase());
            if due && asked.len() < 10_000 {
                asked.insert(nick.to_ascii_lowercase(), Instant::now());
            }
            due
        });
        if due {
            s.say(&format!(
                "PRIVMSG {nick} :{MARK}I only answer people signed in to their account on this network (NickServ): sign in, then write again."
            ))
            .await?;
        }
        Ok(())
    }

    /// The session, opened if needed.
    async fn session<'a>(&self, slot: &'a mut Option<Session>) -> Result<&'a mut Session, Error> {
        if slot.is_none() {
            *slot = Some(self.open(false).await?);
            self.holding.store(true, Ordering::Release);
        }
        slot.as_mut().ok_or_else(|| unavailable("The IRC server"))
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
        let mut out = std::mem::take(&mut s.pending);
        if s.last_read.elapsed() > QUIET * 2 {
            return Err(unavailable("The IRC server"));
        }
        if s.last_read.elapsed() > QUIET && !s.pinged {
            s.write("PING :bragnan").await?;
            s.pinged = true;
        }
        let until = tokio::time::Instant::now() + WAIT;
        while out.is_empty() {
            let Some(line) = s.read(until).await? else {
                break;
            };
            match self.take(s, line).await? {
                Seen::Message(m) => out.push(*m),
                Seen::Anonymous(nick) => self.ask_to_sign_in(s, &nick).await?,
                Seen::Nothing => {}
            }
        }
        Ok(out)
    }

    /// The nickname to write to for an account: the one that wrote from it lately, or one WHOIS
    /// shows signed in to it.
    async fn nick_of(&self, s: &mut Session, account: &str) -> Result<String, Error> {
        let known = self
            .seen
            .lock()
            .ok()
            .and_then(|seen| seen.get(&account.to_ascii_lowercase()).cloned());
        if let Some((nick, at)) = &known
            && at.elapsed() < FRESH
        {
            return Ok(nick.clone());
        }
        let nick = known.map_or_else(|| account.to_owned(), |(n, _)| n);
        s.write(&format!("WHOIS {nick}")).await?;
        let until = tokio::time::Instant::now() + Duration::from_secs(15);
        let mut signed_in_as: Option<String> = None;
        loop {
            let Some(line) = s.read(until).await? else {
                break;
            };
            match line.command.as_str() {
                // RPL_WHOISACCOUNT: `<me> <nick> <account> :is logged in as`.
                "330" if same_name(line.param(1), &nick) => signed_in_as = Some(line.param(2).to_owned()),
                // RPL_ENDOFWHOIS, or no such nickname.
                "318" | "401" if same_name(line.param(1), &nick) => break,
                _ => match self.take(s, line).await? {
                    Seen::Message(m) => s.pending.push(*m),
                    Seen::Anonymous(n) => self.ask_to_sign_in(s, &n).await?,
                    Seen::Nothing => {}
                },
            }
        }
        if signed_in_as.is_some_and(|a| same_name(&a, account)) {
            return Ok(nick);
        }
        Err(Error::new(
            ErrorKind::Conflict,
            "This person is not connected to the IRC network right now.",
        ))
    }

    async fn send_on(&self, slot: &mut Option<Session>, to: &str, out: &Outgoing) -> Result<(), Error> {
        let s = self.session(slot).await?;
        let nick = self.nick_of(s, to).await?;
        let head = format!("PRIVMSG {nick} :");
        let room = MAX_LINE - 2 - head.len() - PREFIX_ROOM;
        let mut lines: Vec<String> = Vec::new();
        for line in out.rich_headed().irc_lines() {
            if line.trim().is_empty() {
                continue;
            }
            lines.extend(pieces(&line, room));
        }
        if lines.len() > MAX_LINES {
            lines.truncate(MAX_LINES);
            if let Some(last) = lines.last_mut() {
                last.push('…');
            }
        }
        for (i, line) in lines.iter().enumerate() {
            let mark = if i == 0 { MARK } else { "" };
            s.say(&format!("{head}{mark}{line}")).await?;
        }
        Ok(())
    }
}

impl ChatChannel for Irc {
    fn channel(&self) -> Channel {
        Channel::IRC
    }

    fn send<'a>(&'a self, to: &'a str, out: &'a Outgoing) -> Fut<'a, Result<String, Error>> {
        Box::pin(async move {
            let mut slot = self.session.lock().await;
            match self.send_on(&mut slot, to, out).await {
                Ok(()) => Ok(String::new()),
                Err(e) if e.kind == ErrorKind::Unavailable => {
                    self.drop_session(&mut slot);
                    Err(e)
                }
                Err(e) => Err(e),
            }
        })
    }

    fn check(&self) -> Fut<'_, Result<(), Error>> {
        Box::pin(async move { self.open(true).await.map(|_| ()) })
    }

    fn address(&self) -> Fut<'_, Option<String>> {
        Box::pin(async move { Some(format!("{} ({})", self.cfg.nick, self.cfg.server)) })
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
    use tokio::io::{AsyncBufReadExt, BufReader};
    use tokio::net::TcpListener;
    use tokio::sync::mpsc;

    #[test]
    fn lines_are_read_with_their_tags() {
        let l = Line::parse("@account=ada;msgid=a\\sb :ada!u@h PRIVMSG bot :hello there\r\n").unwrap();
        assert_eq!(l.tag("account"), Some("ada"));
        assert_eq!(l.tag("msgid"), Some("a b"));
        assert_eq!((l.nick(), l.command.as_str()), ("ada", "PRIVMSG"));
        assert_eq!(l.params, vec!["bot".to_owned(), "hello there".to_owned()]);
        let p = Line::parse("PING :irc.example").unwrap();
        assert_eq!((p.command.as_str(), p.param(0)), ("PING", "irc.example"));
        assert!(Line::parse("").is_none());
        assert!(same_name("Bot[1]", "bot{1}"));
        assert_eq!(pieces("ééé", 4), vec!["éé".to_owned(), "é".to_owned()]);
    }

    fn config(port: u16) -> IrcConfig {
        IrcConfig {
            server: "127.0.0.1".into(),
            port,
            tls: false,
            nick: "bot".into(),
            account: "bot".into(),
            password: Secret::new("pw".into()),
            contact: "Ada <ada@example.org>".into(),
        }
    }

    /// A network that signs the bot in, then says what the test gives it; every line the bot
    /// writes is passed on.
    async fn network() -> (
        u16,
        mpsc::UnboundedSender<String>,
        mpsc::UnboundedReceiver<String>,
    ) {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let (say, mut to_say) = mpsc::unbounded_channel::<String>();
        let (heard, hear) = mpsc::unbounded_channel::<String>();
        tokio::spawn(async move {
            let (stream, _) = listener.accept().await.unwrap();
            let (read, mut write) = tokio::io::split(stream);
            let mut lines = BufReader::new(read).lines();
            loop {
                tokio::select! {
                    line = lines.next_line() => {
                        let Ok(Some(line)) = line else { return };
                        let reply = match line.as_str() {
                            "CAP LS 302" => Some(":irc.test CAP * LS :sasl=PLAIN account-tag message-tags".to_owned()),
                            l if l.starts_with("CAP REQ") => Some(format!(":irc.test CAP * ACK :{}", &l[9..])),
                            "AUTHENTICATE PLAIN" => Some("AUTHENTICATE +".to_owned()),
                            l if l.starts_with("AUTHENTICATE ") => {
                                let ok = BASE64.decode(&l[13..]).unwrap() == b"bot\0bot\0pw";
                                Some(if ok { ":irc.test 903 bot :SASL ok" } else { ":irc.test 904 bot :no" }.to_owned())
                            }
                            "CAP END" => Some(":irc.test 001 bot :Welcome\r\n:irc.test 005 bot BOT=B :are supported".to_owned()),
                            "WHOIS bob" => Some(":irc.test 330 bot bob robert :is logged in as\r\n:irc.test 318 bot bob :End".to_owned()),
                            "WHOIS ada" => Some(":irc.test 330 bot ada ada :is logged in as\r\n:irc.test 318 bot ada :End".to_owned()),
                            _ => None,
                        };
                        heard.send(line).unwrap();
                        if let Some(r) = reply {
                            write.write_all(format!("{r}\r\n").as_bytes()).await.unwrap();
                        }
                    }
                    Some(line) = to_say.recv() => {
                        write.write_all(format!("{line}\r\n").as_bytes()).await.unwrap();
                    }
                }
            }
        });
        (port, say, hear)
    }

    async fn heard(hear: &mut mpsc::UnboundedReceiver<String>, start: &str) -> String {
        loop {
            let line = tokio::time::timeout(Duration::from_secs(5), hear.recv())
                .await
                .unwrap()
                .unwrap();
            if line.starts_with(start) {
                return line;
            }
        }
    }

    #[tokio::test]
    async fn people_are_known_by_their_account_and_answers_are_marked() {
        let (port, say, mut hear) = network().await;
        let irc = Irc::new(&config(port));
        assert!(!irc.holding());
        assert!(irc.listen().await.unwrap().is_empty());
        assert!(irc.holding());
        heard(&mut hear, "USER bot 0 * :Bragnan AI assistant (bot), run by Ada").await;
        assert_eq!(heard(&mut hear, "MODE").await, "MODE bot +B");

        // Without an account, a channel message, a CTCP request: none is a message.
        say.send(":eve!u@h PRIVMSG bot :hi".into()).unwrap();
        say.send("@account=ada :ada!u@h PRIVMSG #room :hi all".into())
            .unwrap();
        say.send("@account=ada :ada!u@h PRIVMSG bot :\u{1}VERSION\u{1}".into())
            .unwrap();
        say.send("@account=ada;msgid=m1 :ada!u@h PRIVMSG bot :link 123456".into())
            .unwrap();
        let mut got = Vec::new();
        for _ in 0..5 {
            got.extend(irc.listen().await.unwrap());
            if !got.is_empty() {
                break;
            }
        }
        assert_eq!(
            got,
            vec![Inbound {
                at: crate::At::default(),
                update_id: "ada:m1".into(),
                from: "ada".into(),
                lang: None,
                kind: Kind::Text {
                    name: "ada".into(),
                    text: "link 123456".into()
                },
            }]
        );
        heard(&mut hear, "PRIVMSG eve :[AI] I only answer people signed in").await;

        let out = Outgoing::markdown("**Linked**\n\nsecond line");
        irc.send("ada", &out).await.unwrap();
        assert_eq!(
            heard(&mut hear, "PRIVMSG ada").await,
            "PRIVMSG ada :[AI] \u{2}Linked\u{2}"
        );
        assert_eq!(heard(&mut hear, "PRIVMSG ada").await, "PRIVMSG ada :second line");

        // Someone the bot has not heard from lately is checked first: `bob` is signed in to
        // another account.
        let refused = irc.send("bob", &Outgoing::text("hi")).await.unwrap_err();
        assert_eq!(refused.kind, ErrorKind::Conflict);
        assert_eq!(heard(&mut hear, "WHOIS").await, "WHOIS bob");
    }

    #[tokio::test]
    async fn a_wrong_password_is_refused() {
        let (port, _say, _hear) = network().await;
        let mut cfg = config(port);
        cfg.password = Secret::new("wrong".into());
        let e = Irc::new(&cfg).check().await.unwrap_err();
        assert_eq!(e.kind, ErrorKind::Unauthenticated);
    }
}
