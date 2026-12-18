# ADR-0071: Calendars

Status: Accepted · Date: 2026-12-18

## Context
Bragnan showed tasks and planned automations in a month view, with no calendar of its own and no
way to see the calendars people already use. People keep them at Google, at Microsoft, on CalDAV
servers (iCloud, Fastmail, Nextcloud) and as published ICS links, often several at once. The
assistant needs to read them, find free time and change events, without being steered by what an
invitation says and without changing anything the person did not approve.

## Decision
- **A crate, `bragnan-calendar`, and three tables** (`calendar_accounts`, `calendar_calendars`,
  `calendar_events`), each with tenant, workspace and user and row-level security on the
  non-bypass role: a person sees only their own. Every person has a calendar kept in Bragnan
  (account kind `local`), made on first use.
- **Four kinds of account.**
  - *Google* and *Outlook* sign in through the OAuth manager (ADR-0024) with the purpose
    `calendar`: the same app registration as the email sign-in, but a connection of its own
    that asks only for the calendar scopes (Google `calendar.calendarlist.readonly` and
    `calendar.events`; Graph `Calendars.ReadWrite`, `offline_access`). A sign-in missing one of
    them is refused. The email account's address is passed as `login_hint`. One combined token
    (`include_granted_scopes`) was not used: a mail connection must not carry calendar rights
    or the reverse, and each can be disconnected alone.
  - *CalDAV*: a server address, a user name and an app password, checked by discovering the
    calendars (RFC 6764 `/.well-known/caldav`, RFC 5397 principal, calendar home) before
    anything is saved.
  - *ICS link*: read only; `webcal://` is read as `https://`.
  CalDAV passwords and ICS addresses (which often carry a token) are sealed with the envelope
  encryption (purpose `calendar.secret`, rewrapped with the others); OAuth tokens stay in the
  OAuth manager.
- **Incremental sync in the worker.** `calendar.sync` runs every two minutes and takes the due
  accounts (a claim of five minutes keeps two syncs of one account apart). Google uses sync
  tokens (`410 Gone` starts over); Graph the delta of a calendar view from 90 days back to 400
  days ahead; CalDAV `sync-collection` (RFC 6578), else the CTag and each resource's ETag, read
  with `calendar-multiget`; ICS links the whole file unless its ETag is unchanged. Accounts sync
  every 10 minutes (ICS every 30); after a failure the delay doubles up to twelve hours. Event ids
  in Bragnan stay the same across full syncs and edits, so links and the agent's references hold.
- **Times in UTC with their zone; series expanded when read.** An event keeps its instants in UTC,
  its own IANA zone (Windows names from Outlook are translated) and, for all-day events, dates.
  Google and CalDAV series are stored as series with their overrides and exceptions and expanded
  for a range on wall-clock times (by our own RFC 5545 code since the addendum below, first with
  `rrule` 0.14.0), then placed in the series' zone with `jiff`, so a 09:00 meeting stays at 09:00 across daylight saving changes. Graph's calendar
  view comes expanded already. A range is capped (400 days, 5,000 occurrences).
- **Writes at the service first.** Creating, changing or deleting an event is sent to the service
  (CalDAV with `If-Match`/`If-None-Match`), then stored; a refusal changes nothing and names the
  calendar and the reason (`read_only`, `auth_failed`…). A calendar the service shares read only,
  and every ICS link, refuses writes. Changing a repeating event changes the series, except in
  Outlook where the occurrence changes; repeating events are not created in Outlook yet.
- **Egress through the guard.** Every request goes through `bragnan_net`. Private origins are
  refused unless listed in `BRAGNAN_CALENDAR_PRIVATE`, the only ones allowed over plain HTTP; a
  CalDAV answer pointing to another origin over plain HTTP is refused, so the password never
  leaves for an unchecked host. Answers are size-limited and parsed as untrusted text.
- **Agent tools.** `calendar_list_events` and `calendar_find_free_time` read the shown calendars
  (or one the person names) and return events as outside content, framed as data (ADR-0039).
  `calendar_create_event` and `calendar_move_event` are sensitive, `calendar_delete_event`
  critical: the policy engine asks the person first, the approval says what changes, and a retry
  after a crash checks what already happened.
- **Interface.** A Calendar place with day, week and month views, the tasks with a due date among
  the events, and **My Bragnan → Calendars** to add accounts and choose the calendars shown.

## Consequences
- The worker holds the sync; the API only syncs an account just added or on **Sync now** (rate
  limited per person).
- Removing an account deletes its calendars and events here and its OAuth connection (revoked
  where the provider allows), and never touches the service.
- Google and Outlook stay off until an administrator registers the app; the page says so and, to
  administrators, what to set (docs/operations/calendars.md).
- Tests run against local stand-ins of Google, Graph and CalDAV (`bragnan_calendar::testing`) and a
  CalDAV and ICS stand-in in the end-to-end run (`apps/web/e2e/fake-calendar.mjs`); nothing reaches
  a real service.

## Addendum (2026-12-18): recurrences expanded by our own RFC 5545 code on jiff

`rrule` and `chrono-tz` depend on `chrono`, which is now unmaintained (RUSTSEC-2026-0543). Series
are expanded by `bragnan_calendar::rrule`, our own implementation of RFC 5545 §3.3.10 on `jiff`
(1.1.1 in `Cargo.lock`, with its time zone database bundled by `tzdb-bundle-always`, so images
without `/usr/share/zoneinfo` still find every zone), and the crate no longer depends on `chrono`.
- Every part of a rule is understood, with the expand and limit table of §3.3.10; every example
  of §3.8.5.3 is a test. Invalid dates (30 February) are skipped, never moved.
- `DTSTART` is always the first occurrence and counts in `COUNT`, as §3.3.10 says, even when it
  does not match the rule (`rrule` left it out then). An `EXDATE` does not give a count back.
- Daylight saving is unchanged: a wall time skipped in spring moves forward by the gap, one
  repeated in autumn is the first (§3.3.5); two wall times that land on one instant are shown
  once.
- Bounds: a rule of 2,000 bytes at most, 100,000 periods looked at per expansion (a rule that
  never gives a date stops), 1,000 occurrences per series and range; without `COUNT` the
  expansion starts at the range instead of the series' start. A rule that cannot be read (an
  unknown part, a part given twice, a value out of range, an `UNTIL` that is not a date, a
  combination §3.3.10 forbids, an all-day series repeating more often than daily) shows the
  first occurrence only.
