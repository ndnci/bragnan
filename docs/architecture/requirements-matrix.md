# Requirements matrix

Each requirement of the specification has an ID; this page says where it is implemented, how it
is tested and where it is documented. Status: **done** (implemented with passing tests),
**partial** (what is missing is stated), **planned** (not started).

`scripts/check-requirements-matrix.sh` (run by `make lint`) fails when a path quoted here does not
exist. Update a row in the same commit as the change. E2E stories are in
`apps/web/e2e/presence.spec.ts` and named here by their title.

## Foundation

| ID | Requirement | Status | Code | Tests | Docs |
|---|---|---|---|---|---|
| F-001..003 | Repository rules, local agent state, AGENTS.md | done | `AGENTS.md`, `.gitignore` | — | `AGENTS.md` |
| F-004 | Architecture overview and ADRs | done | — | — | `docs/architecture/overview.md`, `docs/architecture/adr/README.md` |
| F-005 | This matrix | done | `scripts/check-requirements-matrix.sh` | `make lint` | this page |
| F-006 | Licence, notice, trademarks, security policy, contributing, code of conduct | done | `LICENSE`, `NOTICE`, `TRADEMARKS.md`, `SECURITY.md`, `CONTRIBUTING.md`, `CODE_OF_CONDUCT.md` | — | — |
| F-007 | Rust toolchain and workspace | done | `rust-toolchain.toml`, `Cargo.toml` | CI | — |
| F-008 | pnpm workspace, strict TypeScript, Prettier, ESLint | done (no Turborepo: `pnpm -r` is enough with one web app; revisit with mobile and extension) | `pnpm-workspace.yaml`, `tsconfig.base.json`, `apps/web/eslint.config.mjs` | CI | — |
| F-009 | Makefile with every required target | done | `Makefile`, `make/build.mk` | — | `AGENTS.md` |
| F-010 | Dev and production Compose | done | `deploy/compose` | local smoke run | `docs/operations/docker-compose.md` |
| F-011 | CI (Rust, JS, E2E, images) | done (not yet run remotely) | `.github/workflows/ci.yml` | — | — |
| F-012 | Build cleanup | done | `scripts/prune-build.sh` | — | `AGENTS.md` |

## Backend core and identity

| ID | Requirement | Status | Code | Tests | Docs |
|---|---|---|---|---|---|
| B-001 | Config, errors (problem+json), ids, telemetry | done | `crates/core` | unit tests | — |
| B-002..004 | Pool, migrations, tenant transactions, RLS with a non-bypass role | done | `crates/db`, `crates/db/migrations` | `crates/db/tests/rls_isolation.rs` | ADR-0003 |
| B-005 | Durable job queue (leases, retries, dead-letter, outbox) | done | `crates/queue` | `crates/queue/tests/queue.rs` | ADR-0002 |
| B-006 | HTTP server, OpenAPI, request ids, security headers, rate limits | done | `crates/api/src/lib.rs`, `crates/api/src/openapi.rs` | `crates/api/tests/http_flow.rs`, `crates/api/tests/rate_limit.rs` | — |
| B-007 | Bootstrap token, Argon2id, sessions, CSRF, audit | done | `crates/identity` | `crates/identity/tests/identity_flow.rs`, E2E "first run" | ADR-0017 |
| B-008 | Two-step sign-in (TOTP, recovery codes) | done | `crates/identity/src/mfa.rs` | `crates/identity/tests/two_factor.rs`, E2E "security" | ADR-0017 |
| B-009 | OIDC sign-in | done | `crates/identity/src/oidc.rs` | `crates/identity/tests/oidc_tokens.rs`, `crates/api/tests/oidc.rs`, E2E "single sign-on" | ADR-0017 |
| B-009b | Accounts from the sign-in provider: the named subject becomes the first administrator of an instance nobody set up; a regular account for people the provider lets in, when allowed; first password and password change | done | `crates/identity/src/oidc.rs`, `crates/identity/src/bootstrap.rs`, `crates/identity/src/password.rs`, `crates/api/src/routes/me.rs`, `apps/web/src/app/setup/page.tsx`, `apps/web/src/components/panels/PasswordSettings.tsx` | `crates/api/tests/oidc.rs`, `crates/api/tests/cloud_contracts.rs`, `crates/core/src/config.rs` | ADR-0051 |
| B-010 | Passkeys (WebAuthn) | done | `crates/identity/src/passkeys.rs` | `crates/api/tests/passkeys.rs`, E2E "passkeys" | ADR-0017 |
| B-011 | Device tokens with rotating refresh and reuse detection | done | `crates/identity/src/session.rs` | `crates/identity/tests/device_tokens.rs` | ADR-0017 |
| B-012 | Workspaces, roles, invitations | done | `crates/identity/src/invitations.rs` | E2E "people" | — |
| B-012b | Avatars and workspace icons: a photo, a drawn avatar or initials for each person; a picture, a symbol and colour or a letter for each workspace; renaming, a translated "Personal" and a switcher | done | `crates/identity/src/avatar.rs`, `crates/identity/src/workspace.rs`, `crates/files/src/picture.rs`, `crates/api/src/routes/avatars.rs`, `apps/web/src/components/Avatar.tsx`, `apps/web/src/components/WorkspaceIcon.tsx` | `crates/api/tests/avatars.rs`, `picture::tests`, `apps/web/src/lib/avatars.test.ts`, `apps/web/src/lib/workspaces.test.ts`, E2E "avatars and spaces" | ADR-0067 |
| B-013 | Pairing, signed discovery, instance identity | done | `crates/identity/src/pairing.rs`, `packages/sdk/src` | `crates/api/tests/http_flow.rs`, E2E "devices" | — |
| B-014 | Worker binary, scheduler, graceful shutdown | done | `crates/worker` | `crates/worker/tests/updates.rs` | — |
| B-015 | Admin CLI: setup, status, doctor, config, update, admin, token, agent, task, app | done (backup and restore are in the installer, see D-002) | `crates/cli/src/admin.rs`, `crates/cli/src/main.rs` | `admin::tests` (tokens, kill switch, config report) | `docs/operations/cli.md` |
| C-004 | Signed webhooks, API tokens | done | `crates/automations/src/webhook.rs`, `crates/api/src/routes/api_tokens.rs` | `crates/api/tests/api_tokens.rs`, E2E "API tokens" | ADR-0014 |

