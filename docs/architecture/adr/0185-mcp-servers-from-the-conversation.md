# ADR-0185: MCP servers proposed in the conversation, and sign-ins a server only announces

Status: Accepted · Date: 2026-12-26 · Amends ADR-0023, ADR-0024

## Context
The assistant can propose a web API to connect (ADR-0089), but for an MCP server it could only give the link
to the screen: people read an address in its answer, opened My Bragnan, and copied it there by hand.

A second gap showed with the same servers. Bragnan offered a sign-in only when a server refused its first
request (401). Some servers answer anyone, list all their tools, and refuse only the calls that need an
account. Bragnan showed such a server as working, with no way to sign in, and most of its tools failed.

Last, the MCP authorization specification (2025-11-25) lets a client name the address of a document that
describes it (client ID metadata document) instead of registering. Servers that offer only that could not be
signed in to.

## Decision

### A proposal, decided by the person
- Five tools: `list_mcp_servers`, `connect_mcp_server`, `update_mcp_server`, `check_mcp_server`,
  `remove_mcp_server`. None begins with `mcp_`, the mark of the tools of a server.
- `connect_mcp_server` writes a **proposal**: the server's row with `proposal` (the reason in the assistant's
  words, and whether the request had read outside content), off, without tools. The database refuses a
  proposal that is on. **Nothing is sent to the address before the person decides**: an address found in a
  page is a way to send data out, and the click is the person's.
- The card under the answer, and My Bragnan → MCP servers, show the name, the address and the reason, with a
  warning when the request had read something from outside. **Connect** reaches the server for the first time:
  it is kept with its tools, or sends the person to its sign-in, or asks for a token, which only the person
  types. Coming back from the sign-in approves the proposal. Declining removes it.
- The tools join from the person's next message: a request's tools are chosen when it starts.
- Renaming, turning off or on and checking run on their own; removing asks, as for an API. The address, the
  token and the choice of tools stay on the screen. A server that is a program (ADR-0027) is added on the
  screen: its command runs code and its variables hold keys.

### A sign-in that a server announces without asking for it
- When a server answers without a token, Bragnan also reads its protected resource metadata (RFC 9728). If it
  names a sign-in Bragnan can use, the server is kept and **Sign in** is offered beside it
  (`sign_in_offered`). The check does it again, so servers added before get it too.
- A call refused with 401 offers the sign-in as well, and the assistant tells the person where it is.

### Client ID metadata documents
- `GET /api/v1/oauth/client.json` describes the instance: its name and where sign-ins come back. It is public
  and holds no secret.
- Dynamic registration stays first, because it also works for an instance the internet cannot reach. The
  document is used where nobody can register, by instances with an `https` address.

## Consequences
- Adding a server is a sentence and a click, and its sign-in when it has one.
- Adding or checking a server without a token costs up to four more requests to it, bounded to 10 seconds.
- Whether a sign-in opens more tools is not known for sure: servers do not all say which tools need it.
