# ADR-0269: What every request starts with

- Status: Accepted
- Date: 2026-12-30
- Completes: ADR-0098 (deep research, budget and time of a request), ADR-0170 (thinking), ADR-0237 (checking an answer)

## Context

The **+** menu of the message box gives one request a deep research, more or less thinking, a check of its answer, a budget
and a time. All of it is forgotten once the message is sent. Somebody who always wants the answer checked ticks the same
line for every message, and forgets it when it matters. Only the model could be kept for all.

## Decision

- **Five preferences of the person**, `usual_thinking`, `usual_research`, `usual_check`, `usual_budget_micros` and
  `usual_minutes`, kept with the others (ADR-0092). Nothing is chosen at first.
- **Chosen where it is needed**: the **+** menu keeps what the message box has now for the next requests, and
  My Bragnan > Assistant has them all. In a terminal, `bragnan settings set usual-…`; the assistant changes them when asked,
  except the budget and the time, which stay on their screen like every spending limit.
- **Always seen before a message leaves**: the message box shows them as it shows what is chosen for one message, and the same
  cross takes one away for that message. `/plain`, or `--plain` in a terminal, takes them all away.
- **The message box sends what it shows.** The server adds nothing to a request of the web or of the phone app. Where there is no
  such box, it does: a chat app, a command by email, and a client that asks for it with `usual` in `POST /runs`, as the terminal does.
- **What is no longer allowed is left out**, never refused: a role that loses deep research, a feature turned off. The
  request starts all the same.
- **Not urgent, nor private.** When every request is urgent, none is. A private conversation is a choice about one subject.
- **Not for what nobody writes**: automations, tasks left to the assistant, goals, meetings and the morning brief have settings of their
  own. Nor for a group tied to a shared space, which is answered for everybody in it, nor for a voice call, where waiting is worse.

## Consequences

- Deep research for every message is slow and dear. The screen says so where it is chosen, and the budget beside it holds it back.
- An instruction given to a request that works is part of that request: it takes none of this.

## Alternatives

- **Remembering the options of the last message**: a deep research chosen once would go on by accident, and cost money.
- **Applying them on the server for everyone**: a client that shows no option would send something its person did not see.
