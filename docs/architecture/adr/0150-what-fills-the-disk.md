# ADR-0150: What fills the disk

- Status: accepted
- Date: 2026-12-25
- Amends: [0124](0124-server-activity.md) (what the machine uses was kept nowhere)

## Context

Server activity shows the processor and the memory with a line of their last two minutes, and the disk with a percentage
alone. A line of two minutes would be flat for a disk, so there was none, and the two questions people have about a disk had no
answer: what fills it, and when is it full? ADR-0124 kept no reading, because this is not a monitoring system.

## Decision

**One reading a day is kept, for ninety days**, in `server_disk_readings`: the size of the disk, what is used, and what each
kind of thing takes. Nothing else of the machine is kept: the processor and the memory change by the second, a disk by the day.

**The worker reads it four times a day** (`server.disk`), and when an administrator asks; the last reading of a day replaces the
others. The database knows its own size and that of the members' files and trash; files kept in a bucket are not counted,
they are elsewhere. The manager asks Docker for its volumes and images, and adds up the backups. A volume counted by Docker is
preferred to the count of the database, because everything in it is there. Without a manager, only what the
database knows is shown, and the screen says why.

**What is of no kind is called "Everything else"**, never hidden: the parts always add up to what is used.

**"Full in about N days"** follows the line through the readings of the last thirty days. It is said only from seven
readings on, when the disk does fill, and within a year. Under thirty days it is a warning, with what can be done.

## Consequences

- Docker walks through its volumes to count them, which reads the disk: this is why no screen asks for it directly, why one
  reading runs at a time, and why it is given up after two minutes. What the database knows is kept all the same.
- The images are those of the whole Docker, other programs included: Docker shares layers between them, and a sum of
  Bragnan's alone would be wrong. The screen says so.
- The reading has no limit of tries (ADR-0127): it is light, starts nothing and leaves nothing behind.
