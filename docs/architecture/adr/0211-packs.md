# ADR-0211: Packs

- Status: Accepted (2026-12-26)
- Uses: [ADR-0157](0157-what-is-on-or-off.md) (what is on or off), [ADR-0097](0097-modes.md) (what asks first)

## Context

Skills, automations, connections and memory each have a screen of their own. Somebody who has just become self-employed has to know that all four
exist, and find in each what would help. And what one person set up well can only be explained to another, not given.

## Decision

**A pack names or holds things of these four kinds, and nothing else.** It adds no way of doing something that a person could not do by hand on the
screens there are, with the same checks: it goes through `skills`, `automations::create`, `apis::propose` and `memories::remember`.

**Six come with Bragnan**, in `crates/agent/packs/`: one file says what each holds, one catalog per language says it in words. They name
skills that come with Bragnan and never copy them, so that these go on being kept up to date.

**Others are files.** One JSON file with a number for its format. There is no registry of packs: a list that anyone writes in would need somebody to read every
one, since a pack speaks to the assistant. The catalog of apps can carry them later.

**What a file says is somebody else's words.**

- All of it is shown before anything is added, instructions and requests whole.
- Skills wait for a review, as those of any file. Automations arrive paused, whatever the request asked. Instructions are not ticked.
- Hidden characters, what looks like a secret, programs, and automations started by a secret address are refused when the file is read, not when it is added.
- `list_packs` and `add_pack` know only the packs of Bragnan: no text of a file reaches the model before its person added it.

**A connection of a pack is a proposal.** An API waits for the person's key. An MCP server is only an address: it is added on its own screen, which
asks the server what it has first.

**Taking a pack away leaves what became the person's.** Each thing is kept with a mark of what it was when it was added. What still has its mark goes; what was
changed, or was given a key, stays and is named. Whether an automation is paused is not a change.

**A pack is added whole or not at all**, in one transaction, one at a time per person.

## Consequences

- A new pack is a few lines in one file and a text in 22 languages; a test checks that each language has every text, and that each skill exists.
- Automations of the packs use RRULE, so that the screen says when they run in words.
- What a pack brought in one language stays in it when the person changes theirs.
- An instruction that the person already gave in the same words is not added twice.
- Turned off, packs cannot be added or made. What was added stays and can be taken away.
