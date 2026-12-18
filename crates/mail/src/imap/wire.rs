//! A small IMAP client: tagged commands written with correct quoting and literals, responses framed
//! by lines and literals, and parsed with `imap-proto`. It knows only what Bragnan uses (RFC 3501,
//! RFC 9051): greeting, STARTTLS, LOGIN, AUTHENTICATE, ordinary commands and LOGOUT.
//!
//! Every command reads at most [`MAX_RESPONSE`] bytes before its tagged answer, so a hostile server
//! cannot make the client keep an endless response in memory. Timeouts are the caller's
//! (`imap::timed`).

use base64::Engine;
use imap_proto::Response;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use zeroize::Zeroizing;

use crate::MAX_MESSAGE;

/// The most a single command may read from the server: the largest message plus room for the
/// response around it.
pub(crate) const MAX_RESPONSE: usize = MAX_MESSAGE + 1024 * 1024;

/// What went wrong while talking to the server.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Fault {
    /// Reading or writing the connection failed.
    Io,
    /// The server closed the connection.
    Closed,
    /// The server sent more than the command may read.
    TooLarge,
    /// The server sent something this client does not understand at this point.
    Protocol,
    /// A value cannot be sent (a line break or a NUL in it).
    Invalid,
    /// The server answered NO.
    No,
    /// The server answered BAD.
    Bad,
}

impl From<std::io::Error> for Fault {
    fn from(_: std::io::Error) -> Self {
        Fault::Io
    }
}

impl std::fmt::Display for Fault {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Fault::Io => "connection error",
            Fault::Closed => "connection closed by the server",
            Fault::TooLarge => "response over the size limit",
            Fault::Protocol => "unexpected response",
            Fault::Invalid => "a value cannot be sent",
            Fault::No => "refused by the server (NO)",
            Fault::Bad => "rejected by the server (BAD)",
        })
    }
}

enum Part<'a> {
    /// Written as is (the command name, atoms, quoted strings).
    Text(Zeroizing<String>),
    /// Sent as a synchronizing literal: `{n}` CRLF, the server's go-ahead, then the bytes.
    Literal(&'a [u8]),
}

/// A command's arguments. A value that cannot be sent marks the command invalid: it is then
/// refused before anything is written.
pub(crate) struct Command<'a> {
    name: &'static str,
    parts: Vec<Part<'a>>,
    invalid: bool,
}

/// Longest value sent as a quoted string; longer ones go as literals.
const MAX_QUOTED: usize = 1000;

impl<'a> Command<'a> {
    pub(crate) fn new(name: &'static str) -> Self {
        Self {
            name,
            parts: vec![Part::Text(Zeroizing::new(name.to_owned()))],
            invalid: false,
        }
    }

    fn text(&mut self) -> &mut String {
        if !matches!(self.parts.last(), Some(Part::Text(_))) {
            self.parts.push(Part::Text(Zeroizing::new(String::new())));
        }
        match self.parts.last_mut() {
            Some(Part::Text(t)) => t,
            // Pushed just above.
            _ => unreachable!(),
        }
    }

    /// Protocol tokens written as they are (keywords, UID sets, flag lists, dates). They come from
    /// this crate, never from a person or a server; a line break still makes the command invalid.
    pub(crate) fn atom(mut self, token: &str) -> Self {
        if token.is_empty() || token.bytes().any(|b| matches!(b, b'\r' | b'\n' | 0)) {
            self.invalid = true;
            return self;
        }
        let t = self.text();
        t.push(' ');
        t.push_str(token);
        self
    }

    /// A string argument: quoted when it is short 7-bit text, a literal
    /// otherwise. CR, LF and NUL are refused: no string form may carry them.
    pub(crate) fn string(mut self, value: &'a str) -> Self {
        let bytes = value.as_bytes();
        if bytes.iter().any(|b| matches!(b, b'\r' | b'\n' | 0)) {
            self.invalid = true;
            return self;
        }
        if value.is_ascii() && value.len() <= MAX_QUOTED {
            let t = self.text();
            t.push_str(" \"");
            for c in value.chars() {
                if matches!(c, '"' | '\\') {
                    t.push('\\');
                }
                t.push(c);
            }
            t.push('"');
            self
        } else {
            self.literal(bytes)
        }
    }