## Agent, providers, budgets

| ID | Requirement | Status | Code | Tests | Docs |
|---|---|---|---|---|---|
| A-001..002 | Typed run protocol, event store, SSE with resume | done | `crates/agent/src/runs.rs`, `crates/api/src/routes/runs.rs` | `crates/agent/tests/runs.rs`, E2E "agent run" | ADR-0005 |
| A-003..006 | Tools, policy (deny by default), approvals, kill switch, bounded loop, checkpoints | done | `crates/agent/src/executor.rs`, `crates/agent/src/tools` | `crates/agent/tests/executor.rs`, `crates/agent/tests/adversarial.rs`, E2E "tools" | ADR-0009 |
| A-007 | One assistant named Bragnan for everyone (no name to choose, no rename) | done | `crates/db/migrations/20270109000001_one_name.sql`, `crates/agent/src/executor.rs`, `apps/web/src/app/setup/page.tsx` | `crates/api/tests/http_flow.rs`, `crates/identity/tests/identity_flow.rs`, E2E "settings: sections, theme and language" | ADR-0038 |
| A-008 | Outside content (web, email, MCP, API answers, attachments) makes outgoing actions ask, except browser steps on a site the request opened | done | `crates/agent/src/policy.rs`, `crates/agent/src/executor.rs`, `crates/agent/src/tools/browser.rs` | `crates/agent/tests/executor.rs` (outside_content_makes_outgoing_actions_ask), `crates/agent/src/tools/mod.rs` unit tests | ADR-0039 |
| A-009 | Settings from the chat: find_settings and change_setting over one catalog; security and permission settings screen only | done | `crates/agent/src/settings_catalog.rs`, `crates/agent/src/tools/settings.rs` | `crates/agent/tests/settings.rs`, `crates/agent/src/settings_catalog.rs` unit tests | ADR-0040 |
| A-010 | Showing the way in the app: one guide over the real controls, for the first visit and for the agent (show_in_app); known places only, never acts | done | `crates/agent/src/tools/show.rs`, `apps/web/src/lib/guide.ts`, `apps/web/src/components/Guide.tsx` | `crates/agent/tests/guide.rs`, `apps/web/src/lib/guide.test.ts`, `apps/web/e2e/presence.spec.ts` | ADR-0059 |
| P-001..002 | Provider trait and adapters | done | `crates/providers` | `crates/providers/tests/adapters.rs`, E2E "models" | — |
| P-003..006 | Catalogue, prices, profiles, usage, budgets | done | `crates/agent/src/usage.rs` | `crates/agent/tests/billing.rs`, E2E "budgets" | ADR-0010 |
| P-007 | Fake provider only in test/demo | done | `crates/providers` | unit tests | ADR-0007 |
| P-008 | Encrypted provider keys, connectivity test | done | `crates/api/src/routes/providers.rs` | E2E "models" | — |
| P-009 | A model provider supplied by the host from settings: one shared read-only provider, written at start and after setup, key sealed and replaced when it changes, removed with the setting; a model for each profile and a light model for people who chose none | done | `crates/core/src/config.rs`, `crates/agent/src/providers.rs`, `apps/web/src/components/panels/ModelsSettings.tsx`, `contracts/cloud/v1/data-plane.schema.json` | `crates/agent/tests/managed_provider.rs`, `crates/api/tests/managed_provider.rs`, `crates/api/tests/cloud_contracts.rs` | ADR-0050 |

## Memory and evaluation

