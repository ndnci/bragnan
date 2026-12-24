# ADR-0136: Everyone can go back, each to their own backup

- Status: accepted
- Date: 2026-12-23
- Completes ADR-0135

## Context

`install.sh` backs up the whole instance and restores it, from a terminal on the server. That leaves out two needs:

- **One person among others.** Somebody who regrets an import, or deleted too much, cannot ask for the whole
  instance to go back: everybody else would lose their day.
- **An administrator without a terminal.** The app showed when the last backup was made, not which ones there are, and
  only the command could restore one.

An import (ADR-0135) can bring thousands of conversations, tasks and files at once. Nobody dares to press the button
when there is no way back.

## Decision

### A member's own backups

- **A backup is everything that belongs to one member at one moment**, read in one transaction, compressed, and
  encrypted under a key of its own like the archive of an import. The content of the files is not copied: the
  backup holds on to it, so that a file deleted for good stays for as long as a backup needs it.
- **Every table is in the backup, or in the list of what is left out with its reason** (`crates/backups/src/tables.rs`).
  A test compares both with the database: a new table cannot be forgotten.
- **Some things never go back**: the account and how to sign in (it would lock somebody out, or let somebody back in),
  rights and sharing (what was taken away must not come back by itself), connections to other services (their keys
  change with use), and what was spent.
- **What tells the past is never rewritten.** The steps of a request that are still there stay as they are; only those
  that were lost come back.
- **Going back is one transaction**: it is done whole or not at all. A backup of the present is made first, so that
  going back can itself be undone.
- **One is made by itself before an import, before an import is undone and before going back.** It is not a choice: the
  import does not start when its backup fails. The last five of those are kept, and up to ten that were asked for.
- **An import can be undone alone.** What it made is written in `agent_import_items`; that goes away, and what the
  person did since stays. Its files go to the trash and its archive is kept, to import it again.

### The backups of the instance

- **Administration → Server lists the files of `backups/`** and restores one of them through the manager (ADR-0063), with
  the same `install.sh restore` as by hand. The request names a file of the list, never a path.
- **The password is asked every time**, however recent the sign-in: everybody goes back, not only the one who asks.
- **An encrypted backup is restored on the server only.** Its key is not on the server, which is the point of it, and
  no screen asks for it. The app shows the command.
- **`install.sh restore` goes back by itself** to the database, the files and the master key of before when Bragnan does
  not start with the backup. It refuses a backup made by a newer version before it changes anything.

## Considered

- **A copy of each member's rows inside the database.** It would double the database, and a mistake in the database would
  take the copy with it.
- **Going back by replaying the audit log in reverse.** It says who did what, not what things were.
- **A choice of what to restore, table by table.** A task without its project or a message without its conversation makes
  no sense, and nobody can tell which ones hold together. An import is the one part that can be taken away alone.
- **Asking for the key of an encrypted backup in the app.** It would then have passed through the server that it
  protects against.

## Consequences

- A document that an import replaced by a newer version of itself does not go back to the older one when the import is
  undone. The older one is in the backup made just before.
- Backups take room. The page says how much each one keeps for itself, above all files deleted since.
- Files on S3-compatible storage are held by a member's backup like the others, but are still not in the instance's
  own backup: the provider's versioning is.
- Two versions of Bragnan can differ in their tables. A backup says which columns it holds; those added later keep the
  value they have, and a backup of a later form is refused.
