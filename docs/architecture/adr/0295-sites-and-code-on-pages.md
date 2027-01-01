# ADR-0295: Other sites, and code people paste, on a page

- Status: Accepted (2027-01-01)
- Completes: ADR-0260 (pages people arrange), ADR-0288 (widgets people act on)
- Amends: ADR-0180 (players of other sites) and ADR-0288, for the widgets of pages

## Context

People asked for a widget that holds another site, and for one that holds HTML they write or paste, as the page builders they know have. They also found it a pity that a video they had put on a page
themselves was hidden until a click. And a chart of a table could be bars, a line or shares, when the answers of Bragnan draw ten kinds.

A frame is somebody else's page inside ours. Code that is pasted is worse: run at home, it would have the session of the person and everything Bragnan knows.

## Decision

**Code runs in a document of no site at all.** The web server answers three addresses, `/embed/alone`, `/embed/outside` and `/embed/site`, with an almost empty page. Those for code carry `Content-Security-Policy: sandbox`
without `allow-same-origin`: whatever opens them, the document has no origin, so no session, no storage and no way into the page around it. The page around gives it the code with a message once it is there.

**Nothing to show is ever in an address.** `/embed/site?url=…` would let anybody make a link of this Bragnan that shows a page of theirs. The pages take one message, from the page around them only, and may be framed by
this Bragnan only. The policy of the app itself does not change: a new origin in its `frame-src` for each site would have opened it for every page.

**Alone by default, other sites when a person says so.** The policy of code allows what is in it and nothing else: no picture, no script, no request from elsewhere. One switch, kept with the widget, opens it to HTTPS. When the
code names other sites and nobody decided, the widget asks, and keeps a no as well as a yes.

**The assistant may write both, and open neither.** An address or code can come from something it read. What it puts on a page has no `outside`, and loses it when it changes the address or the code: a site is then only an address with a button **Show this site**,
and code runs alone. A person who types an address in the window, or writes `outside=yes` in the terminal, has decided.

**A site that refuses to be shown is said before it is added.** A browser shows an empty frame and tells the page nothing. The server reads the two headers that decide (`GET /api/v1/framing`), through the guard of everything it reads on the web
(no private address), and answers yes, no, or that it does not know.

**This Bragnan never shows itself in a frame**: its own pages refuse it already, and the frame does not try.

**A player is there at once on a page.** In an answer, the address was chosen by the assistant, and a click stays needed. On a page, somebody put it there to see it. The player is shown without starting by itself, and the window says that its
site receives the address of everyone who opens the page. The list of players stays closed.

**The phone has the same walls.** The code and the site are in a frame with the same sandbox and the same policy, inside a web view that holds nothing else: the microphone that the app may use is never theirs.
On Android, a frame takes every movement of the finger or none: the code says whether it is taller than its place, and the page moves under the finger when it is not. The app hears nothing else from it.

**A chart of a table is any of the ten an answer draws.** Six of them take a second column, which the server counts with the first one in one question; the cloud of points reads two columns of numbers and counts nothing. Beyond twelve series,
the smallest are put together when they can be added up, and left out when they cannot.

## Limits

60 000 bytes of code in a widget, 2 000 crossed groups and 500 points in a chart.

## Consequences

- Each site on a page learns the address of those who open it. The window says so, and an administrator can turn the two widgets off (`page_embeds`): those already there then show nothing.
- Both widgets stay out of pages on the web, where visitors agreed to nothing.
- A site on a secure Bragnan must be secure too: browsers refuse the others, and the window says it.
- Code keeps nothing between two visits: a document without an origin has no storage.
- The static demo has no server to send headers: there the policy is written in the document, and the sandbox on its frame.