| ID | Requirement | Status | Code | Tests | Docs |
|---|---|---|---|---|---|
| M-001..008 | Schema, context router, ingestion, embeddings, hybrid retrieval, versions, forgetting, private mode, export | done | `crates/memory` | `crates/memory/tests/memory_flow.rs`, `crates/agent/tests/memory.rs`, E2E "memory" | ADR-0011, `docs/operations/local-embeddings.md` |
| M-009 | People | done | `crates/memory` | E2E "memory" | — |
| M-010 | Cost-aware calls | done | `crates/agent/src/executor.rs` | `crates/evals/tests/evaluate.rs` | ADR-0012 |
| M-011 | Imports from other agents (OpenClaw, Hermes Agent, Claude Code, ChatGPT export), uploaded or fetched over SSH with a key made for the import: preview, then cited memory documents, skills in review, read-only conversations, secrets ticked one by one, other files to Files; a chosen, estimated digest reads them with the memory tools only and learns the usual way | done | `crates/agent/src/imports`, `crates/agent/src/imports/digest.rs`, `crates/agent/src/imports/remote.rs`, `crates/memory/src/router.rs`, `crates/api/src/routes/imports.rs`, `apps/web/src/components/panels/ImportSettings.tsx`, `apps/web/src/components/panels/ImportSsh.tsx` | `crates/agent/tests/imports.rs`, `crates/agent/tests/import_digest.rs`, `crates/agent/tests/import_ssh.rs`, `crates/memory/tests/memory_flow.rs`, `crates/api/tests/imports.rs`, `crates/api/tests/cloud_contracts.rs` | ADR-0055, ADR-0056, ADR-0057 |
| E-001 | Reproducible evaluations | done | `crates/evals` | `crates/evals/tests/evaluate.rs` | `docs/operations/evaluation.md` |

## Tasks, automations, notifications

| ID | Requirement | Status | Code | Tests | Docs |
|---|---|---|---|---|---|
| T-001 | Tasks | done | `crates/tasks` | `crates/tasks/tests/tasks_flow.rs`, `crates/agent/tests/tasks.rs`, E2E "tasks" | ADR-0013 |
| T-002 | Automations | done | `crates/automations` | `crates/automations/tests/flow.rs`, E2E "automations" | ADR-0014, `docs/operations/automations.md` |
| T-003 | Notifications and channels | done | `crates/notify` | `crates/notify/tests/channels.rs`, E2E "notifications" | ADR-0013, `docs/operations/notifications.md` |

## Vault, files, connectors

