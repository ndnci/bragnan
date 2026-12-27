# ADR-0186: Groups and topics in the chat apps

- Status: accepted
- Date: 2026-12-26
- Amends: ADR-0022 (chat apps), ADR-0068 (subjects), ADR-0101 (every chat app)

## Context

A linked chat was one conversation. Someone who talks of their work, their house and a trip in the same chat mixes them, and
`/new` loses the thread of one to start another. People solve it in other assistants with a private group that has topics: one
conversation in each. Bragnan ignored every group, on purpose: a message there may come from anybody.

## Decision

- **A place is a conversation.** The private chat outside of any topic stays what it was. A topic of it, a group, and a topic of a
  group are *places* (`chat_places`), each with its own thread of requests, its `/new`, its `/stop` and its `/retry`. The assistant,
  its memory and its permissions are those of the person, everywhere.
- **Three things are never taken for one another** (`bragnan_channels::At`): who wrote, the group, the topic. Until now the address
  of a chat was enough to know its person; in a group it is not.
- **A group is connected from itself**, with `/here`, by a person whose own chat is linked. That proves both that they are in it and
  that they want it. A group belongs to one person, `chat_groups.user_id`.
- **Only that person is answered.** To anybody else the assistant stays silent, also when they mention it: it says neither what it is
  nor who has an account. Buttons pressed by somebody else do nothing.
- **What the others can read is said**, in the message that connects the group and on the screen: they read the answers. Sensitive
  actions still ask, there, and only the person can allow them.
- **Every message, or only what mentions it.** Alone with the assistant, everything is for it; with others, only what mentions it,
  answers it or is a command. Changed by `/here all`, `/here mention`, the screen or the terminal. When the app does not give every
  message (the privacy of Telegram's bots, the message content of Discord), the assistant says what to change.
- **A topic can be tied to a topic of the memory**: what is written there is filed under it. Otherwise it is found for each request, as in
  the app.
- **Seven apps**: Telegram (groups, topics of groups and of private chats), Discord (a server; its channels and threads), Slack,
  Mattermost, Rocket.Chat and Matrix (threads), Zulip (topics). The others have no topics, do not let a bot in a group, or could not be
  read in one without a permission that people cannot get by themselves: they keep the private chat only.
- **A place that is gone never becomes the private chat.** An answer that was being prepared when its group is disconnected reaches
  the person in private, and the conversation of the group is not continued there. When only the topic is gone, the answer goes to
  the group it was in.

## Consequences

- Telegram's topics in private chats are a setting of the instance (`BRAGNAN_TELEGRAM_TOPICS`), which Bragnan sets at Telegram.
  Notifications already had a topic for each subject (ADR-0068): an answer written in one goes on in it.
- Slack needs more permissions for channels, given once by the administrator. Without them, direct messages work as before.
- Several people cannot share an assistant in a group. It would need rules about whose memory answers whom, which this decision
  leaves to another one.
- Only tried against stand-ins so far: the shape of each app's messages follows its documentation.
