# ADR-0045: The code sandbox's features are switched in the interface

Status: Accepted · Date: 2026-12-12

## Context
The code sandbox's optional features were environment variables of the API and the worker:
internet access for programs (`BRAGNAN_SANDBOX_INTERNET`), the browser (`BRAGNAN_SANDBOX_BROWSER`)
and app writing (`BRAGNAN_SANDBOX_APP_BUILDS`). Turning one on or off meant editing `.env` on the
server and restarting, and nothing in the interface said what the sandbox could do. They are
decisions an administrator makes about the instance, not facts about its infrastructure: the
controller already says what it can do (`/healthz`: isolation, network, browser, builds).

## Decision
- **Stored in the database.** `instance_settings` gains `sandbox_internet`, `sandbox_browser` and
  `sandbox_app_builds`, NULL until an administrator chooses. `set_sandbox_features` (security
  definer) refuses anyone but an instance administrator; every change is audited
  (`admin.sandbox.features`).
- **The environment gives the initial state.** While a column is NULL, the variable's value
  applies, so existing installs behave as before until someone changes a switch.
- **Every sandbox tool is registered; each request is offered those of the features that are
  on.** The executor reads the features when a request starts and takes the tools of the others
  away (`Registry::without`), so the model neither sees nor calls them, `find_tools` included.
  MCP programs get network only while internet access is on. A change applies to the next
  requests without a restart.
- **The interface.** Administration → Instance → Code sandbox shows the controller's isolation
  and what it can offer, with one switch per feature; one the controller cannot offer stays off.
  The browser needs internet access, in the database and in the interface.
- **Not by chat.** No tool reaches these switches (AGENTS.md: the model never widens its own
  scope).
- What stays in the environment: where the controller is and its token, the limits, and the
  controller's own settings (allowed hosts, images), which are its infrastructure.

## Consequences
- Turning internet access or the browser off takes effect for the next request; a request in
  progress keeps the tools it was given.
- The API and the worker read one row per request; the instance has one row.
- The allowed hosts are narrowed in the interface since the addendum below.
- Tested: `crates/agent/tests/sandbox_features.rs` (initial values, administrators only, the
  browser needs internet, audit, a request not offered a switched-off tool) and unit tests.

## Addendum (2026-12-12): the sites programs may reach
- **Administrators list the sites** programs, MCP servers and the browser may reach, in
  Administration → Instance → Code sandbox, under internet access: everything the sandbox allows
  (the default), or only the sites listed (host names, `*.domain`, `*`, or `host:port` for a
  service on the local network; at most 100). Stored in `instance_settings.sandbox_sites`,
  changed through `set_sandbox_sites` (instance administrators only), audited.
- **Sent with each request that uses the network**: `run_code_online`, browser sessions and MCP
  programs carry the list (`allow`), read when they start. The controller checks every
  destination against its own rules **and** that list (`Rules::narrowed`): the list can only
  narrow what `BRAGNAN_SANDBOX_EGRESS_ALLOW` / `_PRIVATE` allow, so a compromised or mistaken
  core cannot widen the sandbox's reach. A private destination needs both lists to name it.
- The controller's health lists its own rules (`sites`), shown as the ceiling beside the list.
- The controller's variables stay its infrastructure: an operator who wants the list managed in
  the interface sets the controller to `*` and narrows it there.
- Tested: `crates/net/src/proxy.rs` (narrowed rules, site lists), `crates/agent/tests/sandbox_features.rs`
  (administrators only, normalized, at most 100, back to the sandbox's list, audit).
