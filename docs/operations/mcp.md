# MCP: other apps' tools, and Bragnan for other apps

Bragnan speaks the Model Context Protocol (MCP) both ways, over Streamable HTTP, and starts MCP
servers distributed as a program (stdio) in the code sandbox. The same screen holds [agents outside Bragnan](#agents-outside-bragnan-a2a). It speaks the revision 2026-07-28 and the
older ones (2025-11-25, 2025-06-18, 2025-03-26), and finds out by itself which one a server or an app speaks. Design: ADR-0023,
ADR-0027, ADR-0164, ADR-0165, ADR-0166.

## Connecting an MCP server

Each person adds servers in My Bragnan → Other apps (MCP): a name, the server's address (the
Streamable HTTP endpoint the app documents, often ending in `/mcp`) and, if the server needs one,
an access token sent as `Authorization: Bearer`. Bragnan checks the server before saving it and
lists its tools.

- Tools that only read run on their own. Tools that change things ask first, unless the person
  made a rule; tools that may delete always ask. This comes from the hints the server gives
  (`readOnlyHint`, `destructiveHint`); a tool without hints always asks.
- When a check (the **Check** button, or a new token) finds that the server changed its tools,
  the server shows **Needs review**. The assistant keeps the tools it had until the person
  accepts the new definitions.
- A server or any of its tools can be turned off. Every call appears in Activity.

**Servers that ask you something.** In the middle of an action, a server can ask for what it lacks: a
date, a choice, or a page to open, such as a payment. The question appears where approvals do, with the
name of the server, and in your inbox; a chat tells you to answer in the app, and the terminal asks where you write. Your answer
is sent to that server, so never write a password or a key in it. Not answering stops the action, and
a question nobody answers ends after 24 hours. The assistant does not see the question and cannot
answer it for you.

**Servers that show a screen.** Some servers have a page for a result: a map, a plan, a board (the extension MCP
Apps). It appears under the answer, in the web app, with the name of the server and the other sites it may use; it can
take the whole window. Its tools are marked **With a screen** in the list, and those that only its screens use **For its
screens**. The page is the server's own code, so it is kept apart from Bragnan: it gets the result it was made for, not
your conversation, and has no cookie, camera, microphone or position. What it wants to change asks you first, a message it writes
waits in the message box until you send it, and a link is shown before it opens. The phone app and the terminal give the link to
the answer. An administrator can turn screens off for everyone in **Administration → Features**: results are then text only, and
those kept earlier are no longer shown. Design: ADR-0165.

**Servers that say what happens.** Some servers announce events: a new incident, a new order, a table that is booked
(the extension MCP Events). An automation can start from one: in Automations, choose **On an event**, then **When something
happens in a connected service**, the service, and what happens there. You can also ask the assistant in the chat. Bragnan asks
the server what is new, every minute at most and at least once a day, as the server wishes: your instance needs no address on the
internet for it. It starts from now on, once for each event; what happened while the automation was paused is not caught up. What
the server says is data for the automation, never a request from you. A server that does not answer is asked less and less often,
then the automation is paused and you are told. Programs (stdio) have no events, as they only run while they are used, and
events a server only sends to an address are shown but cannot be chosen. Design: ADR-0166.
**From the conversation.** Ask the assistant to connect a service that has an MCP server. It proposes it: a
card under its answer shows the address and why. **Connect** takes you to the service's sign-in, or asks for
its token when it wants one; nothing is sent to the address before that. The assistant has the tools from your
next message. It can also check a server, rename it, turn it off, and remove it after asking. Design: ADR-0185.

**Private servers.** Addresses must be public `https` by default. To let people add a server on
your network, list its origin (`scheme://host:port`) in **Administration → Network and trust**, one per
line, or in `BRAGNAN_MCP_PRIVATE`, comma-separated, in the environment of **both the API and the
worker**:

```
BRAGNAN_MCP_PRIVATE=http://127.0.0.1:8931,https://tools.lan
```

Cloud metadata addresses stay blocked whatever this says.

**Servers that ask for a sign-in.** When a server answers without a token by asking for one
(OAuth 2.1), the form offers **Sign in**: the person signs in at the server's own page and comes
back to Bragnan, which finds the server's authorization server, registers itself there and keeps
the tokens encrypted, renewing them by itself (docs/operations/oauth.md, ADR-0024). The
authorization server's addresses follow the same rule as the server: public `https`, or an origin
listed in `BRAGNAN_MCP_PRIVATE`. A server that offers no sign-in Bragnan can use (no PKCE, no way to
register) takes an access token instead.

