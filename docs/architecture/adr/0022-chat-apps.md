# ADR-0022: Chat apps — Telegram and WhatsApp

Status: Accepted · Date: 2026-12-09

Completed by [ADR-0101](0101-chat-app-registry.md): every chat app is a module of a registry, with one
webhook route, its own words and the assistant's texts in 22 languages.

## Context
People want to talk to their assistant from the messaging app they already use, answer its
approval requests there, and receive notifications there. The specification asks for a Telegram
bot and, as an opt-in, the WhatsApp Business Cloud API. A chat app is a new entry point: anyone
can write to a bot, and messages arrive through a third party, so the person behind a chat must
be proven before anything is done on their behalf.

## Decision

### One bot, one number, per instance
- The administrator configures one Telegram bot (`BRAGNAN_TELEGRAM_BOT_TOKEN`) and/or one WhatsApp
  Business number (`BRAGNAN_WHATSAPP_*`). Without them the feature is off and its screens say so.
- Tokens and secrets come from the environment or `_FILE` secrets, never from the database, and
  never appear in logs or error messages. The Bot API token is part of Telegram's URL path, so
  request errors are reported without their URL.
- API base URLs can be changed for tests. Outside production, `http` is accepted on loopback only;
  in production they must be `https`. Calls go through the egress guard.

### Linking a chat
- In Your account → Chats a person asks for a link code: 8 characters from an alphabet without
  look-alikes, valid 15 minutes, once. Only its SHA-256 is stored, and a new code replaces the
  previous one. Codes are rate limited per person.
- The person sends the code from the chat (`/start CODE` through a `t.me` link, or `link CODE` on
  WhatsApp through a `wa.me` link). The chat is then linked to that person (`chat_links`,
  row-level security: their own only). A chat belongs to one person; one person has at most one
  chat per app. Linking and unlinking are audited.
- `/unlink` unlinks from the chat (it was `/stop` before ADR-0183); the person can also unlink in the app.
- A chat that is not linked only ever receives instructions. Only private Telegram chats are
  handled; groups are ignored.

### Talking to the assistant
- A text message from a linked chat starts a run exactly like a message typed in the app, with the
  person's permissions and budgets. Its answer is sent back to the chat by the worker
  (`chat_runs`, claimed before sending so it is never sent twice). Photos, voice notes and files
  get a reply pointing to the app.
- Replies are plain text: no Markdown or HTML is interpreted, link previews are off, and long
  answers are cut at 4,000 characters.
- When a run started from a chat waits for approval, the request is sent to that chat with Allow
  and Deny buttons (`chat_prompts`, once per approval). A button decides the approval once, in the
  chat owner's scope: an approval belonging to someone else is not found. The message then loses
  its buttons and says what was decided. Each link has "Answer approval requests here", on by
  default; when off, requests only point to the app. Critical actions are approved the same way as
  in the app, once at a time; "always" rules are only set in the app.

### Receiving updates
- **Telegram:** by default the worker asks for updates (long polling), which also works behind NAT;
  one worker polls at a time (advisory lock). With `BRAGNAN_TELEGRAM_WEBHOOK_SECRET` set, the
  worker registers `BRAGNAN_PUBLIC_URL/api/v1/channels/telegram/webhook` and Telegram must send
  that secret in `X-Telegram-Bot-Api-Secret-Token` (compared in constant time).
- **WhatsApp:** by webhook only, at `/api/v1/channels/whatsapp/webhook`. Meta's verification uses
  `BRAGNAN_WHATSAPP_VERIFY_TOKEN`; every notification must carry a valid `X-Hub-Signature-256`
  (HMAC-SHA256 of the body with the app secret). Messages for another phone number ID are ignored.
- Every update is recorded once by app and update ID (`chat_updates`, kept 7 days), so retried
  webhooks and repeated polls are handled once.

### Notifications
- Linked chats are a notification channel, `chat`, next to email and push (ADR-0013): one switch
  and one column per kind in Your account → Notifications, quiet hours and grouping apply, at most
  30 an hour per person.
- WhatsApp only accepts free-form messages within 24 hours of the person's last message. Outside
  that window a notification uses the approved template named in `BRAGNAN_WHATSAPP_TEMPLATE`
  (title only), or is skipped when there is none. Answers and approval requests are never sent
  outside the window.

## Consequences
- Each instance needs its own bot and, for WhatsApp, a Meta business account, an app and an
  approved template: this is setup for the administrator, described in
  `docs/operations/chat-apps.md`.
- Anyone who controls a linked chat (an unlocked phone, a stolen Telegram session) can talk to the
  assistant as the person, within their permissions. Approvals from the chat can be turned off.
- Text only for now: attachments and voice arrive with later work on the composer and voice
  (VO-001).
- Tests run against local stand-ins of both APIs (`crates/agent/tests/chat.rs`,
  `crates/api/tests/chats.rs`, `crates/notify/tests/channels.rs`, and a fake Bot API in the E2E
  run).