    /// Bytes sent as a literal (a message given to APPEND, any octet but NUL allowed).
    pub(crate) fn literal(mut self, bytes: &'a [u8]) -> Self {
        if bytes.contains(&0) {
            self.invalid = true;
            return self;
        }
        let t = self.text();
        t.push_str(&format!(" {{{}}}\r\n", bytes.len()));
        self.parts.push(Part::Literal(bytes));
        self
    }

    pub(crate) fn is_valid(&self) -> bool {
        !self.invalid
    }

    /// The bytes written for this command, as if every literal were accepted (for tests).
    #[cfg(test)]
    pub(crate) fn wire(&self, tag: &str) -> Vec<u8> {
        let mut out = format!("{tag} ").into_bytes();
        for p in &self.parts {
            match p {
                Part::Text(t) => out.extend_from_slice(t.as_bytes()),
                Part::Literal(b) => out.extend_from_slice(b),
            }
        }
        out.extend_from_slice(b"\r\n");
        out
    }
}

/// One complete response from the server, as received (literals included).
pub(crate) struct Frame(Vec<u8>);

/// A frame made of the given bytes (for tests of what is read from responses).
#[cfg(test)]
pub(crate) fn tests_frame(bytes: &[u8]) -> Frame {
    Frame(bytes.to_vec())
}

impl Frame {
    /// The parsed response, when `imap-proto` knows it.
    pub(crate) fn parse(&self) -> Option<Response<'_>> {
        match Response::parse(&self.0) {
            Ok(([], r)) => Some(r),
            _ => None,
        }
    }

    fn is_continuation(&self) -> bool {
        self.0.first() == Some(&b'+')
    }

    fn is_untagged(&self) -> bool {
        self.0.starts_with(b"* ")
    }

    /// The status word of an untagged condition (`* OK`, `* PREAUTH`, `* BYE`).
    fn untagged_status(&self) -> Option<&[u8]> {
        self.0.get(2..)?.split(|b| matches!(b, b' ' | b'\r')).next()
    }

    /// The status of a tagged response for `tag`.
    fn tagged(&self, tag: &str) -> Option<&[u8]> {
        let rest = self.0.strip_prefix(tag.as_bytes())?.strip_prefix(b" ")?;
        rest.split(|b| matches!(b, b' ' | b'\r')).next()
    }
}

/// `{n}` or `{n+}` (or `~{n}`) at the end of a line, before its CRLF: a literal of n octets follows.
fn literal_at_end(line: &[u8]) -> Option<usize> {
    let line = line.strip_suffix(b"\r\n")?.strip_suffix(b"}")?;
    let line = line.strip_suffix(b"+").unwrap_or(line);
    let open = line.iter().rposition(|b| *b == b'{')?;
    let digits = line.get(open + 1..)?;
    if digits.is_empty() || digits.len() > 10 || !digits.iter().all(u8::is_ascii_digit) {
        return None;
    }
    std::str::from_utf8(digits).ok()?.parse().ok()
}

/// An IMAP connection: the socket and what was read from it but not yet used.
pub(crate) struct Client<S> {
    io: S,
    buf: Vec<u8>,
    next_tag: u32,
}

const READ_CHUNK: usize = 16 * 1024;
/// The most untagged responses kept for one command (each costs more memory than its bytes).
const MAX_FRAMES: usize = 100_000;

impl<S: AsyncRead + AsyncWrite + Unpin> Client<S> {
    pub(crate) fn new(io: S) -> Self {
        Self {
            io,
            buf: Vec::new(),
            next_tag: 0,
        }
    }

    /// The socket back, for STARTTLS. Bytes the server sent after its answer would be read as if
    /// they came over TLS (a command injection); the connection is refused instead.
    pub(crate) fn into_inner(self) -> Result<S, Fault> {
        if self.buf.is_empty() {
            Ok(self.io)
        } else {
            Err(Fault::Protocol)
        }
    }

    async fn fill(&mut self, budget: usize) -> Result<(), Fault> {
        if self.buf.len() >= budget {
            return Err(Fault::TooLarge);
        }
        let room = (budget - self.buf.len()).min(READ_CHUNK);
        self.buf.reserve(room);
        let n = (&mut self.io).take(room as u64).read_buf(&mut self.buf).await?;
        if n == 0 {
            return Err(Fault::Closed);
        }
        Ok(())
    }

