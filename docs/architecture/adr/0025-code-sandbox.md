# ADR-0025: Code sandbox: a separate controller, one locked-down container per run

Status: Accepted · Date: 2026-12-09

## Context
An assistant that can run code calculates, converts and checks things far better than one that
guesses. The code it runs is untrusted: the model writes it, and a page, an email or a document
it read can steer what it writes. The specification (X-003, §16) asks for code to run only in an
isolated sandbox: non-root, read-only file system, dropped capabilities, seccomp, resource limits,
gVisor when available, and never a host shell or the Docker socket in the core. Docker alone is
not strong isolation: a container shares the host kernel.

## Decision

### A separate controller (`crates/sandbox`, binary `bragnan-sandbox`)
- The controller is the only Bragnan process that reaches the container engine. The API and the
  worker never get the Docker socket; they call the controller over HTTP with a bearer token
  (`BRAGNAN_SANDBOX_URL`, `BRAGNAN_SANDBOX_TOKEN`, at least 32 characters, compared in constant
  time). Without a URL the feature is off and the assistant has no tool to run code.
- The controller does one thing with the engine: create, attach, start, wait for and remove
  containers of one configured image, labelled `bragnan.sandbox=run`. It takes no image, command,
  mount or option from the caller, only a language, the code, input files and a time limit. It
  talks to the Docker Engine API over the Unix socket itself (no Docker CLI, no SDK).
- A fixed number of runs at a time (`BRAGNAN_SANDBOX_MAX_RUNS`); a request that waits more than
  30 seconds for a slot is told the sandbox is busy (`429`).
- At start it checks the engine, picks the runtime, pulls the image if it is missing and removes
  containers a previous controller left behind.

### One container per run
- **gVisor first.** With `BRAGNAN_SANDBOX_RUNTIME=auto` (the default) runs use `runsc` when the
  engine has it, which puts a user-space kernel between the program and the host. Without it,
  runs use the standard runtime and the controller warns at start; the health center shows a
  warning. `runsc` makes gVisor required: the controller refuses to start without it.
- **Locked down.** User `nobody` (65534), read-only root file system, every capability dropped,
  `no-new-privileges`, the engine's default seccomp and AppArmor profiles, no network at all
  (`NetworkMode: none`), memory with no swap, CPU, process (`PidsLimit`), open file and core
  dump limits. `/work` and `/tmp` are size-limited `tmpfs` mounts with `noexec,nosuid,nodev`:
  programs are read by the interpreter, nothing written can be executed. No volume, no host
  path, no environment from Bragnan, no logs kept by the engine.
- **Input and output as tar streams.** The engine cannot copy into a `tmpfs`, so the run's files
  go in on the container's standard input as a tar archive (the program, its language, its time
  limit and the input files under `in/`) and the results come out on standard output as one
  (`.stdout`, `.stderr`, `.exit` and the files under `out/`). The runtime image's entry point
  (`deploy/docker/sandbox-run.sh`) unpacks, runs the program under `timeout` and packs. The
  controller reads only regular files with clean names from the archive, within fixed caps
  (64 KiB per stream, 20 files, 2 MiB per file, 8 MiB in all); anything past them is cut and
  flagged, never buffered without limit.
- **Always removed.** The controller kills the container at the time limit plus a grace period,
  whatever the program does, and removes it (with its anonymous volumes) in every case.

### The runtime image (`deploy/docker/sandbox-runtime.Dockerfile`)
Debian slim with Python 3, Node.js, Bash and the core utilities, nothing of Bragnan but the entry
point. Administrators who want libraries build their own image `FROM` it and set
`BRAGNAN_SANDBOX_IMAGE`. Published as `bragnan-sandbox-runtime` next to the server image.

A **data image** (`deploy/docker/sandbox-data.Dockerfile`, published as `bragnan-sandbox-data`)
is the same image plus Debian's Python packages for tables, spreadsheets, PDFs, Word files,
images, charts and numerical work, so administrators need not build one for everyday analysis.
Debian packages rather than pip: they come with the base image's security updates, and the build
fails if one of them does not import.

### The `run_code` tool
- Python, Node.js or Bash, up to 200,000 characters of code, up to 20 text input files and a
  time limit of 1 to 300 seconds (30 by default).
- The result reaches the model framed as data, not instructions: how the program ended, its
  output and the text of small output files.
- It is a **read, low-risk** tool that needs no approval: the run sees only what the model gives
  it, cannot reach the network, Bragnan, the person's files or secrets, and leaves nothing behind.
  It is offered only when the sandbox is set up.

### Deployment
The controller ships in the server image. In Docker Compose it is the `sandbox` service, under
the `sandbox` profile, on the internal network only. It is the only service with the engine
socket mounted (with the socket's group added, not as root) and has the same hardening as the
others: read-only, no capabilities, `no-new-privileges`. `bragnan-sandbox check` is its health
check.

## Consequences
- Whoever controls the controller controls the container engine, so it is a small program with
  one narrow API behind a token, on a network only the API and the worker reach. Its compromise
  is the most serious one after the database's: the engine socket gives root on the host.
- Without gVisor, a kernel vulnerability reachable from a locked-down container could let a
  program escape. Administrators are told so at start and in the health center.
- Programs have no network. Runs that need it (installing packages, fetching data) can get it
  through a per-run egress proxy when the administrator names destinations (ADR-0026). MCP
  servers over stdio (C-003) run in this sandbox as sessions (ADR-0027).
- One container per run costs about a second of start-up (more with gVisor). That is acceptable
  for an assistant's tool call; nothing is reused between runs, which is the point.
- A program is not thrown away unseen: its step keeps the code (the first 64 KiB, in
  `run_steps.code`) and Activity shows it. Code that proves useful becomes an app (ADR-0032)
  through a request the person reads and sends (**Make it an app**), not through a separate
  "scripts" store with its own sharing and permissions. The code is text the model wrote, already
  in the run's transcript; vault values never reach the model (ADR-0006), so they are not in it.
- Tested against the real engine (`crates/sandbox/tests/docker.rs`): files in and out, no network,
  no writes outside `/work`, no privilege gain, time, memory and process limits, cut output, bad
  input refused, wrong token refused, no container left behind.
