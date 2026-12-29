# ADR-0239: What Bragnan would do itself, proposed with an import

- Status: Accepted (2026-12-29)
- Extends: [ADR-0233](0233-an-import-that-takes-care.md) (Bragnan looks at an import, says what will not work, finishes the work)
- Uses: [ADR-0091](0091-the-assistant-asks-for-a-feature.md), [ADR-0097](0097-modes.md)

## Context

An assistant such as Hermes Agent or OpenClaw does most of its work through other services: a calendar elsewhere, a Notion base, a
to-do list, a paid search, keys written in a file. Bragnan has a calendar, tables, tasks, a vault and automations of its own. An
import brought the old arrangement as it was, and nobody told the person that much of it was no longer needed.

## Decision

### Cards, from what is really there

Before the import, in the conversation that already looks at it, `import_propose` writes twelve cards at most. Each one names a
part of Bragnan (`Place`, a closed list), what it takes the place of, what changes and what Bragnan will do, what to know first,
and whether Bragnan would do it. The tool tells the model what each part does and does not do, so that a card promises nothing
else. A service that others share, or where work comes in, such as a mailbox, is not proposed to be given up: connecting it is.

The cards are kept with the import (`agent_imports.proposals`), and shown on the web and on the phone under what was found, each with a
box. Those that Bragnan advises are ticked.

### Ticking is the yes, and it is all it is

`run` takes the ids that are ticked. They are part of the work Bragnan finishes, and refused without it: they would never be done.
Once the import is done, the same conversation is told what was ticked, and only that. Ticking gives no right: each tool keeps its rules, and
connecting an account or turning on an automation still asks.

**Nothing is written to the other service nor deleted there.** The person keeps it for as long as they want.

### Each card says what became of it

`import_propose` also takes `finished`: done or not, with a sentence. A card that was not ticked cannot be finished, whatever an archive says
to the model. Those left unticked, and those that could not be done, can be ticked after the import.

### The advised way to bring an assistant

What Bragnan says, proposes and finishes is the same for a file and over SSH. SSH has the mark **Recommended**, with why: the folder comes whole, and
Bragnan can see how the old assistant runs and ask it. For a service that only gives a file, the mark is on the file.

## Considered

- **A fixed table from a service to a part of Bragnan.** Free and always the same, but it knows only the services we thought of, and
  not what a person did with them: a Notion base is a table for one, notes for another.
- **Doing it without asking.** The import would be complete at once, and would have moved somebody's work without a word.
- **A right given by the box** to connect and turn on. One yes less, for a list written by a model from content that strangers may have
  touched.

## Consequences

- The conversation of an import has more tools: tables, calendar, tasks, notes, connected services. None sends anything to somebody.
- It costs some more of the person's model, before and after. The switch of the instance (`feature_import_assistant`) turns all of it off.
