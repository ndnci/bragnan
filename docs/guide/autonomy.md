# Autonomy: what Bragnan does without asking

Bragnan can ask before every sensitive action, or act by itself and ask only for a few things. You choose when
you install it, and change it whenever you want in **Administration → Autonomy**.

## The three modes

| Mode | What it does |
|---|---|
| **Careful** | Bragnan asks before every sensitive action: sending an email, changing a calendar, running a script. What it learns is used at once, except what came from outside content and changes to skills you wrote. This is how it starts if you choose nothing. |
| **Free for administrators** | For the people who run the instance, Bragnan acts without asking and uses [everything it learns](../apps/skills.md#the-ones-bragnan-learns). For everyone else it stays careful. |
| **Free** | Bragnan acts without asking, for everyone, and uses everything it learns at once. |

A mode only fills the settings in. Each one can be changed afterwards; the screen then says *your own
settings*. Choosing a mode again shows what it would change before you apply it.

Both free modes also offer to open internet access, the browser and the workshop of the
[code sandbox](../operations/sandbox.md), when the server has one.

::: warning
An assistant can be wrong, and a web page or an email can try to mislead it. Choose a free mode if you accept
that Bragnan acts before you have looked. What it did is always in **Activity**.
:::

## What always asks

Even where Bragnan is free, it asks before:

- **paying**: buying something, or making a card to buy with;
- **using a secret of the vault**: a password, an API key or a card;
- **deleting for good**, and what an app says cannot be undone;
- **sending something out after reading from outside**: once a request has read a web page, an email or a
  file from someone else, sending, publishing and installing ask first;
- **opening an address nobody gave it, after reading from outside**: an address can carry data out.

An address you wrote in the topic, or one that a search or a page of the request showed, opens without
asking. For the others, you can accept the whole site until the request ends.

An administrator can take each one off the list. The screen says what it risks, and keeps saying it.

Two things ask in every mode: turning on a feature that is off, and changing a setting of the instance. A
[program written for an automation](inbox-subjects.md) also waits for its owner's approval.

## Stop the questions in one conversation

Wherever Bragnan asks, each person can turn **[Accept everything](accept-everything.md)** on for a conversation: it then stops asking, but for a few
things such as paying. An administrator can turn this off in **Administration → Features**.

## Answering in your own words

When Bragnan waits for you, you can also **write what you want instead** in the message field, or dictate it: "not this one, the cheaper one". What waits is
not done, its card goes, and Bragnan goes on at once with your message. It works the same on the web, on your phone, in the
[terminal](terminal.md) and in the [chat apps](chat-apps.md). The link **Say something else** under the card leads to the field.

**A message never allows anything**, not even "yes, go ahead": only the button does. If your message still wants the action, Bragnan asks
again.

## Who it is free for

- Administration → Autonomy has one choice for **the people who run this instance** (everyone whose role opens a
  part of Administration) and one for **everyone else**.
- A [role](roles.md) of the instance can say otherwise: *as the instance*, *careful* or *free*.
- **Someone looks twice.** Where the assistant acts freely, a short second look compares each weighty action with what you asked, and
  asks you when it does not fit. The arrow of **Allow** says that this action needs no second look any more ([Watched actions](../security/watched-actions.md)).
- **Your own rules come first.** In My Bragnan → Permissions, "Ask" and "Block" hold whatever the mode is.

[Programs connected to Bragnan](../operations/mcp.md) and apps made by others always follow the careful rules.

## At installation

The installer asks, or takes the answer from `--mode careful`, `--mode free-for-admins` or `--mode free`. The
first visit shows it and lets you change it.

[How it was decided](../architecture/adr/0097-modes.md)
