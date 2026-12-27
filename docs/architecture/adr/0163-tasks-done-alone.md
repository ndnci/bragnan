# ADR-0163: Tasks the assistant does alone

- Status: accepted
- Date: 2026-12-25
- Amends: ADR-0013 (a task left to the assistant was a mark, and started nothing)

## Context

A task could be marked "For Bragnan". Nothing started from it: one had to open a conversation and ask. People expected the
opposite of a thing they had left to somebody.

## Decision

- **Leaving a task begins it**, as soon as possible or on the day it is due. What stands between the task and its request is
  written in a table of its own, `task_works`, one line for each task: who left it, when it starts, where it stands. A task
  marked before this change has no line, and nothing starts it by surprise.
- **It is an ordinary request**, with the trigger `task`, in a topic of its own and linked from the task. Approvals, budgets,
  roles and the limits of a request are those of any other. It is told that nobody is there to answer.
- **It ends in "to read", never in "done".** Only the person marks the task done, and the tasks that wait for it start after
  that. The request itself is refused when it tries.
- **One at a time for each person**, the most urgent first, and 20 in 24 hours. Without a budget left, it waits.
- **A request that began is never begun again by itself**: it may have sent or bought something. One that could not be
  started is tried 3 times, then given up and said (ADR-0127).
- **In a shared space, it works only as the person who left it**, and not after somebody else changed the title, the notes, the
  subtasks or the links: their words would be carried out with the rights of another.
- **The assistant can take a task**, with a tool that asks each time. An automation, or a task being done, cannot: it
  would make work for itself without end.
- **Two switches**, both on at first: `feature_tasks_alone` for the instance and `tasks_alone` for the person. Nothing starts
  without a task that somebody left.

## Consequences

- Each task left is a request to a model, with its cost; the screen says it.
- A look every minute at an indexed table, in the jobs that can wait: a server that suffers leaves it for later.
