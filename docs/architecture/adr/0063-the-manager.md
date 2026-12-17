# ADR-0063: The manager, and updates offered by default

Status: Accepted · Date: 2026-12-18

## Context
Bragnan told administrators that a new version existed, but they then had to open a terminal to
update it, to make a backup, or to add the antivirus or the voice service. Update checks were also
off unless someone set a release list and its key. The API, the worker and the assistant must
never reach the container engine (AGENTS.md, Security requirements): whoever controls the engine
controls the machine.

## Decision
- **A separate service, the manager, does what needs the engine.** It ships with installs made by
  `install.sh` (`--no-manager` leaves it out) and is optional on Coolify, Dokploy and OpenShip,
  which update through their own API instead (ADR-0064). Its image holds its binary, the Docker CLI
  and Compose, and the programs `install.sh` uses.
- **A closed list of actions.** Update to a version, back up, install or remove the antivirus, the
  voice service or the code sandbox. Each action becomes one fixed command of the install's own
  `install.sh`, the script a person would run by hand. No text from a request reaches a command
  line, except a version that is a semantic version and is in the signed release list.
- **Who can ask.** Only the API, on the internal network, with a token of its own that the
  installer writes; the assistant has no tool that reaches it. The API asks only for an
  administrator who typed their password again (the same limiter as other sensitive actions), and
  records each request in the audit log.
- **It trusts nobody's word for a version.** Before an update, the manager downloads and verifies
  the signed release list itself, then the deployment files of that version against the SHA-256 the
  list gives. It backs up first, starts the new version, checks that it answers, and goes back to
  the previous files when it does not.
- **Updates are offered by default.** Published images are built with the project's release list
  address and public key (`BRAGNAN_DEFAULT_UPDATE_MANIFEST_URL` and `…_PUBLIC_KEY`, compiled in from
  repository variables, never written in the code). The release workflow writes that list from
  `CHANGELOG.md` (`scripts/release-list.sh`), signs it with a key kept in the repository's secrets
  and publishes it with the release. An administrator can switch checks off in Administration →
  Updates; a setting can point to another list or turn them off (`off`).
- **Backups are recorded.** The installer, the all-in-one image and the manager write each backup
  to `backup_runs`, so Health can tell when the last good one was. A nightly backup at 03:00 can be
  turned on when the manager is there.

## Consequences
- The manager's container holds the engine's socket: its only reachable port is on the internal
  network, its token never leaves the server, and the threat model lists it as a high-value asset.
- An install without the manager keeps working as before: the release notes and how to update by
  hand.
- Every update is preceded by a backup, which needs the disk space of one.
