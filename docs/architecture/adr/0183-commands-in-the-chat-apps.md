# ADR-0183: Commands in the chat apps

- Status: accepted
- Date: 2026-12-25
- Amends: ADR-0022 (chat apps), ADR-0101 (every chat app)

## Context

Telegram and a few other apps show the commands of a bot beside the message box. Bragnan never gave them any list, and only
understood two commands: `/start CODE` to link a chat, and `/stop`, which unlinked it. Someone who wrote `/stop` to interrupt
an answer lost their link. Everything else had to be asked in a sentence, which costs a call to a model even to read the
tasks of the day.

## Decision

- **One list of commands for every app** (`crates/agent/src/chat_commands.rs`): `new`, `stop`, `status`, `retry`, `tasks`,
  `agenda`, `inbox`, `model`, `automations`, `usage`, `app`, `help`, `unlink`. Each has an emoji and one line of explanation in
  the 22 languages. The names are the same in every language, since the apps only take small Latin letters.
- **No model answers them.** They read the database with the rights of the person, in the same transaction as the app would
  use, so they are immediate and free. What can be changed from there is what is undone in one press: a task ticked, the model
  kept for the next messages, a new conversation.
- **The menu is given by Bragnan where the app takes one from a bot**: Telegram, in each language, Discord, in the languages it
  has and only in direct messages, Messenger, and WhatsApp, which has one language and refuses emojis. It is given once each
  time the worker starts, with three more tries at most (ADR-0127). In the other apps `help` writes the list.
- **A command is read with `/`, with `!`, or alone.** Several apps (Slack, Mattermost, Matrix…) keep the slash for themselves, so
  the name alone is enough when it is the whole message. With words after it, the sign is needed: “model gpt” is a sentence
  for the assistant. `/something` that is no command is said to be unknown and is not sent to a model.
- **`/stop` stops what is being done, and `/unlink` unlinks.** That is what `stop` means in every other assistant, and an
  interrupted answer must not cost the link. By text message, Twilio answers a bare STOP or HELP itself, so the commands are
  written with their slash there.
- **A chat that is not linked learns nothing from a command**: it gets the same instructions as for any other message.

## Consequences

- People who used `/stop` to unlink now read how to do it.
- No menu has been tried with a real account yet: all four follow the documentation of their app and are tested against a
  stand-in. An app that refuses its menu loses nothing else, and the reason is in the log of the worker.
- A new command is one line in the list and its texts: the menus, `help` and the tests take it from there.