    /// Reads one response: a line, and when it ends with a literal, the literal and the rest of the
    /// response. Counts what it returns against `budget`.
    async fn frame(&mut self, budget: &mut usize) -> Result<Frame, Fault> {
        let mut scanned = 0;
        loop {
            let found = self
                .buf
                .get(scanned..)
                .and_then(|b| b.windows(2).position(|w| w == b"\r\n"));
            let Some(at) = found else {
                // A CRLF may straddle two reads; never look back into a literal already read.
                scanned = scanned.max(self.buf.len().saturating_sub(1));
                self.fill(*budget).await?;
                continue;
            };
            let end = scanned + at + 2;
            let line = self.buf.get(..end).ok_or(Fault::Protocol)?;
            match literal_at_end(line) {
                Some(n) => {
                    let after = end.checked_add(n).ok_or(Fault::TooLarge)?;
                    if after > *budget {
                        return Err(Fault::TooLarge);
                    }
                    while self.buf.len() < after {
                        self.fill(after).await?;
                    }
                    scanned = after;
                }
                None => {
                    if end > *budget {
                        return Err(Fault::TooLarge);
                    }
                    *budget -= end;
                    let rest = self.buf.split_off(end);
                    let frame = std::mem::replace(&mut self.buf, rest);
                    return Ok(Frame(frame));
                }
            }
        }
    }

    async fn write(&mut self, bytes: &[u8]) -> Result<(), Fault> {
        self.io.write_all(bytes).await?;
        self.io.flush().await?;
        Ok(())
    }

    /// The server's greeting: `* OK` or `* PREAUTH`.
    pub(crate) async fn greeting(&mut self) -> Result<(), Fault> {
        let mut budget = MAX_QUOTED * 64;
        let f = self.frame(&mut budget).await?;
        match f.untagged_status().map(<[u8]>::to_ascii_uppercase).as_deref() {
            Some(b"OK" | b"PREAUTH") => Ok(()),
            _ => Err(Fault::Protocol),
        }
    }

    fn tag(&mut self) -> String {
        self.next_tag += 1;
        format!("A{}", self.next_tag)
    }

    /// Reads until the tagged answer to `tag`, gathering the untagged responses. A continuation
    /// request is returned to the caller (`Ok(None)` of the status).
    async fn until_done(
        &mut self,
        tag: &str,
        budget: &mut usize,
        gathered: &mut Vec<Frame>,
    ) -> Result<Option<Frame>, Fault> {
        loop {
            let f = self.frame(budget).await?;
            if f.is_continuation() {
                return Ok(Some(f));
            }
            if f.is_untagged() {
                if gathered.len() >= MAX_FRAMES {
                    return Err(Fault::TooLarge);
                }
                gathered.push(f);
                continue;
            }
            let status = f
                .tagged(tag)
                .map(<[u8]>::to_ascii_uppercase)
                .ok_or(Fault::Protocol)?;
            return match status.as_slice() {
                b"OK" => Ok(None),
                b"NO" => Err(Fault::No),
                b"BAD" => Err(Fault::Bad),
                _ => Err(Fault::Protocol),
            };
        }
    }

    /// Sends a command and returns the untagged responses it produced, once the server said OK.
    pub(crate) async fn run(&mut self, cmd: &Command<'_>) -> Result<Vec<Frame>, Fault> {
        let result = self.run_inner(cmd).await;
        if let Err(fault) = &result {
            tracing::debug!(command = cmd.name, %fault, "IMAP command failed");
        }
        result
    }

    async fn run_inner(&mut self, cmd: &Command<'_>) -> Result<Vec<Frame>, Fault> {
        if cmd.invalid {
            return Err(Fault::Invalid);
        }
        let tag = self.tag();
        let mut budget = MAX_RESPONSE;
        let mut gathered = Vec::new();
        let mut out = Zeroizing::new(format!("{tag} ").into_bytes());
        for part in &cmd.parts {
            match part {
                Part::Text(t) => out.extend_from_slice(t.as_bytes()),
                Part::Literal(bytes) => {
                    // The text so far ends with `{n}` CRLF: wait for the go-ahead.
                    self.write(&out).await?;
                    out.clear();
                    if self.until_done(&tag, &mut budget, &mut gathered).await?.is_none() {
                        // OK before the literal was sent.
                        return Err(Fault::Protocol);
                    }
                    self.write(bytes).await?;
                }
            }
        }
        out.extend_from_slice(b"\r\n");
        self.write(&out).await?;
        match self.until_done(&tag, &mut budget, &mut gathered).await? {
            None => Ok(gathered),
            Some(_) => Err(Fault::Protocol),
        }
    }

