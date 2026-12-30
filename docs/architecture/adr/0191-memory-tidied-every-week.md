# ADR-0191: The memory tidied every week

- Status: Accepted (2026-12-25); how often it is done is changed by ADR-0256
- Uses: ADR-0095 (a request of its own, outside of the conversations), ADR-0127 (nothing without an end), ADR-0157 (a switch for
  each feature)

## Context

A memory is written as conversations go, one fact at a time. The same thing said twice in other words makes two memories,
unless both have the same key. Search then gives the model two lines for one fact, sometimes an old one beside a new one,
and the list that people read grows until they stop reading it.

## Decision

### Finding costs nothing, judging is one request

Once a week, the server compares a person's memories with each other: by the words they share, and by their vectors when the
instance has a model for them. No model is asked for that. Only the groups that look alike go to the person's model, in one request
without any tool: 12 groups of 5 memories at most. It says for each group whether they say the same, contradict each other, or
differ. Nothing alike, no request. A pair that was looked at is not looked at again until one of the two changes.

What is over needs no model either: a memory whose date passed 30 days ago, or a guess noted once and unused for 90 days. Important
memories are left out.

### Proposed, not done

By default everything waits for the person, at the top of Memory. They may let Bragnan put together at once what says the same. They
cannot let it forget: a memory that goes is gone for good, and no saving is worth a wrong one.

Two memories that contradict each other join those already settled under **To review**: there is one place for this question.

### What the model answers is checked

The new text must hold in a memory, look like no secret, and have no number that none of the originals had: a rent, a date or a street
number is where a wrong word costs most. A memory is in one verdict at most. Anything else is dropped without a word, and the
memories stay as they are.

What comes from a document or from another assistant always waits for the person, whatever they chose: a text written by somebody else
could be made to look like a fact, and to change it.

### Put together, and taken apart

The new memory takes after the most trusted of its originals, then the latest. It is shared only when all of them were, and as private as
the most private one. It belongs to a document only when all of them come from that one. The originals stay behind it, out of the
searches: for 30 days one button brings them back, and forgetting the new one forgets them too.

## Consequences

- One more request a week for each person with alike memories, under the same budgets as the others, and shown where such requests are.
- Vectors in several models are compared only within the one that is used.
- A person with more than 1500 memories has the latest 1500 compared.
- Proposals are not in a backup: the next look finds them again. What was put together stays so, and can no longer be taken apart after
  a restoration.

## Considered

- **Putting together when a memory is written**: a request at each memory, in the middle of an answer. The key of a fact already covers
  the simple case.
- **Doing it all without asking**: people find out that something changed by missing it.
- **Forgetting what is seldom used**: an allergy is seldom used.
