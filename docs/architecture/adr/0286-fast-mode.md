# ADR-0286: Fast mode, and what a request works with

- Status: Accepted (2026-12-31)
- Amends: ADR-0098 (limits of a request)
- Uses: ADR-0170 (thinking), ADR-0193 (goals), ADR-0237 (check before answering), ADR-0269 (usual options), ADR-0283 (a switch for the conversation)

## Context

A request can be given more: a deep research, a check, more thought, a goal. Nothing gives it less time. A person who wants a good answer now, not
a complete one in half an hour, can only stop it, and loses what it found, or wait until it reaches a limit, where it waits for them.

Quick thinking is not this: it changes how long the model thinks at each step, not how many steps there are, and the steps are what takes the time.

Once a request was sent, nothing on screen said what it had been given. Somebody who found it long could not tell whether they had asked for a deep research.

## Decision

### Fast is a way to work, not another model

The model stays the one the person chose. With `runs.fast`, the request:

- is told to answer from what it knows when that does not change, to make its searches in one call, to open only the pages that decide, and to say what it did not check;
- has no helpers, no plan to keep, no deep research, and no check of its answer. It thinks as little as its model can;
- has 8 turns, 20 actions and 3 minutes of work. The limits of the instance and of the person stay in force where they are lower.

At any of these limits it does not wait for anybody: it writes its answer with what it has, in the same way as **Give me what you have** (ADR-0098).

What it does for the person is unchanged: the same tools, the same rules, the same questions before it acts.

### At any moment

The switch works on the request on screen. Turned on after more than three minutes of work, the next thing the request does is its answer. A request that waits at a limit of the
instance answers too. Turned off, the request has its ordinary limits again.

### What takes time replaces it, and the other way round

Of fast mode on one side, and a deep research, a goal, a check or deep thinking on the other, the last one chosen stays. When both arrive in one call of the API, the
deep research or the goal goes first: they are the costlier to lose.

### Offered after ten minutes of work

The time counted is the time worked, not the time spent waiting for the person. The message says how long it has worked and what the answer will lack. Nothing changes without a press.
It comes before the note about a slow server (ADR-0127), which helps only whoever runs it.

### What a request works with is above its question

Labels, on the web and the phone, for as long as the request is kept. They say who turned a deep research on, and why.

### On by default, off in one place

`feature_fast` is on. Turned off, the switch, the command and the offer go away, and requests at work take their time again.

## Consequences

- A fast answer can be wrong where a complete one would not be. The switch and the answer both say that less was checked.
- The three minutes are those of the request: a page that takes one minute to answer is waited for, up to its own limit.

## Rejected

- **Making every request faster by the same means.** Ordinary requests would lose what makes their answers reliable. What made them long for no reason is repaired apart.
- **Fast by itself after ten minutes.** The person may have left it to work on purpose.
- **A smaller model for fast requests.** It would change the quality in a way nobody chose, and cost a second model to configure.
- **A slider between fast and deep.** Three points with a name are easier to choose than a position on a line.