    /// `AUTHENTICATE mechanism`: the first challenge is answered with `response` (base64-encoded);
    /// a later one carries the server's error and is answered with an empty line, so that the
    /// server can end the exchange with NO.
    pub(crate) async fn authenticate(
        &mut self,
        mechanism: &'static str,
        response: &[u8],
    ) -> Result<(), Fault> {
        let result = self.authenticate_inner(mechanism, response).await;
        if let Err(fault) = &result {
            tracing::debug!(command = "AUTHENTICATE", %fault, "IMAP command failed");
        }
        result
    }

    async fn authenticate_inner(&mut self, mechanism: &'static str, response: &[u8]) -> Result<(), Fault> {
        let tag = self.tag();
        let mut budget = MAX_QUOTED * 64;
        let mut gathered = Vec::new();
        self.write(format!("{tag} AUTHENTICATE {mechanism}\r\n").as_bytes())
            .await?;
        let mut first = true;
        while self.until_done(&tag, &mut budget, &mut gathered).await?.is_some() {
            let mut line = if first {
                Zeroizing::new(
                    base64::engine::general_purpose::STANDARD
                        .encode(response)
                        .into_bytes(),
                )
            } else {
                Zeroizing::new(Vec::new())
            };
            first = false;
            line.extend_from_slice(b"\r\n");
            self.write(&line).await?;
        }
        Ok(())
    }

