# ADR-0156: The home screen is arranged as each person likes

- Status: accepted
- Date: 2026-12-25
- Amends: ADR-0082 (the request on screen), ADR-0092 (the answer and its card)

## Context

The home screen shows the sphere and one answer at a time; arrows go to the other questions of the topic. Some people want
to read the whole conversation as it went, by scrolling. Nobody should lose what they are used to.

## Decision

- **An arrangement is a structure of the home screen, chosen by each person** (`preferences.layout`), among those of
  `contracts/layouts.json`, read by the server and the web app. The first one of the list is the screen everyone knew before
  there was a choice, and what an instance starts with, so that an update changes nobody's screen. The rest of the app is the same in all of them, and so are the
  parts of the home screen: the message box, the cards of the requests, the answer and its steps are never copied.
- **An arrangement is a few traits, not a screen of its own**: `flow` (one answer, or a thread), `sphere`, `list` (the
  requests beside the sphere, in a column, or behind a button) and `split` (what a wide screen puts side by side).
  `lib/layouts.ts` says what they give for the width of the screen; `components/layouts/home.css` gives each part its room.
  A correction of the answer or of the message box is then made once, for all of them. On a narrow screen nothing is side
  by side, and each arrangement keeps its flow.
- **The instance has one for who chose nothing** (`home_layout`, `BRAGNAN_HOME_LAYOUT`), set by those who set what the app
  offers. A person's own choice is `instance` until they choose, so that a change of the administrators reaches them.
- **A phone has its own choice** (`preferences.layout_phone`), `same` until the person makes it: what the arrangement of
  the wide screen leaves once nothing is side by side. `phones` of the contract lists those that differ there, with a
  drawing of their own. With one answer per screen, a finger goes to the next question; the arrows stay.
- **The phone app follows the same choice.** It has the same four, made of what its home screen already had: Presence is
  that screen as it was. One choice for a phone, whether its browser or its app is open, is one thing less to know, and the
  terminal and the assistant change both. Without the sphere, the app does not start the 3D scene.
- **The sphere, the live view and the steps are switches, whatever the arrangement.** `sphere` is `layout` until the
  person says otherwise. Without it the 3D scene is not loaded, what it would project is a picture in the page, what it
  would say is there too, and the guide shows the menu of the avatar, which has the same places.
- **The choice shows what it offers**: a window with an address of its own (`/account/home/layouts`), a card for each,
  a search, and only the filters that tell some of them apart. A card shows a picture of the app itself, which opens as large as the screen. Who prefers the
  drawings has them instead, in that browser.
- **Bragnan helps to choose** (`POST /me/layouts/suggest`): the person writes what they like, and it says which
  arrangements suit them and why. It is a private request made for that alone, as for finding a past one (ADR-0119): it is
  told the arrangements, knows nothing of the person, has no tool, and costs, stops and is limited like any other. It
  changes nothing: its answer is shown as the cards of what it suggests, and the person chooses.
- **The pictures are never out of date, nor in the repository.** The capture of the screens takes each arrangement in
  both themes with a conversation that is the same each time (`layout-*` on the `screenshots` branch), and the image of the web
  app is built with the latest (`scripts/screenshots/layouts.sh`). A server without internet access has them too. An arrangement
  without a picture, as in development, is drawn from the `zones` of the contract.
- **In a terminal they are drawn in characters**, from the same zones (`scripts/layout-art.mjs`, checked by CI), by the
  installer and by `bragnan settings layouts`. A picture turned into blocks of colour was tried: at the size of a
  terminal nothing in it can be told apart.
- **The installer's answer is where the setting starts** (`--layout`, `BRAGNAN_INSTALL_LAYOUT`), read once with the first
  account, as for the browser (ADR-0153).
- **The thread is the home screen with every exchange** (`presence-thread`): the sphere at the top, and under it every exchange of the
  topic, one after the other. The request of the address stays the one the sphere speaks of, at its place among them.
- **Only what is near the screen is read.** Each exchange keeps its question and its room; its answer is asked for
  within a screen or so of what is seen, and leaves the page further away. Once read, it is not asked for again until the
  page is loaded again. The server gives 200 questions at a time, `before` one of them for the older ones.
- **What is on screen does not move.** The first exchange that starts on screen keeps its place while those around it
  are read or grow. The browsers do this by themselves in different ways, and one not at all: it is done by hand in all of
  them (`lib/threadPlace.ts`), without a library. The place is found again when the page is loaded again.
- **An older question that cannot be read is said there, with a button.** It never asks again by itself (ADR-0127).
- **Everywhere** (ADR-0111): on the screen, in the terminal (`bragnan settings set layout presence-thread`,
  `bragnan settings layouts --ask "like a messenger"`) and by asking.

## Consequences

- Another arrangement made of the same traits is a line of the contract, its texts and its room in `home.css`.
- Who has the Classic arrangement on a wide screen, and chose nothing for a phone, has Messages in the phone app too.
- An exchange of the thread that is still at work shows its steps; its questions are answered by opening it.

## Later

- 2026-12-30: "Workbench, in one piece" is gone. It was the workbench without a line, and two pictures that look the same make the
  choice harder. Who had it has the workbench; its name in `BRAGNAN_HOME_LAYOUT` still means it.
- 2026-12-30: every arrangement was looked at while a request thinks, works, writes, asks and is over. In a thread and on a
  phone, what it did on the way folds once its answer is being written: open, it pushed the answer off the screen. Beside the
  sphere, the steps are above the answer, since only three of them fitted under the sphere, and the sphere no longer grows back
  once there is something to read. On a phone, a question is the same message everywhere, with its menu beside it, on the web
  and in the app.
