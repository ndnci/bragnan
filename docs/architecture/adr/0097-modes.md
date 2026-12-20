# ADR-0097: How much the assistant does without asking

Status: Accepted · Date: 2026-12-20 · Amends [ADR-0009](0009-tools-policy-and-agent-loop.md),
[ADR-0039](0039-outside-content-raises-the-bar.md), [ADR-0091](0091-features-on-request.md),
[ADR-0095](0095-learning-loop.md), [ADR-0096](0096-roles.md)

## Context
Every sensitive action asked the person first, on every instance, and the only way out was a rule per tool
and per person. That is the right start for a family or a company. It is a wall for someone who runs Bragnan
alone, on their own server, and wants work done overnight: the request waits for a click, and an action that
asks every time can never be allowed.

## Decision
- **Two levels.** Careful is what existed: ADR-0009 and ADR-0039 as they stand. Free means that the assistant
  acts without asking, the actions that ask every time included.
- **The instance says it twice**: for the people who run it (a role that opens a part of Administration) and
  for everyone else. A role of the instance can say otherwise for those who have it; the provided roles
  follow. Nobody makes or gives a freer role than their own, unless they decide for the instance (`features`).
- **A short list still asks where the assistant is free**: paying, using a secret of the vault, deleting for
  good, and sending or installing something once the request has read from outside. An administrator can take
  each one off, after reading what it risks. Every built-in tool that asks every time is sorted, and a test
  fails when a new one is not. What an app or an MCP server adds and asks every time counts as deleting for
  good, so what nobody sorted asks.
- **Three modes fill the settings in**: careful, free for administrators, free. A mode sets the two levels, the
  whole list, and what becomes of what the assistant learns (applied at once only when free for everyone);
  it can open internet access, the browser and the workshop of the code sandbox. It is compared with what is
  set, never stored: there is no mode to disagree with the settings, and the screen says "your own settings"
  when they match none.
- **Chosen at the start, changed at any time.** The installer asks, the first visit shows its answer and can
  change it, and Administration → Autonomy changes all of it, saying what would change before it does. Careful
  is the answer when nobody gives one.
- **What freedom does not reach.** The person's own rules come first: "ask" and "block" stand. Turning on a
  feature that is off and changing a setting of the instance ask in every mode, because the assistant would be
  widening its own powers. A program for an automation still waits for its owner. Programs connected through
  the MCP endpoint and the interfaces of apps follow the careful rules: the instance trusted its assistant,
  not them.
- **In the database, read at each call.** A change applies to the next action of a request at work, and the
  function that saves it checks the capability itself.

## Alternatives considered
- **Free without a list.** Rejected: the four points are where one mistake cannot be taken back.
- **A mode stored as such.** Rejected: after one change by hand it would be a label that lies.
- **Freedom as an environment variable.** Rejected: an administrator could not change it in the app. The one
  the installer writes is read on the first visit only.

## Consequences
- A free assistant can be misled by what it reads. The fourth point of the list keeps what it knows from
  leaving; inside the instance, it can still change or add things that a page suggested, and Activity shows
  them. The screens say so before the choice.
- Where the assistant is free, a request that read from outside also asks before the actions that ask every
  time elsewhere, such as installing an app, which the careful rules always asked.
- Existing instances stay careful.
