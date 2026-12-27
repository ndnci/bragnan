# ADR-0223: Fewer stops at a limit

Status: Accepted · Date: 2026-12-27 · Amends [ADR-0098](0098-request-limits-and-deep-research.md),
[ADR-0134](0134-learning-from-corrections.md)

## Context
At a limit of the instance, a request waits for the person with what it found (ADR-0098). That is right the first time.
Somebody whose requests are often long presses **Give it more** several times a day, and work left alone for the
night is found stopped after ten minutes. Nothing noticed that the same limit came back, and nothing said which
setting would help, or who could change it.

## Decision
1. **A limit that keeps stopping somebody is noticed.** A request remembers the limits that stopped it
   (`runs.limits_met`). Three different requests of one person stopped by the same limit within seven days, private ones
   left out, make a proposal: the fourth kind of the habits of ADR-0134, with its own switch (`corrections_limits`).
2. **The values come from what those requests used**: a quarter more than the most of them, half as much again at least,
   five times the present value at most, rounded to a number people would choose, inside the bounds of the setting.
   The other limits of the same setting that they would have met next are raised with it, so that the next stop is
   not one step further. A request counts only if the limit would still stop it today.
3. **It is a proposal, in the inbox and under the request at its limit.** Accept it, choose other values, or keep the
   limit. Who may change the limits (`models`) saves them, through the code of the setting's screen; anybody else sends
   them to the administrators as an ordinary proposal (ADR-0140). A no is for good while the limit keeps its value.
   A person sees the value of the limit that stopped them, whatever their role: it is why their request waits.
4. **A request can go on by itself.** Each person chooses how many times (1, 2, 3, 5 or 10; **never by default**, because it spends).
   At a limit of the instance, the request is queued again with those limits once more, as after **Give it more**, and says
   so (`run.limits`, `by: itself`). After the last time, it waits and the person is told, as before.
   - The count is of the request (`runs.went_on`), written in the same statement that lets it go on: a worker that restarts
     never starts it again (ADR-0127).
   - Only the limits of the instance: the budget and the time the person gave, a cost that is unknown, and the budgets of
     the role and of the instance stop it as before.
   - Automations, goals, tasks left to the assistant and requests from a chat go on too, then end with what they have:
     they are the work people leave alone.
5. **The administrator has the last word**: `BRAGNAN_GO_ON_ALONE` (Administration, Shared models) is the most times anybody
   may choose, or `off`.

## Alternatives considered
- **Higher limits for everyone by default.** Rejected: an ordinary question would be allowed to spend like a long work.
- **Raising the limit without asking.** Rejected: it changes what every request of the instance may cost.
- **Going on without a number.** Rejected: nothing would end a request that goes round in circles slowly enough.
- **A model that decides whether to go on.** Rejected: a call that costs, for an answer a number gives.
