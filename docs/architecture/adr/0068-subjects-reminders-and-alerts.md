# ADR-0068: Subjects, reminders and alerts

Status: Accepted · Date: 2026-12-18 · Amends ADR-0013, ADR-0014, ADR-0022 and ADR-0033

## Context
People who let an assistant watch several things for them end up with one long stream: on a
chat app, job application answers, "back in stock" alerts and reminders arrive one after the
other in the same conversation, with nothing to say where each comes from, whether it was read,
or which ones matter now. Turning notifications off for one of them turns them off for all.

The question asked was: how does Bragnan avoid this mixed stream, and can the phone do better,
with reminders and alerts for things that repeat every day?

Bragnan already had the pieces (ADR-0013 notifications with channels, quiet hours, grouping and
an email digest; ADR-0014 automations; ADR-0022 Telegram and WhatsApp; ADR-0033 the phone app),
but every message went out as one item of one list.

## Decision

### Every message belongs to a subject
- A **subject** is either one automation (`automation:<id>`, named after it) or a theme:
  `approvals`, `reminders`, `tasks`, `people`, `files`, `apps`, `system`, `general`. Each person
  has their own subjects (`subjects`, `UNIQUE (user_id, key)`, row-level security on the owner).
- A database trigger files each notification into its subject when it is inserted
  (`notifications.subject_id`), from its kind and what it is about (`subject_key`). Every producer
  (the scoped `app_notify`, the system `notify_system`, the automation engine) is covered
  without changing it, and older notifications are filed by the migration.
- The word is **subject**, not *topic*: "topic" already means a memory context in the interface
  (ADR-0011). The existing `notifications.subject` (what a notification is about, e.g. a task)
  is unrelated and keeps its meaning.
- An automation's finished run sends its result (the run's last assistant message) to its
  subject, so results of different automations never share a thread.

### Per subject, the person chooses how messages arrive
- **At once** (default), **daily digest** at a chosen local hour (default 18:00), or **silent**
  (kept in the inbox, nothing on the phone, chats or email). Quiet hours (ADR-0013) still apply to
  every choice: a digest due during quiet hours waits until they end.
- A digest sets the subject's deliveries aside (`status = digest`, `subject_digest`), then sends
  one message per channel at the most recent digest hour with the messages created before that
  hour, skipping what was read meanwhile. The subject row is locked (`FOR UPDATE SKIP LOCKED`)
  and `last_digest_at` moves in the same transaction, so two workers or a retry never send a
  digest twice. A temporary failure leaves the messages set aside for the next pass. Switching a
  subject back to *at once* or *silent* releases what was set aside.
- The account-wide email digest of ADR-0013 leaves out what a subject digest owns.

### The inbox, the web app and the phone
- The inbox lists subjects with their unread count and latest message, the most recent first;
  a subject opens its messages, marks them read, and shows its delivery choice and its
  automation. The API: `GET /api/v1/subjects`, `GET|PATCH /api/v1/subjects/{id}`,
  `POST /api/v1/subjects/{id}/read`, `GET /api/v1/notifications?subject=`; another person's
  subject answers 404.
- Phone pushes stay content-free (ADR-0033): they carry the instance, notification and subject
  identifiers only, and tapping one opens that subject. A web push's link opens the subject
  (`/?subject=<id>`).

### Chats: one Telegram topic per subject, grouped WhatsApp messages
- **Telegram.** Verified against the Bot API: 9.3 (31 December 2025) added `has_topics_enabled`
  to `getMe` and `message_thread_id` in private chats; 9.4 (9 February 2026) allowed
  `createForumTopic` in private chats. When the bot's owner turns topics on for private chats (in
  @BotFather; `getMe` then answers `has_topics_enabled`), Bragnan creates one topic per subject in each linked private chat on first use, named
  after the subject, and sends into it (`chat_subject_threads`, system path only). Without
  topics, or when a topic was deleted by the person, the message starts with the subject's name
  in bold (an entity, no markup parsing), and a deleted topic's mapping is dropped.
- **WhatsApp** has no threads: messages of one subject due together go out as one message, the
  subject's name in bold first, then one line per message. Outside the 24-hour window the
  approved template (ADR-0022) gets "Subject: title" or the count.
- Both extend the existing channel code (`Outgoing.heading`, `Outgoing.thread`); there is no
  second delivery path.

### Reminders and alerts reuse automations
- A **reminder** ("remind me Thursday at 9 to call the bank") is an automation with
  `purpose = 'reminder'`, a `notify` action and a `once` or `schedule` trigger (every day, every
  weekday, every week, every month, kept at the local hour across daylight saving changes). It
  goes off as `reminder.due` under the **Reminders** subject, which appears from the first
  reminder on. Reminders are hidden from the automations list and managed from the inbox
  (`/api/v1/reminders`); one-time reminders that went off are cleaned up after 7 days.
- An **alert** (a condition watched for the person) is a program automation of ADR-0066 with
  `purpose = 'alert'`: it is approved like any program and its findings go to its own subject,
  marked as an alert.
- The assistant sets them in one sentence: `create_reminder`, `list_reminders`,
  `cancel_reminder` (low risk, the person's own reminders only, refused inside automation runs,
  secrets refused), and `create_automation_script` with `alert: true`.
- Why automations rather than tasks: schedules with time zones and repeat rules, exactly-once
  runs, catch-up, budgets and loop protection already live in the automation engine (ADR-0014);
  a scheduler for reminders would duplicate them. Task reminders (a reminder on a task) stay as
  they are and are filed under Reminders too. A reminder does not create a task the person did
  not ask for.

### Read by itself (2026-12-23)
- A notification has nothing left to say once its matter is **settled** (an approval, a proposed program
  or API, a request to administrators, a limit) or **opened** (a task, a file, a result, a version).
  `bragnan_notify::follow::KINDS` says which for every kind: a kind without a rule fails the tests.
- What asks for a decision is read when it is decided, never when it is only opened. When several people
  were asked, one answer settles it for all of them.
- The screens say what they show (`POST /api/v1/notifications/seen`); changing a task or an automation
  counts as seeing it, so the terminal and the assistant need nothing of their own.
- On by default, and each person can turn it off (`notification_settings.follow`). A push that waits
  is not sent once its notification is read, as before.

### Privacy and isolation
- Subjects, threads and reminders carry `tenant_id`; the person reads and changes only their
  own (row-level security; the only insert allowed to the application role is their own
  Reminders subject). Telegram thread mappings are system-only.
- Logs never contain message content or subject names; outcomes are recorded in
  `notification_deliveries` (`silent` is a new skip reason).
- A Telegram topic's name is the subject's name: it reaches Telegram like the messages already
  do. Phone pushes carry identifiers only.

## Consequences
- Job applications, stock alerts and reminders arrive apart everywhere: in the inbox, on the
  phone, in separate Telegram topics, or headed and grouped on WhatsApp, and each can be quieted
  on its own without missing the others.
- One more trigger runs on each notification insert (one upsert); subject lists are capped at
  300 per person.
- A bot without topics turned on still works, with the subject's name as a heading.
