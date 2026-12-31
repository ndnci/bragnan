# ADR-0277: The assistant finds what people have by its address, and deletes it when they ask

Status: Accepted · Date: 2026-12-30 · Amends [ADR-0182](0182-tables-of-ones-own.md), [ADR-0260](0260-pages-people-arrange.md)

## Context
People asked the assistant to delete an old key of their vault. It answered that it had no way to, and told them to do it themselves. They pasted the
address of the item, `https://…/vault/ID`, and it could not say whether that was the right one: its tools know a vault item by its name only.

It was not only the vault. The API has more than a hundred deletions; about ten had a tool. For the others the assistant sent people to a
screen, whether or not there was a reason to.

## Decision
- **One tool reads any address of the app** (`find_things`): what kind of thing it is, its name, a few facts, what uses it, and the
  identifier the other tools take. Without an address it finds things by their name. It never reads the value of a secret. The policies of the
  database answer: what belongs to somebody else is not found, and nothing says that it exists.
- **It is offered when a message holds such an address**, on top of the tools chosen by their words.
- **One tool deletes** (`delete_things`), up to thirty things in a call, whatever their sorts: vault items, automations, tables, their columns and views,
  pages, people, skills, packs, apps and their drafts, what was trained. It calls the functions the screens call. All of them go, or none does.
  Files and folders only go to the trash.
- **The question names what goes**, in the language of the person: each thing by its name, what uses it, and whether it can come back. An address
  or an identifier says nothing to anyone. What cannot be deleted is refused before anybody is asked.
- **For a vault item, nothing answers in place of the person** (`Stake::Person`): a key or a password that is gone may lock somebody out of an
  account. The rest follows the setting for what is deleted for good (ADR-0097), and the trash follows the rules of the tool.
- **An app keeps its data** when the assistant removes it, so that installing it again finds it back. Its screen can erase it.
- **An alias or a temporary address** of the instance's domain has its own tool, `addresses_remove`, where the other tools of addresses are. The main
  address holds the mailbox, and stays for the person to remove.
- **Every deletion of the API is in a list**, with the tool that does it or the reason why the assistant does not. A test compares the list with the API:
  a new deletion cannot be forgotten.

What the assistant never deletes: what decides who can come in (passkeys, tokens, sessions, members, roles, permissions, purchase rules), the accounts of
other services, what is for everyone on the instance, and what holds much and cannot come back (a whole topic, backups, a file for good). A page
or an email that tricks it must not reach these, even with a yes given too fast.

## Alternatives considered
- **A tool for each deletion.** Rejected: every definition costs tokens at each call and makes the model choose worse; "delete these four things" would ask
  four times.
- **Giving identifiers in the answers of the existing tools only.** Rejected: people paste addresses, and no tool could tell what one is.
- **Deleting by name.** Rejected: two things may have the same name. The name finds the address, and the address is deleted.

## Consequences
- A new screen with an identifier in its address says in `crates/agent/src/tools/things.rs` how it is read: a test compares it with
  `contracts/app-routes.json`.
- The assistant sees the name, the site and the last use of a vault item it is asked about, as it did with `find_credentials`.