    /// LOGOUT, then the connection is closed (TLS with its close notification).
    pub(crate) async fn logout(mut self) {
        let _ = self.run(&Command::new("LOGOUT")).await;
        let _ = self.io.shutdown().await;
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;
    use tokio::io::{AsyncWriteExt, DuplexStream, duplex};

    #[test]
    fn strings_are_quoted_or_sent_as_literals_and_line_breaks_are_refused() {
        let c = Command::new("LOGIN")
            .string("ada@example.org")
            .string(r#"pa"ss\word"#);
        assert!(c.is_valid());
        assert_eq!(
            c.wire("A1"),
            b"A1 LOGIN \"ada@example.org\" \"pa\\\"ss\\\\word\"\r\n".to_vec()
        );
        assert_eq!(
            Command::new("SELECT").string("").wire("A2"),
            b"A2 SELECT \"\"\r\n"
        );
        // 8-bit text goes as a literal.
        let c = Command::new("LOGIN").string("ada").string("mot-de-passe-é");
        assert_eq!(
            c.wire("A3"),
            "A3 LOGIN \"ada\" {15}\r\nmot-de-passe-é\r\n".as_bytes().to_vec()
        );
        // A line break would end the command and start another one.
        for bad in ["x\r\nA9 LOGOUT", "x\ny", "x\ry", "x\0y"] {
            assert!(!Command::new("SELECT").string(bad).is_valid(), "{bad:?}");
            assert!(!Command::new("SEARCH").atom(bad).is_valid(), "{bad:?}");
        }
        assert!(!Command::new("SEARCH").atom("").is_valid());
        assert!(!Command::new("APPEND").literal(b"a\0b").is_valid());
        // A literal may carry line breaks: they are counted, not interpreted.
        let c = Command::new("APPEND").string("Drafts").literal(b"a\r\nb");
        assert_eq!(c.wire("A4"), b"A4 APPEND \"Drafts\" {4}\r\na\r\nb\r\n".to_vec());
    }

    #[test]
    fn literals_are_found_at_the_end_of_a_line() {
        assert_eq!(literal_at_end(b"* 1 FETCH (BODY[] {12}\r\n"), Some(12));
        assert_eq!(literal_at_end(b"A1 APPEND x {3+}\r\n"), Some(3));
        assert_eq!(literal_at_end(b"* 1 FETCH (BODY[] ~{0}\r\n"), Some(0));
        assert_eq!(literal_at_end(b"* OK {x}\r\n"), None);
        assert_eq!(literal_at_end(b"* OK {}\r\n"), None);
        assert_eq!(literal_at_end(b"* OK {99999999999}\r\n"), None);
        assert_eq!(literal_at_end(b"* OK done\r\n"), None);
    }

    /// A client and the server's end of the connection.
    fn pair() -> (Client<DuplexStream>, DuplexStream) {
        let (a, b) = duplex(64 * 1024);
        (Client::new(a), b)
    }

    async fn read_line(s: &mut DuplexStream) -> String {
        let mut out = Vec::new();
        let mut byte = [0u8; 1];
        while !out.ends_with(b"\r\n") {
            s.read_exact(&mut byte).await.unwrap();
            out.push(byte[0]);
        }
        String::from_utf8(out).unwrap()
    }

    #[tokio::test]
    async fn responses_split_across_reads_are_put_back_together() {
        let (mut client, mut server) = pair();
        let srv = tokio::spawn(async move {
            server.write_all(b"* OK ready\r\n").await.unwrap();
            assert_eq!(
                read_line(&mut server).await,
                "A1 UID FETCH 7 (UID BODY.PEEK[])\r\n"
            );
            // The response arrives a few bytes at a time, cut inside the line and the literal.
            let reply = b"* 1 FETCH (UID 7 BODY[] {12}\r\nHello\r\nWorld)\r\n* 2 EXISTS\r\nA1 OK done\r\n";
            for chunk in reply.chunks(3) {
                server.write_all(chunk).await.unwrap();
                server.flush().await.unwrap();
                tokio::task::yield_now().await;
            }
            server
        });
        client.greeting().await.unwrap();
        let frames = client
            .run(&Command::new("UID FETCH").atom("7").atom("(UID BODY.PEEK[])"))
            .await
            .unwrap();
        assert_eq!(frames.len(), 2);
        match frames[0].parse() {
            Some(Response::Fetch(1, attrs)) => {
                assert!(attrs.iter().any(|a| matches!(
                    a,
                    imap_proto::AttributeValue::BodySection { section: None, data: Some(d), .. }
                        if d.as_ref() == b"Hello\r\nWorld"
                )));
            }
            _ => panic!("not a FETCH"),
        }
        drop(srv.await.unwrap());
    }

    #[tokio::test]
    async fn literals_wait_for_the_go_ahead_and_a_refusal_ends_the_command() {
        let (mut client, mut server) = pair();
        let srv = tokio::spawn(async move {
            assert_eq!(
                read_line(&mut server).await,
                "A1 APPEND \"Drafts\" (\\Draft) {5}\r\n"
            );
            server.write_all(b"+ go ahead\r\n").await.unwrap();
            let mut body = [0u8; 5];
            server.read_exact(&mut body).await.unwrap();
            assert_eq!(&body, b"hello");
            assert_eq!(read_line(&mut server).await, "\r\n");
            server.write_all(b"A1 OK APPEND done\r\n").await.unwrap();
            assert_eq!(read_line(&mut server).await, "A2 APPEND \"Drafts\" {5}\r\n");
            server.write_all(b"A2 NO [LIMIT] too big\r\n").await.unwrap();
            server
        });
        let ok = Command::new("APPEND")
            .string("Drafts")
            .atom("(\\Draft)")
            .literal(b"hello");
        client.run(&ok).await.unwrap();
        let refused = Command::new("APPEND").string("Drafts").literal(b"hello");
        assert_eq!(client.run(&refused).await.err(), Some(Fault::No));
        drop(srv.await.unwrap());
    }

    #[tokio::test]
    async fn invalid_commands_are_not_sent() {
        let (mut client, mut server) = pair();
        let bad = Command::new("SELECT").string("INBOX\r\nA2 DELETE INBOX");
        assert_eq!(client.run(&bad).await.err(), Some(Fault::Invalid));
        drop(client);
        let mut rest = Vec::new();
        server.read_to_end(&mut rest).await.unwrap();
        assert!(rest.is_empty(), "nothing was written");
    }

    #[tokio::test]
    async fn a_server_sending_more_than_the_limit_is_cut_off() {
        let (mut client, mut server) = pair();
        let srv = tokio::spawn(async move {
            let _ = read_line(&mut server).await;
            // A literal announced over the limit is refused before it is read.
            server
                .write_all(format!("* 1 FETCH (BODY[] {{{}}}\r\n", MAX_RESPONSE + 1).as_bytes())
                .await
                .unwrap();
            server
        });
        let r = client
            .run(&Command::new("UID FETCH").atom("1").atom("BODY[]"))
            .await;
        assert_eq!(r.err(), Some(Fault::TooLarge));
        drop(srv.await.unwrap());

        // An endless line, and endless small responses, stop at the limit too.
        for small in [false, true] {
            let (mut client, mut server) = pair();
            let srv = tokio::spawn(async move {
                let _ = read_line(&mut server).await;
                let chunk = if small {
                    b"* 1 EXISTS\r\n".repeat(4096)
                } else {
                    vec![b'x'; 64 * 1024]
                };
                // Writes fail once the client stops reading and drops the connection.
                while server.write_all(&chunk).await.is_ok() {}
            });
            let r = client.run(&Command::new("NOOP")).await;
            assert_eq!(r.err(), Some(Fault::TooLarge), "small responses: {small}");
            drop(client);
            srv.await.unwrap();
        }
    }

    #[tokio::test]
    async fn authenticate_answers_the_first_challenge_and_ends_an_error_with_an_empty_line() {
        let (mut client, mut server) = pair();
        let srv = tokio::spawn(async move {
            assert_eq!(read_line(&mut server).await, "A1 AUTHENTICATE XOAUTH2\r\n");
            server.write_all(b"+ \r\n").await.unwrap();
            assert_eq!(read_line(&mut server).await, "dG9rZW4=\r\n");
            server.write_all(b"+ eyJzdGF0dXMiOiI0MDEifQ==\r\n").await.unwrap();
            assert_eq!(read_line(&mut server).await, "\r\n");
            server
                .write_all(b"A1 NO [AUTHENTICATIONFAILED] invalid\r\n")
                .await
                .unwrap();
            assert_eq!(read_line(&mut server).await, "A2 AUTHENTICATE XOAUTH2\r\n");
            server.write_all(b"+\r\n").await.unwrap();
            assert_eq!(read_line(&mut server).await, "dG9rZW4=\r\n");
            server
                .write_all(b"* CAPABILITY IMAP4rev1\r\nA2 OK welcome\r\n")
                .await
                .unwrap();
            server
        });
        assert_eq!(
            client.authenticate("XOAUTH2", b"token").await.err(),
            Some(Fault::No)
        );
        client.authenticate("XOAUTH2", b"token").await.unwrap();
        drop(srv.await.unwrap());
    }

    #[tokio::test]
    async fn bytes_left_after_starttls_refuse_the_upgrade() {
        let (mut client, mut server) = pair();
        let srv = tokio::spawn(async move {
            assert_eq!(read_line(&mut server).await, "A1 STARTTLS\r\n");
            // An attacker in the middle appends a response meant to be read after the upgrade.
            server
                .write_all(b"A1 OK begin TLS\r\n* OK injected\r\n")
                .await
                .unwrap();
            server
        });
        client.run(&Command::new("STARTTLS")).await.unwrap();
        let _server = srv.await.unwrap();
        // Both lines came in one write, so one read: the injected one is still buffered.
        assert_eq!(client.into_inner().err(), Some(Fault::Protocol));
    }

    #[tokio::test]
    async fn greeting_bye_and_closed_connections_fail() {
        let (mut client, mut server) = pair();
        server.write_all(b"* BYE too many connections\r\n").await.unwrap();
        assert_eq!(client.greeting().await.err(), Some(Fault::Protocol));
        let (mut client, server) = pair();
        drop(server);
        assert_eq!(client.greeting().await.err(), Some(Fault::Closed));
        let (mut client, mut server) = pair();
        server.write_all(b"* PREAUTH ready\r\n").await.unwrap();
        client.greeting().await.unwrap();
    }

    #[tokio::test]
    async fn untagged_responses_are_gathered_and_unknown_ones_skipped_by_parse() {
        let (mut client, mut server) = pair();
        let srv = tokio::spawn(async move {
            let _ = read_line(&mut server).await;
            server
                .write_all(
                    b"* LIST (\\HasNoChildren \\Drafts) \"/\" \"Drafts\"\r\n* NONSENSE here\r\n\
                      * LIST (\\NoSelect) \"/\" {4}\r\nWork\r\nA1 OK LIST done\r\n",
                )
                .await
                .unwrap();
            server
        });
        let frames = client
            .run(&Command::new("LIST").string("").string("*"))
            .await
            .unwrap();
        assert_eq!(frames.len(), 3);
        let names: Vec<String> = frames
            .iter()
            .filter_map(|f| match f.parse() {
                Some(Response::MailboxData(imap_proto::MailboxDatum::List(l))) => Some(l.name.into_owned()),
                _ => None,
            })
            .collect();
        assert_eq!(names, vec!["Drafts", "Work"]);
        drop(srv.await.unwrap());
    }
}
