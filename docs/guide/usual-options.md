# What every request starts with

If you tick the same option in the **+** for every message, choose it once: each new request then starts with it.

You can keep how much Bragnan [thinks](models.md#how-much-it-thinks), a [deep research](deep-research.md), the
[check of the answer](answers.md#check-before-answering), [everything accepted](accept-everything.md), [fast mode](fast-mode.md), and a [budget and a time](deep-research.md). Nothing is kept at first.

## Choose them

- **From the message box**: choose your options in the **+**, then **Keep for the next ones** in the same menu.
- **From the settings**: **My Bragnan → Assistant → What every request starts with**.
- **Ask Bragnan**: "always check your answers before you give them". It cannot change the budget and the time, nor accept everything for you: these are on that screen.
- **In a terminal**: `bragnan settings set usual-thinking deep`, `usual-check true`, `usual-research true`, `usual-accept-all true`, `usual-fast true`, `usual-minutes 30`.

A deep research for every message makes even a small question long and expensive. A budget holds it back.

## For one message

The message box shows them before you send. The cross of one takes it away for this message only, and `/plain` takes them all away. The
next message has them again. **Accept everything** is about the whole conversation: its cross takes it away there. To keep none any more, take them all away, then choose **Start with no option** in the **+**.

`bragnan ask --plain` and `/plain` in `bragnan chat` do the same in a terminal.

## Where they apply

| Where | Do they apply? |
|---|---|
| The web app, the phone app, the terminal | Yes |
| Your chat apps, and commands by email | Yes, although nothing shows them before you send |
| A group tied to a [shared space](chat-apps.md) | No: Bragnan answers everybody in it |
| Automations, tasks left to Bragnan, goals, the morning brief | No: they have their own settings |
| What you add while a request works | No: it is part of that request |

**Urgent** and **private** are never kept: they are about one message.

What an administrator turned off, or what your role no longer allows, is left out, and the request starts all the same.
([ADR-0269](../architecture/adr/0269-what-every-request-starts-with.md))
