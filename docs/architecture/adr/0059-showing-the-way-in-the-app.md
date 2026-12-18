# ADR-0059: Showing the way in the app

Status: Accepted · Date: 2026-12-17

## Context
The guide of the first visit was three boxes of text in a corner. It named places without showing
them, and it could not help later. People ask Bragnan where something is ("where do I add a
model?") and get a path in words, which they then have to follow alone.

Letting the agent point at the interface must not let it act there: what a model writes can come
from a page or an email it read (ADR-0039), and the same screen holds passwords and permissions.

## Decision
- **One guide, two uses.** The web app darkens the screen except for one real control, puts a few
  words beside it and goes on when the person uses the control or presses Next. It opens the panel
  or section the control is in and follows it when it moves. The tour of the first visit and what
  the agent shows are lists of the same steps. The code is ours, without a library.
- **`show_in_app` takes places, not selectors.** A step is a place from a fixed list (the items of
  the menu, the sections of My Bragnan and Administration, a few buttons) and up to 400 characters
  of plain text, 8 steps at most. The list is in `tools/show.rs`; a test keeps it equal to what the
  web app knows (`lib/guide.ts`, `menu.ts`, `settingsTabs.ts`).
- **It shows, it never acts.** The guide does not click, type or confirm. Text is shown as text, so
  it cannot hold a link or markup. Places only administrators have are refused for others.
- **Only where it can be seen.** A client says that it can show guides when it starts a request
  (`shows_guides`; the web app does). For a chat, an automation, a helper or another client the
  tool refuses and the agent explains the way in words.
- **Once, then on demand.** The steps travel as a `guide.shown` event of the run. The guide opens
  when the answer it belongs to ends on the screen that asked. Reconnecting or reading an old
  answer never opens it; a button in the answer does.

## Consequences
- A new menu item, section or pointed button is one line on each side, and the test fails until
  both have it.
- The phone app and the browser extension have their own screens: they keep getting words.
- A misled model can still write misleading words next to a real button. The frame shows they come
  with a guide, sensitive actions keep their own approval (ADR-0009), and secrets are only ever
  asked for by the app's own forms.
