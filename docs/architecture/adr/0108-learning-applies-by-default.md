# ADR-0108: What the assistant learns is applied by default

Status: Accepted · Date: 2026-12-22 · Amends [ADR-0095](0095-learning-loop.md), [ADR-0097](0097-modes.md)

## Context
ADR-0095 made every learned skill wait for an approval, and ADR-0097 applied it at once only on an instance free
for everyone. In use, the approvals pile up: people who let the assistant learn want it to learn, and the ones
who did not look at the list got nothing from it. Undoing is easy, since each earlier text is kept.

## Decision
- **Four levels**: `off`, `propose`, `apply` (used at once, with two protections) and `all` (nothing is asked).
  The protections of `apply` are those of ADR-0095: what was learned from a request that read outside content, and
  changes to a skill the person wrote, imported or installed, are proposed.
- **By default the instance follows its mode** (`mode`): `apply` for a person the assistant is careful with, `all`
  for one it is free with. With "free for administrators", administrators get `all` and the others `apply`.
  Choosing a mode puts the setting back on `mode`.
- **An administrator can fix one level for everyone** instead. Each person may still be more careful than the
  instance (propose, or off), never less.
- **What stays true at every level**: each change is told in the inbox and shown in Skills, Learned, with its history
  and a way back; turning off or merging skills is proposed; a lesson from a request that read outside
  content is not remembered; a learned skill has no script and grants nothing.

## Alternatives considered
- **`all` everywhere by default.** Rejected: on a careful instance, a page could teach a habit to people who asked to
  be asked.
- **Keeping the protections in the free modes.** Rejected: the person chose not to be asked, and most requests read
  something from outside, so nearly everything would still wait.

## Consequences
- Where everything is applied, a trapped page or email can make the assistant write a skill that steers later
  requests. The setting, the modes and the documentation say so. What always asks (ADR-0097) still does.
- An instance where nobody chose a level follows the new default from this version on. A level that was saved,
  also by a mode chosen earlier, stays: choose the mode again to follow it.
