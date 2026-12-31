# First steps

## Create the first administrator

Open the one-time link the installer printed (`https://…/setup#token=…`). The token is in the
part after `#`, which browsers never send to a server, so it does not end up in access logs. Give
your email, a passphrase of at least 12 characters, your first name, your last name if you wish, and your language. The link then
stops working.

Lost it, or it expired? `./install.sh setup-link` (or `bragnan admin bootstrap-token` in the API
container) issues a new one and invalidates the old one. Once the instance is set up, no link can
be issued any more.

## The setup assistant

The first time you sign in, the setup assistant opens. Everything it sets stays editable in
My Bragnan, and you can open it again from **My Bragnan → Assistant**.

- **Simple** covers the essentials: general preferences, models, notifications and security.
- **Advanced** adds voice, memory, budgets, permissions, connections, MCP servers, email,
  storage, network locations and instance settings. Some of these only appear for
  administrators.

On the **Models** step, Bragnan looks at the server's memory and processor. It tells you whether
local models would run well here, or whether a hosted service is the better choice. Adding a
provider only lists its models, which costs nothing.

## Add a model provider

In **My Bragnan → Models**, add a provider:
- a hosted service with your API key: OpenAI, Anthropic, Gemini, Mistral, DeepSeek, OpenRouter,
  Vercel AI Gateway, Groq and [many more](models.md#providers);
- any server that speaks the OpenAI API (vLLM, LM Studio, LiteLLM…);
- Ollama on your own hardware.

Keys are stored in the vault, encrypted with the instance's master key. [Models and costs](models.md)
explains profiles, fallbacks, prices and budgets.

## Ask something

Type a request in the composer and send it. The agent shows its steps as it works. When it wants
to do something with an effect outside (send a mail, delete a file, spend money), it stops and asks
you; the request waits in **Inbox** until you decide.

## Coming from another assistant?

Until your first request, a button under the greeting takes you there: **I come from another assistant**.

**My Bragnan → Import** brings your conversations, memory, skills, automations and files from ChatGPT, Claude, Gemini,
OpenClaw, Hermes Agent and 19 others. Do it early: Bragnan knows you from the first day.
See [Moving from another assistant](import-from-another-assistant.md).

## You do not know where to start?

Until your first request, a button under the greeting says so for you: **I don't know where to start**. Bragnan
asks a few short questions, one at a time, and reads the page or the site you give it. Then it tells you what it
understood. Once you agree, and not before, it remembers it, fills in your own card (**Memory → People**, marked
**You**), and offers two or three things to begin with.

Answer as little as you like, or ask for something else: it follows you. In the terminal, `/start` does the same.

## Right-click

On the web, a right-click on a file, a task, an automation or a request opens what you can do with it. On an empty place it offers what the screen
can do: a new folder, reload, copy the link to this screen. The menu key of the keyboard does the same, and so does a long press on a touch screen. In a
field, on text you have selected and with **Shift** held, the menu of your browser opens. **My Bragnan → Profile** turns it off.

## Invite people

In **My Bragnan → People**, an administrator invites people. Bragnan sends them the link from the server's
outgoing email, set in **Administration → Outgoing email**; without one, copy the link and give it to them yourself.
It works once, for 7 days. The list of waiting invitations says until when each one is good, and whether it was
sent by email: **Send again** and **New link** make another link, and the one before stops working, because Bragnan
keeps no link it could show a second time.

Each person gets their own agent, memory and personal workspace; shared workspaces are for what a group works on together. Nobody, administrators
included, reads another person's personal workspace.

When the instance signs people in with a provider that itself decides who may use it, an
administrator can let that provider create the accounts instead (**Administration → [Single
sign-on](../operations/single-sign-on.md)**): people then need no invitation, and choose a password in **My Bragnan → Security** if
they want one.

## Secure the accounts

In **My Bragnan → Security**, add two-step sign-in or a passkey. The [health center](../operations/health.md)
flags administrators who have neither.

## Next

- [A tour of the features](features.md)
- [Back up the instance](../operations/install.md#backups), and try a restore once
- Know where [your own backups](backups.md) are
- Pair your [phone](../operations/mobile.md) or the [browser extension](../operations/extension.md)
