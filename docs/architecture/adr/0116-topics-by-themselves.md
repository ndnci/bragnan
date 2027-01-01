# ADR-0116: Requests find their topic by themselves

Status: Accepted · Date: 2026-12-22 · Amends [ADR-0011](0011-memory-contexts-and-retrieval.md) and
[ADR-0094](0094-request-cards.md)

## Context
A person asks about their holidays, then about their car, and the second question lands among the holidays. Three
rules made that happen. A message of six words or fewer stayed in the current topic without a look. The card open on
screen gave its topic as an order. And a request sent from an empty screen went on with the last conversation. The
light model was asked only when the scores hesitated, and only by profiles that have one. Measured without a model,
the router put 72 % of messages in the right place among distinct topics, and 42 % among close ones.

## Decision
- **The arbiter is asked for every request a person writes**, except when it can only go on: a word or two, or a few
  words that answer the assistant's question, within five minutes. It is the light model, or the main one without
  it. It has four seconds. Requests of automations ask it only when the scores hesitate, as before.
- **An automation has one topic, which has its name** (since 2027-01-01). What its program found one day, such as the notes of a
  release, said neither what the automation is for nor where the others of its requests are. It is filed by its name, its
  description and its goal; the following requests go where the last one is, moved by the person included.
- **It sees more than titles**: the current topic, the end of the last answer in it, up to five topics found by meaning,
  those whose title is written, and the person's last words in each. The places left go to the topics used last: an
  instance without a model for memory search finds a topic by its words only, so never from another language. All of it is data between quotes; it answers a
  number of the list or `new`, and anything else is ignored.
- **What is on screen is a hint** (`near_context_id`), and so is "new topic": a request about something else leaves the
  open card, and a "new topic" about one that exists joins it. An explicit choice (`context_id`), a `#tag` and a
  pinned topic stay orders. A title inside a sentence is only one more candidate.
- **A request without a conversation stands alone.** It no longer goes on with the last one. Chat apps go on with their
  own conversation, since nobody opens a request there.
- **Earlier messages follow the topic**, not the conversation: a request that joins a topic has what was said in it.
- **It is said, and undone in one click.** `context.routed` carries where the request was (`from`), what is proposed
  (`proposed`) and the title of a topic of its own (`apart`). The bubble shows one line, with one button. Undoing moves
  the request, its answer and what was learned from it, and removes the topic opened for it alone.
- **Three ways** (`BRAGNAN_TOPICS`, in Administration; each person may choose otherwise in My Bragnan): `auto` (default),
  `propose` (it stays, and the other topic is proposed) and `off`.
- Without an answer from the model, the scores decide as before. They never take a request out of the open card
  unless one topic wins clearly, and never when they come from words alone.

## Alternatives considered
- **Better thresholds only**: the scores of close subjects overlap in every embedding model that was measured.
- **Letting the answering model move the request** with a tool: the topic decides what history it is given, so it has to
  be known before.
- **Asking the person each time**: that is the `propose` choice; as a default it adds a click to every change of subject.

## Consequences
- One short call for most requests, a few hundred tokens, counted in the budgets of the person like the others.
- A request waits for that call before its first word; four seconds at most.
- Merging and splitting topics now move the requests too, so that the cards of the home screen follow.
