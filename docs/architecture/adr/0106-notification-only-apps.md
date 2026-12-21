# ADR-0106: Apps that only receive notifications: ntfy, Gotify, Pushover and signed webhooks

Status: Accepted · Date: 2026-12-21 · Extends [ADR-0101](0101-chat-app-registry.md)

## Context
Many people already read their alerts in a notification app, and some want them in their own
tools. Unlike the chat apps of ADR-0102 to ADR-0105, nobody writes to the assistant there: there is
no chat to send a link code from. Their official documentation, read on 2026-12-21, gives:

- **ntfy** (v2.38): publishing is a `POST` of JSON to the server's root, with `topic` (1 to 64 of
  `[-_A-Za-z0-9]`), `message` (4,096 bytes, longer becomes an attachment), `title` (1 KB) and
  `markdown`. On a public server "the topic is essentially a password". An access token (`tk_`, 32
  characters) gives the whole account. Without one, ntfy.sh limits each address (60 requests at
  once, one every 5 seconds, 250 messages a day). `/v1/health` needs no sign-in; nothing tells
  whether a topic may be written to without writing to it.
- **Gotify** (v3.2): `POST /message` with an application token (`X-Gotify-Key`), `message`,
  `title`, and `extras` for Markdown. "Only the user who created the application can see its
  messages." An application token may do nothing but send, so it cannot be checked without
  sending. `/health` needs no sign-in.
- **Pushover**: `POST /1/messages.json` with the application's token (30 letters and digits), the
  user or group key (the same shape), `message` (1,024 characters), `title` (250), `device`.
  `POST /1/users/validate.json` checks a key and its devices without sending; refusals name the
  invalid parameter (`"token": "invalid"`). The monthly allowance belongs to the account owning the
  application; a 4xx must never be sent again, or the address is blocked for a while.
- **Standard Webhooks** (specification changed 2026-11-18): `webhook-id`, `webhook-timestamp` and
  `webhook-signature` headers, the signature `v1,` and base64 of HMAC-SHA256 over
  `id.timestamp.body` with a `whsec_` secret of 24 to 64 bytes, unique per address; 2xx is a
  delivery, `410` means stop, `429`, `502` and `504` mean later; redirects are not followed; 15 to
  30 seconds of timeout. Its reference libraries refuse timestamps more than five minutes away.

## Decision
1. **They are chat apps of the registry, one-way** (`About::two_way` false): the same settings,
   the same notification path, the same list in My Bragnan → Chats. They have no link code, no stop
   word, no buttons, no webhook of this instance; approvals are refused there (nobody can answer)
   and nothing is said when one is removed.
2. **Each person gives their destination**, through `POST /api/v1/chats/destinations`: an ntfy
   topic (or its address on the instance's server), a Gotify application token, a Pushover key with
   devices, a webhook address. `ChatChannel::destination` checks it (Pushover asks
   `users/validate.json`; the webhook address goes through the egress guard) and says what is kept
   and what the person sees of it (`ntfy.sh/ab…`, `…0001 · phone`, the webhook's host). One per
   person and app; a new one replaces the old.
3. **Destinations are sealed** like secrets (ADR-0004): `chat_links` gains `key_version`,
   `wrapped_dek` and `ciphertext`, sealed with the link's id and the purpose `chat.destination`,
   rewrapped with the master key like every other table. The link's `external_id` is only `d:` and
   its id, so that nobody can learn whether someone else uses a destination. Notifications open the
   destination just before sending.
4. **Signed webhooks follow Standard Webhooks**: a `whsec_` secret of 32 random bytes, made by
   Bragnan and shown once, sealed with the address; a JSON body
   `{type: "bragnan.notification", timestamp, data: {title, text, markdown}}`; every call through the
   egress guard, public HTTPS only unless the administrator allows private networks (a home
   automation server), cloud metadata always refused; no redirects; 20 seconds.
5. **Administrators turn each on**: ntfy (server address, optional token), Gotify (server address,
   which may be private), Pushover (application token), signed webhooks (on, and private networks
   or not, a setting that asks for the password again).
6. **Errors**: refusals of the service are not retried; unavailability and rate limits are, as for
   every chat app. Pushover never resends a 4xx.

## Consequences
- Four more ways to receive notifications, about 25 in all. ntfy, Gotify and Pushover are marked
  **Not confirmed yet**; signed webhooks pass the reference test of the specification.
- On ntfy.sh without a token, everyone of an instance shares its address's daily limit; the guide
  says so and suggests a token.
- Gotify and ntfy destinations cannot be checked without sending: *Send a test* in Notifications
  does it.
- A person can make the instance call an address of theirs; allowing private networks lets them
  reach the instance's own network, which the setting says.