Some servers work without an account and need one for part of their tools. Bragnan then adds the server and
offers **Sign in** beside it. For a server added before version 0.14, press **Check** once to see it.

Bragnan registers itself (dynamic client registration). Servers that instead read a client's own document
(client ID metadata document) are given `<public address>/api/v1/oauth/client.json`: this needs an instance
with a public `https` address that the service can reach.

## Agents outside Bragnan (A2A)

Some services publish an agent rather than tools: you give it a message, and it answers, or works for a while. Your assistant can ask those that
speak version 1 of A2A (Agent2Agent), over JSON-RPC or REST.

An administrator first turns on **Administration → Features → Agents outside Bragnan**. Then, in My Bragnan → Other apps (MCP), choose **Add a
server**, then **Agent**, and give it a name, the address of its site or of its card (`…/.well-known/agent-card.json`), and a token if it wants one.
Bragnan reads the card and shows what the agent says it can do.

- **Each message sent to an agent asks you first**, unless you made a rule: it leaves Bragnan. The agent sees that message, never your conversation.
- **An agent may take its time.** Your assistant waits up to ten minutes. After that it can look at the task again when you ask. Stopping your
  request tells the agent to stop too.
- **An agent may ask something.** The assistant answers from what it knows, or asks you. When the agent wants you to sign in, do it on its own site:
  never write a password in the conversation.
- **When its card changes**, or the address where it answers, the agent shows **Needs review**. The assistant uses what you accepted until then.
- **Your token only goes to the site you wrote**, or to a part of it: `api.example.org` for `example.org`. An agent that answers elsewhere is refused with a
  token; write the address of that other site instead.
- Files that an agent makes are named in its answer, and not brought in.

An agent on your network follows the rule of private servers above. Agents that only speak gRPC or version 0.3 cannot be added, nor those that want another sign-in
than a token. Design: [ADR-0214](../architecture/adr/0214-outside-agents.md).

## Servers that run as a program (stdio)

Some MCP servers are a program to start rather than an address. When the code sandbox is set up
(docs/operations/sandbox.md, `BRAGNAN_SANDBOX_URL` for the API and the worker), the form offers
**Program**: the program and its arguments, one per line, and environment variables for the keys
it needs. Bragnan starts it in a locked-down sandbox container, lists its tools and stops it;
each tool call starts it again, in a new container, and stops it after the answer.

- Variable values are stored encrypted with the person's key and never shown again; only their
  names are. **Variables** replaces them all: the program must start with the new values before
  they are kept. Arguments are shown in clear: put secrets in variables.
- Variables the sandbox sets itself are refused (`PATH`, `HOME`, proxies, `LD_*`, …).
- **Internet access** is offered only while internet access for programs is on (Administration →
  Instance → Code sandbox); the program then goes
  out through the sandbox's egress proxy, to the destinations in `BRAGNAN_SANDBOX_EGRESS_ALLOW`
  only (docs/operations/sandbox.md, "Internet access"). Without it, the program has no network.
- The program runs from the sandbox's runtime image, as `nobody`, with `/work` not executable.
  A server that is a single Python or JavaScript file runs as is (`node`, `-e` or `python3`,
  `-c`, …). Anything else must be **installed in a custom runtime image**: see "MCP servers in
  the runtime image" in docs/operations/sandbox.md. `npx -y …` does not work, by design: what
  runs is what you put in the image.
- Sessions share the sandbox's slots (`BRAGNAN_SANDBOX_MAX_RUNS`) with code runs; a busy sandbox
  answers "busy" after 30 s. Programs that do not answer in 120 s when checked fail with
  "took too long".
- A program's error output is never logged or shown: test it by hand with the image when it
  stops (`docker run --rm -i <image> <program> <args…>`).

## Using Bragnan from another app

The MCP address is shown in My Bragnan → Other apps (MCP):
`BRAGNAN_PUBLIC_URL/api/v1/mcp`.

1. In My Bragnan → Devices, create an API token. **Read only** offers only tools that read;
   **Read and change** offers the others too.
2. In the other app, add an MCP server of type "Streamable HTTP" (sometimes called "HTTP") with
   that address and the header `Authorization: Bearer <token>`.

The app sees the person's tools that the permissions allow **without asking**: anything that
would need an approval is not offered, so allow it in My Bragnan → Permissions first if the app
should use it. Critical tools, internal tools and tools of other MCP servers are never offered.
Each call is checked again, appears in Activity as "Another app (MCP)" and is audited; the
assistant's off switch stops them too. Revoking the token cuts the app off.
