# ADR-0119: Every request, and finding one again

- Status: accepted
- Date: 2026-12-22

## Context

The cards beside the sphere (ADR-0094) left a day after an answer was read, 40 of them at most. What was asked
before that was in Activity, a list of runs made to see what Bragnan did, not to find what one had asked. People
who come back to something after a month remember neither its topic nor its words.

## Decision

**The cards stay.** `cards_hours` takes 1 month, 3 months and 0, for good, which is what applies to whoever chose
nothing. The first 40 come at once and the others as the person goes down the column, up to 400. The live stream only
sends the first ones: the rest does not move by itself.

**One window has every topic**, opened from the cards: a table, cards, or bubbles whose size is the number of
requests. The server sorts, filters and counts (`GET /runs/topics`), so that the browser never holds them all. The
table uses TanStack Table, which later screens with tables will share. The bubbles are buttons placed by a
small function of our own: they are read by a screen reader and reached with the keyboard, which a canvas is not.

**Two ways to find a request**:

- **By its words** (`GET /runs/search`): every word is in the question, the answer or the name of the topic. No
  model, and an answer at once.
- **By asking Bragnan** (`POST /runs/find`): what the person remembers, in their own words. It is a request of its
  own, with three tools that only read (`find_requests`, `search_conversations`, `recall`). It is followed, stopped,
  limited and paid for like any other, so budgets need nothing new. It is private (ADR-0118): in no list, and
  deleted a day later. Its answer is one line per request with the reason it fits, which the screen shows as
  results.

`find_requests` is also a tool of ordinary requests: "find where we talked about the boiler" works in the
conversation, in the terminal and in a chat app.

### Deleting a request (amended on 2026-12-25)

A person deletes a request of theirs for good, with its answer, its steps and its helpers (`DELETE /runs/{id}`), from the menu
of the message, the terminal, or by asking the assistant (`delete_requests`, which lists what goes and asks every time,
unless the person decided otherwise).

- **One request, not the rest of the conversation.** Those before and after it stay. A conversation or a topic left empty goes with
  the last one; a topic that was pinned stays.
- **The model no longer reads it.** The words of the topic used to file requests are counted again, and a summary of the conversation
  that covered it is written again when it is next needed.
- **What it made stays**: files, tasks, and what was remembered. Each has its own way to be deleted, and somebody who removes a message
  does not expect to lose a file. What it cost stays too, without the request, or a budget could be emptied by deleting.
- **Not while it is at work**: it is stopped first. Several are deleted together or not at all.

## Consequences

- An instance that is updated shows more cards than before: those that left by age come back, not those
  that were put away.
- The search by words reads the text of the messages without an index of its own. It only reads one person's
  requests, which is fast enough for tens of thousands; an index can come when someone needs it.
- Private requests and those of helpers, automations and other apps are in none of these lists.
