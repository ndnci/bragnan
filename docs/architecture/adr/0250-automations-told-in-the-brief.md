# ADR-0250: Automations told in the morning brief

Status: Accepted · Date: 2026-12-29 · Amends [ADR-0159](0159-a-morning-brief.md)

## Context
Somebody with a morning brief at 07:30 and three automations around that time gets four messages and pays for four requests, each of which reads
the same instructions again. The brief already reads several things and tells them in one message. Nothing told the person that the two could meet, and an
automation did not say on its card whether it usually ends well.

## Decision
1. **The brief tells what an automation asks, when its person wants it.** What it asks is added to the request of the brief, under its name. One message and one
   request. The automation keeps its schedule, its history and its pause: its run takes the request of the brief, with no cost of its own, so that nothing is
   counted twice.
2. **The person decides, in two ways.** A list on the screen of the brief takes those that come at the same time, or within one, two or three hours; a button on
   the card of each automation puts it there or keeps it apart, and wins over the list. At first, nothing is gathered.
3. **Which ones come together is known from their times.** No model is asked. The same rule proposes it: above the list of automations and on the screen of the
   brief until the person answers, in a notice once a quarter at most, and by the assistant when it has just created one that comes within an hour of the brief.
4. **Only what loses nothing by it can be told there**: an automation that asks the assistant something, on a schedule, once a day at most, and tells its answer each
   time. One that speaks only when something is new would lose its silence, and one that signs in to a site has a permission of its own.
5. **It comes alone each time the brief does not come**: on another day, with a brief that is paused, that is turned off for the instance, that failed to
   start, or that began without it. One whose time is before that of the brief waits for it, and no longer.
6. **Eight at most in one brief**, and 24,000 characters of what they ask: the others come alone.
7. **The card counts the runs of the last 30 days**: done, stopped at a limit, failed. One that did not begin is not counted.

## Consequences
- An automation set at 07:00 and told in a brief of 07:30 is heard at 07:30.
- When the request of the brief fails, so do the runs of those it told: each can be tried again, alone, from its history.
- The monthly budget of an automation does not count what the brief spends for it. The budgets of the person do.

## Alternatives considered
- **Each one works alone, and the brief quotes the answers.** Rejected: as many requests as before, and the brief would wait for the slowest.
- **Gathered by default.** Rejected: a message that somebody expects at its time would move by itself.
- **A model that decides what belongs together.** Rejected: it would cost at each look, for what two times already say.
