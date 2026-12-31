# Chat apps

Your assistant can be in the chat apps you already use. You ask it something there, approve
what it asks, and get your notifications, in your language. It has the same permissions there as
in the web app. It answers you in your own chat with it, and in the
[groups you connect](#groups-and-topics).

Which apps you can use depends on your instance: an administrator sets each one up
([Setting up chat apps](../operations/chat-apps.md)). Bragnan knows 22 of them: Telegram, WhatsApp,
Discord, Slack, Mattermost, Rocket.Chat, Zulip, Matrix, Microsoft Teams, Google Chat, Messenger,
LINE, Viber, text messages, Signal, IRC, XMPP, Nextcloud Talk, Zalo, Feishu or Lark, WeCom and
DingTalk. Four more only receive notifications: ntfy, Gotify, Pushover and a signed webhook of
yours ([below](#apps-that-only-receive-notifications)).

## Linking your chat

1. Open **My Bragnan → Chats** and press **Link** next to the app.
2. Send what it shows to the assistant in that app: `/start` and the code on Telegram, `link` and
   the code elsewhere. Some apps have a button that opens the chat with the code ready to send.
3. A few seconds later, the chat shows as linked. Write to your assistant there.

A code works once, for 15 minutes. A chat belongs to one account, and you have one chat per app:
linking another one replaces it. An app marked **Not confirmed yet** was made from the service's
documentation but not yet tried with a real account; tell your administrator if something does not
work as described.

## Asking and approving

Write as you would in the web app. The answer comes with the app's own formatting; charts arrive as
pictures where the app can show them, otherwise as text ([Answers you can see and
use](answers.md)).

When a request needs your approval, it can ask you there, with **Allow** and **Deny** buttons, or
with numbered answers where the app has no buttons: reply with the number. Similar requests come in one message, and your
answer is for all of them. Only the last question
of the chat can be answered that way, within a day. Turn **Answer approval requests here** off in
My Bragnan → Chats to approve only in the web app.

Or write what you want instead: what waits is not done, and the request goes on with your message. Words never allow anything,
not even “yes”: only the button or its number does.

WhatsApp, Messenger and WeCom let a business write to you only within 24 hours of your last message
there. After that, your notifications stay in your inbox until you write again (WhatsApp may still
send a short notice when your administrator set one up).

## Voice messages, pictures and files

Send them as you would to anyone, with a few words beside them or right after: several pictures sent together
are one request.

- **A voice message** is written down, and what was understood is shown before the answer (not where each message
  counts against an allowance). It is listened to with what you chose in **My Bragnan → Voice**, or by the voice
  models of your instance when it has some. Bragnan never picks a paid service by itself: when nothing can
  listen, it says so and gives the link to choose. The recording is not kept.
- **Pictures and files** are put in **Files → From chats**, where you delete them like any other. A model that
  sees pictures looks at them; documents are read like those you attach in the app.
- 20 MB for each file and 10 files at a time at most. For more, use the app.

This works in Telegram, WhatsApp, Discord, Slack, Mattermost, Rocket.Chat, Zulip, Matrix, Google Chat, Messenger,
LINE, Viber, text messages (pictures only, where the operator carries them), Signal, Zalo, Feishu or Lark, WeCom and DingTalk. In Microsoft
Teams, Nextcloud Talk, IRC and XMPP, only text is read.

## Groups and topics

On Telegram, Discord, Slack, Mattermost, Rocket.Chat, Zulip and Matrix, your assistant can also answer you in a group,
so that you keep a conversation for work, one for the house, one for a trip. Each group is a conversation of its own, and
so is each topic in it: what the app calls a topic (Telegram, Zulip), a thread (Slack, Mattermost, Rocket.Chat, Matrix), or
a channel and its threads (Discord). The assistant and its memory are the same everywhere.

1. Link your own chat with the assistant first ([above](#linking-your-chat)).
2. Add the assistant to the group. It can be a group with only you and it.
3. In the group, write `/here` on Telegram and Discord, `!here` elsewhere. It says that the group is connected.

Alone with it, everything you write there is for it. With other people, it answers when you mention it, answer one of its
messages or write a command. Change that with `/here all` or `/here mention`, in **My Bragnan → Chats**, or with
`bragnan chats answer <group> all`.

- **It answers only you**, whoever is in the group: the others get no answer at all. **But they can read what it answers
  you**: do not ask there for what they should not see. Its questions before something sensitive appear there too, and only
  you can answer them.
- **On Telegram**, a bot only receives what mentions it, unless it is an administrator of the group. To get topics, turn on
  **Topics** in the settings of the group. Your private chat with the bot can have topics too, if your administrator turned
  them on.
- **On Discord**, it only receives what mentions it, unless your administrator turned on *Message Content Intent*.
- `/new` starts again only the topic you write it in. The others go on.

In **My Bragnan → Chats**, under the app, you see your groups and topics, and choose for each which topic of your memory it is
about: everything you write there is then filed under it. Left alone, your assistant finds it for each request. In the
terminal: `bragnan chats`, then `bragnan chats subject <topic> <topic of your memory>`.

Disconnect a group there, or write `/unlink` in it. Your own chat stays linked, and what was said stays in the app.

### A group for a shared space

A family or a team that shares a space in Bragnan can ask your assistant together, in a group of its own. An administrator of your Bragnan first
turns on **Shared spaces in groups** in **Administration → Features**. Then, if you are an owner or an administrator of the space:

1. Connect the group as above.
2. In **My Bragnan → Chats**, on the line of the group, choose the space in **What this group is about**. In the terminal:
   `bragnan chats space <group> <space>`; without a space, the group is about your own things again.

- **Every member of the space whose own chat is linked is answered**, when they mention the assistant, answer it or send it a command. The
  others get no answer.
- **It uses the files and the tasks of that space, and the web.** Nothing of your own nor of anybody else: no memory, mail, calendar or
  private file. What it creates goes into the space.
- **Everybody in the group reads the answers**, also those who are not in the space. Tie only a group whose people may read what the space
  holds.
- Each request uses the model and the spending limits of whoever asks, and they alone can allow what it asks before something sensitive.
- Nothing said there is remembered. Bragnan deletes its copy like that of any [private request](private-requests.md); the chat app keeps its own.
- `/new`, `/stop`, `/retry`, `/here` and `/help` work there. The other commands are about your own things: send them in your private chat.

If you leave the space, nobody is answered in the group any more until you choose something else for it.

## Commands

Some things need no sentence: Bragnan answers these by itself, at once, without using a model.

| Command | What it does |
| --- | --- |
| ✨ `/new` | Starts a new conversation. Words after it are its first message: `/new Plan a weekend in Rome`. |
| ⏹️ `/stop` | Stops what is being done in this chat. |
| ⏳ `/status` | Shows what is going on, here and in the app. |
| 🔁 `/retry` | Launches your last request again, without writing it a second time: one that failed or was stopped goes on with what it had found, one that was answered gets another answer. |
| ✅ `/tasks` | Your tasks for today and the late ones, each with a button to mark it done. |
| 📅 `/agenda` | Your calendar, today and tomorrow. |
| 🔔 `/inbox` | Your unread messages. |
| 🧠 `/model` | Chooses the model for your messages. `/model gpt` looks for one by its name. |
| ⚙️ `/automations` | What runs by itself, and when next. |
| 💰 `/usage` | What you spent this month. |
| 🌐 `/app` | The address of your Bragnan. |
| 💬 `/here` | In a group: connects it, or changes what is answered there (`/here all`, `/here mention`). |
| ❓ `/help` | This list, in your language. |
| 🔌 `/unlink` | Unlinks this chat. |

Telegram, Discord, Messenger and WhatsApp show the list beside the message box: open the menu, or type `/`. In the
other apps, several of which keep `/` for their own commands, write the name alone (`tasks`), or with an exclamation
mark when words follow it (`!new Plan a weekend in Rome`).

## Notifications

Choose in **My Bragnan → Notifications** whether they reach your chat apps, with your quiet hours
and your daily digest ([Messages that never mix](inbox-subjects.md)). Where each message counts
against an allowance (WhatsApp, Messenger, LINE, Viber, text messages, Zalo, DingTalk, Pushover),
notifications of a subject are gathered into one message.

## Unlinking

Press **Unlink** in My Bragnan → Chats, or send `/unlink` in the chat (`unlink` where the app keeps the slash for
itself). You can link it again later. `/stop` only stops the answer being prepared.

## Apps that only receive notifications

ntfy, Gotify, Pushover and signed webhooks have no chat with the assistant: instead of a code, you
say where your notifications go, in **My Bragnan → Chats**.

| App | What you give |
| --- | --- |
| ntfy | A topic of your instance's ntfy server. Choose one only you know, as hard to guess as a password, and subscribe to it in the ntfy app. |
| Gotify | The token of an application you create under *Apps* in your own Gotify account. |
| Pushover | Your user key, and the names of devices after a space if only some should ring. Pushover checks it. |
| Signed webhook | An address of yours (a home automation server, a script, a workflow tool). Bragnan shows a signing secret once: keep it to check each call ([how](../operations/chat-apps.md#signed-webhooks)). |

What you give is kept encrypted, like a secret, and used only to send. Your list shows just enough
of it to recognize it. **Change** gives another one; **Stop** deletes it. Send a test from **My
Bragnan → Notifications** to try it. Your assistant never reads anything there, and nothing asks for
your approval there.
