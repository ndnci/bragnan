# ADR-0214: Agents outside Bragnan, over A2A

- Status: Accepted (2026-12-26)
- Uses: [ADR-0023](0023-mcp.md) (MCP servers and the review of their tools), [ADR-0157](0157-what-is-on-or-off.md) (what is on or off)
- Completes: [ADR-0213](0213-coding-agents.md) (coding agents)

## Context

Companies and tools publish agents of their own: one plans trips, one knows the stock of a shop, one looks after a server. People want their
assistant to ask them, rather than copy a question from one to the other.

Agent2Agent (A2A) is the open protocol for this. An agent says in a card who it is, what it can do and where it answers; it is given a message, and
answers at once or with a task that takes time. Version 1.0 is stable, and is not compatible with 0.3.

## Decision

**An agent outside is kept like an MCP server.** It has the same needs: an address, a token, something to review, a switch, rules on what asks first.
The table, the sealed token, its rotation, the backups, the journal and the screen are those of ADR-0023, with a third kind of connection, `a2a`.

**It gives two tools.** `ask` sends a message and waits for what comes of it; `follow` looks at a task that was still going on. The description of
`ask` is what the card says of the agent and of its skills: the person reviews it when they add the agent, and again when it changes, together with
the address where the agent answers. `ask` sends something out of Bragnan, so it asks first; `follow` only reads.

**The client is ours, and small.** The official one for Rust brings 183 packages, gRPC included. JSON-RPC and REST are spoken, whichever the card
lists first, because an agent may offer only one of them. gRPC and version 0.3 are not.

**Bragnan looks, and is never called.** A long task is looked at after one second, then less and less often, for ten minutes at most. After that the
assistant has the name of the task, and looks again later. Nothing outside needs to reach the instance. When the person stops their request, the agent is
told to stop the task.

**The card does not decide where the token goes.** The address in the card passes the same guard as the one the person wrote. A token is only sent to
the host they wrote, or to a part of it (`api.example.org` for `example.org`). A private address that the administrator allowed is used only when the
person wrote it.

**What an agent says is outside content.** Its card, its answers, its questions and the state of its tasks are somebody else's words (ADR-0039). A question is
given to the assistant, which answers from what it knows or asks the person. When an agent wants a sign-in, the person does it on its side; no
password goes through the conversation. A file is named and never brought in.

**Off until an administrator turns it on**, since what is sent leaves the instance. The assistant cannot add an agent.

## Not done

- **Being an agent for others.** Other programs already reach Bragnan by MCP, by the address compatible with OpenAI and by the API, each with a token and its limits. A
  fourth way in would have to answer strangers' agents, and nobody asked for it yet.
- **Signed cards.** A signature is worth what its key is worth. When the card itself says where the key is, it proves only that whoever holds that address
  signed it, which `https` already says.
- **Other sign-ins than a token** (OAuth, a key in a header of its own, certificates).

## Consequences

- The screen of the MCP servers also holds agents, with a mark of their own.
- An agent that moves to another address is used again only once the person accepted it.
