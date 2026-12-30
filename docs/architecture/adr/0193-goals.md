# ADR-0193: Goals the assistant keeps at

- Status: Accepted (2026-12-25)
- Uses: ADR-0039 (outside content), ADR-0095 (short readings without tools), ADR-0127 (nothing without an end), ADR-0157 (a switch
  for each feature), ADR-0163 (tasks done alone)

## Context

Long work ends too early: the assistant answers with a part of it, and the person writes "go on" five times. Deep research
(ADR-0098) goes on by itself, but only to search. A task left to the assistant (ADR-0163) is one request, whatever is left at
its end.

## Decision

### One turn after the other, in one conversation

A goal is what is to be reached, how that is known, and a number of turns. It is kept in `goals`, and each of its requests in
`goal_turns`. The turns are ordinary requests with the trigger `goal`, in the conversation the goal was given in: approvals,
budgets, roles and the limits of a request are those of any other, and the person reads and writes there as they like. While
something else goes on in that conversation, the goal waits.

### A check that the worker does not make itself

After each turn that succeeded, a reading aside, without any tool, says `reached`, `go_on` or `needs_person`, with a note for
the person. The assistant is not asked whether it has finished: it would often say yes. The check reads what the person asked
as a proof ("reached when"), the actions of the turn and its answer, and what the check before said, so that a turn that brought
nothing new ends in `needs_person` rather than in a circle.

A check that gives no answer does not mean "go on": the goal is put on hold.

### What was read outside stays outside

Nobody looks between two turns. So:

- the message of a turn holds the words of the person alone. The note of the check, written by a model that read the work,
  reaches the turn after it between markers, as data;
- a turn counts as having read outside content when an earlier turn of the goal did (`policy::read_outside_content`), so what
  asks the person after a page or an email was read still asks them one turn later;
- a goal never gives another goal, an automation or a task to do alone.

### It always ends

Turns: 10 by default, 50 at most. Five goals under way for a person, one turn at a time, 100 turns in 24 hours. A turn
that fails is not made again by itself: it may have sent or bought something. One that cannot be started is tried 3 times.
Whatever stops a goal puts it on hold and tells the person, with the reason and one button to go on.

### On by default

Nothing goes on without a goal that somebody gave, and the assistant asks before it keeps one. The switch is `feature_goals`.

### In the message box (added 2026-12-30)

People did not find goals: they were behind the tasks. **Goal** is now a choice of the message box, like a deep research, on the web, the phone and
the terminal. The message is the goal, and its request the first turn, made in one transaction: a goal that is refused (another one under way in this
conversation, five already, a private conversation) sends nothing, and says why. It has no "reached when": the check reads the message. That
first turn is the person's own request, with the model and the budget they chose for it.

An answer that did a part of long work can also propose it (ADR-0230): the button asks the assistant to make it a goal, with what shows that it is reached,
and the person approves it as before.

## Consequences

- A goal costs its turns, and one small request for each check. The number of turns is on screen before it begins.
- A check can be wrong, in both directions. The screen says so, and **Go on** and **Give up** are always there.
- Going back to a backup starts nothing: goals that were under way are left out, their conversations are not.

## Rejected

- **Asking the assistant itself** whether it has finished: cheaper, and wrong too often.
- **One very long request**: its context fills up, its cost is one block, and nobody can write in between.
- **Going on until the budget is spent**: a goal that cannot be reached would spend all of it.
