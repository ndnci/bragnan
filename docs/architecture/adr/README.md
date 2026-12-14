# Architecture Decision Records

Format: context → decision → consequences. Status: Proposed | Accepted | Superseded by ADR-XXXX.
ADRs are immutable once accepted; supersede them with a new ADR instead of rewriting history.

| ADR | Title | Status |
|---|---|---|
| [0001](0001-modular-monolith.md) | Modular monolith in Rust with independent workers | Accepted |
| [0002](0002-postgresql-only.md) | PostgreSQL as the only primary datastore, durable queue in PostgreSQL | Accepted |
| [0003](0003-multi-tenancy-rls.md) | Multi-tenancy with tenant/workspace keys and Row-Level Security | Accepted |
| [0004](0004-frontend-conventions.md) | Frontend stack and Mantine/Tailwind usage convention | Accepted |
| [0005](0005-run-event-protocol.md) | Typed run/step/event protocol streamed over SSE | Accepted |
| [0006](0006-vault-envelope-encryption.md) | Vault envelope encryption and secret broker | Accepted |
| [0007](0007-demo-and-fake-providers.md) | Fake providers restricted to test and demo modes | Accepted |
| [0008](0008-commercial-cloud-boundary.md) | Boundary with the private commercial cloud | Accepted |
| [0009](0009-tools-policy-and-agent-loop.md) | Agent tools, permission policy and the bounded agent loop | Accepted |
| [0010](0010-model-profiles-usage-and-budgets.md) | Model profiles, usage accounting and budgets | Accepted |
| [0011](0011-memory-contexts-and-retrieval.md) | Memory, contexts, document ingestion and retrieval | Accepted |
| [0012](0012-cost-aware-calls.md) | Cost-aware model calls: prompt caching, tool subsets and a light model | Accepted |
| [0013](0013-tasks-and-notifications.md) | Tasks, attribution and review, notifications and their delivery (email, Web Push, birthdays) | Accepted |
| [0014](0014-automations.md) | Automations: schedules, events, signed webhooks, exactly-once runs, budgets and no loops | Accepted |
| [0015](0015-files-and-storage.md) | Files, versions, trash, quotas, malware scans, share links and storage backends (local, S3) | Accepted |
| [0016](0016-activity.md) | Activity: run list, React Flow map with helpers, accessible timeline, live updates | Accepted |
| [0017](0017-authentication.md) | Authentication: Argon2id, sessions, re-authentication and two-step sign-in (TOTP, recovery codes) | Accepted |
| [0018](0018-apps.md) | Apps: signed packages, a WebAssembly sandbox with a capability broker, per-user installs and blocks | Accepted |
| [0019](0019-skills.md) | Skills: procedures as reviewed text, imported and exported as SKILL.md, never code | Accepted |
| [0020](0020-app-registries.md) | App registries: a signed index with a serial, reviewed submissions, any number of registries | Accepted |
| [0021](0021-email.md) | Email: IMAP and SMTP accounts, approved sends, authenticated commands by email | Accepted |
| [0022](0022-chat-apps.md) | Chat apps: Telegram and WhatsApp, linked by one-time code, approvals and notifications | Accepted |
| [0023](0023-mcp.md) | MCP: a client with reviewed tool definitions and a server offering only what is allowed without asking | Accepted |
| [0024](0024-oauth-connections.md) | OAuth connections: email at Google and Microsoft (XOAUTH2) and MCP servers found by discovery, with PKCE, sealed tokens and rotation | Accepted |
| [0025](0025-code-sandbox.md) | Code sandbox: a separate controller, the only one with the container engine, and one network-less, locked-down container per run (gVisor when available) | Accepted |
| [0026](0026-egress-proxy.md) | Egress proxy for sandbox runs with internet access: allowlist rules, then the egress guard, a per-run internal network and proxy, every destination recorded | Accepted |
| [0027](0027-mcp-stdio.md) | MCP servers over stdio: a hardened sandbox session per call, the program's environment sealed, network only through the egress proxy | Accepted |
| [0028](0028-browser.md) | A browser in the code sandbox: Chromium through Playwright as a hardened session, pages only through the egress proxy, sensitive tools to open and act | Accepted |
| [0029](0029-browser-live-view.md) | Live view and takeover of the browser: the run's session in the database, pictures over SSE, an exclusive control lock, a critical handover tool | Accepted |
| [0030](0030-browser-recordings.md) | Browser recordings: off by default, or a picture of each of the assistant's steps in Files with a chosen retention; nothing while the person drives or a password field holds something; no video | Accepted |
| [0031](0031-voice.md) | Voice: per person the browser's speech, this server's voice service (whisper.cpp and Piper, no route out, pinned and checksummed models installed on request, hardware ratings) or a chosen provider; audio never stored | Accepted |
| [0032](0032-agent-authored-apps.md) | Apps written by the assistant: drafts per person, built and tested offline in a sandbox build image, screenshots from sample data, a private install for the author, submission only on explicit consent, signed with a per-person publisher key | Accepted |
| [0033](0033-mobile-app.md) | The phone app: Expo, pairing checked against the signed instance key before any code is sent, tokens in the keychain, content-free pushes through Expo tied to the phone's session, the person's voice mode | Accepted |
| [0034](0034-browser-extension.md) | The browser extension: WXT for Chrome and Firefox, activeTab and the instance's origin only, the person sees and chooses what is sent, clips kept in Files and attached to a request as data, no session sharing | Accepted |
| [0035](0035-cloud-contracts.md) | Cloud contracts: a directory of instances that only says where and which key, a data plane that runs one customer's instance in gVisor or Firecracker on shared hosts (plain containers only on a dedicated VM), usage reports without names; contract tests against the real discovery, readiness, statistics and configuration | Accepted |
| [0036](0036-all-in-one-image.md) | An all-in-one image beside the multi-container install: assembled from the server and web images of the same version, PostgreSQL 17 on the loopback, s6-overlay with one user per service, one `/data` volume, console administrator, backups in the installer's format | Accepted |
| [0037](0037-dev-vm-and-real-model-guard.md) | Real models in development only inside a disposable Lima VM: pinned and checked download, nothing shared, code copied in one way, sized from the computer; the server refuses real providers and the sandbox in development and demo modes outside it | Accepted |
| [0038](0038-one-name.md) | One assistant, one name: Bragnan for everyone; no name to choose at setup, no rename, "your agent" becomes "Bragnan" in the interface | Accepted |
| [0044](0044-gvisor-required.md) | gVisor required for the code sandbox: the controller refuses to start without it unless `runc` is chosen explicitly; the installer's `--sandbox` installs it (Debian package or checked archive), existing installs without it get `runc` written down with a warning | Accepted |
| [0045](0045-sandbox-features-in-the-interface.md) | The code sandbox's features (internet access for programs, browser, app writing) are switched by administrators in the interface and stored in the database, the environment giving only their initial state; each request is offered the tools of the features that are on | Accepted |
| [0039](0039-outside-content-raises-the-bar.md) | Outside content raises the bar: once a request has read a web page, an email, an MCP or API answer or an attached file, its outgoing actions ask the person even with an "always" rule, except browser calls that stay on a site the request opened; the approval says why | Accepted |
| [0048](0048-vault-sources.md) | Connected password managers read by reference: a 1Password Connect source lists names and sites of chosen vaults hourly, values are read from it at the moment of use and audited, linked items are read-only, the token is a vault secret | Accepted |
| [0040](0040-settings-from-the-chat.md) | Settings from the chat: one catalog of settings (section, label, kind); `find_settings` and `change_setting`, always offered; comfort settings change through the Settings functions, security and permission settings are found but changed only on screen; a test keeps the catalog in line with the web app | Accepted |
| [0041](0041-credentials-in-the-browser.md) | Saved logins in the browser: `find_credentials` for the browser lists only the site's own logins, `browser_act` fills username, password or a server-computed two-step code from a handle, and the driver checks the page's site right before filling | Accepted |
| [0046](0046-javascript-apps.md) | Apps in JavaScript: a manifest names a `script` instead of a `module`; the server carries a JavaScript runtime (Boa, built to `wasm32-wasip1` by `crates/apps/build.rs`) that is itself an app module, so the sandbox, limits and broker are unchanged; no build; packaging and review check the script registers the declared tools | Accepted |
| [0049](0049-python-apps.md) | Apps in Python: a `.py` script runs in RustPython built to `wasm32-wasip1` (an ordinary app module), downloaded from the release when an administrator turns Python apps on and deleted when they turn them off; reproducible build, SHA-256 pinned in the code; the assistant writes Python only when asked | Accepted |
| [0047](0047-static-demo.md) | A static demo on the documentation site: the web app exported with a base path, answering in the browser (`fetch` and `EventSource` replaced, not a service worker) from a recording of a real demo instance made by the Screenshots workflow; writes in memory, recorded runs replayed, two accounts | Accepted |
| [0042](0042-new-logins-saved-by-the-assistant.md) | New logins saved by the assistant: `create_credential` asks first, the server makes the password with the web app's rules, the item is tagged `created-by-bragnan`, the model gets only a browser handle, and a retried call reuses the login it saved | Accepted |
| [0043](0043-automation-sign-ins.md) | Sign-ins an automation may use: one saved login on its own site, given on the automation's screen and never by a tool, lets that automation's runs find and fill it without an approval; everything else keeps the person's rules | Accepted |
| [0050](0050-managed-model-provider.md) | A model provider supplied by the host: `BRAGNAN_MANAGED_PROVIDER_*` settings make one shared, read-only `openai_compatible` provider, written on the system path at start and after setup, default only when there is none, removed with the setting; in the cloud contract as three settings and one secret reference | Accepted |
| [0051](0051-accounts-from-the-sign-in-provider.md) | Accounts created by the sign-in provider: `BRAGNAN_OIDC_OWNER_SUBJECT` makes the named subject the first administrator of an instance nobody set up, `BRAGNAN_OIDC_CREATE_ACCOUNTS` gives a regular account to people a restrictive provider lets in; such accounts choose a first password within ten minutes of signing in (`PUT /me/password`); both settings in the cloud contract | Accepted |
| [0052](0052-browser-file-upload.md) | Files from Files uploaded in the browser: `browser_act` `upload` with a `file_id` read under the person's identity, sent to the driver in parts and set on the file field or its file chooser on the approved site only, 10 MB at most; asked every time through a per-call risk (`Tool::risk_for`) with the file and site named in the approval; `find_files` finds a file by name | Accepted |
| [0054](0054-payment-cards-and-purchase-rules.md) | Payment cards and purchase rules: a `card` vault item (brand and last digits in clear) filled at a checkout from a handle, hidden from reads and pictures; `browser_act` `pay` names the amount the page must show and is asked every time unless a purchase rule the person wrote covers it (site, product, amount, currency, expiry, monthly cap); every attempt recorded; bank confirmations handed to the person; `Tool::standing_approval` | Accepted |
