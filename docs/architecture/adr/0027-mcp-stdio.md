# ADR-0027: MCP servers over stdio, in the code sandbox

Status: Accepted · Date: 2026-12-09

## Context
Many MCP servers are distributed as a program to start, not as an address: the client starts the
program and speaks JSON-RPC with it on its standard input and output, one message per line (the
stdio transport). ADR-0023 left them out because the core never starts processes: no host shell,
no container engine (AGENTS.md). The code sandbox (ADR-0025) now gives a place where an untrusted
program can run, and its egress proxy (ADR-0026) a way to give it limited network.

Such a program is someone else's code, run with the credentials the person gives it. It must not
reach the host, the database, other people's data or the network beyond what the administrator
allowed, and its credentials must stay as protected as an HTTP server's token.

## Decision

### Sessions in the controller (`crates/sandbox/src/session.rs`)
- The controller gains **sessions**: a container that stays up while a program answers messages.
  `POST /v1/sessions` starts the program (`command`, `env`, `network`), `POST
  /v1/sessions/{id}/messages` writes one message and, when an answer is expected, reads lines
  until the answer with that ID; `DELETE /v1/sessions/{id}` removes the container.
- The container is **hardened exactly like a run** (ADR-0025): gVisor when available, `nobody`,
  read-only root, no capabilities, no new privileges, `/work` as `noexec` tmpfs, memory, CPU and
  process limits, no network unless asked. The program is the container's entry point; nothing
  is installed at start.
- A session takes one of the controller's run slots (`BRAGNAN_SANDBOX_MAX_RUNS`), waits up to
  30 s for one, then reports `busy`. It is closed when idle for two minutes or fifteen minutes
  old, whichever comes first; a reaper checks every ten seconds, and leftovers are removed when
  the controller starts.
- Limits: 64 arguments of at most 4 KB, 64 environment variables (64 KB in all), 4 MB per
  message either way. Variables the sandbox sets itself are refused: `PATH`, `HOME`, `LANG`,
  `NODE_OPTIONS`, `PYTHONPATH`, `PYTHONSTARTUP`, anything with `PROXY`, `LD_*`, `NPM_CONFIG_*`,
  `BRAGNAN*`.
- Notifications from the program are dropped. Its requests are answered for `ping` and refused
  for anything else (`-32601`): Bragnan offers stdio servers no client capabilities (no sampling,
  no roots, no elicitation). Its standard error is kept, the last 4 KB, only to tell that it
  stopped: it is never logged or shown to the model, since it may echo its credentials.

### MCP client (`crates/mcp`)
- A server has a `transport`: `http` (an address, as before) or `stdio` (a `command`). The same
  `Session` type speaks both; for stdio, each check and each tool call starts a session,
  initializes it, makes its requests and closes it, as with HTTP (ADR-0023). Nothing outlives a
  call. Starting a program can take longer than an HTTP round trip: checks wait up to 120 s.
- The program's **environment is sealed** like a token (purpose `mcp.token`, the person's key);
  only the variables' names are kept in clear. A new environment replaces the old one only after
  the program started with it and listed its tools. Arguments are stored in clear and shown to
  the person: secrets belong in variables, which the form says.
- **Network** is off by default. A person can turn it on for a program only when the instance
  allows code with internet access (`BRAGNAN_SANDBOX_INTERNET`, the switch of `run_code_online`);
  the session then goes through the egress proxy, with the controller's allowlist. Turning the
  switch off later stops such programs from starting.
- Without a sandbox, stdio servers cannot be added and their tools are left out of runs.
- Tools, risks from hints, tool review, policy, approvals and audit are unchanged (ADR-0023). A
  stdio server cannot use OAuth sign-in (`oauth_connection_id` must be empty, checked in the
  database).

### Settings
Settings → Other apps (MCP) offers **Address** or **Program** when the sandbox is set up:
program and arguments one per line, name and value pairs for variables, and the network switch
when allowed. A program's row shows its command, the names of its variables and whether it has
internet; **Variables** replaces them (values typed again).

## Consequences
- The default runtime image has Python and Node.js but no package manager in the path the program
  can write to execute (`/work` is `noexec`): MCP servers written as a single script run as is,
  others must be **installed in a custom runtime image** (`BRAGNAN_SANDBOX_IMAGE`), which the
  operations guide shows. Installing at start (`npx -y …`) is not supported, by design: what runs
  is what the administrator put in the image.
- One container per call costs about a second (more with gVisor) on top of the program's own
  start. Acceptable for an assistant's tool call; a pool of warm sessions per server can come
  later without changing the API.
- A program and its credentials meet only in a container that cannot reach the host, other
  containers or, without network, anything at all; with network, only the allowlisted names.
- Tested against the real engine: sessions answer JSON-RPC, requests from the program answered
  or refused, environment given, closed and removed (`crates/sandbox/tests/docker.rs`); a stdio
  server checked, sealed and used in a run, left out without a sandbox
  (`crates/agent/tests/mcp.rs`); the API (`crates/api/tests/mcp.rs`); and the E2E story "mcp
  program".
