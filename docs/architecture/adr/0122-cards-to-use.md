# ADR-0122: Cards to use, a page that follows them, and views shown when they help

Status: Accepted · Date: 2026-12-22 · Amends [ADR-0093](0093-views-of-an-answer.md)

## Context
The views of an answer came too rarely: the instructions listed them and ended with "a short answer needs none", and
the model took the easy way. And a card could be read, not used: no picture of what was found on the web, no button,
no quantity. "Do my shopping" ended as a list of words.

## Decision
- **The instructions say which situation calls for which view**, and when none does (small talk, one fact, one or two
  sentences; rarely more than two views in an answer).
- **Cards have a layout** (`list`, `grid`, `large`), up to three **buttons** (open a page, open a file, say a sentence as
  the person) and a **quantity**, `- n +`, whose name formulas use. A total stays in view under them. "Send my choice"
  sends the quantities as the next message, like a form: it approves nothing.
- **`document` is a page**, in Markdown with formulas, which follows quantities and controls as they move. It is printed
  or saved as a PDF by the browser, from a copy in a frame of its own: every script and font the person's computer has,
  no service to run, nothing sent.
- **Pictures of web pages go through the server.** An answer that loads a picture from an address is the classic way to
  make a model leak what it knows: the address carries it. So a picture is fetched only when `web_read` or
  `web_search` gave that very address as a picture, in the same conversation: not when the model wrote it, nor when a
  program or the text of a page did. The server fetches it once through the network guard (https, public addresses
  only), reads it as PNG, JPEG or WebP within limits, encodes it again at 720 pixels at most and keeps it with the
  request (`answer_pictures`). It goes with the request, private ones included. The device of the person never calls the
  site.
  Galleries show them too, with the page each one comes from; the browser and the phone only know an address of the
  instance, never the site's.
- **Nothing moves.** The place of a picture is there before it, a letter on a tint stands for one that does not come, and
  the longest value a quantity can take has its room from the start. A browser test measures the shift while
  quantities change.
- **Chat apps, emails and the terminal** say how many of each and the total; the quantities are changed in the app or
  said in a message. The phone has the cards and their buttons, and shares a document as text.

## Consequences
- The line of each view in the instructions is part of what providers cache: they may take 5,200 characters, up from 4,500.
- `web_read` tells up to twelve pictures of a page, with its first part, and `web_search` the picture of a result
  where the service gives one (SearXNG, Brave, Exa, Serper).
- A picture asked again later comes from the database: 720 pixels in JPEG weigh about 60 kB, and a request keeps
  80 at most.
