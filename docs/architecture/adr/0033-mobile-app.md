# ADR-0033: The phone app

Status: Accepted, amended by ADR-0068, ADR-0128 and ADR-0129 · Date: 2026-12-10

## Context
The specification asks for an Expo app for iOS and Android. It must give access to:
- typing and voice, notifications, task follow-up and approvals;
- files, memory and the main settings;
- a manual browser where feasible.

The app connects straight to a self-hosted instance by URL or QR code, with no official account.
Pairing uses a one-time challenge over TLS and checks the instance. A phone can hold several
instances. Mobile tokens are short, with rotating refresh tokens kept in secure storage. A moved
instance may be followed only after a signed check, never silently. An optional official account
may later help find one's instances.

The server side already exists:
- pairing codes, the signed discovery document, `/auth/pair` and `/auth/refresh` (B-013);
- the TypeScript SDK (SDK-001);
- runs streamed over SSE, approvals, the inbox (T-003), tasks, files, memory and voice (ADR-0031).

## Decision

### Shape
`apps/mobile` is an Expo app with `expo-router`:
- five tabs: Assistant, Inbox, Tasks, Files, More;
- two pages reached from More: Memory and Settings;
- a Connect flow for pairing.

It uses the generated SDK (`openapi-fetch`) with a fetch that adds the phone's token. Texts come
from `packages/i18n/messages/mobile/*.json`, in the same languages as the web, with
`use-intl`. The language follows the person's setting on the instance, else the phone's.

The logic is plain TypeScript with no React Native imports, and is unit-tested with Vitest. It
lives in `packages/client`, which the browser extension shares (ADR-0034):
- parsing links, checking discovery and redeeming codes (`pairing.ts`);
- the token life cycle (`session.ts`);
- the SSE reader and the run reducer (`sse.ts`, `run.ts`);
- the instance list (`instances.ts`).

### Pairing and trust
- **The link.** `bragnan://pair?url=…&code=…&fp=…` comes from the web's pairing dialog, as a QR code
  or pasted. A person can also type the address and the code.
- **Before any code is sent.** The app fetches `/.well-known/bragnan` and checks its Ed25519
  signature. When the link carries a fingerprint, the key must match it. When the address was typed,
  or when a link from outside opened the app, the app shows the address or the fingerprint and waits for
  the person to confirm: anybody can make a link, and it would tie the phone to a server of theirs.
- **The pairing answer.** It must carry the same fingerprint and instance id, or the app drops it.
- **Crypto.** Hermes has no WebCrypto Ed25519 or SHA-256, so `@noble/curves` and `@noble/hashes`
  are passed to the SDK's `verifyDiscovery` and `fingerprintOf`. Browsers keep WebCrypto.
- **HTTPS.** Release builds refuse `http://`; development builds accept it for test networks.
- **Once per launch,** the app checks the instance it uses:
  - The same key at a new address: the app offers the move. It only switches when the person
    accepts.
  - A key that does not match: the app marks the server untrusted and sends it nothing.
  - No answer: nothing changes.

### Tokens
The phone stores instances and tokens with `expo-secure-store` (`WHEN_UNLOCKED_THIS_DEVICE_ONLY`:
no backup, no other device).
- **Refresh.** The access token is refreshed a minute before it expires. Refreshes happen one at a
  time. The new pair is saved before it is used.
- **Rejection.** A 401 triggers one refresh and one retry. A refused refresh (401/403) deletes the
  tokens on the phone and asks the person to pair again.
- **Server side.** A replayed refresh token already signs the device out (B-013).

### Notifications
Phones receive notifications through Expo's push service, which sends them on to APNs and FCM.
- **Opt-in.** The operator turns it on with `BRAGNAN_MOBILE_PUSH=expo`. An Expo access token can be
  added.
- **Tokens.** `mobile_push_tokens` ties each token to the phone's session (`ON DELETE CASCADE`,
  one per session, one row per token).
- **Registration.** `app_mobile_push_register` is `SECURITY DEFINER`. It only accepts a live
  `mobile` session of the calling person. Delivery only counts tokens whose session is still live.
- **No content.** A push carries a generic line in the person's language, the instance id and the
  notification id. Title, body and subject stay on the instance: the phone fetches them with its
  own token when the person opens the app. Apple, Google and Expo learn that the person got a
  notification, and nothing about it.
- **Channel.** Phones are part of the Push channel. They follow its settings, quiet hours, digests
  and retry policy, on the same delivery table as Web Push. A token Expo reports gone is deleted.
- **Build.** A build without an EAS project id cannot get a push token. Settings then says so.

### Voice
The app follows the person's voice setting (ADR-0031):
- **System.** The phone's speech recognition dictates (ADR-0128), and `expo-speech` reads answers aloud.
- **Local or provider.** The app records with `expo-audio` (AAC in MP4), sends the recording to
  `/voice/transcribe`, then deletes it. It plays the audio from `/voice/speak`.

### Files
Uploads stream the picked file to `/files/upload`. Opening a file downloads it to the app's cache
with the bearer token, then hands it to the system share sheet. Files are never stored outside the
cache.

## Not in this decision
- **The optional official account** that finds a person's instances is D-005 (cloud contracts).
  Direct pairing never depends on it.
- **The manual browser.** The live view and takeover of the assistant's browser (ADR-0029) stay in
  the web app. That page works on a phone's browser. A native view would need its own input
  handling and is left for later.
- **Invitations.** They are accepted on the web, where the account is created. The new member then
  pairs a phone like anyone else.
- **Offline storage.** The app shows what the instance returns and caches nothing on disk except
  tokens. A local SQLite store can come later if offline reading proves useful.
- **Official builds.** Decided since, in ADR-0129.

## Consequences
- The phone app needs no server-side relay. Its push channel is the only third party, and only
  when the operator enables it.
- The SDK's pairing checks now take an injectable crypto implementation. Web and phone share the
  same verification code.
- CI covers the app's typecheck and unit tests through the pnpm workspace. A store build needs EAS
  and stays manual.
