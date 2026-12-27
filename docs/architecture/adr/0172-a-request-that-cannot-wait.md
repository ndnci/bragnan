# ADR-0172: A request that cannot wait: the person's others let it go first, and go on by themselves

- Status: accepted
- Date: 2026-12-25
- Amends: ADR-0098 (what a request is given), ADR-0142 (what a request waits for)

## Context

A person's requests work side by side, up to four at once and five in progress. When one cannot wait, all they could do was
pause the others one by one, then remember to continue each of them. With five in progress, the sixth was even refused.

## Decision

- **A request can be urgent**, when it is sent ("+" of the composer, `--urgent`, `/urgent`) or while it works (the menu of the message,
  `bragnan requests urgent`). Only the person says so: the assistant knows that it exists and where, and never decides it.
- **The person's other requests let it go first.** Each stops between two steps, never in the middle of an action, with
  everything it did, as when the person pauses it. One that had not begun waits.
- **They go on by themselves** once the urgent one is over, however it ended, and also while it waits for the person: for an
  approval, at a limit, or paused. When it works again, they let it go first again.
- **Which ones stop is the person's choice** (My Bragnan, Assistant): all of them (at first), only as many as it takes for the
  urgent one to start at once, or none, which turns urgent requests off. With "only as many", automations stop first,
  then what did the least.
- **Letting another go first is not being paused.** The request says which one it lets go first, with "Go on now". Its card
  says that it waits for its turn, in no colour that calls for the person.
- **What the person decided by hand stays.** A request they paused stays paused. One they made go on all the same does not give way
  again. One they pause while it gives way stays paused after the urgent one.
- **Two urgent requests work side by side**; the others wait for both.
- **It never passes in front of somebody else.** On a shared instance, the places and the queue between people do not change.
- **Nothing is retried.** `runs.gives_way_to` names the urgent request; whatever ends it, or makes it wait, lets the others go on in the
  same transaction. What a stopped server left in between is found by the sweep that already looks for lost requests.

## Consequences

- A request that is taken up again had a second job in the queue when its first one had not begun. Both could work on it
  at the same time. `forget_waiting_run_jobs` replaces the first: a request has one job.
- A long request that gives way takes a little longer than the wait: the step it was at is not lost, and its model reads the
  conversation again.

## Considered

- **Refusing nothing and pausing nothing, with a higher place in the queue**: an urgent request would wait for four long ones, and on a shared
  instance it would pass in front of other people.
- **Letting the assistant decide what is urgent**: everything would be, or a web page could say that it is. Since [ADR-0230](0230-advice-under-an-answer.md),
  a message whose own words say so gets a button, which only the person presses.
- **Stopping the others at once, in the middle of a step**: an email half sent, or a purchase nobody knows the end of.
