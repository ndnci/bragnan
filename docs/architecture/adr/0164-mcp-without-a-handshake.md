# ADR-0164: MCP without a handshake, and servers that ask the person

- Status: accepted
- Date: 2026-12-25
- Amends: ADR-0023 (MCP client and server), ADR-0024 (sign-ins at MCP servers), ADR-0027 (servers that run as a program)

## Context

The revision 2026-07-28 of the Model Context Protocol removes the `initialize` handshake and sessions: each request says the
version it speaks, who sends it and what it can do, and over HTTP the same is said in headers. A server that needs something
from the person ends the call with questions, and the call is made again with the answers. Clients describe themselves to
an authorization server by a document at an address of theirs, and registering dynamically is on its way out.

Servers of the older revisions are still the most common, and Bragnan's own endpoint has clients of both kinds. Until now Bragnan spoke
only the older revisions and ignored what a server asked.

## Decision

### Both kinds of revisions, on both sides

- **As a client**, Bragnan asks a server who it is (`server/discover`). One that does not know the question is older and gets the handshake.
  A program (stdio) that says nothing within 15 seconds is older too, and one that stops at the question is started again and spoken to the
  older way.
- **The revision found is kept with the server** and used for its next calls, so that each call does not ask again. When a server no longer
  understands, it is asked once more, and the request is sent again only if it speaks something else now: a call that may have done
  something is never repeated otherwise.
- **As a server**, `/api/v1/mcp` answers `initialize` as before, and requests that declare the newer revision without a handshake. It checks that their
  headers say what they say, as the revision asks, so that what stands between both programs is not told something else.
- **Arguments a server wants in headers** (`x-mcp-header`) are sent there. A tool whose marks are not valid is left out, over HTTP.

### A server that asks the person

- **The question waits like an approval**: same table, same place in the app, same notification, same 24 hours. The call is then made again with the
  answer and with the state the server gave, which never leaves the database for a browser.
- **The person sees who asks**, the server's own words as text, that the answer goes to that server, and that no password belongs there. A page to open shows its
  whole address and has to be `https`. Bragnan never opens it by itself.
- **Saying no is always possible** and stops the action. A yes is not an answer: it cannot be given for longer, with others, or from a chat, which has
  no form. A chat says where to answer.
- **The assistant never answers in the place of the person**, and does not see the question. Helpers cannot ask, as for an approval.
- **What is answered is checked** against the fields the server described, and forgotten once the call was made.
- **It ends**: a server asks at most five times during a call, five questions at once of twenty fields each. One that only wants to be called
  again gets three more calls.
- **Nothing else is offered**: Bragnan does not declare that a server can use the person's model (sampling) or see folders (roots), and refuses a server
  that asks for it.

### Signing in

- Bragnan **registers itself when the authorization server allows it**, and gives the address of its document (`/api/v1/oauth/client.json`) otherwise. The revision
  prefers the document. Registering comes first here because it also works for an instance that the internet cannot reach, where nobody
  could read the document.
- The document is public, the same for everyone, and says nothing that the sign-in page does not show.
- When the person comes back, **who answers is compared with who was asked** (RFC 9207) before the code goes anywhere.

## Considered

- **Only the newer revision.** Most servers people connect today would stop working.
- **Asking who it is before each call.** One more request each time, and up to 15 seconds for a program that does not answer.
- **Letting the assistant answer from what it knows of the person.** It would send personal data to a third party without anybody reading the question.

## Consequences

- `approvals` has three more columns. `reply` and `server_state` are empty again once the call ended.
- A tool that takes answers implements `Tool::call_answered`; the others do not change.
- Screens that a server draws and events that start an automation come next, on the same client.
