# MCP: other apps' tools, and Bragnan for other apps

Bragnan speaks the Model Context Protocol (MCP) both ways, over Streamable HTTP. Design: ADR-0023.

## Connecting an MCP server

Each person adds servers in Settings → Other apps (MCP): a name, the server's address (the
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

**Private servers.** Addresses must be public `https` by default. To let people add a server on
your network, list its origin (`scheme://host:port`, comma-separated for several) in
`BRAGNAN_MCP_PRIVATE`, in the environment of **both the API and the worker**:

```
BRAGNAN_MCP_PRIVATE=http://127.0.0.1:8931,https://tools.lan
```

Cloud metadata addresses stay blocked whatever this says.

**Not yet:** servers started as a local program (the stdio transport) need the sandbox, and
servers that require an OAuth sign-in need the OAuth connection manager. Both are planned.

## Using Bragnan from another app

The MCP address is shown in Settings → Other apps (MCP):
`BRAGNAN_PUBLIC_URL/api/v1/mcp`.

1. In Your account → Devices, create an API token. **Read only** offers only tools that read;
   **Read and change** offers the others too.
2. In the other app, add an MCP server of type "Streamable HTTP" (sometimes called "HTTP") with
   that address and the header `Authorization: Bearer <token>`.

The app sees the person's tools that the permissions allow **without asking**: anything that
would need an approval is not offered, so allow it in Settings → Permissions first if the app
should use it. Critical tools, internal tools and tools of other MCP servers are never offered.
Each call is checked again, appears in Activity as "Another app (MCP)" and is audited; the
assistant's off switch stops them too. Revoking the token cuts the app off.
