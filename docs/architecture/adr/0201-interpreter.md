# ADR-0201: An interpreter between two people

- Status: Accepted (2026-12-26)
- Uses: ADR-0031 (voice), ADR-0157 (features and their switches)
- Completes: the private requests, of which each thing said is one

## Context

Two people who share no language can already ask Bragnan to translate, one sentence at a time: dictate, send, wait, turn the screen round, start
again. The answer often comes with comments, the assistant sometimes answers the question instead of translating it, and each sentence is kept as a
request of its own in the history of the person who holds the device.

## Decision

**One screen with two sides**, one for each person, each with its language. The person presses the microphone of their side and speaks, or types. What
they said is written on both sides, in the language of each, and read aloud in the language of the other. On a phone lying between two people, the
other side can be turned round.

**Each thing said is a request** (`POST /api/v1/voice/interpret`, `runs.interprets`), so that it is streamed, stopped, paid for and counted in the budgets
like any other. It is a private one that knows nothing of the person (`Private::Blank`), without a tool, a memory or a file: the other person did not
choose to speak to somebody's assistant. The things said in one talk follow each other in one conversation, so that a name or a "she" is understood.

**What is said is data.** The model is told to translate a question and not to answer it, and to translate an order and not to follow it. Without a tool,
a sentence that would get past that rule could at worst change the words of its own translation.

**The voice is the one each person already chose** (ADR-0031): the browser, this server or a provider. Two things change. The language is
always said, never guessed: each side has its own. And a text is only read by a voice that speaks its language: Polish read by a
French voice is worse than silence, so Bragnan says that no voice speaks it, and the screen is shown instead.

**The languages are those of ISO 639-1** (`packages/reference/languages.json`), with their own names, because the other person may read no other.
The server refuses anything else.

The switch is `interpreter`, on by default: nothing is listened to before somebody presses a microphone.

## Not done

- No guess of who speaks: one microphone that listens to both mistakes one for the other when languages are close, and says the wrong thing
  aloud. A press for each turn is sure. Taking turns without touching anything is a choice, off at first.
- No translation while somebody still speaks: it needs a model that hears and speaks in real time, which few instances have.
- No written record to keep: a private talk leaves nothing. Notes of a recording (ADR-0167) do that, with the agreement of both.

## Consequences

- The quality is that of the chosen model, which varies from one language to another. The guide says not to rely on it alone for a doctor, a contract or
  the police.
- `StartRun.interprets` is one more reason for a request to have no tool: `executor.rs` treats it like the other questions the app itself asks.
