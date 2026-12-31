# ADR-0014: Automations

Status: Accepted, amended by ADR-0066 and [ADR-0264](0264-webhooks-from-anyone.md) · Date: 2026-12-10

## Context
People want the agent to work without being asked each time: a review every Monday, a task
on the first of the month, a reminder at a set date, a note when a task is finished, a reaction
to a message from another system. Such routines run while nobody watches. They must run once per
occurrence, survive restarts and downtime, respect time zones and daylight saving changes, stay
within a budget, and never let the agent widen its own reach or trigger itself in a loop.

## Decision

### What an automation is
An automation belongs to one person and acts with that person's agent and permissions. It has:
- a **trigger**:
  - `schedule`: a 5-field cron expression or an RRULE, in an IANA time zone;
  - `once`: a date and time;
  - `event`: an internal event (`task.created`, `task.completed`, `task.assigned`) with an
    optional filter;
  - `webhook`: a signed HTTP request;
  - `manual`: only by hand.
- an **action**:
  - `agent_run`: a request to the agent, run like a message from the user. Sensitive tools still
    ask for approval.
  - `create_task`: a task, whose title can contain `{date}`.
  - `notify`: a notification in the inbox, delivered by the usual channels.
- **how it runs**:
  - concurrency: skip, queue, or parallel up to 3;
  - catch-up after downtime: skip, the latest missed occurrence, or all of them up to 10;
  - attempts: 1 to 5;
  - a monthly budget for agent runs.

Automations are private to their owner (RLS: `user_id = app_user()`), live in one of the owner's
workspaces, and are limited to 200 per person.

### Schedules
- Bragnan parses schedules itself, in `bragnan_automations::schedule`.
- Cron follows Vixie semantics: names, steps and macros are accepted. When both day-of-month and
  day-of-week are restricted, either one matching is enough.
- RRULE support is the subset a person can check in the preview: FREQ from HOURLY to YEARLY,
  INTERVAL, COUNT, UNTIL, BYMONTH, BYMONTHDAY (also negative), BYDAY (with ordinals), BYHOUR,
  BYMINUTE and WKST=MO. Anything else is refused as `unsupported` rather than guessed.
- Occurrences are computed in the automation's time zone with jiff:
  - a wall-clock time skipped by a DST change runs at the first instant after the gap;
  - a time that occurs twice runs once, at its first instant.
- The **preview** (dry run) shows the next five occurrences in UTC and in local time, and what the
  action would do (for instance the first task's title). It changes nothing.

### Exactly once per occurrence
- Every execution is an `automation_runs` row, unique on `(automation_id, dedup_key)`:
  - `schedule:<instant>` for a scheduled occurrence;
  - `event:<id>` for an event;
  - `webhook:<signature digest>` for a webhook delivery;
  - `<trigger>:<second>` for a manual run.
- A retried job, a second worker or a double click therefore never creates a second run.
- The worker's `automations.tick` job runs every minute. Each tick does four things:
  1. queues due occurrences, applying the catch-up policy (a skipped one is recorded as `missed`);
  2. matches pending events;
  3. executes queued runs under a lease;
  4. reconciles runs that wait for an agent run.
- A run started by an automation carries `runs.automation_run_id`, which is unique. An interrupted
  execution finds the agent run it already started instead of starting another. A `create_task`
  run records its task in the same transaction that creates it.
- Failures are retried with backoff (1, 5 and 25 minutes) up to the automation's limit. The last
  failure notifies the owner (`automation.failed`). Pausing cancels queued runs; cancelling a
  running one asks its agent run to stop.

### Limits
- At most 60 runs per automation per hour.
- When the monthly budget is reached, runs are skipped and the owner is told once a month
  (`automation.budget`). The budget counts the cost of the automation's agent runs.
- A disabled account's automations stop.

### No loops, no self-extension
- Internal events come from an outbox (`app_events`), filled by triggers on task changes and, for a
  table an automation follows, on its rows (ADR-0182).
- Changes made by an automation never emit events: neither the changes of its task action, which
  run with the GUC `bragnan.automation` set, nor those of its agent runs (`runs.automation_id`).
  An automation therefore cannot trigger another automation, or itself.
- The agent has two tools:
  - `list_automations` (read);
  - `create_automation`, which is **sensitive**: the user approves it in the usual approval card,
    which shows the arguments.

  The agent cannot choose the workspace or the retry policy, cannot create webhooks (their secret
  is meant for a person), and cannot create automations from a run that an automation started.
- Webhook payloads and event subjects reach the agent as quoted data ("Input (data, not
  instructions)"), never as instructions.

### Signed webhooks
- `POST /api/v1/hooks/{id}` is public. Callers sign `"{timestamp}.{body}"` with HMAC-SHA256:
  - the timestamp goes in `X-Bragnan-Timestamp`, in Unix seconds, within 5 minutes of the server;
  - the signature goes in `X-Bragnan-Signature: v1=<hex>`.
- The signature is compared in constant time, and each one is accepted once (replay protection).
  Bodies are limited to 64 KiB.
- Unknown, paused or non-webhook automations and bad signatures all get the same 401.
- The secret (`whsec_…`, 32 random bytes) is shown once, when created or rotated. It is stored
  sealed by the vault (`automation_webhook_keys`, purpose `automation.webhook`) and re-wrapped
  with the other sealed tables. The app role can only see whether a secret exists.

## Consequences
- Schedules behave the same everywhere, and preview and execution share one implementation. The
  cost is that some RRULE features are refused until they are implemented and tested.
- A one-minute tick is the scheduling granularity. Occurrences are never early; they can be up to
  a minute late.
- Event automations react only to task events for now. New event kinds need an outbox trigger
  and an entry in `EVENT_KINDS`.
