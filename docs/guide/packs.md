# Packs

A pack is a set of things that go together: skills, automations, connections and instructions for one purpose. You add it at once,
take only what you want of it, and can take it all away again.

## The ones that come with Bragnan

Open **Skills → Packs**. Six are there, in your language:

| Pack | For |
|---|---|
| **Everyday life** | the day and the meals, the shopping list, birthdays, papers that expire |
| **Self-employed** | clients who have not answered, contracts, meetings, the expenses of the month |
| **Looking for a job** | offers, applications, interviews, following up |
| **Studies** | revising, explanations, sources, deadlines |
| **Content creation** | ideas, posts, pictures, a look back at the week |
| **Software development** | code reviews, bug reports, release notes, what changed since yesterday |

Or tell Bragnan what your days are made of: "I have just become self-employed, what can you do for me?" It knows the packs, proposes one,
and shows you everything it holds before you agree.

## Add one

Open a pack to see all of it, thing by thing, and untick what you do not want. Then press **Add**.

- **Skills** are turned on. Most of them are already yours: they come with Bragnan.
- **Automations** arrive paused. Tick **Begin the automations at once** if you want them to run from now on. Each run costs like a request.
- **Connections** are proposals. Nothing is connected until you give your own key, and none is ticked for you.
- **Instructions** go to your memory, where you can read, change and forget them.

Then press **Let Bragnan ask me**: it asks the few things it needs to know, such as your trade or what you do not eat.

What you have already is marked, and nothing of it changes.

## Take one away

Open it and press **Take it away**. What it brought goes, except what you made yours: an automation or a skill you changed since, an
instruction you rewrote, a connection you gave a key to. Bragnan names what stays. The skills that come with Bragnan stay too.

## Make one and give it

In **Skills → Packs**, press **Make a pack**. Choose among your skills, automations, connections and instructions, give it a name, and save the
file. Whoever you give it to opens it with **Add from a file**.

Read the file before you give it: it holds what you wrote, word for word. Bragnan leaves out what must not travel, and says why beside it:

- what looks like a password or a key;
- an automation that runs a program, happens once, starts by a secret address, or is tied to one of your lists, labels or services;
- a connection whose address is your own.

No key ever goes in a pack.

## Add one from a file

A file is somebody else's words. Bragnan shows you all of it before anything is added, and is more careful with it:

- its skills wait in **Skills** until you approve them;
- its automations always arrive paused;
- its instructions are not ticked for you, because an instruction counts in every conversation as soon as it is added;
- a server that gives tools (MCP) is connected by you, on its own screen, once you have seen what it can do.

A file that holds hidden characters, a key, or a program is refused. A pack from a file is never shown to your assistant as something to
follow: only you add it.

## In a terminal

```bash
bragnan packs                          # the packs, and those you added
bragnan packs show everyday            # all that one holds
bragnan packs add everyday             # adds it, after showing it
bragnan packs show ./garden.json       # the same with a file
bragnan packs parts                    # what you have that could go in one
bragnan packs remove everyday
```

`bragnan packs make --help` says how to make one.

## Turn them off

An administrator turns packs off for everyone in **Administration → Features**. What was added stays, and can still be taken away.

Why it works this way: [ADR-0211](../architecture/adr/0211-packs.md).
