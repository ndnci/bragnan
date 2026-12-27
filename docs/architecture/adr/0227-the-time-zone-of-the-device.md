# ADR-0227: The time zone follows the device, without insisting

- Status: Accepted (2026-12-27)
- Amends: ADR-0111 (one more setting changed the same way in the app, in the terminal and by the assistant)
- Uses: [ADR-0189](0189-what-changes-comes-by-itself.md) (what is planned is read again by itself)

## Context

An account has one time zone, and everything goes by it: reminders, automations, the morning brief, quiet hours, what the assistant calls "today". On the web, the first administrator and
whoever accepts an invitation give the zone of their browser. Two ways of making an account had no browser to ask:

- the installer gives the zone of the server, and most rented servers are in UTC;
- an account made by a company directory gets UTC.

Nothing said so afterwards. A reminder came one or two hours late, and the cause was in a list nobody opens. The same happened to whoever moved to another country.

## Decision

**A zone that nobody chose is a guess, and the account says so** (`timezone_guessed`, written by the server alone). The first device that opens the app gives its own zone, without a question,
and says it in a passing message. Choosing a zone, anywhere, ends the guess.

**A zone that somebody chose is never changed for them.** When the clock of the device does not agree with it, the home screen asks once, beside the sphere and at rest only, after anything more important:
use the zone of the device, or keep the one of the account. Keeping is remembered with the account (`timezone_kept`), so no other device asks about that zone again. Another country asks again, once.

**Only clocks that differ are worth a question.** Two zones are compared by what they show now and in each month of the year to come. Paris and Brussels never ask; London and UTC do, even in winter.
A device that says UTC, or nothing, is not believed: some browsers say it to protect who uses them.

**In the settings, the zone of the device is one press away**, under the list. Choosing by hand a zone that is not the one of the device is an answer too: the home screen does not ask about it.

**What is planned is asked about.** Automations and reminders keep the zone they were made with, because a person may have meant it. When the account changes, Bragnan counts those that still go by the
former zone and proposes to move them: each keeps its hour on the clock. A reminder for one moment that would already be past stays as it is.

**The same everywhere**: the web, the phone, the terminal (`bragnan settings set timezone here`, with `--schedules-from` for what is planned) and the assistant, which says what still goes by the former zone.

## Not chosen

- **Following the device always.** Whoever travels for a week would see every automation move, and move back.
- **A notification, by push or by email.** The person is in front of the app when the difference is found: the question is there, and nowhere else.
- **The country of the network address.** A VPN or a rented server gives another country; the device knows better.

## Consequences

- An account made before this version has no guess written: it gets the question, once, if its clock is wrong.
- The rules are in `packages/client/src/timeZone.ts`, one place for the web and the phone.