| ID | Requirement | Status | Code | Tests | Docs |
|---|---|---|---|---|---|
| V-001..003 | Envelope encryption, vault items, secret broker | done | `crates/vault` | `crates/vault/tests/vault_store.rs`, `crates/agent/tests/credentials.rs`, E2E "vault" | ADR-0006 |
| V-003b | Saved logins filled in the browser (username, password, two-step code) from handles, on the item's own site only | done | `crates/agent/src/tools/browser.rs`, `crates/agent/src/tools/credentials.rs`, `services/browser/src/driver.mjs` | `crates/agent/tests/credentials.rs` | ADR-0041 |
| V-003c | New logins saved by the assistant with a password made on the server, filled in the browser from a handle; pending until the sign-up is confirmed; two-step keys from the page saved without reaching the model | done | `crates/vault/src/generate.rs`, `crates/vault/src/created.rs`, `crates/agent/src/tools/credentials.rs`, `services/browser/src/rules.mjs`, `services/browser/src/qr.mjs` | `crates/agent/tests/credentials.rs`, `crates/vault/src/generate.rs` (unit tests), `services/browser/test/rules.test.mjs`, `services/browser/test/qr.test.mjs` | ADR-0042 |
| V-003d | Sign-ins an automation may use without asking: one saved login on its own site, given on screen | done | `crates/agent/src/sign_ins.rs`, `crates/api/src/routes/automations.rs`, `apps/web/src/components/panels/automations/SignIns.tsx` | `crates/agent/tests/sign_ins.rs` | ADR-0043 |
| V-003e | Payment cards: a `card` item kind (brand and last digits in clear), filled at a checkout from a handle (frames included), hidden from reads and pictures; `pay` checks the amount on the page, is asked every time unless a purchase rule covers it (site, product, amount, currency, expiry, monthly cap locked in the database), records every attempt, and hands bank confirmations to the person | done | `crates/vault/src/cards.rs`, `crates/vault/src/transfer.rs`, `crates/agent/src/purchases.rs`, `crates/agent/src/tools/browser.rs`, `crates/agent/src/tools/credentials.rs`, `crates/api/src/routes/purchases.rs`, `services/browser/src/driver.mjs`, `services/browser/src/rules.mjs`, `apps/web/src/components/panels/vault/Purchases.tsx` | `crates/agent/tests/browser_payments.rs`, `crates/agent/tests/purchases.rs`, `crates/agent/tests/executor.rs`, `crates/api/tests/purchases.rs`, `services/browser/test/payment.test.mjs` | ADR-0054 |
| V-004 | Import/export of password manager files | done | `crates/vault/src/transfer.rs` | unit tests, E2E "vault: import" | — |
| V-004b | Live import from 1Password Connect and `bw serve` (read-only, admin-allowed private origins, same preview) | done | `crates/vault/src/live.rs`, `crates/vault/src/transfer.rs`, `apps/web/src/components/panels/vault/Transfer.tsx` | `crates/api/tests/vault_live.rs`, E2E "vault: import" | `docs/architecture/adr/0006-vault-envelope-encryption.md` |
| V-004c | Connected 1Password Connect sources read by reference: items listed hourly, values read at use and audited, read-only, personal | done | `crates/vault/src/sources.rs`, `crates/api/src/routes/vault_sources.rs`, `crates/worker/src/vault_jobs.rs`, `apps/web/src/components/panels/vault/Sources.tsx` | `crates/api/tests/vault_sources.rs` | `docs/architecture/adr/0048-vault-sources.md` |
| S-001..005 | Object stores, files, uploads, share links, storage migration, sorting rules | done | `crates/storage`, `crates/files` | `crates/storage/tests/stores.rs`, `crates/files/tests/flow.rs`, `crates/files/tests/migration.rs`, `crates/files/tests/organize.rs`, E2E "files", "storage" | ADR-0015, `docs/operations/files.md` |
| C-001 | Email: IMAP/SMTP accounts (password or Google/Microsoft sign-in with XOAUTH2), search, read, drafts, approved sends, authenticated commands by email | done | `crates/mail`, `crates/agent/src/tools/mail.rs`, `crates/worker/src/mail_jobs.rs`, `crates/api/src/routes/mail.rs`, `apps/web/src/components/panels/MailSettings.tsx` | `crates/mail/tests/greenmail.rs`, `crates/agent/tests/mail.rs`, `crates/api/tests/mail.rs`, E2E "email" | ADR-0021 |
| C-002 | Telegram, WhatsApp: linking by one-time code, runs and approvals from the chat, notifications | done | `crates/channels`, `crates/agent/src/chat.rs`, `crates/worker/src/chat_jobs.rs`, `crates/api/src/routes/chats.rs`, `apps/web/src/components/panels/ChatsSettings.tsx` | `crates/agent/tests/chat.rs`, `crates/api/tests/chats.rs`, `crates/notify/tests/channels.rs`, E2E "chats" | ADR-0022, `docs/operations/chat-apps.md` |
| C-003 | MCP client (Streamable HTTP, OAuth sign-in through C-005, stdio programs in the code sandbox) and server with scoped tools | done | `crates/mcp`, `crates/sandbox/src/session.rs`, `crates/agent/src/tools/mcp.rs`, `crates/agent/src/mcp_server.rs`, `crates/api/src/routes/mcp.rs`, `apps/web/src/components/panels/McpSettings.tsx` | `crates/agent/tests/mcp.rs`, `crates/api/tests/mcp.rs`, `crates/sandbox/tests/docker.rs`, E2E "mcp", "mcp program" | ADR-0023, ADR-0027, `docs/operations/mcp.md`, `docs/operations/sandbox.md` |
| C-005 | OAuth connection manager: PKCE, single-use state bound to the session, sealed tokens, refresh with rotation, revocation, scopes shown, sign in again; email providers and MCP discovery with dynamic registration | done | `crates/oauth`, `crates/api/src/routes/oauth.rs`, `crates/db/migrations/20270102000001_oauth.sql`, `apps/web/src/components/panels/ConnectionsSettings.tsx` | `crates/oauth/tests/flows.rs`, `crates/api/tests/oauth.rs`, `crates/mail/tests/greenmail.rs`, E2E "oauth" | ADR-0024, `docs/operations/oauth.md` |

## Security

