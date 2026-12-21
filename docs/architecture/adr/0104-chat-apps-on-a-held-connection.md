# ADR-0104: Signal, IRC and XMPP

Status: Accepted · Date: 2026-12-21 · Extends [ADR-0101](0101-chat-app-registry.md)

## Context
After the apps of ADR-0102 and ADR-0103 come Signal, IRC and XMPP. Their official documentation
(read on 2026-12-21: signal-cli's manual pages and source, the IRC specifications of
modern.ircdocs.horse and IRCv3, RFC 6120, RFC 6121 and the XEPs) shows that none of them calls a
webhook:

- **Signal** has no API for bots. signal-cli (GPLv3, an official image `ghcr.io/asamk/signal-cli`)
  speaks as a Signal account: a number registered for it, or a phone it is linked to as a device.
  Its daemon has a JSON-RPC API (`POST /api/v1/rpc`) and a stream of server-sent events
  (`GET /api/v1/events`, the last 1,000 kept, resumed with `Last-Event-ID`), **without
  authentication**. Signal refuses signal-cli releases older than a few months. Its terms forbid
  bulk and automated messaging; whether an assistant answering its own people falls under them is
  not stated.
- **IRC** is a line protocol over TLS. The bot signs in to its services account with SASL. A
  nickname proves nothing: anyone may take one. IRCv3's `account-tag` has the server put the
  sender's account on each message; WHOIS (`330`) answers it later, racily. A network lets a
  nickname in once. Libera.Chat's policy asks bots that use language models to mark what they
  write, say so to each person, give a way to reach who runs them, and never join channels by
  themselves.
- **XMPP** is an XML stream over TLS (STARTTLS or direct TLS), with SASL (SCRAM mandatory to
  implement). The server stamps the sender of each stanza, and delivers to a resource only once it
  said it is available. Message styling (XEP-0393) and chat states (XEP-0085) are plain stanzas.

None of these apps can be tried here with a real account.

## Decision
1. **Signal** is an optional part of the server (`install.sh component add signal`, the `signal`
   profile): the project's image, pinned, on the internal network only, its keys in a volume. The
   worker reads the event stream (`poll`, the last event id as the cursor) and sends with
   JSON-RPC. The daemon runs without an account given, so each call names it
   (`BRAGNAN_SIGNAL_ACCOUNT`). An administrator links it to a phone in the app (**Link a phone**:
   `startLink`, a QR code, `finishLink`), written in the audit log. People are known by their
   Signal account id (ACI), which survives a change of number. Only one-to-one data messages are
   read; styles are ranges in UTF-16 units.
2. **IRC** and **XMPP** are clients the worker keeps connected, through the egress guard
   (`bragnan_net::tcp`: checked address, then TLS verified against the system's authorities; plain
   TCP only to a local test server). XMPP certificates are checked for the account's domain.
3. **A held connection.** A network lets the bot in once, so only the worker that reads an app's
   chats (it holds the poll lock) writes to them. `ChatChannel::held` marks such apps and
   `holding` says whether this process holds the connection. Elsewhere, `Clients` leaves the
   message in `chat_sends`; the holding worker sends it after each poll, which waits two seconds at
   most. A message a day old is dropped. Such apps change no message once sent.
4. **IRC identity**: `sasl` and `account-tag` are required of the network; a chat is the sender's
   account, never a nickname. A message without an account gets a request to sign in, once an hour
   at most, and nothing else. An answer goes to the nickname that last wrote from the account
   within ten minutes, otherwise to one WHOIS shows signed in to it, or nowhere. Every message
   starts with `[AI]`, the real name says it is an AI assistant and names who runs it
   (`BRAGNAN_IRC_CONTACT`, required), bot mode is set where the network has one, invitations are
   ignored. Lines are cut to 512 bytes and paced after a short burst; an answer stops at 40 lines.
5. **XMPP sign-in**: SCRAM-SHA-256, else SCRAM-SHA-1 (the server's final message is verified);
   PLAIN only inside TLS. The SRV records are not read: the server is the account's domain unless
   the administrator gives another. DTDs end the stream; stanzas are bounded at 256 KiB. Every
   request (`iq`) is answered; subscription requests are accepted. A chat is the sender's bare
   address.
6. None of the three has buttons everyone shows: answers are numbered (ADR-0102).

## Consequences
- 17 chat apps. Signal adds a JVM service of about 300 MB, for x86_64 only, which must follow
  Bragnan's releases to keep working.
- Anyone who reaches the Signal service controls its account: it is never published, and the
  threat model says so.
- An IRC network that does not tag accounts cannot be used. A person must be signed in to their
  account to talk to the assistant there.
- XMPP servers whose SRV records point elsewhere need their address in the setting.
- Signal, IRC and XMPP carry `confirmed: false` until tried with real accounts.
