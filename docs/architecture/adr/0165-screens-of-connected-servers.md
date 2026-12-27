# ADR-0165: The screens of connected servers

- Status: Accepted
- Date: 2026-12-25
- Relates to: ADR-0023 (MCP), ADR-0164 (MCP without a handshake), ADR-0066 (views of answers), requirements C-003

## Context

A tool of an MCP server gives text. Some results are better seen than read: a seating plan, a map, a board. The
extension MCP Apps (`io.modelcontextprotocol/ui`, stable since 2026-01-26) lets a tool name a page of its server,
`ui://…`, which shows the result and may call the server's tools again. Other assistants show these pages, so servers
already have them.

The page is a program written by somebody else, shown in the middle of an answer of Bragnan. It could try to read the
conversation, to act for the person, to send what it sees elsewhere, or to pass for Bragnan.

## Decision

1. **Bragnan says it shows such pages**, to servers of both eras, and reads what a tool declares: its page and who may
   call it. A tool for the screens alone never reaches the assistant; a tool for the assistant alone is refused to
   screens. Both are part of what the person reviews: a server that adds a screen to a tool has its tools reviewed again.
2. **The page is read right after the call**, in the same connection, and kept with the answer: opening the answer later
   asks nothing of the server. One version is kept for each address of a server, the last one. The arguments and the
   whole result are kept too, as the page needs more than what the model reads. A page that does not come, is
   larger than 2 MB or is not one, and a result over 512 KB, leave the answer with its text: the call itself worked.
3. **The page is alone.** The API serves it under a policy made from what the server declared, in a sandbox without an
   origin: no cookie, no storage, nothing of the page around it, no form sent anywhere. It reaches no site unless the
   server declared it, and then only public names over HTTPS; the answer lists them under the screen. The
   camera, the microphone, the position and the clipboard are never given.
4. **It gets the result it was made for, and nothing else**: not the conversation, nor who the person is. It is told the
   language, the time zone, the colours and the size.
5. **What it asks goes through the person.** A call of a tool follows the same rules as a call of the assistant: what
   reads is done, what changes something asks first, in a window of Bragnan. A message it writes is put in the message
   box, never sent. A link is shown whole before it opens. Calls are limited to 60 a minute and written in the audit log.
6. **What Bragnan does not offer is refused by name**, so that a page does without it: reading other resources, changing
   what the model reads (`ui/update-model-context`), asking the model.
7. **The model is told that the person sees the screen**, so that it does not write the whole result again. It never
   reads what the server kept for the page (`structuredContent` beside a text, `_meta`).
8. **The web app shows the pages.** The phone app and the terminal say that there is one and give the link to the answer:
   nothing there keeps such a page as far from the rest as a browser does.

9. **A screen never takes the place of the answer.** Every action of a service can bring one, and each keeps the result it
   was made for, so a request with five changes had five pages open, four of them out of date. Only the last one of each
   service stays in sight, the others are behind "Earlier screens". On a phone every screen is folded to one line that says
   what it is; on a wide screen only the last one is open. Nothing of a folded screen is read. (Added 2026-12-27.)

An administrator turns screens off with `feature_mcp_screens`, on by default: no page is read any more, results are text,
and those kept earlier are not served.

Removing a server removes its pages and its screens; deleting a request removes its screens.

## Consequences

- The specification puts the page in a second frame, inside one that has another origin. A self-hosted instance has one
  address only. A frame without `allow-same-origin` has an origin of its own already, and the policy comes with the page
  itself: the page sees the same protocol. One that needs storage or a stable origin of its own does not get it.
- A page loaded from its server's own sites can change without a review, as any page of the web. What it can do does not
  depend on it: only tools the person accepted, under their rules.
- A site that a page may use sees the address of the person's browser, as when they open one of its pages.
