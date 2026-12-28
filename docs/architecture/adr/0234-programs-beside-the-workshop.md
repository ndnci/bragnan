# ADR-0234: Programs of automations beside the workshop

- Status: Accepted (2026-12-28)
- Amends: ADR-0066 (programs of automations)
- Uses: ADR-0090 (workshops), ADR-0137 (ways out), ADR-0187 (next versions without asking), ADR-0127 (a server that is never exhausted)

## Context

The program of an automation runs in a fresh sandbox, for a minute, with the standard library of its language, and keeps 16 KiB. That suits a
watch on a price. It does not suit what people bring from other assistants, or ask for later: read a page with a real parser, keep a small
database, convert a video, go through two hundred offers. The assistant could already install software in the person's workshop, but only
what it does itself, in a conversation, could use it. What it had set up there stopped being of use as soon as it had to run alone.

The workshop could not simply be opened by automations. It is one container with one reach: opening it for a program that reaches a site would
close the one in which the person's request is working, and the other way round. And a program that runs every hour with the right to change
the workshop could break everything else that uses it.

## Decision

**A version of a program says where it runs**: in the sandbox, as before and by default, or beside the workshop. The person reads it on the
approval, with how long it may last.

**Beside the workshop, not in it.** The program has a container and a home of its own, named by its automation. The person's workshop is there
read-only, where it usually is: its programs are on the path, its Python and Node.js packages can be imported. So:

- a request that works in the workshop is never stopped by an automation, nor changed under it;
- the files of a program stay from one run to another, 1 GiB at most, and are deleted with the automation;
- a test starts in an empty home that goes with it: it never touches what the version in use keeps.

**The rules of ADR-0066 do not change.** Nothing runs before the person approves it, the program reaches only the sites it lists and the
instance allows, by the way out of programs when there is one, and it gives its answer in the same file. "Always, for this automation" lets a
later version run by itself only if it stays where the approved one was, or comes back to the sandbox, and lasts no longer.

**Up to thirty minutes, in a job of its own.** The pass of every minute hands it over and goes on. One program at a time for each automation,
whatever its settings say, since its files are in one place. Its container closes as soon as it ends. When every workshop that may be open is
in use, the run waits a minute and asks again.

**A program that the server cut short is not started again by itself.** It may have done half of its work. The history says that the server
stopped before its end, the person is told as for any failure, and the automation goes on with its schedule.

## Consequences

- With sites, a program could send what is in the workshop to them. The approval says so. Nothing of Bragnan is in a workshop, and nothing of
  the vault.
- The proxy of an open workshop does not tell which sites were reached: what such a program hands on is outside content as soon as it lists one.
- It needs the workshop to be on. When an administrator turns it off, these runs fail with that reason; the others go on.
- Backups hold the program, not the files it keeps, as for a workshop.
- A small server opens one or two workshops at a time (ADR-0091): a long program takes one of these places while it runs.

## Rejected

- *Opening the person's own workshop for the program.* It stops their work, and lets a program break the software of all the others.
- *Copying the software into the home of each program.* Gigabytes for each automation, and an update to make in each.
- *An image for each automation.* A build on the server for each change, which many of them cannot afford.
- *Longer runs in the plain sandbox.* It would keep a place that short runs wait for, and still has no software.
