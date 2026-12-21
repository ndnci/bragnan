# ADR-0105: Nextcloud Talk, Zalo, Feishu / Lark, WeCom and DingTalk

Status: Accepted · Date: 2026-12-21 · Extends [ADR-0101](0101-chat-app-registry.md)

## Context
After the apps of ADR-0102 to ADR-0104 come the chat apps of organizations that host their own
(Nextcloud Talk) and those most used in Vietnam (Zalo) and China (Feishu, its international
version Lark, WeCom, DingTalk). Their official documentation, read on 2026-12-21, gives:

- **Nextcloud Talk**: webhook bots (Talk 17.1 and later), installed by the administrator with
  `occ talk:bot:install` and a shared secret of 40 to 128 characters, then turned on in each
  conversation. Each call is signed (`X-Nextcloud-Talk-Signature`, HMAC-SHA256 of a random value
  and the body); a bot signs what it sends the same way, over the random value and the message.
  Calls are ActivityStreams objects; a bot sees every message of a conversation it is on in, from
  users, guests and people of other servers alike. No buttons, no pictures.
- **Zalo Bot Platform**: a bot with a token, an API close to Telegram's, a webhook whose
  `secret_token` comes back in `X-Bot-Api-Secret-Token`. Markdown, pictures, no buttons. The free
  plan allows 3,000 messages a month. Zalo's Official Account API needs a verified Vietnamese
  business and a paid plan.
- **Feishu / Lark**: an app of the organization with the bot feature. Events go to an address of
  the instance, encrypted with the Encrypt Key (AES-256-CBC, key SHA-256 of the Encrypt Key) and
  signed (`X-Lark-Signature`, SHA-256 of the timestamp, the nonce, the Encrypt Key and the body);
  the check of the address (`url_verification`) is not signed and must be answered within a second
  with its challenge, as JSON. The app's token comes from Feishu's OAuth endpoint
  (`accounts.feishu.cn/oauth/v3/token`, the older one marked historical) and, on Lark, from
  `tenant_access_token/internal`, the only one Lark documents. The long connection is described
  only for the platform's own software kits, over an undocumented binary protocol.
- **WeCom**: an intelligent robot in API mode may use a long connection
  (`wss://openws.work.weixin.qq.com`, JSON commands): subscribe with the BotID and Secret,
  receive `aibot_msg_callback`, send `aibot_send_msg` within 24 hours of the person's last message,
  heartbeat every 30 seconds. One connection per robot: a new one ends the old. Self-built apps
  need a trusted IP address and a domain registered in mainland China.
- **DingTalk**: Stream mode. The app asks for a ticket (`/v1.0/gateway/connections/open`), opens a
  WebSocket with it, answers each push (a ping echoed, a callback acknowledged) and sends with the
  robot's one-to-one API (`/v1.0/robot/oToMessages/batchSend`), which counts against the
  organization's monthly calls. Buttons need card templates made in the console. The international
  DingTalk's stream gateway could not be confirmed.

None of these apps can be tried here with a real account.

## Decision
1. **Webhooks**: Nextcloud Talk, Zalo and Feishu / Lark come to the one webhook route of
   ADR-0103. Talk's and Feishu's addresses are given by the administrator (`About::callback`);
   Zalo's is given by the worker, with a secret derived from the token (HMAC-SHA256), so that the
   administrator keeps one value. `HookReply::Json` answers Feishu's check.
2. **Feishu calls must be encrypted.** The Encrypt Key and the Verification Token are required: a
   call that does not decrypt is refused; an event needs its signature and the Verification Token;
   the check of the address needs the Verification Token. Bragnan uses the site's documented token
   endpoint (above) and caches the token until 30 minutes before it ends.
3. **Connections**: WeCom and DingTalk are read by the worker over a WebSocket through the egress
   guard. DingTalk's stream address must be one of DingTalk's hosts. WeCom sends through its one
   connection, so it is a held app (ADR-0104): other workers leave their messages in `chat_sends`.
   Its `check` only checks the setup, since subscribing would take the connection away.
4. **Who may write**: Talk's chat is a person in a conversation (`<token>:users/<id>`), and only
   users of the Nextcloud server are read; Zalo's private chats, Feishu's direct messages
   (`p2p`), WeCom's and DingTalk's one-to-one chats only. Groups are never read.
5. **Answers**: Markdown everywhere (Feishu as rich text with an `md` element); numbered answers,
   as none of the five has buttons that do not need more setup. Pictures for Zalo and Feishu, text
   elsewhere. Zalo and DingTalk gather notifications, as each message counts there.
6. Left out, and said so in the guide: Zalo Official Accounts, WeCom self-built apps, Feishu's long
   connection and the international DingTalk.

## Consequences
- Five more chat apps, marked **Not confirmed yet** until tried with a real account.
- The guide says what each service asks for (an organization, a console, a plan), and Talk's bot is
  meant for a conversation of one's own.
- A robot of WeCom used by another program stops receiving here, and the other way round.
