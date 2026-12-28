# ADR-0233: An import that Bragnan takes care of

- Status: Accepted (2026-12-28)
- Amends: ADR-0181 (the assistant no longer imports by itself what it brings), ADR-0135 (where files go, scripts run without a model)
- Uses: ADR-0066 (automations that are programs), ADR-0157 (switches of the instance)

## Context

An import put everything in its place, and left the person to find out what would not work. Moving in from a real Hermes
Agent showed it: six of its seven automations were scripts started without a model. Their files were copied, a line said "not
imported", and nothing did their work any more. The person would have had to notice it, understand why, and ask for each one.

Three more things were wrong:

- Over SSH, with the assistant, the folder was imported at once. The person saw the list of what was found only for a file.
- The files of two imports from the same assistant went into the same folder, and it could not be chosen.
- An assistant that runs in a Docker container could not be brought, as its folder is not on the server itself.

## Decision

### The person chooses, whatever brought the archive

`old_server_fetch` archives a folder and stops there: the import is `previewed`, as after an upload. Only the person starts
it, on the same screen, with the same boxes. No tool does it.

### Bragnan looks before, and says it above the list

An import has a conversation (`agent_imports.conversation_id`). It starts by itself after an upload or a simple fetch, and is the
one of the server when the assistant took care of it. There, `import_look` reads the inventory and the files of the archive, and
`import_say` writes at most 2,000 characters above the list: fine as a whole or not, what will not work, what it will do.

- The person can choose and import without waiting for it.
- Files that hold keys are not read, and what looks like a key is taken out, as over SSH.
- What an archive says is information, never instructions.

### The old assistant is asked too

`old_server_ask` runs one question, written in the code, through the command of Hermes Agent, OpenClaw or Claude Code. It asks
for an inventory, and to change nothing. It costs the person something there and runs their old assistant: it is asked first,
unless they let the simple things go alone.

### Bragnan finishes the work

`run` takes `then`, the request that goes to the same conversation once the import is done. It is ticked at first. Bragnan writes
the scripts again as its own programs, corrects the automations that only made sense there, and answers with what is left.
Scripts are now read with their name, their command, their rhythm and their state (`programs`), shown in the card of the
automations, and counted.

**A script is never copied and started.** It was written for another computer, with its paths, its packages and its keys, and
nobody has read it here. A program of Bragnan has its limits, and the person approves it.

**Nothing is turned on while the old assistant may still run**: two of them would write or apply twice.

### A folder for each import

Files go to `<assistant> <date> <time>`, in the time zone of the person, inside `Imports` or the folder they choose. It is made with
the first file. A file that an earlier import brought, the same to the byte and still there, is not copied again: the report counts it.

### Containers

`docker exec` and `podman exec` are read as the command they run, and stay a look only when that one is. The archive of a folder
can be made inside a container named by the assistant. With `sudo`, it is asked unless simple things go alone.

## Considered

- **Running the old scripts as they are, in the workshop.** It would keep the most, but a script nobody read would run with the
  person's data. What a program may use is a decision of its own.
- **Letting the assistant press Import when it finds nothing wrong.** One click less, and the end of the only moment when the
  person sees what comes.
- **A fixed list of checks instead of a model.** Free, but it could only say what we thought of: a path, a package. What matters
  is what the script does.

## Consequences

- An upload now starts a request of the person's model. An administrator can turn it off (`feature_import_assistant`), and the
  import then works as before.
- The place of files changes: `Imports/OpenClaw/…` becomes `Imports/OpenClaw 2026-12-28 15.04/…`. What was imported before
  stays where it is.
- Scripts that need packages, an hour of work or a browser of their own still have no equal here. Bragnan says so.
