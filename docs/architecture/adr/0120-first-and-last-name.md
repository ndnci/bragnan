# ADR-0120: First name and last name apart

- Status: accepted
- Date: 2026-12-22

## Context

An account had one name, `users.display_name`. The app greeted people by its first word, the assistant used all of
it, and nothing could tell which part was which: "Jean Pierre Martin" was greeted as Jean.

## Decision

`users` has `first_name` and `last_name`. The last name can be empty: not everyone has one or wants to give it.

**The whole name stays**, in `display_name`, for everything that shows a person: members, shares, the audit log. A
trigger keeps it in step. Whoever writes the two names gets the whole one, and whoever writes only the whole one gets
the two others. A server that goes back to the version before still works on the same database.

**Existing names are split by the migration**: the first word is the first name, all the others are the last name. The
whole name itself is not rewritten, so nothing is lost, and anyone can correct the split in their profile.

**Clients that do not know the two names go on working.** Setup, invitations and `PATCH /me` take `first_name` and
`last_name`, or `display_name`, which is split the same way. So does `bragnan admin create --name`, beside
`--first-name` and `--last-name`.

**A sign-in provider** gives `given_name` and `family_name` to a new account; without them, its `name` is split.

The app and the assistant call the person by their first name.

## Consequences

- The whole name is written first name first, in every language.
- A name of several first words, given as one, is split wrongly until the person corrects it.
