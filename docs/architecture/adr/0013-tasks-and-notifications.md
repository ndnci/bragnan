# ADR-0013: Tasks and the notification inbox

Status: Accepted · Date: 2026-12-08

## Context
The agent must keep track of things to do with the user, and sometimes with the people they share
a workspace with: a family's errands, a small team's project. People and the agent both create and
change tasks, so every change has to say who made it. The agent must not fill the list with work
nobody asked for. Reminders and assignments have to reach people without becoming spam, and a
retried background job must never notify twice.

## Decision

### Tasks belong to a workspace
- A task belongs to one workspace. Every member reads it. Owners, admins and members change it.
  Viewers only read, though they can set personal reminders. Row-level security enforces this
  through `app_can_write(workspace)`; the API and the agent's tools call the same functions, in the
  caller's scope.
- Lists and projects (`task_lists.kind`) group tasks. A task without a list is in the **inbox**.
  Deleting a list does not delete its tasks: they go back to the inbox.
- Subtasks are tasks with a parent in the same workspace. A task can never become its own
  ancestor. Subtasks follow their parent when it moves to another list, and are deleted with it.
- Dependencies say that a task waits for another one in the same workspace. Cycles are refused.
  A task waiting for an unfinished one is **blocked**: this is computed, never stored, and such a
  task cannot be marked done until its dependencies are finished or removed.
- Labels are per workspace, with unique names (case-insensitive).
- Assignees must be members of the workspace (checked by a trigger). A task can also be assigned to
  the agent.
- Due dates are either a day (all day, stored as the start of that day in the user's time zone) or
  an exact instant. The interface reads and writes both in the time zone of the user's profile.
- Links point to runs, memories, documents, people, topics or web pages (http and https only).
  The caller must be able to see a target to link it. A link never gives access to its target.

### Attribution and review
- Every change is recorded in `task_events`, with the person or the person's agent and the run
  that acted. Notes are recorded as "edited", never copied into the history.
- The agent creates a task directly only when the user asked for it (`user_requested`). Otherwise
  the task is **proposed** (`needs_review`): it waits in the Tasks panel until a person accepts or
  dismisses it.
- Deleting is a sensitive tool, so the agent always asks first. A deletion leaves an audit entry
  with the task id and the number of tasks removed, never their titles.

### Notifications
- One inbox per user. A notification has a kind (`area.event`), a short title, an optional body,
  a subject (`{"kind": "task", "id": …}`), a priority and two keys:
  - `dedup_key`, unique per user, so a producer is idempotent: a retried job or a repeated request
    never notifies twice;
  - `group_key`, so a burst of the same kind can be folded together.
- Producers notify inside the transaction of the change that causes the notification, through
  `app_notify`. Nothing is announced for a change that was rolled back. `app_notify` only notifies
  oneself, or people who share a workspace with the caller. Background jobs use the system path.
- Reminders belong to the person who set them, even on a shared task. The worker delivers due
  reminders every minute. Each notification is keyed by its reminder, and the reminder is marked
  sent in the same transaction, so it is delivered exactly once. Reminders of finished or
  cancelled tasks, or of people who left the workspace, are closed without notifying anyone.
- Assigning a task to someone else notifies them, unless the task is already finished.
- The inbox also shows the approvals waiting for the user, so an action can be answered without
  going back to its run.
- Read notifications are deleted after 90 days, the others after a year (see
  docs/security/data-retention.md).

## Consequences
- Shared tasks work for families and small teams without a separate permission system: workspace
  roles already say who reads and who writes.
- Delivery channels other than the inbox (email, web push, Telegram), per-channel settings and
  quiet hours are added on top of this table: the inbox is the record, and channels are only
  deliveries of it.
- Recurring tasks and schedules are automations (T-002). They create tasks and notifications
  through the same functions.
- Attachments arrive with file storage (S-*), as a new link kind.
