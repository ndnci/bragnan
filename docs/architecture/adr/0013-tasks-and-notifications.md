# ADR-0013: Tasks, the notification inbox and its delivery channels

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

### Delivery channels
- The inbox is the record. Email and Web Push only deliver copies of it. Each notification gets
  at most one delivery row per channel (`notification_deliveries`), so a retried job never sends
  twice.
- The worker runs a single job every minute, in three steps:
  - **Dispatch.** Once per notification, the job decides which channels get it and when, from the
    person's settings: channels turned on, per-kind overrides, quiet hours in the profile time
    zone, and the daily digest.
    - Urgent (high-priority) notifications may pass quiet hours.
    - Low-priority notifications, and any older than 12 hours when dispatched, never interrupt:
      they go to the inbox and, when the digest is on, to the digest.
  - **Send.** Each due delivery is taken with a short lease (two workers never send the same
    one).
    - It is skipped when the notification was already read in the app, when one of the same
      group went out on that channel within 15 minutes, or when the hourly limit for that channel
      is reached (10 emails, 30 pushes).
    - Temporary failures are retried after 1, 5, then 30 minutes. After four attempts the
      delivery is marked failed.
  - **Digest.** At the chosen local hour, one email lists what was set aside, leaving out what was
    already read.
- **Email** uses the instance's SMTP relay (`BRAGNAN_SMTP_*`).
  - STARTTLS is required when chosen, and certificates are verified.
  - The password is read from a mounted file or the environment. It is never stored in the
    database or logged.
  - Messages are plain text, in the person's language, and marked `Auto-Submitted`.
- **Web Push** follows RFC 8030, RFC 8291 and RFC 8292, built on aws-lc-rs (already in the
  dependency tree through rustls).
  - Payloads are encrypted for the browser's key, so the push service relays only ciphertext.
  - Requests are signed with the instance's VAPID key. That key is generated on first use, sealed
    by the vault (`instance_keys`) and re-wrapped on key rotation.
  - Requests go through the egress guard: public HTTPS endpoints only, no redirects.
  - A `Topic` built from the group key lets a newer push replace an undelivered older one.
  - Subscriptions the push service reports as gone (404/410), or that keep failing, are removed.
- **Subscription endpoints are bearer capabilities.** The API only shows their host.
  - A browser endpoint belongs to whoever subscribed last on it, so a shared computer never
    shows the previous person's notifications.
  - Signing out removes the browser's subscription.
- Linked chats (Telegram, WhatsApp) are the `chat` channel on the same delivery table (ADR-0022);
  mobile push will be the mobile app's (MO-001).

### Birthdays
- People the user asked to be reminded about (`remind_birthday`) produce a notification on the
  day, from 08:00 local time, and a low-priority one a week before. Each is keyed by person and
  year.
- Birthdays on 29 February are celebrated on the 28th in common years.

## Consequences
- Shared tasks work for families and small teams without a separate permission system: workspace
  roles already say who reads and who writes.
- New channels only add a sender and a channel value: dispatch, quiet hours, grouping, limits
  and retries are shared.
- Push needs a secure context (HTTPS, or localhost). The settings say so when it is missing.
- Recurring tasks and schedules are automations (T-002). They create tasks and notifications
  through the same functions.
- Attachments arrive with file storage (S-*), as a new link kind.
