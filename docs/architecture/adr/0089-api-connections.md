# ADR-0089: Web APIs people connect, with their keys in the vault

Status: Accepted · Date: 2026-12-20

## Context
Most services have an API and few have an MCP server (ADR-0023). Until now the assistant could call
one with `call_api`: one request at a time, to an address it had to know, with a key it had to find in
the vault and how to send it. Nothing remembered how an API works, so each request read its
documentation again, asked the person again, and often guessed wrong.

## Decision

### A connection
- A connection is **where an API is, how it is signed in to, and which item of the vault holds the
  key**. It never holds the key: a key typed in the form is first saved in the person's vault, as an API
  key or a login, then used from there. Deleting the item stops the connection; deleting the connection
  leaves the item.
- Connections belong to one person (row-level security). An administrator allows private addresses, as
  for MCP servers: `BRAGNAN_API_PRIVATE`, also in **Administration → Network and trust**.
- Ways to sign in: none, `Authorization: Bearer`, Basic, a header of its own with an optional word
  before the key, one or two query parameters, and OAuth 2 client credentials (the token is exchanged
  when needed and kept in memory only).
- **REST and GraphQL** are the same thing to people. What an API can do is read once: from its OpenAPI
  document (versions 2 and 3, JSON or YAML, at an address or pasted), from the GraphQL schema, or from
  the list that comes with a ready-made service. Up to 5,000 operations are kept, each in a compact
  form (parameters and body, what is required first), and searched by words in PostgreSQL.
- **Ready-made services** (`crates/apis/services.json`, 51 of them) hold the address, the way to
  sign in, the fixed headers, where the key is made and one harmless request that tells whether it
  works. Each was read in the service's own documentation. A service needs one key a person can make
  alone; those that only offer a sign-in page (an authorization code) are left out. Since ADR-0272 they can be connected too.

### Calls
- Seven tools. `api_list` and `api_search` find the operation; **`api_read` and `api_write` are two
  tools** because what they risk differs: reading runs on its own, changing asks first, deleting asks
  every time. What a call does is decided here, never by the assistant: the method, the few POST that a
  service documents as searches, and for GraphQL the document itself, read word by word (anything that
  is not plainly a query is a change or an error).
- **Changes are closed by default.** A connection may only read until the person turns changes on for
  it. A closed one is refused before anyone is asked.
- The key is opened last, for one call, and put on the request only. Every form of it (encoded, in an
  address, the token it was exchanged for) is removed from the answer. Headers that carry keys cannot be
  set by hand. A path cannot leave the connection's address, and redirects are never followed.
- `call_api` stays for a single request to an API nobody needs to keep, and goes through the same code.
- **Checking a connection sends a request**, for an API described by hand too: its test address (a path that
  only answers with a right key, given by the person or proposed by the assistant), or else its address. The
  answer is one of three: the key works, it is refused, or the API answers and nothing tells whether the key
  is right. A call that succeeds with the key says that it works.

### The key and the vault
- The connection points to an item of the vault, whose value is read at every call: a change made there is
  enough. A new key typed on the connection replaces the value of the item that the connection made; a key
  the vault already has is used from there, never saved twice. The item says what signs in with it.

### Headers filled in from the vault (added 2026-12-28)
An API may want a second key beside the first. A header of a connection described by hand names an item of the vault
(`secret_headers`: the item, and the text before its value), opened for each call like the key, hidden from every answer
like it, and part of where keys go: sent to a new origin, it has to be chosen again. Only the person chooses one. A proposal
of the assistant keeps those that are there when it stays at the same origin, and loses them otherwise; an app made from a
connection never carries them. A key typed as a plain header is still refused.

### A refused key (added 2026-12-28)
A connection to Discord described by the assistant sent its key as `Bearer`, where Discord wants `Bot`. Every call was
refused, "Check" read an address that answers whatever the key is and took the refusal back, and the person was told to
replace a key that may have been good.
- A description made by hand at the address of a ready-made service takes that service's rules (`Setup::or_ready_made`),
  and its check when no test address was given.
- When such a connection is refused, the same key is tried once more the way the service wants it, only when it goes
  to the same origins. What works is kept, and written in the audit log.
- The path of the last refused `GET` is kept, without its parameters: "Check" reads it again. An answer that proves nothing
  never takes back a refusal.
- The assistant is told how the key was sent, and that a refusal has two possible reasons. Ways of sending a key are
  never tried one after the other at an address nobody knows: that is guessing with somebody's key.

### What the assistant may set up
- `api_connect` and `api_update` let it describe an API it read the documentation of. An address, a way
  to sign in and the right to change things are **proposals**: kept apart, contacted by nothing and used
  by nothing until the person reads them on screen, chooses the key and approves. The existing
  connection goes on as it is meanwhile. A proposal changed while it was being read has to be read again.
- It may rename a connection, turn it off and rewrite the list of operations by itself.
- **A key never goes somewhere new by itself.** When a change would send it to another origin (scheme,
  host or port, the address that exchanges tokens included), the key has to be chosen again.

## Consequences
- What an API's document and answers say is text written by others: they reach the assistant framed as
  data, and make outgoing actions ask for the rest of the request (ADR-0018 rules, requirement A-008).
- A service may change its API: its documentation, not Bragnan, is the reference, and a connection to
  any service can be described by hand.
- The addresses and rules of the ready-made services were checked against their documentation and with
  requests that carry no key. They were not tried with a real account of each service.

## Rejected
- **The key in the connection**, sealed like an MCP token: a second place to keep, rotate and audit
  secrets, when the vault does all three.
- **One tool per operation**, as MCP servers have: a single API has hundreds, and they would fill the
  prompt.
- **One tool for every call**: its risk would be the highest of them all, so reading would ask too.
- **Trusting the assistant to say whether a call reads**: the text of a page could talk it into it.
