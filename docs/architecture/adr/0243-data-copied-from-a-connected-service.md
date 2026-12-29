# ADR-0243: What a connected service holds, copied once into a table

- Status: Accepted (2026-12-29)
- Extends: [ADR-0239](0239-what-bragnan-does-itself-after-an-import.md) (what Bragnan would do itself after an import)
- Uses: [ADR-0089](0089-api-connections.md) (connected APIs), [ADR-0127](0127-never-exhaust-the-host.md) (no try without an end),
  [ADR-0182](0182-tables-of-ones-own.md) (tables), [ADR-0189](0189-what-changes-comes-by-itself.md) (what changes comes by itself)

## Context

An import proposes tables here instead of a Notion base. It made the table with the right columns, and left it empty or filled it
with the few rows the model read by itself. A list of thousands of rows cannot go through a model: it costs a lot, it takes hours, it loses
rows, and it asks the service too much at once. When something failed in the middle, everything had to start again.

## Decision

### The model writes a recipe, the server follows it

`copy_data` takes a recipe: which call lists the things, where the list, the id of a thing, the following page and the total are in the
answer (JSON pointers, with `*`), what goes into which column, and, when the text of a thing takes a call of its own, that call. The tool
tries it on the first page and shows what the first rows become. It starts only when that works. The worker then does the copy alone,
**without a model**: it costs nothing more and invents nothing.

It only reads. A call that could change something in the service is refused, whatever the connection allows. It is one copy, not a
synchronization.

### It goes on from the last row

The rows and the names of the things they come from are written in the same transaction, a hundred at a time. Where the copy is in the
list is kept after each page. Whatever stops it, nothing is written twice and nothing read is lost.

### It asks little, and waits when it is told to

One call at a time with a pause between them; twice the pause after each "too many requests". A short wait is waited for on the spot, a longer one
frees the worker until the hour the service gives. A service that does not answer is tried again after 30 seconds, then later and later, for
about five hours. One job works for four minutes, then lets others have their turn. Five copies of one person run at the same time at most.

### It is never silent, and never without an end

Four steps, the rows so far, their number when the service says it. While it waits: why, and until when. When it cannot go on by itself it is
**stuck**: the person is told once, with the reason, what the service answered, and what helps. That is *Go on* (from the last row), *Ask Bragnan to
look* (in the conversation that started it, where `copy_data` can repair the recipe of that copy), or the connection when the key is refused.
A list whose place is not known any more is read again from its start without what is here, twice at most.

### The card says whether the data can come

When a card names a service Bragnan knows, the server looks for a connection to it, or for a key in the import whose name is that of the
service, and tries it with the smallest call. The card says that the data comes too, or that a key is missing or refused, with the button to give one. A
key is tried only on the service whose name it has, at the address Bragnan knows for it.

## Considered

- **An importer for each service.** Exact for Notion, nothing for the thousands of others. The recipe is the same work, done once by the model for
  any service with an API.
- **The model reading page after page.** It is what happened before.
- **Synchronizing both.** It would need the other service for ever, and to decide who wins. The person is leaving it.

## Consequences

- Files, comments, history and links between bases do not come: a cell gets their text or their address. The person is told by the assistant.
- What a column cannot hold is left empty and listed, as for an imported file.
- The model still has to write a right recipe. A wrong one fails on the first page, before anything is written.
