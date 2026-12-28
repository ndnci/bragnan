# ADR-0117: Similar requests are asked together, and one answer can cover them all

Status: Accepted · Date: 2026-12-22 · Amends [ADR-0009](0009-tools-policy-and-agent-loop.md),
[ADR-0039](0039-outside-content-raises-the-bar.md), [ADR-0109](0109-opening-addresses.md)

## Context
A request that reads the web opens many addresses. Each asked by itself, one after the other: the run stopped, waited for an
answer, opened a page, stopped again. "Always" did not exist there (ADR-0109 removed it, since it changed nothing), and
"this site, for this request" did not help when every address was on another site. People answered the same thing ten times,
which teaches to press "Allow" without reading.

## Decision
- **Calls of the same kind in one turn ask at once.** A kind is one tool, or, for addresses nobody gave, any address whatever the
  tool and the site. When a call has to ask, the calls after it in the turn that would ask for the same kind join its card, up to
  twenty. One notification, one message in a chat app. The person answers for all of them, or opens them one by one. The run goes
  on when none waits any more.
- **"Allow" has an arrow**: this time, until this request ends, for an hour, always. Beyond this time, the answer is about the kind,
  not about the site or the arguments on the card, and the menu says so in words. It settles at once whatever else of that
  kind is waiting.
- **These answers are kept apart from the rules** (`approval_grants`). A time that ends leaves the person's own rule as it was; before,
  "for 24 hours" replaced an "always ask" for good. "Always" also writes the rule of the tool, where Permissions shows it. Permissions
  lists every answer that outlives its request, each with a button to take it back. Changing the rule of a tool forgets them.
- **"Always" exists again for what is asked because of outside content.** It is now honoured: the next request that has read a web page
  does not ask either. The person decides it, on a card that says that an address can carry data out.
- **Everything, for this request or an hour**, since the addendum of [ADR-0195](0195-second-opinion.md): never for good, and never what puts something at stake.
- **Critical calls are out of all this**: asked one by one, every time, never covered by an answer. *Since
  [ADR-0225](0225-longer-answers-for-connected-services.md), those of a service the person connected can be.*
- **When the third address is asked for and nothing lets the request search the web, the card says so**, with a button to choose a search
  service for whoever may, and "ask an administrator" for the others. Guessing addresses is what makes it ask so much.
- The API still takes `site` and `day`, that older phone apps send.

## Alternatives considered
- **One card for everything that waits, whatever the kind.** Rejected: "Allow" would cover an email and an address at once, and
  nobody reads a list of different things as one decision.
- **A family of tools as a kind** (everything that deletes, everything that sends). Rejected: "always" on a small thing would open a big
  one that the person did not see.
- **Asking about the whole plan before starting.** Rejected: the model does not know yet what it will open.

## Consequences
- A person who answers "always" for addresses gives up what ADR-0109 protects, for themselves only: a page that steers the assistant could
  have it open an address holding what the request knows. Paying, using a password and deleting for good keep asking.
- Another program that acts through the MCP endpoint, or the interface of an app, is not covered by these answers: only the
  assistant is.
