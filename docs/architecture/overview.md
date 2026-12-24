# Architecture overview

Bragnan is a modular monolith in Rust with background workers, PostgreSQL as the only primary
database, and a Next.js web client. Decisions are recorded in [ADRs](adr/README.md); what each
requirement maps to is in the [requirements matrix](requirements-matrix.md); threats and
mitigations in the [threat model](../security/threat-model.md).

## Processes

```text
             browser / PWA            CLI, scripts, devices (API tokens, device tokens)
                  │                                   │
                  ▼                                   │
        apps/web (Next.js) ── /api/* ──┐              │
                                        ▼              ▼
                              bragnan-api (Axum) ◄────────── other instances (registry index, discovery)
                                │        │
                     SQL (RLS)  │        │ LISTEN/NOTIFY (live run events)
                                ▼        │
                           PostgreSQL ◄──┘
                         (+ pgvector)
                                ▲
                                │ jobs (SKIP LOCKED leases), outbox, schedules
                        bragnan-worker ──► model providers, mail, Web Push, object stores,
                                │          app hosts (all through the egress guard)
                                │ HTTP + token (optional)
                                ▼
                        bragnan-sandbox ──► container engine: one locked-down container per run

         bragnan-api, bragnan-worker ── HTTP + token (optional) ──► bragnan-voice
                                         (whisper.cpp, Piper; internal network, no route out)

         bragnan-api, bragnan-worker ── HTTP + token (optional) ──► LocalAI
                                         (models an administrator chose; downloads them itself)
```

- **bragnan-api** serves the REST API under `/api/v1` (OpenAPI at `/api/openapi.json`), Server-Sent
  Events for live runs, the signed discovery document (`/.well-known/bragnan`), the public app
  registry index when enabled, and optionally Prometheus metrics on a separate listener.
- **bragnan-worker** runs durable jobs: agent runs, memory ingestion and embeddings, file purges and
  storage migrations, notification delivery, automations, update checks, maintenance and
  statistics roll-ups. A crash never loses a job: leases expire and the job is retried.
- **apps/web** renders the "presence" interface (sphere, orbital menu, panels). `/` is rendered on
  the server with prefetched data; everything else talks to the API through `/api/*`.
- **bragnan-sandbox** (optional) runs the code the assistant writes, one network-less, locked-down
  container per run, gVisor when available, and MCP servers that are a program as sessions
  (ADR-0025, ADR-0027), and the browser the assistant uses for web pages, a Chromium in such a
  container that reaches pages only through the egress proxy (ADR-0028,
  [operations](../operations/sandbox.md)); its owner can watch it and take it over from the web
  app, through the API (ADR-0029). It also holds the workshops, under gVisor only: one home
  directory per person, where the software their assistant installs stays (ADR-0090).
- **bragnan-voice** (optional) turns speech into text and text into speech on the instance's own
  machine, for people who choose it over their browser's speech or a provider; it has no route
  out, and the worker hands it the pinned, checksummed models an administrator installs
  (ADR-0031, [operations](../operations/voice.md)).
- **LocalAI** (optional, absent by default) runs the models an administrator downloads: text, images,
  speech, videos and music. Its models are a shared provider named "This server" (ADR-0087,
  [operations](../operations/local-models.md)).
- **bragnan** (CLI) administers an instance: setup, doctor, configuration check, updates, tokens,
  the agent kill switch, background tasks, apps, release signing, evaluations
  ([reference](../operations/cli.md)).

Nothing in the core or the agent gets a host shell or the Docker socket. Third-party code runs as
WebAssembly in the app sandbox (ADR-0018); code the assistant writes runs only through the
separate sandbox controller, the one process that reaches the container engine (ADR-0025).

## Data and isolation

- Every tenant row carries `tenant_id` (and a workspace or user where relevant). The API and worker
  connect as a role that cannot bypass row-level security and set the identity per transaction
  (`SET LOCAL`). A few named, audited system paths use the owner role (ADR-0003).
- Secrets use envelope encryption (XChaCha20-Poly1305 data keys wrapped by a master key kept outside
  the database); they never reach logs, events, prompts, URLs or embeddings (ADR-0006).
- Files are stored on local disk or S3-compatible stores; PostgreSQL keeps metadata, versions and
  the trash, and bytes are only deleted by a purge job (ADR-0015).
- App packages and their signatures live in PostgreSQL (so backups include them); each app's own
  data is a locked-down SQLite file per user (ADR-0018).

## Agent

