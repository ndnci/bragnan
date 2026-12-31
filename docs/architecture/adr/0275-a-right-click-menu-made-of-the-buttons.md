# ADR-0275: A right-click menu made of the buttons that are there

- Status: accepted
- Date: 2026-12-30
- Completes: ADR-0081 (addresses), ADR-0092 (preferences kept with the account)

## Context

People who come from Windows or a Mac press the right button of the mouse on a file, a task or an empty place, and expect to find there
what can be done. In a browser they got "Save as" and "Inspect". Only a message had a menu of its own.

Writing a menu for each kind of thing would make a second way to do everything: each with its own questions before deleting, its own reasons when
something is refused, and one more list to forget when a button is added.

## Decision

- **The menu is read from the screen.** On a right-click, the nearest row or card with something to do is found (`li`, `tr`, `article`, or
  `data-thing`), and each of its buttons, switches and ticks becomes a line: its name, its icon, whether it is on, what it does when the name does not say it, and why it is off.
  Choosing the line presses the button. What asks first there asks first here.
- **What is only on the screen of a thing is added by its row** (`useThing`): the status and the priority of a task, duplicating. The same functions as that
  screen. A line never exists in the menu alone: somebody who never presses the right button misses nothing.
- **On an empty place**: what the card or the screen has at its top (new folder, upload, new task…), then back, reload, copy the link to this screen,
  search, light or dark. A thing with one thing to do has these too, so that a menu is never empty.
- **The browser keeps its menu where it is the useful one**: in a field, over selected text, on a picture, on a link to another site, and everywhere with
  Shift held. A preference of the account turns ours off (`right_click`), in My Bragnan, in the terminal and by asking the assistant.
- **From the keyboard**, with the menu key or Shift+F10, under what has the focus. **With a finger**, a long press on a button of a row; what
  already answers a long press or is dragged keeps doing so.
- **The short name of a button** is `data-does`: "Rename", where its name for a screen reader is "Rename budget.pdf". `apps/web/src/lib/rightClick.test.ts` asks for it.

## Consequences

- A new row or card has its menu without anything to write. A button that must not be in it says `data-no-act`.
- The phone app has no right-click: it keeps its sheets.
- Tasks and automations can be duplicated. A program that somebody approved is not copied: the approval is for one automation.
