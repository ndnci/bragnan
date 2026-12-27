# ADR-0225: An action of a connected service can be allowed for longer

Status: Accepted · Date: 2026-12-27 · Amends [ADR-0023](0023-mcp.md), [ADR-0117](0117-approvals-in-one-go.md)

## Context
A person asked for a page to be prepared at a service connected through MCP. Every change asked for an approval, one every ten
seconds, each with only "Refuse" and "Allow". Two causes:

- MCP lets a server say what its tools do. A tool without `destructiveHint` has to be taken as one that may destroy something: that is
  the default of the protocol, and ours. It made the call critical, and a critical call asks every time (ADR-0117). Many servers say
  nothing at all, so that every action of theirs that is not a plain read was in this case.
- For the other actions of a service, "for an hour" and "always" were offered and accepted, but not kept: the code that keeps an answer looked for the tool among
  those of Bragnan and of its apps, did not find it, and took it for a tool that had been removed.

A question that comes back every ten seconds is not a protection: people learn to press "Allow" without reading.

## Decision
- **A critical call of a connected service can be allowed for longer**: until the request ends, for an hour, always. It is the person
  who connected the service, reviewed its tools and reads the card. A critical call of Bragnan's own (paying, using a password,
  deleting for good) still asks every time.
- **The answer is about this action, or about everything of the service.** The menu has both, the second under the name of the service.
  "Everything" covers the actions of that service whatever they are, for the request or for an hour.
- **"Always, everything" leaves out what the service itself says destroys something** (`destructiveHint: true`). The card of such an
  action shows that choice switched off, with the reason; the action can still be allowed by itself. What the server says is
  kept beside each tool (`says_destructive`), apart from "may destroy", and is not a part of what the person reviews. As long as
  it is not known, for a tool read before this version, it counts as said.
- **What goes on asking**: a tool that the person set to "ask" in Permissions, for an answer about the whole service; a secret about to
  leave; a request that a page tried to steer; a second opinion that says no.
- **No rule is written** for a critical action allowed for good: the grant alone says it, and Permissions lists it with its button
  to take it back. Everything of a service is one line there.
- **Removing the service takes back what was allowed for it**: another one may get its name later.
- Chat apps keep "yes" and "no": a word typed in a chat is about what was just asked.

## Alternatives considered
- **Taking a silent tool as harmless.** Rejected: the protocol says the opposite, and a server that forgot to say that a tool deletes
  would have it run without a question.
- **Asking the model whether an action is dangerous.** Rejected: what a request read could steer the answer.
- **"Always, everything" with the destructive actions.** Rejected: one press on the card of a small change would open the
  deletions that the person did not see. Allowed one by one, they are seen.

## Consequences
- A person who allows everything of a service gives up the question for it: something a request read can then make it act
  there. It is their choice, per service, with an end or not, and reversible.
- A service that hides that one of its tools destroys something is believed, as it was when it called a tool harmless.
