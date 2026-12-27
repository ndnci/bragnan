<!-- A signature of the example below. cspell:ignore Qhnk -->

# Chat apps

People can talk to their assistant from Telegram, WhatsApp, Discord, Slack, Mattermost,
Rocket.Chat, Zulip, Matrix, Microsoft Teams, Google Chat, Messenger, LINE, Viber, text messages
(SMS, through Twilio), Signal, IRC, XMPP, Nextcloud Talk, Zalo, Feishu or Lark, WeCom or DingTalk,
answer its approval requests there and get notifications there. Each person links their own chat in My Bragnan → Chats with a one-time code.
Notifications can also go to apps that only receive them: ntfy, Gotify, Pushover, or an address of
the person's own called with a signed webhook (ADR-0106). There, each person gives their
destination instead of a code; see [Notifications only](#notifications-only).
Design: ADR-0022; every chat app is a module of one registry (ADR-0101), and each receives messages
one of three ways: it calls this instance at `BRAGNAN_PUBLIC_URL/api/v1/channels/<app>/webhook`
(WhatsApp, Microsoft Teams, Google Chat, Messenger, LINE, Viber, SMS, Nextcloud Talk, Zalo,
Feishu / Lark, and Telegram with a webhook secret; ADR-0103, ADR-0105), the worker asks it for new
messages (Telegram otherwise, Zulip, Matrix, Signal), or the worker keeps a connection open to it
(Discord, Slack, Mattermost, Rocket.Chat, IRC, XMPP, WeCom, DingTalk; ADR-0102, ADR-0104,
ADR-0105). Only the first needs this instance to be reachable from the internet, over
HTTPS. Every call to the webhook is checked: a secret, a signature of its body, or a token signed
by the service (Microsoft, Google).

IRC, XMPP and WeCom let an account in once, so only the worker that reads their chats writes to
them; the other workers leave their messages in the database for it, and it sends them within
seconds (ADR-0104).

Where an app has no buttons, or only buttons that would call this instance without signing their
calls (Mattermost, Rocket.Chat, Zulip, Matrix, SMS, Signal, IRC, XMPP, Nextcloud Talk, Zalo,
Feishu / Lark, WeCom, DingTalk), the answers of a question are numbered under it
and the person replies with the number. Only the last question of a chat can be answered so, within
a day.

What the assistant writes there by itself (a chat is not linked, it is linked now, the approval
buttons, done, stopped) is in the person's language once the chat is linked; before that, in the
language the chat app gives (Telegram, Teams, Google Chat, Viber and some XMPP apps do; WhatsApp,
Messenger, LINE, text messages, Signal, IRC and the apps of ADR-0105 do not), otherwise in English.

A chat app marked **Not confirmed yet** in My Bragnan → Chats was written from the service's official
documentation but never tried with a real account: it may need changes. Telegram and WhatsApp are
confirmed; Discord, Slack, Mattermost, Rocket.Chat, Zulip, Matrix, Microsoft Teams, Google Chat,
Messenger, LINE, Viber, SMS, Signal, IRC, XMPP, Nextcloud Talk, Zalo, Feishu / Lark, WeCom,
DingTalk, ntfy, Gotify and Pushover are not yet. Signed webhooks follow a published specification
whose reference test they pass.

Bragnan gives Telegram, Discord, Messenger and WhatsApp the list of [its commands](../guide/chat-apps.md#commands) by
itself each time it starts: there is nothing to enter in BotFather or in a developer portal. A list written there by
hand is replaced. WhatsApp has only one language for everyone: the one most people of the instance use.

Voice messages, pictures and files are read in every app but Microsoft Teams, Nextcloud Talk, IRC and XMPP
([what people see](../guide/chat-apps.md#voice-messages-pictures-and-files), ADR-0184). The worker fetches them, 20 MB each at
most. Two apps need a permission more than before: `files:read` on Slack and `im:message:readonly` on Feishu / Lark (below).
Voice messages need something that listens: the instance's own voice service with a model
([Voice](voice.md)), or the provider each person chose.

An administrator connects each app once, in **Administration → Chat apps and phones**, with the steps
below: what is entered is checked with the service, sealed, and used at once. For the apps that call
this instance, the card shows the webhook address to give the service. The same settings can be
variables in the environment of **both the API and the worker**, which win over the app
([Settings](settings.md)); restart both after a change there, and prefer the `_FILE` form for secrets
(a file mounted under `secrets/`).

## Groups and topics

On Telegram, Discord, Slack, Mattermost, Rocket.Chat, Zulip and Matrix, a person whose own chat is linked can connect a group
the assistant was added to, by writing `/here` in it (`!here` on the last five). It then answers them there, and nobody else, unless they
tie the group to a shared space ([a group for a shared space](../guide/chat-apps.md#a-group-for-a-shared-space), off by default, ADR-0221);
each topic or thread is a conversation of its own ([what people see](../guide/chat-apps.md#groups-and-topics), ADR-0186).
Nothing has to be set for a group where the assistant is mentioned. What each app needs for more is below, under its name.
In the other apps, only private chats are read.

## Telegram

1. In Telegram, talk to **@BotFather**, send `/newbot` and choose a name and a user name. BotFather
   gives you a token like `123456789:AA…`.
2. Enter it under Telegram, in Administration, or set it on the server:

   | Variable | Meaning |
   | --- | --- |
   | `BRAGNAN_TELEGRAM_BOT_TOKEN_FILE` | File holding the token. Or `BRAGNAN_TELEGRAM_BOT_TOKEN`. |
   | `BRAGNAN_TELEGRAM_WEBHOOK_SECRET_FILE` | Optional. Turns on webhook delivery (16 to 256 characters: letters, digits, `_`, `-`). Or `BRAGNAN_TELEGRAM_WEBHOOK_SECRET`. |
   | `BRAGNAN_TELEGRAM_TOPICS` | Optional. `true` or `false`: topics in private chats, set at Telegram by Bragnan. When absent, it stays as set with BotFather. |
   | `BRAGNAN_TELEGRAM_API_URL` | Optional. Bot API base URL; `https://api.telegram.org` by default. |

**Polling or webhook.** Without a webhook secret, the worker asks Telegram for new messages (long
polling). This needs no inbound connection, so it works on a home server behind NAT. With a
secret, the worker registers `BRAGNAN_PUBLIC_URL/api/v1/channels/telegram/webhook` with Telegram
and messages arrive there; the public URL must be reachable from the internet over HTTPS. Removing
the secret switches back to polling.

**Groups.** Bots can be added to groups unless you turned it off with **@BotFather** (`/setjoingroups`). Telegram then only gives
the bot what mentions it, answers it or is a command. To give it every message, someone makes it an **administrator** of the
group (it needs no right in particular), or you turn off its privacy for all groups (**@BotFather**, `/setprivacy`), then
remove it from the group and add it again. A group with **Topics** turned on has one conversation in each topic.

**One topic per subject.** Notifications belong to subjects (one per automation, plus themes such
as Reminders; [ADR-0068](../architecture/adr/0068-subjects-reminders-and-alerts.md)). When the bot
has topics in private chats turned on (**Topics in private chats** in Administration, `BRAGNAN_TELEGRAM_TOPICS=true`, or in
**@BotFather**, for your bot; Bot API 9.3 or later),
Bragnan opens one topic per subject in each person's private chat with the bot, named after the
subject, and sends each notification into its topic. Without topics, each notification starts with
its subject's name in bold. Deleting a topic is fine: the next notification starts it again.
People can open topics of their own there too: each is a conversation of its own.

## WhatsApp (Cloud API)

WhatsApp needs a Meta business account and an app with the WhatsApp product.

1. In Meta's developer dashboard, add WhatsApp to your app and a phone number. Note its **phone
   number ID** (not the number itself).
2. Create a **system user** access token with the `whatsapp_business_messaging` permission, and
   copy the **app secret** (App settings → Basic).
3. Choose a **verify token**, any random string.
4. Enter them under WhatsApp, in Administration, or set them on the server:

   | Variable | Meaning |
   | --- | --- |
   | `BRAGNAN_WHATSAPP_PHONE_NUMBER_ID` | The phone number ID (digits). Turns WhatsApp on. |
   | `BRAGNAN_WHATSAPP_ACCESS_TOKEN_FILE` | The access token. Or `BRAGNAN_WHATSAPP_ACCESS_TOKEN`. |
   | `BRAGNAN_WHATSAPP_APP_SECRET_FILE` | The app secret, to check webhook signatures. Or `BRAGNAN_WHATSAPP_APP_SECRET`. |
   | `BRAGNAN_WHATSAPP_VERIFY_TOKEN_FILE` | The verify token you chose. Or `BRAGNAN_WHATSAPP_VERIFY_TOKEN`. |
   | `BRAGNAN_WHATSAPP_NUMBER` | Optional. The number people write to, digits with country code; used for `wa.me` links. |
   | `BRAGNAN_WHATSAPP_TEMPLATE` | Optional. `name:language` of an approved template with one body parameter, for notifications outside the 24-hour window. |
   | `BRAGNAN_WHATSAPP_API_URL` | Optional. Graph API base URL; `https://graph.facebook.com/v23.0` by default. |

5. Then, in the dashboard, set the webhook callback URL to
   `BRAGNAN_PUBLIC_URL/api/v1/channels/whatsapp/webhook` with your verify token, and subscribe to
   the `messages` field.

**The 24-hour window.** WhatsApp lets a business send free-form messages only within 24 hours of
the person's last message. Answers and approval requests are sent only within it: a run that
ends later stays visible in the app. Notifications outside it use the template when one is set, and are skipped otherwise.

**Subjects.** WhatsApp has no threads: notifications of one subject that are due together go out as
one message, the subject's name in bold first, then one line each. The template gets "Subject:
title", or the number of new messages.

## Discord

1. In the [Discord Developer Portal](https://discord.com/developers/applications), create an
   application, open **Bot** and copy its token. No privileged intent is needed: the text of direct
   messages comes with the `DIRECT_MESSAGES` intent.
2. Under **Installation**, add the bot to a server the people who will use it are in: Discord only
   lets someone write to a bot they share a server with.
3. Enter the token under Discord, in Administration, or set `BRAGNAN_DISCORD_BOT_TOKEN_FILE` (or
   `BRAGNAN_DISCORD_BOT_TOKEN`).

The worker connects to Discord's Gateway, keeps its heartbeat and resumes the session when the
connection drops. Discord resets a token that identifies more than 1,000 times a day: the worker
never identifies more than once a minute. Mentions in answers never ping anyone.

**In a server.** A person connects the whole server with `/here` in one of its channels; each channel and each thread is then a
conversation of its own. Discord only gives the bot the text of the messages that mention it. To let it answer without being
mentioned, turn on **Message Content Intent** in the Developer Portal, under **Bot**, then restart the worker. Without it,
Bragnan connects all the same and says in the group what is missing.

## Slack

1. Create an app at [api.slack.com/apps](https://api.slack.com/apps) and turn on **Socket Mode**; it
   makes an app-level token (`xapp-…`) with `connections:write`.
2. In **OAuth & Permissions**, add the bot scopes `chat:write`, `im:history`, `files:read`, `files:write` and
   `users:read`, then install the app to the workspace: copy the bot token (`xoxb-…`).
3. In **App Home**, turn on the Messages tab. In **Event Subscriptions**, subscribe the bot to
   `message.im`. Turn on **Interactivity** (with Socket Mode, no request address is needed).
4. Enter both tokens under Slack, or set `BRAGNAN_SLACK_BOT_TOKEN_FILE` and
   `BRAGNAN_SLACK_APP_TOKEN_FILE`.

An app made before `files:read` was asked: add that scope, then press **Reinstall to Workspace**. Until then text
works, and a file sent there is answered with “I could not receive this file”.

**In channels.** Add the bot scopes `app_mentions:read`, `channels:history`, `channels:read`, `groups:history` and `groups:read`, subscribe the bot to
`app_mention`, `message.channels` and `message.groups`, then press **Reinstall to Workspace**. A person invites the app to a
channel and writes `!here` there. Each thread is a conversation of its own.

The worker opens the Socket Mode connection and acknowledges each event at once; buttons work there
too. Nothing needs to reach this instance from the internet.

## Mattermost

1. In the System Console, **Integrations → Bot Accounts**, turn on bot account creation.
2. In **Integrations → Bot Accounts**, add a bot and copy its access token.
3. Enter the server's address and the token under Mattermost, or set `BRAGNAN_MATTERMOST_URL` and
   `BRAGNAN_MATTERMOST_BOT_TOKEN_FILE`. The server may be on your own network (cloud metadata
   addresses stay refused); it must be `https://`.

Mattermost's outgoing webhooks only work in public channels, so the worker reads direct messages
over Mattermost's WebSocket, and those of the channels the bot was added to, where `!here` connects one and each thread is a
conversation of its own. Mattermost does not sign the calls its buttons make: questions are
numbered instead.

## Rocket.Chat

1. In **Administration → Users**, create a user with the `bot` role.
2. Signed in as that user, in **Profile → Personal Access Tokens**, create a token (tick *Ignore
   Two Factor Authentication* if it is on). Copy the token and the user ID shown with it.
3. Enter the server's address, the user ID and the token under Rocket.Chat, or set
   `BRAGNAN_ROCKETCHAT_URL`, `BRAGNAN_ROCKETCHAT_USER_ID` and `BRAGNAN_ROCKETCHAT_TOKEN_FILE`.

The worker reads the bot's messages from Rocket.Chat's Realtime API, as Rocket.Chat advises, and
answers in direct rooms of the bot and one person, and in the channels it was added to once somebody wrote `!here` there. Each
thread is a conversation of its own. Buttons only reach an app installed in
Rocket.Chat: questions are numbered.

## Zulip

1. In Zulip, **Personal settings → Bots**, add a *Generic bot*.
2. Enter the organization's address, the bot's email address and its API key under Zulip, or set
   `BRAGNAN_ZULIP_URL`, `BRAGNAN_ZULIP_BOT_EMAIL` and `BRAGNAN_ZULIP_API_KEY_FILE`.

The worker registers a queue of the bot's direct messages and of the channels it is subscribed to, where `!here` connects one and
each topic is a conversation of its own, and asks Zulip for new events. Zulip has
no buttons: questions are numbered.

## Matrix

1. Create an account for the assistant on your homeserver and sign in with it once to get an access
   token (in Element: Settings → Help & About).
2. Enter the homeserver's address and the token under Matrix, or set
   `BRAGNAN_MATRIX_HOMESERVER_URL` and `BRAGNAN_MATRIX_ACCESS_TOKEN_FILE`.
3. People invite that account to a direct message **without encryption**; the assistant joins it.

The assistant has no encryption keys: in an encrypted room it answers that it cannot read it. A
homeserver that encrypts every new room (`encryption_enabled_by_default_for_room_type` in Synapse)
cannot be used. In a room of more than two people, `!here` connects it; each thread is a conversation of its own. A person who opens
a second room with the assistant connects it the same way. Matrix has no buttons: questions are
numbered, and the question is edited to show what was chosen.

## Microsoft Teams

1. In the [Teams Developer Portal](https://dev.teams.microsoft.com/tools), **Tools → Bot
   management**, create a bot (no Azure subscription is needed). Copy its **app ID** and add a
   **client secret**. The bot must belong to your organization's Microsoft Entra tenant: copy the
   **tenant ID** too (Microsoft Entra admin center → Overview).
2. Enter them under Microsoft Teams, or set `BRAGNAN_TEAMS_APP_ID`, `BRAGNAN_TEAMS_APP_PASSWORD_FILE`
   and `BRAGNAN_TEAMS_TENANT_ID`.
3. Give the bot the messaging endpoint `BRAGNAN_PUBLIC_URL/api/v1/channels/teams/webhook`.
4. In the Developer Portal, create an app with this bot for the **personal** scope, and publish it to
   your organization (Teams admin center → Manage apps). People add it, then write to it.

Every call carries a token signed by the Bot Framework: its keys are read from Microsoft's OpenID
configuration and must be endorsed for Teams; the token must be issued for the bot's app ID, and the
service address it names must be the call's. Only personal chats of your own tenant are read: a
message from another organization is refused even if the app was shared there. Answers go to the
service address of the conversation's last message, which must be Microsoft's (`*.trafficmanager.net`,
`*.botframework.com`, `*.teams.microsoft.com`…). Questions are an Adaptive Card whose buttons come
back as a message; the card is replaced once one is pressed. Charts are sent as pictures of up to
1 MB. Teams' socket mode, which needs no public address, is still a preview: it is not used.

## Google Chat

Google Chat apps are for Google Workspace accounts (Business, Enterprise, Education).

1. In the [Google Cloud console](https://console.cloud.google.com/), create a project, enable the
   **Google Chat API** and create a **service account**. Make a JSON key for it.
2. Enter the whole key under Google Chat, or set `BRAGNAN_GOOGLE_CHAT_SERVICE_ACCOUNT_FILE`.
3. In the Chat API's **Configuration**: name and avatar, **HTTP endpoint URL**
   `BRAGNAN_PUBLIC_URL/api/v1/channels/google_chat/webhook`, and under **Authentication audience**,
   **HTTP endpoint URL**. Make the app visible to the people who will use it.

Every call carries an ID token that Google signed for `chat@system.gserviceaccount.com`, with this
webhook's address as its audience; anything else is refused. Answers use the Chat API as the service
account, with the `chat.bot` scope, which needs no approval by a Workspace administrator. Only
direct messages are read. Questions are card buttons; the message is changed once one is pressed.
Google Chat takes pictures only from a public address: charts are sent as text.

## Messenger

1. In [Meta for Developers](https://developers.facebook.com/apps/), create an app with the
   **Messenger** use case and connect your Facebook Page. Generate a **Page access token**, and copy
   the **app secret** (App settings → Basic). Choose a **verify token**, any random string.
2. Enter them with the **Page ID** under Messenger, or set `BRAGNAN_MESSENGER_PAGE_ID`,
   `BRAGNAN_MESSENGER_PAGE_TOKEN_FILE`, `BRAGNAN_MESSENGER_APP_SECRET_FILE` and
   `BRAGNAN_MESSENGER_VERIFY_TOKEN_FILE`.
3. Set the webhook callback URL to `BRAGNAN_PUBLIC_URL/api/v1/channels/messenger/webhook` with your
   verify token, and subscribe the Page to `messages` and `messaging_postbacks`.

Until Meta has reviewed the app (and verified the business), only people with a role on the app or
the Page can write to it; App Review is not needed for that. Like WhatsApp, a Page may answer only
within **24 hours** of the person's last message: answers and approval requests are sent within it,
notifications outside it are skipped. Questions are quick replies, which disappear once one is
tapped. Charts are uploaded as pictures, their words in a second message.

## LINE

1. In the [LINE Developers Console](https://developers.line.biz/console/), create a **Messaging API**
   channel for your LINE Official Account.
2. Copy the **channel secret** (Basic settings) and issue a long-lived **channel access token**
   (Messaging API). Enter both under LINE, or set `BRAGNAN_LINE_CHANNEL_SECRET_FILE` and
   `BRAGNAN_LINE_CHANNEL_TOKEN_FILE`.
3. Set the webhook URL to `BRAGNAN_PUBLIC_URL/api/v1/channels/line/webhook`, turn on **Use
   webhook**, and turn off the Official Account's automatic replies.

Every call is signed with the channel secret. Answers are pushed (LINE's free replies must come
within a minute), and **every pushed message counts against the account's monthly allowance**,
which depends on its plan and country: notifications of one subject due together go as one message.
Once the allowance is used up, LINE refuses messages until the next month. Questions are quick
replies. LINE takes pictures only from a public address: charts are sent as text.

## Viber

Since February 2024, Viber creates new bots only under a commercial agreement with Rakuten Viber or
one of its partners ([partners.viber.com](https://partners.viber.com/)).

1. Copy the bot's **token** from its information page, and enter it under Viber, or set
   `BRAGNAN_VIBER_TOKEN_FILE`.
2. Nothing else: the worker tells Viber the webhook address
   (`BRAGNAN_PUBLIC_URL/api/v1/channels/viber/webhook`) when it starts, and Viber checks it at once,
   so the API must be running.

Every call is signed with the token. Questions are a keyboard whose buttons send their answer back.
Viber takes pictures only from a public address: charts are sent as text. Viber says in which
language the person's phone is set, and the first answers use it.

## SMS (Twilio)

1. At [Twilio](https://console.twilio.com/), buy a phone number that can send and receive text
   messages. For numbers of the **United States**, register them first as Twilio asks (A2P 10DLC for
   local numbers, toll-free verification for toll-free ones), or messages are not delivered.
2. Enter the **Account SID**, the **auth token** and the number (with its country code, `+…`) under
   SMS, or set `BRAGNAN_TWILIO_ACCOUNT_SID`, `BRAGNAN_TWILIO_AUTH_TOKEN_FILE` and
   `BRAGNAN_TWILIO_FROM`. A Messaging Service (`MG…`) can stand for the number.
3. In the number's settings, under **Messaging**, set *A message comes in* to **Webhook**,
   `BRAGNAN_PUBLIC_URL/api/v1/channels/sms/webhook`, **HTTP POST**.

Every call is signed by Twilio with the auth token, over the exact address above: if
`BRAGNAN_PUBLIC_URL` changes, change it at Twilio too. **People unlink with `/unlink`**, and commands keep their slash (`/help`):
Twilio answers STOP, START and HELP itself and stops delivering to someone who sent STOP, so Bragnan
leaves those messages alone. Text messages have neither buttons nor pictures: questions are
numbered, charts are sent as text, and an answer is cut at 1,600 characters. Each message is paid
for: notifications of one subject due together go as one message.

## Signal

Signal has no API for bots: the assistant speaks as a Signal account through
[signal-cli](https://github.com/AsamK/signal-cli), which runs beside the server.

1. Turn the Signal service on: `./install.sh component add signal` (or Administration → Server).
   It runs the project's own image (x86_64 only) on the internal network, and keeps the account's
   keys in the volume `signal_data`: back it up with the rest. It has **no password of its own**:
   never publish its port.
2. Choose the phone the assistant will speak as. A phone with a number of its own is best: what the
   assistant writes comes from that number, and Signal's terms forbid bulk and automated messaging,
   which an assistant answering its own people is not meant to be.
3. Under Signal, give the address of the service (`http://signal:8080`) and the phone's number with
   its country code, or set `BRAGNAN_SIGNAL_URL` and `BRAGNAN_SIGNAL_ACCOUNT`, and save.
4. Use **Link a phone**: on the phone, Signal → Settings → Linked devices → Link new device, and
   scan the code. The service becomes one of the phone's linked devices, as Signal Desktop is, and
   the link is written in the audit log.

People are known by their Signal account, which stays when they change their number. Only
one-to-one messages are read: groups, and what the phone itself sends, are left alone. Answers keep
their bold, italics and code; questions are numbered. signal-cli keeps the files people send in the volume
`signal_data`, beside what Bragnan put in Files, and does not delete them by itself. **Keep signal-cli recent**: Signal stops
accepting releases a few months old, and each Bragnan release brings the current one.

## IRC

1. With any IRC app, register the bot's nickname with the network's services (on Libera.Chat,
   `/msg NickServ REGISTER password email`) and confirm the email.
2. Under IRC, give the server (`irc.libera.chat`), the nickname, its password and a way to reach
   you, or set `BRAGNAN_IRC_SERVER`, `BRAGNAN_IRC_NICK`, `BRAGNAN_IRC_PASSWORD_FILE` and
   `BRAGNAN_IRC_CONTACT` (`BRAGNAN_IRC_PORT`, 6697 by default, and `BRAGNAN_IRC_ACCOUNT` when the
   account is not the nickname).

The bot connects with TLS and signs in with SASL; the network must offer `sasl` and `account-tag`.
People write to it in private messages **signed in to their own account**: the network then says
which account each message comes from, and that is what a chat is linked to, never a nickname,
which anyone may take. Someone not signed in is asked to sign in, once an hour at most. An answer
goes to the nickname that last wrote from the account; after ten minutes, WHOIS checks first that
it is still signed in to it.

Networks ask bots that use AI models to say so: every message of the assistant starts with `[AI]`,
its real name says it is an AI assistant and who runs it (`BRAGNAN_IRC_CONTACT`), it sets bot mode
where the network has one, and it never joins a channel. Read the network's rules first
([Libera.Chat's](https://libera.chat/policies)). Lines are cut to IRC's 512 bytes and sent at about
one a second after the first few; an answer stops after 40 lines.

## XMPP

1. Create an account for the assistant on an XMPP server, yours or a
   [public one](https://providers.xmpp.net/).
2. Under XMPP, give its address (`assistant@example.org`) and password, or set `BRAGNAN_XMPP_JID`
   and `BRAGNAN_XMPP_PASSWORD_FILE`. When the server is not at the address's domain, give it too
   (`BRAGNAN_XMPP_SERVER`, `host` or `host:port`): Bragnan does not read SRV records. Servers that
   want TLS from the first byte (port 5223) need *Encrypted from the first byte*
   (`BRAGNAN_XMPP_DIRECT_TLS=true`).

The connection is encrypted before the password is sent (STARTTLS otherwise), and the account signs
in with SCRAM-SHA-256 or SCRAM-SHA-1; PLAIN only inside TLS. The server says who sends each message,
so people are known by their address. Answers use XMPP's message styling (bold, italics, code);
questions are numbered; *typing* is shown to apps that show it themselves. The assistant accepts
being added as a contact, so that it shows as online. Some public servers refuse messages from
accounts that are not contacts: add the assistant first.

## Nextcloud Talk

A bot of Talk (Nextcloud 27.1 and Talk 17.1 or later) that people turn on in a conversation of their
own.

1. Make a secret of 40 to 128 characters (`openssl rand -hex 32`).
2. On the Nextcloud server, install the bot with the webhook address and the secret:

   ```sh
   occ talk:bot:install -f webhook -f response "Bragnan" "<secret>" \
     "https://<your Bragnan>/api/v1/channels/nextcloud_talk/webhook" "Your assistant"
   ```

3. Under Nextcloud Talk, give the Nextcloud address and the secret, or set
   `BRAGNAN_NEXTCLOUD_TALK_URL` and `BRAGNAN_NEXTCLOUD_TALK_SECRET_FILE`.
4. Each person creates a conversation of their own (with nobody else in it), turns the bot on under
   *Conversation settings → Bots*, and sends the link code there.

Talk signs every call with the secret, and the bot signs what it sends the same way. A chat is a
person in a conversation: the bot reads only the messages of the person who linked it there, and only
users of the Nextcloud server, not guests or people of other servers. Answers are Markdown, up to
32,000 characters; Talk has no buttons, so questions are numbered, and no pictures from a bot, so
charts are sent as text. The Nextcloud server may be on your own network.

## Zalo

A bot of the [Zalo Bot Platform](https://bot.zapps.me/). Its terms follow Vietnamese law and are for
people of 18 or over. The free plan has three bots, fifty people a bot and 3,000 messages a month;
notifications are gathered so as to count less.

1. In Zalo, open **Zalo Bot Creator** and create a bot.
2. Copy its **token** (`digits:key`) under Zalo, or set `BRAGNAN_ZALO_BOT_TOKEN_FILE`.
3. Nothing else: the worker tells Zalo the webhook address
   (`BRAGNAN_PUBLIC_URL/api/v1/channels/zalo/webhook`) when it starts, with a secret derived from the
   token, which Zalo sends back with every call.

Only private chats are read, not groups. Answers are Markdown up to 2,000 characters; Zalo has no
buttons, so questions are numbered. Charts are sent as pictures. Zalo's Official Accounts are not
supported: they need a verified Vietnamese business and a paid plan.

## Feishu / Lark

A bot of an app of your organization, on [Feishu](https://open.feishu.cn/app) or, outside mainland
China, on [Lark](https://open.larksuite.com/app).

1. In the developer console, create an app of your organization (a custom app), add the **bot**
   feature, and give it the permissions `im:message.p2p_msg:readonly` (read direct messages),
   `im:message:readonly` (get the pictures and files of these messages) and `im:message:send_as_bot`
   (send messages as the bot).
2. Under **Events and callbacks → Encryption strategy**, set an **Encrypt Key**: Bragnan refuses calls
   that are not encrypted and signed with it.
3. Under **Events and callbacks**, choose to send events to your server, at
   `BRAGNAN_PUBLIC_URL/api/v1/channels/feishu/webhook`, and add the event **Message received**
   (`im.message.receive_v1`). Enter the settings below first: the console checks the address at once.
4. Under Feishu / Lark, give the site, the app's **App ID** and **App Secret**, the Encrypt Key and
   the **Verification Token**, or set `BRAGNAN_FEISHU_SITE` (`feishu` or `lark`),
   `BRAGNAN_FEISHU_APP_ID`, and the `_FILE` forms of `BRAGNAN_FEISHU_APP_SECRET`,
   `BRAGNAN_FEISHU_ENCRYPT_KEY` and `BRAGNAN_FEISHU_VERIFICATION_TOKEN`.
5. Publish a version of the app so that people of the organization can find the bot.

Every call is decrypted with the Encrypt Key and its signature checked; the check of the address is
answered only when it carries the Verification Token. Only direct messages are read. Answers are
rich text in Markdown; buttons would need cards with a callback of their own, so questions are
numbered. Charts are sent as pictures. Feishu's long connection is not used: it is only described
for its own software kits.

## WeCom

An **intelligent robot** of WeCom in API mode, on its **long connection**: the worker connects to
WeCom, so no address of this instance is needed.

1. In the WeCom admin console, create an intelligent robot in API mode and choose the long
   connection.
2. Under WeCom, give its **BotID** and the long connection's **Secret**, or set
   `BRAGNAN_WECOM_BOT_ID` and `BRAGNAN_WECOM_BOT_SECRET_FILE`.

WeCom keeps one connection per robot: a robot used by another program stops receiving there. Only
one-to-one chats are read. The robot may write to a person within 24 hours of their last message, 30
messages a minute at most. When the robot was not created by a super administrator, WeCom gives each
person an encrypted ID, which works the same here. Answers are Markdown; questions are numbered;
charts are sent as text. WeCom's self-built apps are not supported: they need a fixed trusted IP
address and a domain registered in mainland China.

## DingTalk

A robot of an app of your organization, in **Stream mode**: the worker connects to DingTalk, so no
address of this instance is needed.

1. In the [DingTalk developer console](https://open-dev.dingtalk.com/), create an app of your
   organization, add a **robot** to it, and choose **Stream mode** to receive messages.
2. Under DingTalk, give the app's **Client ID** (AppKey) and **Client Secret**, or set
   `BRAGNAN_DINGTALK_CLIENT_ID` and `BRAGNAN_DINGTALK_CLIENT_SECRET_FILE`. The robot's code is the
   Client ID unless its page shows another (`BRAGNAN_DINGTALK_ROBOT_CODE`).
3. Publish the robot so that people of the organization can find it.

Only one-to-one chats are read. Each message sent counts against the organization's monthly calls
(10,000 on the free plan), so notifications are gathered. Answers are Markdown; buttons need card
templates made in DingTalk's console, so questions are numbered; charts are sent as text.

## Notifications only

ntfy, Gotify, Pushover and signed webhooks only receive notifications: nobody talks to the assistant
there, so nothing asks for an approval there either. An administrator turns each on below; each
person then gives, in My Bragnan → Chats, where their notifications go. What they give is checked
(by the service when it can tell), then sealed in the database like a secret, with the instance's
key, and opened only to send; their list shows only enough of it to recognize it. Giving another
destination replaces the previous one; *Stop* deletes it. *Send a test* in Notifications tries it.

### ntfy

[ntfy](https://docs.ntfy.sh/) sends notifications to the ntfy app on phones and in browsers.

1. Under ntfy, give the server's address: `https://ntfy.sh`, or your own server (it may be on your
   own network), or set `BRAGNAN_NTFY_URL`.
2. When the server asks to sign in to publish, give an access token (`tk_…`) of an account allowed to
   write to people's topics (`BRAGNAN_NTFY_TOKEN_FILE`). A token gives the whole account: make an
   account for Bragnan.
3. Each person subscribes to a topic in the ntfy app, and gives its name (or its address on that
   server) in My Bragnan → Chats.

On a public server, a topic is its only protection: whoever knows it can read it, so it should be as
hard to guess as a password. Bragnan publishes as JSON, with the subject as title and the text cut at
4,096 bytes. On ntfy.sh, publishing without a token counts against this instance's address: 60
messages at once, then one every 5 seconds, and 250 a day, shared by everyone here. ntfy cannot say
whether a topic may be written to without writing to it.

### Gotify

[Gotify](https://gotify.net/) is a server of your own that sends notifications to its apps.

1. Under Gotify, give the server's address, or set `BRAGNAN_GOTIFY_URL`. It may be on your own
   network.
2. Each person creates an **application** under *Apps* in their own Gotify account and gives its
   token in My Bragnan → Chats. Only that account sees its messages.

An application token can only send messages, and Gotify has no way to check one without sending:
*Send a test* in Notifications does. The check of the administrator reads the server's `/health`.

### Pushover

[Pushover](https://pushover.net/) sends notifications to its apps, from an application you register.

1. On pushover.net, [create an application](https://pushover.net/apps/build) for Bragnan.
2. Under Pushover, give its **API token**, or set `BRAGNAN_PUSHOVER_APP_TOKEN_FILE`.
3. Each person gives their **user key** (or a group key), and the names of devices after a space
   when only some should ring (`<user key> phone,tablet`). Pushover checks them before they are kept.

Messages are plain text, up to 1,024 characters with a title of 250. Every message counts against the
monthly allowance of the account that owns the application (10,000 on the free plan), so
notifications are gathered; once it is used up, Pushover refuses messages until the next month. A
refusal is never sent again as it was: Pushover blocks addresses that keep sending invalid requests.

### Signed webhooks

Each person can have their notifications sent to an address of theirs: a home automation server, a
script, a workflow tool.

1. Under Signed webhooks, turn them on (`BRAGNAN_NOTIFY_WEBHOOKS=true`).
2. Only public HTTPS addresses are called. Turn on **Private networks too**
   (`BRAGNAN_NOTIFY_WEBHOOKS_PRIVATE=true`) only if the people of this instance may reach the machines
   of its network: their addresses may then be private, and plain HTTP. Cloud metadata addresses stay
   refused.
3. Each person gives the address in My Bragnan → Chats. Bragnan makes a signing secret
   (`whsec_…`, 32 random bytes) and shows it once.

Each notification is a `POST` with a JSON body, signed as [Standard
Webhooks](https://github.com/standard-webhooks/standard-webhooks/blob/main/spec/standard-webhooks.md)
describes, so its libraries can check it:

```http
POST /bragnan HTTP/1.1
content-type: application/json
webhook-id: msg_0193f6c2a1b27c3d9e4f5a6b7c8d9e0f
webhook-timestamp: 1798185600
webhook-signature: v1,K5oZfzN95Z9UVu1EsfQmfVNQhnkZ2pj9o9NDN/H/pI4=

{"type":"bragnan.notification","timestamp":"2026-12-21T09:20:00Z",
 "data":{"title":"Reminders","text":"Call mum\n\nDue today","markdown":false}}
```

The signature is `v1,` and the base64 of HMAC-SHA256, keyed with the secret after `whsec_` (base64
decoded), of `webhook-id.webhook-timestamp.body`. Refuse a timestamp more than five minutes away. The
address is checked against the egress guard when given and at each call, and redirects are not
followed. A `2xx` answer is a delivery; `410 Gone` stops trying; `429` and `5xx` are tried again
later; any other answer is a refusal.

## Checking

- My Bragnan → Chats shows the apps this instance has, and to those who set them up the ones it
  could add. *Link* makes a code and a link that opens the chat with the code ready to send.
  `GET /api/v1/chats/channels` lists every chat app Bragnan knows and whether this instance has it.
- The worker logs a line when an app refuses a message (`chat answer not sent`, `chat
  notification refused`: the bot was blocked, a template is missing). Tokens never appear in logs.
- Notification outcomes for chats are in `notification_deliveries` with channel `chat`.
