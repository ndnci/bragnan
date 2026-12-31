# ADR-0021: Email — IMAP and SMTP accounts, approved sends, authenticated commands by email

Status: Accepted · Date: 2026-12-09

## Context
People want their assistant to search, read and answer their email, and to send it requests by
email. The specification asks for IMAP/SMTP, Gmail and Outlook through their official OAuth,
reading, search, drafts and sending with authorization, and inbound commands that are
authenticated: the `From` line alone must not be trusted. Mail is untrusted content, and a sent
message cannot be taken back.

## Decision

### Accounts
- A person adds up to 10 accounts (`mail_accounts`, row-level security: their own only): address,
  IMAP and SMTP servers (host, port, `tls`, `starttls` or `none`), user name and password or app
  password. The password is sealed with the vault envelope (purpose `mail.password`, rotated with
  the other sealed tables) and never returned.
- Both servers are checked before an account is saved, and again before a new password replaces
  the old one. A failure names the server (`imap` or `smtp`) and a stable code: `auth_failed`,
  `unreachable`, `tls`, `not_allowed`, `tls_required`, `protocol`. Checks are rate limited per
  person like sign-in attempts.
- Gmail and Outlook sign-in through OAuth (XOAUTH2) uses the OAuth connection manager (C-005,
  ADR-0024) when the administrator registered an app there; otherwise those accounts use an app
  password where the provider offers one.

### Network
- Servers are resolved through the egress guard (`crates/net`) and the connection goes to the
  checked address, so there is no second lookup. TLS is verified with the platform's trust store
  for the host name typed.
- Public servers must use TLS or STARTTLS. A server on a private network is refused unless the
  administrator lists its `host:port` in `BRAGNAN_MAIL_PRIVATE_HOSTS`; only those may also run
  without TLS. Cloud metadata addresses are always refused.
- Every operation has a 30 s timeout; a message over 25 MB is not fetched.

### IMAP client
- Bragnan speaks IMAP through its own small client (`crates/mail/src/imap/wire.rs`, on tokio and
  the crate's rustls), not a client library: every Rust IMAP client (`async-imap`, `imap`,
  `imap-codec`, `imap-next`) depends on `chrono`, which is unmaintained (RUSTSEC-2026-0543).
  Responses are parsed with `imap-proto` (MIT or Apache-2.0), which does not.
- It knows only the commands Bragnan sends: LOGIN, AUTHENTICATE XOAUTH2, STARTTLS, LIST, CREATE,
  EXAMINE, SELECT, UID SEARCH, UID FETCH, UID STORE, APPEND and LOGOUT.
- Values are written as quoted strings when they are short 7-bit text and as synchronizing
  literals otherwise (8-bit text, a message given to APPEND), after the server's go-ahead.
  CR, LF and NUL in a value make the command invalid: it is refused before anything is written,
  so no value can end a command and start another one.
- Responses are framed by lines and literals. One command reads at most the largest message plus
  1 MB, and at most 100,000 untagged responses; beyond that the connection is dropped. Bytes the
  server sent after its STARTTLS answer, before the TLS handshake, end the connection rather than
  being read as if they came over TLS.

### Agent tools
| Tool | Effect | Risk | Notes |
|---|---|---|---|
| `mail_search` | read | low | sender, subject, words, age, unread; newest first, at most 50 |
| `mail_read` | read | low | text (20,000 characters at most), header fields, attachment names |
| `mail_draft` | external | low | appended to the drafts folder with `\Draft`; nothing is sent |
| `mail_send` | external | critical | the person approves every message, seeing recipients and text |
| `mail_tidy` | external | low, sensitive when emails move | archive, trash, another folder, read, unread ([ADR-0281](0281-emails-are-sorted-never-deleted.md)) |

- Reading uses `BODY.PEEK` and `EXAMINE`: nothing is marked read by the agent.
- Message content reaches the model framed as data, not instructions.
- Idempotency: a draft carries an `X-Bragnan-Key` header with the call's idempotency key; after a
  crash the drafts folder is searched for it. A sent message has a Message-ID derived from the
  key; after a crash the sent folder is searched for it. Not found means unknown: the call is
  reported as uncertain and never sent again automatically (ADR-0009).

### Commands by email
- Off by default. To turn them on, a person lists up to 10 allowed sender addresses and names the
  server whose `Authentication-Results` they trust (its authserv-id, RFC 8601).
- Every two minutes the worker reads unread messages of the last 3 days. A message is accepted
  only when its sender is listed **and** the topmost `Authentication-Results` field written by
  the trusted server reports `dmarc=pass` for the `From` domain or a `dkim=pass` aligned with it.
  Fields added by anyone else, lower in the message, are ignored.
- Each message is recorded once by account and Message-ID (accepted or refused, with the reason)
  and marked read, so a replayed or duplicated message is never acted on twice. Records are kept
  90 days and shown in Settings → Email.
- An accepted message starts a run like a message typed by the person (subject and text, 4,000
  characters at most), marked as coming by email. It has the person's permissions, no more: what
  needs approval still waits for them.

## Consequences
- Email works with any standards-compliant provider; Gmail and Outlook can also sign in with
  OAuth (ADR-0024) without changing the tools.
- Commands depend on the receiving server's authentication results. A provider that writes none
  cannot be used for commands; the refusal reason says so.
- Attachments are listed, not downloaded, and the agent cannot attach files yet.
- Polling (not IMAP IDLE) keeps one short connection per account every two minutes.
- Tests run against GreenMail, a real IMAP and SMTP server, in the development stack and in CI.