| ID | Requirement | Status | Code | Tests | Docs |
|---|---|---|---|---|---|
| X-001 | Threat model | done | — | — | `docs/security/threat-model.md` |
| X-002 | Egress guard (SSRF) in every client, and an egress proxy for untrusted code: allowlist rules (names, subdomains, private `host:port`), resolve-then-check, metadata and private blocks, per-run internal network without DNS, every destination recorded | done | `crates/net`, `crates/net/src/proxy.rs`, `crates/sandbox/src/runner.rs`, `crates/agent/src/tools/code.rs` (`run_code_online`) | unit tests in `crates/net`, `crates/sandbox/tests/docker.rs` | ADR-0026, `docs/operations/sandbox.md`, threat model |
| X-003 | Code sandbox: separate controller (only process with the engine socket), one container per run with gVisor when available, non-root, read-only, no capabilities, seccomp, no network, limits; `run_code` tool | done | `crates/sandbox`, `crates/agent/src/tools/code.rs`, `deploy/docker/sandbox-runtime.Dockerfile`, `deploy/docker/sandbox-run.sh`, compose profile `sandbox` | `crates/sandbox/tests/docker.rs`, unit tests in `crates/sandbox`, `crates/agent/src/tools/code.rs` | ADR-0025, `docs/operations/sandbox.md`, threat model |
| X-003b | Data sandbox image: the runtime plus common Python data libraries (Debian packages, import-checked at build), published beside it | done | `deploy/docker/sandbox-data.Dockerfile`, `.github/workflows/images.yml` | build-time import check, CI "Container images (build only) (sandbox-data)" | ADR-0025, `docs/operations/sandbox.md` |
| X-003c | gVisor required for the code sandbox unless `BRAGNAN_SANDBOX_RUNTIME=runc` refuses it; the installer's `--sandbox` installs gVisor and turns the sandbox on | done | `crates/sandbox/src/main.rs`, `deploy/install/install.sh`, `deploy/compose/compose.yml` | `scripts/test-install.sh` (dry run with `--sandbox`), `make try` with `VM_SANDBOX=1` | ADR-0044, `docs/operations/sandbox.md` |
| X-003d | The sandbox's features (internet access for programs, browser, app writing) switched by administrators in Administration → Instance, initially from the environment; switched-off tools are not offered | done | `crates/agent/src/sandbox_features.rs`, `crates/api/src/routes/sandbox.rs`, `apps/web/src/components/panels/SandboxSettings.tsx` | `crates/agent/tests/sandbox_features.rs`, unit tests in `crates/agent/src/sandbox_features.rs` | ADR-0045, `docs/operations/sandbox.md` |
| X-003e | The sites programs, MCP servers and the browser may reach, listed by administrators and sent with each request; the controller allows only what both its rules and the list allow | done | `crates/net/src/proxy.rs`, `crates/sandbox/src/runner.rs`, `crates/agent/src/sandbox_features.rs`, `apps/web/src/components/panels/SandboxSettings.tsx` | `crates/agent/tests/sandbox_features.rs`, unit tests in `crates/net/src/proxy.rs` | ADR-0045, `docs/operations/sandbox.md` |
| X-003f | The Rust build image only named at install, downloaded by the sandbox when an administrator turns apps in Rust on and removed when they turn them off; its state shown under the switch, builds refused until it is there | done | `crates/sandbox/src/images.rs`, `crates/sandbox/src/server.rs`, `crates/worker/src/sandbox_jobs.rs`, `apps/web/src/components/panels/SandboxSettings.tsx`, `deploy/install/install.sh` | `crates/sandbox/tests/on_demand.rs`, unit tests in `crates/sandbox/src/docker.rs`, `scripts/test-install.sh` | ADR-0045, `docs/operations/sandbox.md` |
| X-004 | Adversarial tests | done | — | `crates/agent/tests/adversarial.rs` | threat model |
| X-005 | CSP, CSRF, rate limits, safe extraction | done | `apps/web/src/proxy.ts`, `crates/api/src/auth.rs` | E2E "pages carry a nonce-based Content-Security-Policy", `crates/api/tests/rate_limit.rs` | threat model |
| X-006 | Supply chain checks | done (not yet run remotely) | `.github/workflows/security.yml`, `deny.toml` | — | — |

## Web client

