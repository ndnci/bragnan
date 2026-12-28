# ADR-0237: An answer checked before it is given

- Status: Accepted (2026-12-28)
- Amends: ADR-0230 (advice under an answer)
- Uses: ADR-0236 (the work before the answer), ADR-0098 (limits of a request), ADR-0076 (models of a profile), ADR-0157 (features and their switches)

## Context

A model that is asked for a menu of thirty days without pork writes ham on day twelve. The person finds it, says so, and gets another menu with
another mistake. The cheaper the model, the more often. What they asked for can be checked, and nobody does before they read it.

Other assistants have a mode that works until a goal is reached, called "goal" or "loop". Bragnan has [goals](0193-goals.md) for work of several days. What was missing
is for one answer.

What is known of a model that judges itself: asked "is this right?", it nearly always says yes, or changes what was right. It helps when what is checked is
written down first, one thing at a time; when the one that checks does not see how the answer was thought; when a fault has to be shown; and when it stops after
a few turns, since most of what can be repaired is repaired in the first two.

## Decision

**The person chooses it for a request**, "Check before answering" in the **+**, `--check` and `/check` in the terminal, `check` in the API. It is not the default: it
costs more, and shows nothing until it is over.

**Points first.** Three to eight points are drawn from what was asked, one thing each, never a wish of the model's own. The writer is told them before its
first draft, which prevents more mistakes than any correction. When a point forbids something, the words that would show it are listed too, and a plain search
finds them in the draft: a program does not miss the twelfth day.

**A call apart judges.** It gets the request, the points, the draft, what the assistant really did, and what the search found. It does not get how
the draft was thought. It uses the profile's performance model when there is one, else the main one. It looks at every point, and says of one that it does not hold
only with the words of the draft that break it, or with what is missing. Words that are not in the draft are no proof: the fault is left out.

**It ends.** Only what does not hold is corrected, and every point is checked again, since a correction can break another. It stops when all hold, after three
corrections, when a correction repaired nothing, or when the request reaches a limit of its own. **The best draft is given**, not the last, with what still does not hold said
above it. A check that a restart interrupts goes on from where it was.

**A draft is not shown.** The answer would otherwise change under the eyes of the person. They see the points, and which ones hold so far.

**It never stops an answer.** Without points or without a model to check, the answer is given as any other, and it is said that it was not checked.

**Advice proposes it** under an answer to a request with several conditions (`check`, with the ways of ADR-0230).

**A thumb down under each answer** asks what is wrong, in a press or in words, and sends it as the next message, with a check or not. Nothing is counted nor kept apart from
that message: a note that nobody reads is no use to the person who gave it.

## Consequences

- A request that is checked usually makes three calls instead of one, nine at most when it is corrected three times (one list, four drafts, four checks). They count in its budget.
- It checks what was asked, not whether the world is as the answer says. A point such as "the prices are right" holds as far as the actions show it.
- The same model may miss the same thing twice. A performance model of its own in the profile helps.
- An administrator can turn it off (`self_check`, on by default).

## Rejected

- *The name "goal" or "loop".* Goals are something else here, and "loop" tells how it works, not what it is for.
- *For every request.* Most need no check, and the wait would be for nothing.
- *A mark out of ten.* It is not the same from one time to the next, and says nothing to correct.
- *Going on until all is right.* Two wishes that exclude each other never are.
- *Thumbs up and down that are counted.* The instance belongs to the person: what would help is a better answer, now.
