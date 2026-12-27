# ADR-0229: An update may go past several versions, and this is tested

- Status: accepted
- Date: 2026-12-27
- Amends: [ADR-0121](0121-updates-by-themselves.md)

## Context

Somebody on 0.16.0 saw five versions, each with its **Update** button, and could not tell whether to take them one by one. Looking
into it showed four faults:

- Nothing said that the newest version includes the others.
- A version marked as having changes that need attention was only marked on its own card. Whoever pressed the button of a later one was not
  told, and an update that installs itself left the marked one out and took the next, with the same changes in it.
- Since 0.15.0, every version had migrations whose number came before some that were already published. SQLx runs those that are missing from the
  smallest number to the largest, so an instance that is updated ran them in another order than a new one. It already made the two differ
  once: two migrations wrote the same function, and the one that ran last had the word (repaired by `20270702000006`).
- The test of the installer updated a version to itself. No test updated a published version, nor made an update fail to see the older
  version come back.

## Decision

- **Any version to any later one, in one go.** Every version keeps its own button; the screen says that the newest includes the others.
- **A version that needs attention is named by all those after it**, before the update starts. Nothing installs itself from that version on,
  until someone has gone past it.
- **A published migration never changes, and a new one has a number after all the published ones** (`scripts/check-migrations.sh`, in every
  pull request). A number reserved for work that took longer is changed before it is merged. Those already published keep theirs:
  instances have run them.
- **CI updates a real older version** (`scripts/test-update.sh`, with the installer's job): the release five versions back, installed with its own
  files and images, is updated first to a version that changes the database and does not start, then to this one. After each, the password, a
  task, a memory, a file and a secret of the vault must be there. The database must then be the same as that of a new installation.

## Consequences

- The installer's job is longer by that test, in the full run of each merge and in the pull requests that change the installer.
- It needs GitHub and its registry to answer.
- It starts from one version. A fault that only shows from another one is not seen.
- On the server, `install.sh update` does not name the versions that need attention: it does not read the signed list.
