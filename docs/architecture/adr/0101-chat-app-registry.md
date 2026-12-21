# ADR-0101: A registry of chat apps

Status: Accepted · Date: 2026-12-21 · Completes [ADR-0022](0022-chat-apps.md)

## Context
ADR-0022 brought Telegram and WhatsApp. Each one was written into about fifteen places: an enum and
its `match`es in the links, the agent, notifications, the API, the worker and the settings check, a
`CHECK (channel IN ('telegram', 'whatsapp'))` in two tables, one webhook route each, and a screen with a
branch per app. The agent's own words in chats were English only. Many more chat apps are coming
(about twenty-five), and a new one must not mean touching all of that again.

## Decision
- **What a chat app is** is one static `About` in its module (`crates/channels`): its name, its own title,
  whether people talk to their assistant there or only get notifications, whether it was tried with a
  real account (`confirmed`), the setting of the instance that configures it, the field a refusal of the
  service is about, what a person sends to link and to unlink, the reply window of the service
  (WhatsApp's 24 hours), whether several notifications go as one message, and how its client is built
  from the configuration. `channel::ALL` lists them in the order they are shown; `Channel` is a handle on
  one of them.
- **What a configured chat app does** goes through one trait, `ChatChannel`: send (returning a reference
  to change the message later), check a webhook call and read what it carries, ask the service whether
  the configuration works, its address and a link that opens the chat with the code. What not every app
  has has a default: pictures, changing a message once answered, acknowledging a pressed button,
  "typing…", a template outside the reply window, one thread per subject, polling and registering the
  webhook. `Clients` is the list of the configured ones.
- **One webhook route for every app**: `GET` and `POST /api/v1/channels/{channel}/webhook`. Each app checks
  its own secret or signature and answers a subscription check itself; an app that is not set up is
  not found. The addresses of Telegram and WhatsApp stay what they were.
- **The worker** registers the webhook of each app that has one, and polls the others one worker at a
  time, with an advisory lock per app (a fixed hash of its name).
- **The database no longer lists the apps**: a chat app's name is a short word (`^[a-z][a-z_]{1,29}$`),
  and the server only makes a link code for an app of the registry that is set up and that people talk
  to. A subject's thread is text, as most apps name theirs that way.
- **The assistant's own words in chats** (not linked, linked, the approval buttons, done, stopped…) are in
  the server's catalogs in the 22 languages: the person's language once linked, before that the one the
  chat app gives (Telegram's `language_code`), else English. The stop word in them is the app's own.
- **One screen**: My Bragnan → Chats lists the apps of `GET /api/v1/chats/channels` that are set up, with
  their logo, the steps to link, the reply window and the stop word of each, and "Not confirmed yet" with
  its reason for an app never tried with a real account. To those who set up chat apps it names the ones
  the server could add.
- **One stand-in for the tests**: `bragnan_channels::testing` (feature `testing`) answers like the APIs of
  every app and records each call, for the tests of every crate.

### Adding a chat app
A module in `crates/channels` with its `About` and its `ChatChannel`, a line in `channel::ALL`, its
configuration in `bragnan_core::config` and its setting in `bragnan_settings::catalog` (with
`instance_option_capability` in SQL, `connections`), its logo in `apps/web/src/lib/chatApps.ts`, its
answers in the stand-in, and its section in `docs/operations/chat-apps.md`. `confirmed` stays `false`
until someone tried it with a real account.

## Consequences
- A new chat app touches its own module and a handful of lists, not the agent, notifications, the API
  or the worker.
- `GET /api/v1/chats` returns the links only; what each app is moved to `GET /api/v1/chats/channels`.
- The texts of the assistant in chats are translated like every other text of the server.
- A chat app that cannot be tried with a real account is shipped saying so, on its screen and in the
  documentation.
