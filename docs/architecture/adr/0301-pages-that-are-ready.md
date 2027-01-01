# ADR-0301: Pages that are ready, with their data

Status: Accepted · Date: 2027-01-01 · Completes [ADR-0260](0260-pages-people-arrange.md) and [ADR-0285](0285-data-that-widgets-share.md)

## Context
A new page began empty, or with widgets that showed what was there already: nothing told anyone that widgets can share data, follow a table or read an API. The window that made one asked for everything at once: a request to Bragnan, what it begins
with, a name, a symbol, a colour and a picture.

## Decision
- **A page begins with more than widgets**: `starts` of `contracts/page-tiles.json` says which widgets, how each is set, the data they share, a table with a few rows, an API that is read without a key. Nine of them: empty, the day, work, a trip, a
  budget, an event, a project, the home, and an open-source project read on GitHub.
- **It is made at once, by the server** (`crates/pages/src/begin.rs`), in one transaction, in the language of the person (`crates/pages/messages`). All of it is theirs: they change it like the rest. The demo does the same from the same files
  (`packages/demo/src/starts.ts`).
- **Each page has data of its own**: a second trip has another destination. The same data is used again only where it is the same on every page of the person, such as their city, and so is a connection to an API that asks for no key.
- **What is not there is left out**: a widget whose part is off is not put there, and a page that cannot be without it is not offered.
- **Only a person begins with an API**: it connects one, which takes the right to connect, and the assistant never gives itself a way out.
- **One thing at a time**: what it begins with, its name and its look, then a picture for who wants one. Asking Bragnan is the first of the choices, and no longer a field that is always open.

## Considered
- **Pages shared as files** (an export that others import): what is ready would be in one language, and the data, the table and the API would have to travel with it.
- **The assistant makes them** from a request: it does, for what one asks in words; but it takes a model, a minute and a cost for what is the same each time.
- **Using data of the same name again**: two trips would have had one destination.
