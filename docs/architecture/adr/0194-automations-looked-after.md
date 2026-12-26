# ADR-0194: Automations that improve and are repaired

- Status: Accepted (2026-12-26)
- Uses: ADR-0039 (outside content), ADR-0066 (programs people approve), ADR-0095 (short readings without tools), ADR-0127 (nothing
  without an end), ADR-0157 (a switch for each feature)

## Context

An automation is written once and then runs for months. Three things go wrong with time. It says the same thing every morning, and
people stop reading it. Its program fails since the site changed, until Bragnan pauses it (ADR-0066), and nobody repairs it. And
its request turns out to be badly put, which its owner sees but does not correct. Besides, some reminders have no time: "when I speak
of the visa, remind me of the photos".

## Decision

### Only when something is new

An automation that asks the assistant can have `only_new`. The request then holds what the person was told last time, between
markers and as data. The assistant compares, and ends its answer with a mark when nothing is new. The history keeps the answer
without the mark, and nobody is told. It is compared with what the person was **told**, never with an answer they did not see:
small changes add up instead of being lost.

The mark counts only for an automation that has `only_new`, and only as the last line.

### A change is proposed, never made

After 5 answers since its last change, one reading without tools looks at the request, the schedule and the last answers. It may
propose to tell only what is new, to run less often, or a clearer request. The proposal is kept in `automation_proposals` with what
changes, before and after, and shown on the automation's screen, where the person accepts or declines. One waits at a time. The person
changing the automation by hand makes it outdated, and accepting checks that the automation is still as it was shown.

An automation whose list of tasks was deleted fails each time. Its tasks are proposed to go to the inbox: a rule, without a model.

### A program that fails gets a new version

After 3 failures in a row, or once Bragnan paused it, one reading gets the program and what its last runs printed, and writes a
corrected version. It waits for the person like any other version (ADR-0066), with a sentence that says why there is one. Only the
code changes: the sites, the permissions, the wakes and what it asks are those the person approved before. Failures that come from
the instance (no sandbox, no internet) are left alone: another program would do no better. Approving a repair starts again an
automation that Bragnan had paused, never one that the person paused.

### Rules on words

An automation can start on words (`words.said`): 20 words or phrases at most, compared whole, without capitals nor accents, with what
the person writes to their assistant. No model reads them. Only their own messages count: not what an automation, a goal, a task or
the assistant writes, and nothing in private mode. The run keeps the word that was found, never the message. Once a day at most,
unless the person says otherwise.

### What was read outside stays outside

The last answers and what a program printed come partly from websites. They reach the reading between markers, as data, without any
tool. A page can thus try to steer a proposal: this is why nothing of it is applied before the person reads the whole change, why a
repair cannot reach a new site, and why the assistant has no tool that accepts a proposal or approves a program.

### It always ends

An automation is looked over once for one series of failures, and at most every 14 days for its answers; not for 90 days after
the person declined. A look is recorded before it begins, so that one that stops the worker is not begun again. The work is one
of the optional kinds of ADR-0127, and each look counts in the person's budget.

### On by default

Nothing changes without the person. The switch of the instance is `feature_automation_care`, and each person has their own in My
Bragnan, Assistant. `only_new` and the words are choices of an automation: they work without the switch.

## Consequences

- One short request for 5 answers at least, and one for a program that breaks.
- A repair can be wrong. The version approved before stays, and the person can go back to it by declining.
- Words are compared as they are written: a plural is another word. The screen and the assistant say so.

## Considered

- **Applying a repair at once** when the sites do not change: a program acts, and what it prints comes from the sites it reads. Nobody
  would have read the code that runs.
- **Asking a model whether a message speaks of a subject**: it would cost a request for every message, for a rule that waits for months.
- **Pausing an automation whose messages are never opened**: Bragnan already proposes to stop sending the messages of a kind that is
  removed unread (ADR-0134).
