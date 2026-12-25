# ADR-0156: The home screen is arranged as each person likes

- Status: accepted
- Date: 2026-12-25
- Amends: ADR-0082 (the request on screen), ADR-0092 (the answer and its card)

## Context

The home screen shows the sphere and one answer at a time; arrows go to the other questions of the topic. Some people want
to read the whole conversation as it went, by scrolling. Nobody should lose what they are used to.

## Decision

- **An arrangement is a structure of the home screen, chosen by each person** (`preferences.layout`), among those of
  `contracts/layouts.json`, read by the server and the web app. Nobody's screen changes by itself: the first one of the
  list, today's, is what a person has until they choose. The rest of the app is the same in all of them, and so are the
  parts of the home screen: the message box, the cards of the requests, the answer and its steps are never copied.
- **The first other one is a thread** (`presence-thread`): the sphere at the top, and under it every exchange of the
  topic, one after the other. The request of the address stays the one the sphere speaks of, at its place among them.
- **Only what is near the screen is read.** Each exchange keeps its question and its room; its answer is asked for
  within a screen or so of what is seen, and leaves the page further away. Once read, it is not asked for again until the
  page is loaded again. The server gives 200 questions at a time, `before` one of them for the older ones.
- **What is on screen does not move.** The first exchange that starts on screen keeps its place while those around it
  are read or grow. The browsers do this by themselves in different ways, and one not at all: it is done by hand in all of
  them (`lib/threadPlace.ts`), without a library. The place is found again when the page is loaded again.
- **An older question that cannot be read is said there, with a button.** It never asks again by itself (ADR-0127).
- **Everywhere** (ADR-0111): on the screen, in the terminal (`bragnan settings set layout presence-thread`) and by asking.

## Consequences

- Another arrangement is a line of the contract, its texts, and what draws it.
- The phone app has a home screen of its own, which this choice does not change yet.
- An exchange of the thread that is still at work shows its steps; its questions are answered by opening it.