A run is a typed sequence of steps and events (ADR-0005). The executor calls a model through the
provider layer with a stable system prompt and per-call context (ADR-0012), offers a
subset of tools, and sends every tool call through the policy engine: deny by default, sensitive
actions wait for the person's approval, grants are bounded, and a kill switch stops everything
(ADR-0009). Budgets are reserved before each model call and settled after (ADR-0010). Memory is
retrieved by hybrid search (full text + vectors, RRF, MMR) through the context router (ADR-0011).
Apps add tools to the same registry under the same policy; skills add reviewed procedures, never
code (ADR-0019).

## Outbound calls

Every outbound request (providers, webhooks, update checks, registries, app hosts, OIDC) goes
through `bragnan-net`: URL validation, DNS resolution then address checks (metadata, link-local
and private ranges blocked unless allowed), no redirects to blocked addresses, timeouts and size
limits.

## Code map

| Path | What it holds |
|---|---|
| `crates/core` | Configuration, error model, identifiers, redaction, telemetry |
| `crates/db` | Pool, migrations (`crates/db/migrations`), tenant-scoped transactions, audit |
| `crates/settings` | Settings of the instance changed in the app, merged with the environment, and the signal that applies them without a restart |
| `crates/queue` | Durable job queue, outbox, worker runtime |
| `crates/identity` | Users, bootstrap, passwords, sessions, two-step sign-in, passkeys, OIDC, device tokens, pairing, workspaces, invitations, API tokens |
| `crates/vault` | Envelope encryption, keyring, vault items, TOTP, import/export, secret broker |
| `crates/net` | Egress guard, hardened HTTP clients, and the egress proxy for sandbox runs with network |
| `crates/providers` | Model provider adapters, catalogue, prices |
| `crates/agent` | Run protocol, executor, tools, policy, approvals, budgets, activity, skills |
| `crates/memory` | Context router, memory items, ingestion, embeddings, retrieval, people |
| `crates/tasks` | Tasks, lists, projects, dependencies, reminders |
| `crates/automations` | Schedules, events, webhooks, runs |
| `crates/notify` | Inbox and delivery channels |
| `crates/storage`, `crates/files` | Object stores; folders, versions, trash, quotas, scans, share links, migrations, sorting rules |
| `crates/apps` | App manifest, packages, WebAssembly runtime, catalogue, registries |
| `crates/mail` | IMAP and SMTP accounts (password or XOAUTH2), message parsing, authenticated commands by email |
| `crates/channels` | The registry of chat apps (22 two-way, 4 for notifications only), their APIs, chat links and sealed destinations |
| `crates/mcp` | MCP client (Streamable HTTP, and stdio through code sandbox sessions), tool validation, connected servers |
| `crates/apis` | Web APIs people connect (ADR-0089): ready-made services, OpenAPI documents and GraphQL schemas, calls signed with a key of the vault, proposals |
| `crates/sandbox` | Code sandbox: the controller (`bragnan-sandbox`, Docker Engine API, hardened containers, tar input and output, sessions for MCP programs, the browser and workshops) and the client the agent's `run_code` and browser tools use |
| `services/browser` | The browser driver started in the sandbox: Chromium through Playwright, JSON-RPC on its standard streams (ADR-0028) |
| `services/voice` | The voice service: whisper.cpp and Piper behind a small Node server, with the pinned model catalog (ADR-0031) |
| `crates/local-models` | Models that run on the server: the catalog made from LocalAI's index, its client, whether this machine can run a model, the settings (ADR-0087) |
| `crates/oauth` | OAuth connections: sign-in at email providers and MCP servers (discovery, registration, PKCE), sealed tokens, refresh with rotation, revocation |
| `crates/evals` | Reproducible retrieval and memory evaluations |
| `crates/api`, `crates/worker`, `crates/cli` | The three main binaries |
| `crates/paired` | What the programs of a person's computer share, the terminal and the desktop app: pairing, this device's tokens, calls to the HTTP API (ADR-0143) |
| `crates/terminal` | The terminal client people install on their computer: the HTTP API and nothing else (ADR-0113) |
| `apps/web` | Next.js client, Playwright end-to-end tests (`apps/web/e2e`) |
| `packages/sdk`, `packages/i18n` | TypeScript SDK generated from OpenAPI; EN/FR/IT/ES/DE catalogues |
| `sdk/rust`, `sdk/js`, `examples/apps` | App SDKs and example apps |
| `deploy` | Compose files and Dockerfiles |

The hosted commercial service is outside this repository; ADR-0008 sets the boundary.

Planned (see the matrix): `apps/mobile` (Expo), `apps/extension` (WXT), `apps/docs` (VitePress),
and the installer.
