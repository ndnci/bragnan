# ADR-0302: Inviting by name somebody who has an account

Status: Accepted · Date: 2027-01-01 · Completes [ADR-0073](0073-team-use.md) and [ADR-0189](0189-what-changes-comes-by-itself.md)

## Context
An invitation needed an email address, even for somebody of the same instance: one had to ask for it, and the instance sent a link where a word in the app was enough. A list of everyone would have been simpler to use and would have told each
account who else is there, which a family that shares a server with friends, or a server with guests, does not want.

What is set for a whole space (the models that may be chosen, the instructions) filled its card, above the people it is about.

## Decision
- **A space is invited into from its own card**, by name or by email. The list asks the server while one types, and gives the last accounts before that: ten at most, each with a name and a picture. An email address is never in it.
- **Who finds whom is decided by the database** (`app_find_people`), not by the screen. By default a person finds those they invited and the members of the spaces they made. `people_found` (Administration, Members) widens it to the members of all
  their spaces or to everyone, or finds nobody. A new capability of roles, `find_people`, finds everyone; the roles that come with Bragnan and look after people have it, and so had every role with `people` when this came. It makes nobody an
  administrator: it opens no screen of Administration, and the assistant of who has it is not freer.
- **Only for a space one runs**: the same right as inviting into it. Asking about another space answers that it does not exist.
- **Nobody is put in a space**: the account is told (`space.invited`), by the ways it chose, and joins when it accepts. The notification is read by itself once the invitation is accepted, declined, revoked or has expired.
- **No link is made**: there is nothing to forward. The invitation only works for that account.
- **The assistant finds the same people as the person** and asks each time, as before.
- **What is set for a space is in a window of its own**, Settings, that every member can read.

## Considered
- **Everyone finds everyone by default**: simplest in a company, and a leak on an instance shared with guests. It is one setting away.
- **Finding by email address**: it would say whether an address has an account. Only a role with `people`, which reads these addresses already, finds by one.
- **Adding people at once** when who invites is an administrator: a space shows its members to each other, so each of them says yes first.
