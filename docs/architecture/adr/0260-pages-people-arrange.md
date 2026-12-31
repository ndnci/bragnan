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
- **One of them can open first.** Whoever comes to the address of Bragnan itself, or opens the phone app, sees the page they chose; every
  other address still shows what it says. It is a preference of the person (`first_page`), the same on every device, and the home screen
  stays one press away. The server gives it only while the person can open that page: deleted, or no longer shown to them, the home screen
  is back without anyone doing anything. The phone waits for the instance to say which page it is only where one was chosen, two seconds and
  a half at most, so that nobody else waits.
- **Every page at once.** `/pages` shows them as cards, each with a small picture drawn from its widgets, twelve at a time, with a search from
  seven on. The picture is drawn from what the list already says: nothing is photographed nor kept.
- **A page is a grid of twelve columns**, with widgets (`tile` in the code) of the kinds in `contracts/page-tiles.json`: a pinned answer, a
  note, a table or one of its views, an app; what the person has (calendar, month, tasks, what waits, automations, requests, files, unread
  email, reminders, birthdays, goals, spending, health, bank accounts); their files (ADR-0276:
  the explorer, and a shortcut to one file or folder); and small ones (clock, weather, shortcuts, countdown, timer, picture). A page starts empty or from one of two examples, and never with invented data.
- **"Ask Bragnan" is the message box of the home screen itself**, not a second one: files, commands and options are the same code
  (`Composer`, `useSend`), and the answer is the same component, in the widget. A private request goes to the home screen, so that nothing
  of it stays on a page. The phone app, whose home screen is one press away, opens it.
- **The weather comes from Open-Meteo, through the server** (`crates/api/src/weather.rs`): no key, and no device of a person calls it. The
  place typed and coordinates rounded to about a kilometre leave the server. What was read is kept half an hour for everyone, and a failure a
  minute. Its free service is for non-commercial uses, so the switch `weather` exists for the others.
- **Unread email is read in the inbox itself**, without marking anything, at most once a minute for each person; an account whose password was
  refused is not tried again until it is changed.
- **A widget says what to show, not what it showed.** Tables, tasks and the calendar are read as on their own screens, with the rights of the
  person who looks. Only an answer and a note hold words: a pinned answer stays when its request is deleted.
- **The rules of the grid are in one place**, `packages/client/src/grid.ts`: widgets never cover one another, what is dropped on another one
  pushes it down, and holes above are closed. The server checks the result, whole: every widget, none missing, none covering another. If
  somebody changed the page meanwhile, it is refused and read again.
- **On a narrow screen the widgets are one under the other**, in the order they are read, and arrows change that order. There is one
  arrangement and not one per width: keeping two alike would be work for the person.
- **The keyboard does what the pointer does**: arrows move a widget, Shift with the arrows resizes it, and where it went is said aloud.
- **They are the person's** (`pages`, `page_tiles`, row-level security): 100 pages, 40 widgets each. Nothing is shared yet.
- **The assistant** lists pages, makes one, and adds, changes or removes widgets (`list_pages`, `change_page`). It never deletes a page.
  A terminal does the same with `bragnan pages`.

## Consequences

- A new kind of widget has its line in the contract, its check in `crates/pages/src/kinds.rs`, its texts, its icon and its drawing. A version
  that does not know a kind says so in its place, and keeps it.
- What the home screen always does (the news of requests, the phrase that wakes Bragnan, panels) also works beside the pages, because they
  are drawn in the same screen.
- What a pinned answer reads by itself is read through its request, as under that request.

## Considered

- **Widgets on the home screen**: the sphere and the conversation would share the room with them, and both would be too small.
- **A canvas where anything goes anywhere**: it breaks on another width, and nobody can use it with the keyboard.
- **Publishing pages and widgets in the catalog**: apps already bring screens of their own to a page. To see again once people have made some.
