# Accept everything

Bragnan asks before it sends, changes or deletes something. For a task you trust it with, all these questions slow you down. **Accept everything**
answers them for you: Bragnan stops asking, and goes on.

It is always off when you begin. You turn it on for one conversation, at any moment, and take it back when you want.

## Turn it on

- **In the message box**: open the **+**, then turn **Accept everything** on. If a request is waiting for you, it goes on at once.
- **From the keyboard**: write `/accept`, and `/accept off` to take it back.
- **In a terminal**: `bragnan ask --accept-all "…"`, `/accept` in `bragnan chat`, or `bragnan requests accept <id>` for a request that waits.

A label stays above the message box as long as it is on. Its cross turns it off: from the next action on, Bragnan asks again.

It counts for the whole conversation, for what follows too, and for the helpers of a request. A new conversation starts without it.

To have it in every new conversation, choose it in **My Bragnan → Assistant → [What every request starts with](usual-options.md)**. Chat apps and
commands by email then follow it too.

## What it still asks

| Bragnan still asks | Why |
|---|---|
| before **paying**, unless an administrator took it off in **Administration → [Autonomy](autonomy.md)** | the money does not come back |
| before deleting an entry of the **vault** | it may be the only way into an account |
| before **inviting** somebody to a shared space, removing somebody or changing their role | somebody else would see what is there |
| before turning on a feature, or changing a **setting of the instance** | it would give itself more than it has, or change it for everyone |
| when a page or an email **tries to steer it**, or when a password or a key is about to leave | somebody else may be speaking |
| for the tools you set to **Ask** in **My Bragnan → Permissions**, and for [your own checks](checks.md) | you chose it |

What you **blocked** stays blocked. A program written for an automation still waits for you on its own screen, because it runs later, without you. When a page needs you, to
sign in for example, Bragnan still hands you the browser.

::: warning
An assistant can be wrong, and what it reads can mislead it. With this on, an email is sent and a file is deleted before you have looked. Everything it did
is in the steps of the request and in **Activity**.
:::

## Where it does not apply

- **Automations and tasks left to Bragnan** have their own answers: the arrow of **Allow** has *Allow in every run*.
- **A group tied to a shared space**: others write there.
- **[Programs connected to Bragnan](../operations/mcp.md)** and apps made by others always follow the careful rules.

An administrator turns it off for everyone in **Administration → Features**: it stops at once, in every conversation.

([ADR-0283](../architecture/adr/0283-accept-everything-in-a-conversation.md))
