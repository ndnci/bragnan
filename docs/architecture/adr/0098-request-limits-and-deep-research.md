# ADR-0098: The limits of a request, its own budget, and deep research

Status: Accepted · Date: 2026-12-20 · Amends [ADR-0009](0009-tools-policy-and-agent-loop.md),
[ADR-0096](0096-roles.md)

## Context
A request stopped after 12 model turns and 40 actions, constants of the executor. That keeps an ordinary
question cheap. It is far too little for real research: reading thirty sources, comparing them, checking a
figure again. Stopped there, the request wrote a summary of what it had, and everything else was lost. The
person could not say "this one may cost up to 5 €" or "give it an hour", and helpers worked one after
the other.

## Decision
- **The limits are settings of the instance** (ADR-0083): one set for an ordinary request (turns, actions,
  tokens, helpers) and one for deep research (the same, plus helpers at once and minutes of work). They are
  read by the worker at each request.
- **Deep research is a state of a request**: `person` (asked in the composer's "+"), `agent` (the assistant
  turned it on with its reason, tool `research_mode`) or `never` (the person turned it off: the assistant
  cannot turn it back on). It needs the capability `deep_research`, and an administrator can keep the
  assistant from turning it on by itself. While it is on, the request gets the research limits and a short
  brief of what is left, can share progress (tool `share_progress`, at most once a minute, also sent to the
  chat app the request came from), and helpers run side by side.
- **A request has its own budget and time when the person gives them**, in the composer or later
  (`PATCH /runs/{id}/limits`). The budget counts what the request and its helpers spent and reserved; it is a
  new scope `run` of `budget_reserve`, checked after the role's limit per request. The time counts the
  minutes the request worked, not the minutes it waited.
- **A budget nothing counts against stops the request** (`cost_unknown`), before it spends: its model has no price
  and the service does not say what a call cost, so no amount would ever be reached. It goes on once the budget is
  removed. A service that says the cost of each call (OpenRouter) is believed when the model has no price.
- **At a limit, a request the person waits for pauses with everything it found.** That is a request started
  by a person in the app, not an automation or a chat app. It says which limit it reached, the inbox and a
  notification say so too, and it offers three answers: more of the instance's limits (one more round, each
  limit counted again), a higher budget or more time, or "give me what you have" (`POST /runs/{id}/conclude`),
  which writes the conclusion from what was found without starting anything new. The limits of the role and
  of the administration still end the request as before: nobody here can raise them.
- **Helpers belong to the step that made them** (`runs.parent_step_id`). Consecutive delegations run side
  by side, at most "helpers at once" together. A helper stopped by a pause or a limit is taken up where it was,
  never started again.
- **A long request takes notes.** Past 200,000 characters of work, the older turns are replaced, in what the
  model is sent, by notes the model writes of what was found (`run_notes`); the person's instructions are
  kept word for word. Counts and rules still read the whole transcript.

## Stopping
- **Stop is heard whatever the request waits for**: a tool, the opening of a model call, the answer being written.
  The worker looks for it every second. An action that only reads ends as stopped; one that changes something ends
  as uncertain, since it may have been done. After ten seconds, a request that still has not ended is given up.
- **Pause, "give me what you have" and the time are heard between two actions of one turn**, not only between turns.
- **A request no job works on ends**: at once when the person stops it, and by itself within half a minute when its
  worker stopped too many times (`worker_lost`).

## Places
- **Requests have their own places in the worker** (12), apart from maintenance and memory (4), and **one person takes
  4 of them at most**. Four long researches used to hold every place, and everybody else's requests waited.

## Alternatives considered
- **Higher constants.** Rejected: an ordinary question would be allowed to spend like research, and the
  instance could not choose.
- **Stopping with a summary at every limit.** Kept for automations and chat apps, where nobody is there to
  answer; rejected where the person waits, because the work done is worth more than the summary.
- **A budget set only by the role.** Rejected: the role says what a person may spend at most, not what this
  request is worth to them.

## Consequences
- Requests that waited at a limit stay paused until someone answers; the Attention filter of Activity and the
  request cards show them as waiting.
- A helper started before this change has no step: Activity still finds its step the old way.
