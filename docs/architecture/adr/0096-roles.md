# ADR-0096: Roles on the instance

Status: Accepted, amended by [ADR-0097](0097-modes.md) · Date: 2026-12-20 · Amends [ADR-0073](0073-team-use.md), [ADR-0010](0010-model-profiles-usage-and-budgets.md)

## Context
An account was an administrator or it was not: one column, `users.is_instance_admin`, which nothing in
the app could change. Someone who looks after people and spending had to be given the server and the keys
of the models too, and everybody else could use everything: code, the browser, payments, the internet. A
family, a company or a school needs to say who may do what, and how much each may spend.

## Decision
- **A role is a set of capabilities and limits.** Ten capabilities run the instance (one for each part of
  Administration), fifteen are about using it: asking, adding and changing things, automations, code, code on
  the internet, the workshop, the browser, images and sounds, connected accounts, one's own models,
  publishing, API tokens, share links, cards, payments. The list is closed, written once in Rust
  (`bragnan_core::access`) and checked by the database. The limits are money over a day, a week or a month,
  money for one request with its helpers, and requests at once.
- **Six roles come with Bragnan and never change**: owner, administrator, manager, member, restricted
  member, guest. They are rows like the others, which a trigger refuses to change or delete, so that a
  documentation page or a support answer about them stays true. An instance writes its own from a copy.
- **Nobody gives more than they have.** Writing, changing and giving a role is allowed when it holds nothing
  beyond the role of the one who does it, limits included, and nobody touches the account of someone who may
  do more, nor their own. Making owners is a capability of its own, `owners`, only in the owner role: the one
  rule then protects owners without a special case, and an instance always keeps one.
- **Reading one's own things needs nothing.** A guest sees what is shared with them and manages their
  account; disconnecting, cancelling and turning off are always possible. `write` is what makes the rest
  more than reading.
- **One table decides in the API** (`crates/api/src/access.rs`): the method and the route say which capability
  is asked, before the handler runs. What is not listed needs `write` to change something, and `owners` under
  `/admin`, so a forgotten line closes a door instead of opening it.
- **The database checks again**: policies and functions ask `app_can(capability)` where they asked
  for the administrator flag, so that a mistake in the API gives nothing away. The flag and its function
  are gone.
- **Work follows the role, not only clicks**: the agent is not offered the tools the role leaves out and its
  policy refuses them; an automation whose owner lost the right is cancelled with the reason; API tokens and
  share links stop. The role is read at each use, so a change applies at once and nothing has to be revoked.
- **Limits of a role are budgets** (ADR-0010) taken in the same reservation as the others, with the scopes
  `role` and `request`: the strictest limit stops the work, and says who can raise it.
- **Roles of a shared space are another thing** (ADR-0073): they say what someone does in that space, and
  do not change.
- **The way back in** when no owner can sign in is the server's console: `bragnan admin give-role`.

## Consequences
- The administrator who set the instance up becomes its owner, the others administrators, everyone else
  members, with the same rights as before.
- The interface shows the sections of Administration a role opens, and explains a refusal by naming the
  capability. Hiding is a convenience: the server decides.
- A new capability needs a migration that adds it to the closed list and to the provided roles (the guard
  is disabled for it), its texts in every language, and its line in the API.
- Telling an instance "every member may" is done by changing people's roles, not the Member role: a copy of
  it, given to everyone and to invitations.
