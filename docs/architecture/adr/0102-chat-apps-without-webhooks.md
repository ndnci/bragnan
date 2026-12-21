# ADR-0102: Chat apps that send nothing to a webhook

Status: Accepted · Date: 2026-12-21 · Extends [ADR-0101](0101-chat-app-registry.md)

## Context
ADR-0101 made one registry of chat apps, and Telegram and WhatsApp its first two. The next six are
Discord, Slack, Mattermost, Rocket.Chat, Zulip and Matrix. Their official documentation (read on
2026-12-21) shows that most of them cannot, or should not, call a webhook of this instance for the
messages written to a bot:

- **Discord** delivers direct messages to a bot only over its Gateway, a WebSocket the bot opens.
- **Slack** offers HTTP events or Socket Mode, a WebSocket the app opens; Socket Mode needs no
  public address and no signature check.
- **Mattermost**'s outgoing webhooks only work in public channels; direct messages come over its
  WebSocket. The calls its buttons make are not signed.
- **Rocket.Chat** advises its Realtime API (DDP over a WebSocket) for events and its REST API for
  actions. Its buttons are delivered to an app installed in Rocket.Chat, not to an outside service.
- **Zulip** has a real-time events API: a queue the bot registers, then long polling.
- **Matrix** has `/sync`, long polling. Reading encrypted rooms needs the encryption libraries and
  keys kept by the bot.

Many instances are not reachable from the internet; Telegram already works there by polling.

## Decision
- **No webhook for these six.** Each one implements `ChatChannel::poll` (ADR-0101): the worker calls
  it in a loop, under the app's advisory lock, as for Telegram. Zulip and Matrix poll over HTTP
  (cursor: the queue and the last event, or `next_batch`). Discord, Slack, Mattermost and Rocket.Chat
  keep their WebSocket inside the client between calls; `poll` waits up to 25 seconds for messages
  and opens a new connection when the last one closed. The worker is unchanged.
- **WebSockets go through the egress guard** (`bragnan_net::ws`): the address is resolved and
  checked like any other, the connection is made to the checked addresses only, TLS is the same as
  reqwest's (rustls with aws-lc-rs and the system's certificates), messages are bounded to 1 MiB.
  `tokio-tungstenite` only does the WebSocket handshake and framing on that stream.
- **Self-hosted servers** (Mattermost, Rocket.Chat, Zulip, Matrix) are configured by the
  administrator: `https://` addresses, which may be on a private network; cloud metadata addresses
  stay refused. Discord and Slack are public HTTPS only.
- **Each app's own marks.** The answer's words and their parts (`format::Rich`) are written as
  Markdown for Discord, Mattermost and Zulip (whatever is not a mark is escaped), Slack's `mrkdwn`
  (`&`, `<`, `>` escaped), Rocket.Chat's marks, and HTML for Matrix (everything escaped). Each is cut
  to the app's limit after its marks are added. Discord messages carry
  `allowed_mentions: {parse: []}`.
- **Buttons** are used where they arrive over the same connection: Discord's message components
  (acknowledged at once with a deferred update, the message changed when decided) and Slack's
  blocks (`block_actions` envelopes). Elsewhere, `About::buttons` is false and
  `bragnan_channels::ask` numbers the answers under the question, keeping what each number means in
  `chat_choices` (one row per chat: the last question, for a day, removed once answered). A reply of
  only one of these numbers is a press of that button for the agent.
- **Discord's identify limit.** Discord resets a token that identifies 1,000 times in a day: the
  Gateway session is resumed after a lost connection, and a new identification waits at least a
  minute after the last one.
- **Matrix without encryption.** The assistant joins the rooms it is invited to, reads only rooms of
  two people, and answers an encrypted message (`Kind::Encrypted`) by saying it cannot read it. Its
  messages are `m.text`, so that the person is notified; a decided question is edited
  (`m.replace`).
- **Not confirmed yet.** None of the six was tried with a real account: each one's `About` says so,
  and the screen shows it.

## Consequences
- These apps work on an instance nobody can reach from the internet, and their calls need no
  secret of ours to check.
- A worker keeps one connection per app open; another worker takes over (advisory lock) when it
  stops.
- Numbered answers are a little slower than a button; only the last question of a chat can be
  answered by a number.
- Matrix rooms that a homeserver encrypts by default cannot be used until the assistant gets
  encryption keys of its own (a later decision).
- Rocket.Chat's realtime stream of the bot's own messages (`__my_messages__`) is used by its own
  SDK but not described on its own page; the parsing of its events is tested on their documented
  message object.