| ID | Requirement | Status | Code | Tests | Docs |
|---|---|---|---|---|---|
| W-001..003 | App shell, i18n x5, themes, sphere that turns by hand, orbital menu, the universe of what Bragnan knows behind it | done | `apps/web/src`, `apps/web/src/components/universe`, `packages/i18n/messages` | `packages/i18n/src/catalogs.test.ts`, `apps/web/src/lib/universe.test.ts`, `apps/web/src/lib/orbSpin.test.ts`, E2E "presence screen", "orbital menu" | ADR-0004, ADR-0060 |
| W-004 | Composer: multiline, drag and drop, pasted images and documents as thumbnails (view, remove), long pasted texts kept as attachments or inserted, limits checked before sending, microphone with a pill that follows the voice (browser speech, the instance's voice or a provider, VO-001), send, stop, steer, new topic, recent requests with search, moving an exchange to another topic | done | `apps/web/src/components/Composer.tsx`, `apps/web/src/components/composer/`, `apps/web/src/components/RecentRequests.tsx`, `apps/web/src/components/RunResult.tsx`, `crates/api/src/routes/runs.rs`, `crates/agent/src/memory.rs` | `crates/api/tests/http_flow.rs`, `apps/web/src/lib/draft.test.ts`, `apps/web/src/lib/waveform.test.ts`, `crates/agent/tests/attachments.rs`, E2E "composer", "voice", "history" | ADR-0011 |
| W-005 | Result surfaces (plan, actions with a link to what they made, sources and memory used, attached files, approvals, pause and resume, change of topic) and global search (places, settings, requests, memories, files, tasks, people) | done | `apps/web/src/components/Search.tsx`, `apps/web/src/components/RunResult.tsx`, `crates/agent/src/steps.rs` | E2E "search", "tasks", "history" | — |
| W-006 | Setup, login, setup assistant (simple or advanced, reopened from My Bragnan, a model recommendation from the server's memory; a voice step in advanced mode), guide | done | `apps/web/src/app`, `apps/web/src/components/Onboarding.tsx`, `crates/api/src/routes/setup.rs` | E2E "first run", "setup assistant", "presence screen", "people" | — |
| W-007 | Activity | done | `apps/web/src/components/panels/ActivityPanel.tsx` | `crates/agent/tests/activity.rs`, E2E "activity" | ADR-0016 |
| W-007b | Activity shows the code a step ran (`run_code`, first 64 KiB) and **Make it an app** drafts a request to keep it as an app | done | `crates/agent/src/steps.rs`, `crates/agent/src/tools/code.rs`, `apps/web/src/components/panels/activity/StepCode.tsx` | `crates/agent/tests/executor.rs` (`the_program_a_step_runs_is_kept_for_activity`) | ADR-0025, `docs/operations/sandbox.md` |
| W-008..009 | Memory and graph, vault | done | `apps/web/src/components/panels` | E2E "memory", "vault" | — |
| W-010 | Tasks (list, board, calendar with the planned runs of automations) and automations | done | `apps/web/src/components/panels`, `crates/automations/src/lib.rs` | `crates/automations/tests/flow.rs`, `apps/web/src/lib/calendar.test.ts`, E2E "tasks", "automations" | — |
| W-011..014 | Files, stats, apps, health | done | `apps/web/src/components/panels` | E2E "files", "stats", "apps", "health" | `docs/operations/statistics.md`, `docs/operations/health.md` |
| W-015 | Settings: profile, models, voice, storage, spaces and people, updates and What's New, in My Bragnan (yours) and Administration (everyone) | done | `apps/web/src/lib/settingsTabs.ts`, `apps/web/src/components/panels/SettingsPanel.tsx`, `apps/web/src/components/panels/VoiceSettings.tsx` | E2E "settings", "models", "voice", "updates" | ADR-0031, ADR-0060 |
| W-016 | Notifications and approvals, with a badge on the sphere for actions waiting for an answer | done | `apps/web/src/components/Inbox.tsx`, `apps/web/src/components/Presence.tsx` | E2E "notifications", "tools" | — |
| W-017 | PWA | done | `apps/web/public` | — | — |
| W-018 | E2E and accessibility tests | done | `apps/web/e2e`, `scripts/e2e.sh` | E2E "accessibility" | — |

## Browser, voice, apps

| ID | Requirement | Status | Code | Tests | Docs |
|---|---|---|---|---|---|
| BR-001 | Browser service: Chromium through Playwright as a sandbox session (lazy start, idle and age limits, per-run ephemeral context, per-person limit, memory and process quotas), accessibility tree and text reading, actions by role and name, screenshots and downloads to Files through the malware scan | done | `services/browser`, `deploy/docker/sandbox-browser.Dockerfile`, `crates/sandbox/src/session.rs`, `crates/agent/src/tools/browser.rs` | `crates/sandbox/tests/browser.rs`, `crates/agent/tests/browser.rs`, `services/browser/test/rules.test.mjs` | ADR-0028, `docs/operations/sandbox.md` |
| BR-002 | Live view and takeover: pictures of the run's browser over SSE, an exclusive control lock for the person (audited, lapses after ten idle minutes), clicks, wheel, keys and text never logged or stored, a critical handover tool answered "done" from the live view, no API tokens | done | `crates/agent/src/browser_sessions.rs`, `crates/api/src/routes/browser.rs`, `apps/web/src/components/LiveBrowser.tsx`, `services/browser/src/driver.mjs` | `crates/agent/tests/browser.rs`, `crates/api/tests/browser.rs`, `apps/web/src/lib/liveBrowser.test.ts`, E2E "browser" | ADR-0029, `docs/operations/sandbox.md` |
| BR-003 | Recordings: off by default, or a JPEG of the page after each agent step in Files (folder "Browser recordings", provenance), none while the person drives or a password field holds something, no keystroke journal, 100 per run, retention 1–365 days then deleted for good, delete all, audited; no full video (ADR-0030) | done | `crates/agent/src/browser_recording.rs`, `crates/agent/src/tools/browser.rs`, `crates/api/src/routes/browser.rs`, `crates/worker/src/file_jobs.rs`, `apps/web/src/components/panels/BrowserSettings.tsx` | `crates/agent/tests/browser.rs`, `crates/api/tests/browser.rs`, E2E "browser" | ADR-0030, `docs/security/data-retention.md` |
| BR-004 | File uploads: a file of the person's Files (found with `find_files` or attached) put into a file field or its file chooser, read under row-level security, sent in parts with size and digest checked, bound to the page's site, 10 MB at most, asked every time with the file and site named | done | `crates/agent/src/tools/browser.rs`, `crates/agent/src/tools/files.rs`, `crates/agent/src/tools/mod.rs`, `services/browser/src/driver.mjs`, `services/browser/src/rules.mjs` | `crates/agent/tests/browser.rs`, `crates/agent/tests/upload_files.rs`, `crates/agent/tests/executor.rs`, `services/browser/test/upload.test.mjs` | ADR-0052, `docs/operations/sandbox.md` |
| VO-001 | Voice: per-person mode (browser Web Speech with a privacy warning, the instance's voice service, or a chosen provider), push to talk with silence detection, answers read aloud in sentence pieces with stop and barge-in, opt-in continuous conversation, female voice by default, rate, try; voice service with whisper.cpp and Piper on the internal network, pinned catalog downloaded only on request through the egress guard and checked by SHA-256, hardware ratings, benchmark, lazy load and idle unload, concurrency limits; audio never stored; health check (ADR-0031) | done | `crates/agent/src/voice.rs`, `crates/agent/src/voice_local.rs`, `crates/api/src/routes/voice.rs`, `services/voice/src/server.mjs`, `services/voice/catalog.json`, `deploy/docker/voice.Dockerfile`, `apps/web/src/components/panels/VoiceSettings.tsx`, `apps/web/src/components/Composer.tsx`, `apps/web/src/lib/speaker.ts`, `apps/web/src/lib/recorder.ts` | `crates/api/tests/voice.rs`, `services/voice/test/voice.test.mjs`, `apps/web/src/lib/voice.test.ts`, E2E "voice" | ADR-0031, `docs/operations/voice.md` |
| PL-001..005 | App manifest, signed packages, sandbox, installs, SDK, interface bridge | done | `crates/apps`, `sdk/rust`, `sdk/js`, `examples/apps` | `crates/apps/src/runtime_tests.rs`, `crates/api/tests/apps.rs`, `crates/agent/tests/apps.rs`, E2E "apps" | ADR-0018, `docs/apps/README.md` |
| PL-006 | Registries and submissions; skills | done | `crates/apps/src/registry.rs`, `crates/apps/src/publish.rs`, `crates/apps/src/sources.rs`, `crates/agent/src/skills.rs` | `crates/api/tests/registry.rs`, `crates/api/tests/skills.rs`, `crates/agent/tests/skills.rs`, E2E "registry", "skills" | ADR-0019, ADR-0020, `docs/apps/registry.md` |
| PL-006b | Skill folders: references read with `use_skill`, scripts run in the code sandbox with `run_skill_script` (asked every time), zip import and export, caps per file and per skill, review shows every file | done | `crates/agent/src/skill_files.rs`, `crates/agent/src/tools/skill_scripts.rs`, `crates/agent/src/tools/skills.rs`, `crates/api/src/routes/skills.rs`, `apps/web/src/components/panels/apps/SkillsView.tsx` | `crates/agent/src/skill_files.rs` (unit tests), `crates/agent/tests/skills.rs`, `crates/api/tests/skills.rs` | ADR-0053, `docs/apps/skills.md` |
| PL-007 | Apps written by the agent | done | `crates/apps/src/drafts.rs`, `crates/agent/src/app_build.rs`, `crates/agent/src/tools/app_drafts.rs`, `crates/api/src/routes/app_drafts.rs`, `deploy/docker/sandbox-build.Dockerfile` | `crates/api/tests/app_drafts.rs`, `crates/sandbox/tests/docker.rs`, `crates/sandbox/tests/browser.rs`, E2E "app drafts" | ADR-0032, `docs/apps/README.md` |
| PL-007b | Apps in JavaScript, run without a build (a script in place of the module, in a JavaScript runtime that is itself an app module) | done | `runtimes/js`, `crates/apps/build.rs`, `crates/apps/src/runtime.rs`, `examples/apps/shopping` | `crates/apps/src/runtime_tests.rs`, `crates/apps/tests/javascript_example.rs` | ADR-0046 |
| PL-007c | The assistant writes apps in JavaScript by default: drafts checked and tested (their tests.json file) in the app runtime without the code sandbox; Rust drafts only with the instance's *Apps in Rust* switch | done | `crates/agent/src/app_build.rs`, `crates/apps/src/drafts.rs`, `crates/agent/src/tools/app_guide.md` | `crates/agent/tests/app_drafts.rs` | ADR-0046 |
| PL-007d | Apps in Python: RustPython runtime built reproducibly, its SHA-256 pinned, downloaded from the release when an administrator turns Python apps on and deleted when off; drafts in Python only when on | done | `runtimes/python`, `scripts/python-runtime.sh`, `crates/apps/src/python/mod.rs`, `crates/worker/src/app_jobs.rs`, `apps/web/src/components/panels/apps/PythonAppsCard.tsx` | `crates/apps/tests/python_example.rs`, `crates/worker/tests/python_runtime.rs` | ADR-0049 |

## Clients

| ID | Requirement | Status | Code | Tests | Docs |
|---|---|---|---|---|---|
| SDK-001 | TypeScript SDK from OpenAPI | done | `packages/sdk` | `crates/api/src/openapi.rs` (unique operation ids) | — |
| MO-001 | Mobile app | done (official-account discovery: D-005) | `apps/mobile`, `packages/client`, `crates/notify/src/expo.rs`, `packages/sdk/src/pairing.ts` | `packages/client/src/pairing.test.ts`, `packages/client/src/session.test.ts`, `packages/client/src/stream.test.ts`, `crates/notify/tests/channels.rs` (phones), `crates/api/tests/http_flow.rs` (pairing) | ADR-0033, `docs/operations/mobile.md` |
| EX-001 | Browser extension | done | `apps/extension`, `packages/client`, `crates/api/src/routes/clips.rs` | `apps/extension/src/lib/clip.test.ts`, `crates/api/tests/clips.rs`, E2E "browser extension" | ADR-0034, `docs/operations/extension.md` |

## Health, updates, operations, release

| ID | Requirement | Status | Code | Tests | Docs |
|---|---|---|---|---|---|
| H-001 | Health center | done | `crates/api/src/health_center.rs` | `crates/api/tests/health.rs`, E2E "health" | `docs/operations/health.md` |
| H-002 | Metrics, logs, diagnostics | done | `crates/api/src/metrics.rs` | `crates/api/tests/metrics.rs` | `docs/operations/health.md` |
| H-003 | Signed update checks | done | `crates/worker/src/updates.rs` | `crates/worker/tests/updates.rs`, `crates/api/tests/updates.rs`, E2E "updates" | `docs/operations/updates.md` |
| H-004 | Statistics | done | `crates/api/src/routes/stats.rs` | `crates/api/tests/stats.rs`, E2E "stats" | `docs/operations/statistics.md` |
| D-001 | Installer | done (preflight, dry run, coexistence, idempotent, checksums; update and uninstall separate) | `deploy/install/install.sh` | `scripts/test-install.sh` (CI job `install`) | `docs/operations/install.md` |
| D-002 | Encrypted backup and restore | done (age; retention; restore keeps the replaced data aside) | `deploy/install/install.sh` | `scripts/test-install.sh` (CI job `install`) | `docs/operations/install.md` |
| D-003 | Coolify, Dokploy, OpenShip templates | done locally; external validation not done (see the doc) | `deploy/platforms` | `scripts/test-platform-templates.py` (CI job `install`) | `docs/operations/platforms.md` |
| D-004 | Multi-arch images | done | `deploy/docker` | local build | — |
| D-007 | Dev VM, and real models in development only inside it | done | `scripts/vm.sh`, `deploy/vm`, `make/vm.mk`, `crates/core/src/isolation.rs`, `crates/providers/src/lib.rs` | `crates/core/src/isolation.rs` (tests), `crates/providers/src/lib.rs` (tests), `crates/core/src/config.rs` (tests) | ADR-0037, `docs/contributing.md` |
| D-006 | All-in-one image (one container, one volume) | done | `deploy/docker/all-in-one.Dockerfile`, `deploy/docker/all-in-one/rootfs` | `scripts/test-aio.sh` (CI job `install`) | `docs/operations/all-in-one.md`, ADR-0036 |
| D-005 | Cloud contracts and contract tests | done (contracts and tests only; no commercial implementation) | `contracts/cloud` | `crates/api/tests/cloud_contracts.rs` | ADR-0008, ADR-0035 |
| DOC-001 | Documentation site (English, French quickstart) | done | `docs/.vitepress`, `docs/guide`, `docs/reference`, `docs/fr` | `make docs` (fails on dead links; CI job `js`) | `docs/contributing.md` |
| DOC-002 | Marketing website | out of this repository | — | — | — |
| DOC-003 | README (logos, badges, real screenshots, architecture, quickstart) | done (badges go live with the first release and Pages) | `README.md`, `docs/assets/brand`, `.github/workflows/docs.yml`, `.github/workflows/screenshots.yml`, `.github/workflows/screenshots-publish.yml` | `scripts/screenshots.sh` (`apps/web/screenshots/readme.spec.ts`) in the Screenshots workflow, on pull requests and pushes to main; the images live on the `screenshots` branch | `docs/contributing.md` |
| DOC-004 | Release workflow (semver, notes, signed artifacts) | done (the workflows first run on the first tag: Sigstore signing and attestations are not exercised locally) | `.github/workflows/release.yml`, `.github/workflows/images.yml`, `scripts/release-prepare.sh`, `scripts/release-assets.sh`, `scripts/release-notes.sh` | `scripts/test-release.sh` (CI job `rust`) | `docs/contributing.md` |
| DOC-005 | Resource measurements (idle and load) | done | `scripts/measure-resources.sh`, `scripts/measure/load.mjs` | `make measure` (report in the docs) | `docs/operations/resources.md` |
| DOC-006 | Static demo on the documentation site | done (the first recording is made by the Screenshots workflow on main) | `packages/demo`, `apps/web/src/components/demo`, `apps/web/next.config.ts`, `apps/web/screenshots/record.ts`, `scripts/screenshots/publish.py`, `.github/workflows/docs.yml` | `packages/demo/src/api.test.ts`; the recording runs in `scripts/screenshots.sh` (Screenshots workflow) | ADR-0047 |
