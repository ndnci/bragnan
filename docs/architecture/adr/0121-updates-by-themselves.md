# ADR-0121: Updates install themselves, and nothing under way is lost

- Status: accepted
- Date: 2026-12-22
- Amends: [ADR-0063](0063-the-manager.md), [ADR-0064](0064-updates-through-the-platform.md)
- Amended by: [ADR-0229](0229-updates-past-several-versions.md)

## Context

An update waited for someone to press **Update**, so corrections reached most instances late. When one was installed,
nothing waited for the work under way: the worker was killed after ten seconds, a request lost one of its three
attempts, and a job with a single attempt was lost. The people on the page saw nothing: their live streams stayed dead
until they reloaded.

## Decision

**Corrections install themselves**, at 3:00 by default on the clock of the first administrator. An administrator
chooses none, corrections, new features too, or everything, and the hour. A version marked as breaking is never
installed that way. The worker asks for it exactly as the button does, of the manager or of the connected platform, so
the backup, the signature and the way back are the same. An install with neither has no automatic update, and the
screen says why.

**Nobody is surprised.** An instance that existed before is told by a notification, and nothing happens in the 24 hours
that follow. Each automatic update says how it went. A version that did not work is not tried again by itself. An
instance run by a hosting service does not update itself: its host does.

**What is under way finishes first.** Before it stops anything, `install.sh` writes a row in `maintenance`. While it is
there, the queue gives no job to any worker, and the installer waits up to two minutes for those that run. A worker that
is stopped gives its jobs back to the queue: they start again without having lost an attempt, those with a single one
included. The worker that starts deletes the row; it expires after thirty minutes if none does.

**Every screen says it.** `GET /instance/state` gives the version that answers and what is about to happen. A page shows
a line while work finishes, a window while the server is away, and reloads itself on the new version, unless something
typed in a form would be lost. The message being written is kept in the tab, except in private. Live streams open again
from the last event they read.

**Two more actions for the manager**: restart Bragnan, and restart the server. The second runs `systemctl reboot` from a
container that sees the machine. The manager already controls Docker, which can do as much, so this gives it nothing new. It
asks for the password every time, whatever the age of the sign-in, and is not offered where Docker runs without root.

**Backups are kept by number, age and total size.** The three limits are in Administration. Until someone chooses, those of
the installer apply. The last backup always stays.

## Consequences

- An instance that is updated by itself stops for about a minute at night.
- A version older than this one knows nothing of `maintenance`: updating from it still cuts the work short.
- The assistant can say when the next update comes and change the setting, never start an update or a restart.
