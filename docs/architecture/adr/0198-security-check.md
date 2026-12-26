# ADR-0198: A security check of how the instance is set up

- Status: Accepted (2026-12-26)
- Completes: ADR-0124 (what the server works on), ADR-0127 (Bragnan never exhausts its own server)
- Uses: ADR-0097 (what the assistant may do without asking), ADR-0083 (settings of the instance in the app)

## Context

Health says what works. Most of what makes an instance unsafe works very well: an administrator with a password alone, an account of
somebody who left, a feature that opens a way in and that nobody uses any more, a backup anyone can read. Each of these is on a screen of its
own, and nobody opens them all to compare.

A list of warnings that never empties is not read either. Some of these findings are decisions: a family may well let the assistant act without
asking for everyone.

## Decision

**The checks are in Health**, not on a screen beside it, with a view that keeps only those about security. `bragnan doctor` runs the same ones on
the server. Each looks at the state of the instance in its own database and settings: nothing is sent anywhere, no address is scanned.

**A finding can be left as it is**, by who looks after the server, for the checks about a choice. What was found is kept with that decision,
as counts and identifiers of features. Once something else is found, the check needs care again: accepting two sensitive
features does not accept a third. Such a check has a status of its own, `accepted`, which is never shown as fine. What is about what works (the
database, the disk, the vault keys) cannot be accepted.

**Once a week, administrators get one message** when something needs care that they were not told of. The same finding is said once; it is said
again if it was put right and came back. The switch is `security_check`, on by default: the check is light, and it reads only what
is already there. Turning it off stops the message, not the checks.

**Each person closes their own forgotten access.** Their devices and API tokens that nothing used for 90 days are counted in their Health,
and one button closes them. A computer whose window was used since is not forgotten. The session that asks was just used, so it stays.

## Not done

- Nothing is changed by itself: closing the account of somebody on a long leave would be worse than asking.
- The names of the accounts are not in Health, which only counts them: Administration, Members has them, for those who may see it.
- An address reachable from outside is not tested from outside: it would need a service of ours.

## Consequences

- A new check about a choice is added to `security_check::CHOICES`, with its texts and its button.
- A sensitive feature turned on by an administrator shows in Health at once. They may leave it as it is, once.
