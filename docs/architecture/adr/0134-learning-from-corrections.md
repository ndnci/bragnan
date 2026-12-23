# ADR-0134: What a person corrects by hand teaches their assistant

Status: Accepted · Date: 2026-12-23 · Amends [ADR-0116](0116-topics-by-themselves.md)

## Context
Requests find their topic by themselves (ADR-0116), and a wrong one is put right in one click. Nothing came of that click:
the same mistake came back the next day. Someone with a topic for both of their cats and another for one of them had to
move every question about that one. The choice itself was hard to read too: "Move it there" and "Another topic" did not
say which button creates a topic and which one lists those there are.

## Decision
- **A request moved by hand is a correction.** `topic_corrections` keeps, for each request, the topic the person wants and the
  place they refused: another topic, or a topic of its own. The words stay in the message, so deleting the request deletes
  this too. The last choice for a request is the one that counts. The latest 500 are kept.
- **Refusing a proposal counts as well.** "Leave it here" says that the proposed topic was wrong. Closing the note says nothing.
- **Close corrections, four at most, are given to the arbiter**, with the topic chosen and the place refused, as data. Close
  means by the vectors that messages already have for the search of requests, with the thresholds of the router; without a
  model for that, by the share of words in common. Nothing more is computed or sent.
- **One correction is a hint, two that agree are a habit.** When the arbiter does not answer, a habit decides; one alone decides
  only where the scores hesitate.
- **A place already refused is proposed, not taken.** If the arbiter still chooses it for something close, the request
  stays and the other topic is proposed, unless the message names it or the person chose it since for something close.
- **On for everyone, and theirs to turn off.** `preferences.corrections` stops all of it: nothing is learned, and nothing
  learned is used. Under it, one choice for each thing it learns from, `corrections_topics` being the first. Each is a
  preference of its own with `true` as its default, so that one added later is on for who left the main switch on.
- **What was learned is a list**, in **My Bragnan → Assistant**: the request, where it goes, where it does not. Each line can be
  removed, or all of them. It stays readable when learning is off.
- **Private requests teach nothing**: they have no topic, and cannot be moved.
- Merging two topics removes what drew a line between them; the rest follows.

## Alternatives considered
- **A rule written by a model from the corrections** ("questions about Tipou go to…"): readable, but one more thing that can be wrong,
  that costs a call, and that nobody asked to write.
- **Moving the thresholds of the person's router**: it changes every request to repair a few, and cannot be explained.
- **Reading `context_events`**: it already records the moves, but it is a history: it cannot be corrected, nor forgotten line by line.

## Consequences
- The question to the light model grows by a few dozen tokens, only when a close correction exists.
- Other corrections can teach the same way, each with its table, its choice under the switch and its lines in the list.
