# ADR-0260: Pages people arrange, on the other side of the home screen

- Status: accepted
- Date: 2026-12-30
- Completes: ADR-0060 (the living home screen), ADR-0156 (its arrangements)
- Uses: ADR-0081 (addresses), ADR-0111 (everything everywhere), ADR-0138 (views of answers), ADR-0182 (tables), ADR-0189 (live), ADR-0258
  (colours)

## Context

The home screen is a conversation: one thing at a time, and the sphere. People also want what they look at every day in one place: their
calendar beside their tasks, a table, a chart Bragnan made for them, a note. Each of these has its screen, and none shows two of them.

## Decision

- **Pages are a second side of the home screen, not a second home.** A button at the top turns one into the other, `Alt+P` too, and it
  comes back to the conversation as it was left. A page has its address, `/pages/<id>`.
- **Every page at once.** `/pages` shows them as cards, each with a small picture drawn from its tiles, twelve at a time, with a search from
  seven on. The picture is drawn from what the list already says: nothing is photographed nor kept.
- **A page is a grid of twelve columns**, with tiles of ten kinds (`contracts/page-tiles.json`): a pinned answer, a note, a table or one of
  its views, an app, the calendar, the tasks, what waits, the automations, a clock, a field to ask. A page starts empty or from one of
  two examples, and never with invented data.
- **A tile says what to show, not what it showed.** Tables, tasks and the calendar are read as on their own screens, with the rights of the
  person who looks. Only an answer and a note hold words: a pinned answer stays when its request is deleted.
- **The rules of the grid are in one place**, `packages/client/src/grid.ts`: tiles never cover one another, what is dropped on another one
  pushes it down, and holes above are closed. The server checks the result, whole: every tile, none missing, none covering another. If
  somebody changed the page meanwhile, it is refused and read again.
- **On a narrow screen the tiles are one under the other**, in the order they are read, and arrows change that order. There is one
  arrangement and not one per width: keeping two alike would be work for the person.
- **The keyboard does what the pointer does**: arrows move a tile, Shift with the arrows resizes it, and where it went is said aloud.
- **They are the person's** (`pages`, `page_tiles`, row-level security): 100 pages, 40 tiles each. Nothing is shared yet.
- **The assistant** lists pages, makes one, and adds, changes or removes tiles (`list_pages`, `change_page`). It never deletes a page.
  A terminal does the same with `bragnan pages`.

## Consequences

- A new kind of tile has its line in the contract, its check in `crates/pages/src/kinds.rs`, its texts, its icon and its drawing. A version
  that does not know a kind says so in its place, and keeps it.
- What the home screen always does (the news of requests, the phrase that wakes Bragnan, panels) also works beside the pages, because they
  are drawn in the same screen.
- What a pinned answer reads by itself is read through its request, as under that request.

## Considered

- **Widgets on the home screen**: the sphere and the conversation would share the room with them, and both would be too small.
- **A canvas where anything goes anywhere**: it breaks on another width, and nobody can use it with the keyboard.
- **Publishing pages and tiles in the catalog**: apps already bring screens of their own to a page. To see again once people have made some.
