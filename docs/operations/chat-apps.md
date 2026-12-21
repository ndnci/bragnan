# Chat apps: Telegram and WhatsApp

People can talk to their assistant from Telegram or WhatsApp, answer its approval requests there
and get notifications there. Each person links their own chat in My Bragnan → Chats with a
one-time code. Design: ADR-0022; every chat app is a module of one registry (ADR-0101), and each
calls this instance at `BRAGNAN_PUBLIC_URL/api/v1/channels/<app>/webhook`.

What the assistant writes there by itself (a chat is not linked, it is linked now, the approval
buttons, done, stopped) is in the person's language once the chat is linked; before that, in the
language the chat app gives (Telegram does, WhatsApp does not), otherwise in English.

A chat app marked **Not confirmed yet** in My Bragnan → Chats was written from the service's official
documentation but never tried with a real account: it may need changes. Telegram and WhatsApp are
confirmed.

An administrator connects each app once, in **Administration → Chat apps and phones**, with the steps
below: what is entered is checked with the service, sealed, and used at once. The same settings can
be variables in the environment of **both the API and the worker**, which win over the app
([Settings](settings.md)); restart both after a change there, and prefer the `_FILE` form for secrets
(a file mounted under `secrets/`).

## Telegram

1. In Telegram, talk to **@BotFather**, send `/newbot` and choose a name and a user name. BotFather
   gives you a token like `123456789:AA…`.
2. Enter it under Telegram, in Administration, or set it on the server:

   | Variable | Meaning |
   | --- | --- |
   | `BRAGNAN_TELEGRAM_BOT_TOKEN_FILE` | File holding the token. Or `BRAGNAN_TELEGRAM_BOT_TOKEN`. |
   | `BRAGNAN_TELEGRAM_WEBHOOK_SECRET_FILE` | Optional. Turns on webhook delivery (16 to 256 characters: letters, digits, `_`, `-`). Or `BRAGNAN_TELEGRAM_WEBHOOK_SECRET`. |
   | `BRAGNAN_TELEGRAM_API_URL` | Optional. Bot API base URL; `https://api.telegram.org` by default. |

**Polling or webhook.** Without a webhook secret, the worker asks Telegram for new messages (long
polling). This needs no inbound connection, so it works on a home server behind NAT. With a
secret, the worker registers `BRAGNAN_PUBLIC_URL/api/v1/channels/telegram/webhook` with Telegram
and messages arrive there; the public URL must be reachable from the internet over HTTPS. Removing
the secret switches back to polling.

Only private chats are handled. Groups the bot is added to are ignored.

**One topic per subject.** Notifications belong to subjects (one per automation, plus themes such
as Reminders; [ADR-0068](../architecture/adr/0068-subjects-reminders-and-alerts.md)). When the bot
has topics in private chats turned on (in **@BotFather**, for your bot; Bot API 9.3 or later),
Bragnan opens one topic per subject in each person's private chat with the bot, named after the
subject, and sends each notification into its topic. Without topics, each notification starts with
its subject's name in bold. Deleting a topic is fine: the next notification starts it again.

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

## Checking

- My Bragnan → Chats shows the apps this instance has, and to those who set them up the ones it
  could add. *Link* makes a code and a link that opens the chat with the code ready to send.
  `GET /api/v1/chats/channels` lists every chat app Bragnan knows and whether this instance has it.
- The worker logs a line when an app refuses a message (`chat answer not sent`, `chat
  notification refused`: the bot was blocked, a template is missing). Tokens never appear in logs.
- Notification outcomes for chats are in `notification_deliveries` with channel `chat`.
