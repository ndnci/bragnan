# ADR-0249: Going on from the work that was left, and helpers that give what they have

- Status: Accepted (2026-12-29)
- Amends: ADR-0098 (deep research), ADR-0109 (addresses nobody gave), ADR-0123 (helpers)
- Uses: ADR-0223 (limits), ADR-0232 (notes of a long work)

## Context

Somebody asked Bragnan to compare destinations, with deep research. It took an hour and thirty-five minutes, and was then told to go on and finish: one hour and
eight minutes more. Another assistant answered in five. Read from the two requests:

- The web took about five minutes in all. The rest was some 220 calls of the model, ten seconds each.
- The second request spent ten minutes and 37 searches in the conversations looking for its own earlier work, and did part of it again. From one request to the
  following one, only the messages pass: the plan, the notes and what the helpers gave stayed behind.
- The helpers worked one or two at a time, and a request waits for the slowest: one took 17 minutes.
- The instructions of a deep research asked for depth and thoroughness, and never said that somebody waits. The climate of each town was searched, which any
  model knows.

## Decision

**A request is told what was done before it.** When one of the latest requests of the conversation, or of its topic, did a long work, the new one gets its plan, its
notes and the beginning of what each helper gave, about 32,000 characters at most, shared fairly. One tool, `earlier_work`, reads a part whole, or what a request did when
it was stopped before it said anything. It only reads, only in the same conversation or topic, and only what has ended. For a request that was answered, the parts are
only named: its answer is already in the conversation. "Go on" after a work left unfinished is never given to the light model, however short it is.

**A helper has eight minutes, then gives what it has.** It is asked for its answer as at any limit, and its request goes on. It has five turns all the same, for a
model that is slow on the person's own computer. One that writes code has no such limit.

**Readings of the web asked in the same turn are made at the same time**, four at most, as helpers are. They wait for websites and change nothing. The instructions say to
ask together for what does not depend on the rest.

**A deep research aims for a whole answer in fifteen minutes**, and is told when they are over. It gives all its helpers their parts in the same turn, groups
similar cases in one part, and searches only for what changes or decides, not for what a model knows and does not change. It may go beyond, within its limits, for what
would change the answer.

**An address the assistant made up is searched for before anyone is asked.** After outside content, opening an address nobody gave asks the person (ADR-0109), and the
work stops until they answer: a measured request waited there, for a page its model had guessed. Where it can search, the assistant is now told so the first time, for
each site, and looks for the page. If it still wants this address in a later turn, the person is asked as before. Nothing opens that did not open before.

**The answer begins with the answer.** The measured one opened with two sentences in English about what its last helpers had brought back. The instructions
now ask for a last message whole in the language of the person, where what is missing is said beside what it concerns.

## What was measured

The same request (ten destinations compared for a family, with dates, prices and a budget), the same model (DeepSeek V4.1 Flash), on the same
machine, each from an account without earlier requests. One run each: it says the size of the change, not its exact value.

| | 0.25.0 | With this |
|---|---|---|
| From the question to the answer | 62 min | 18 min 30 |
| Stops where a person had to press a button | 4 | 0 |
| Turns, helpers included | 689 | 291 |
| Cost | 0.20 USD | 0.06 USD |

## Consequences

- What is told costs up to about 8,000 tokens, in the part the provider keeps from one call to another: less than one search made again.
- A helper may give a partial answer. It says what it did not find, and its request decides whether that matters.

## Rejected

- *Keeping the whole transcript from one request to another.* It is long, mostly pages that were read, and would fill the context of a small model.
- *A hard limit of fifteen minutes.* Some questions deserve two hours, and the person already has a limit of time of their own.
