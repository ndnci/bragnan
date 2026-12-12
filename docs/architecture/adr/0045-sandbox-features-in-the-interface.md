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

## Addendum (2026-12-13): the Rust build image downloaded when turned on
- **The build image is only named in the environment.** The installer sets
  `BRAGNAN_SANDBOX_BUILD_IMAGE` to the release's `bragnan-sandbox-build` image whenever the
  sandbox is on; the controller no longer pulls it when it starts. It is about 1.2 GB, and only
  instances that build apps in Rust need it.
- **Apps in Rust on: the image is pulled; off: it is removed.** The controller keeps the image's
  state (`absent`, `downloading`, `ready`, `failed`, `bragnan_sandbox::images`) and answers
  `PUT /v1/images/build` (`{"on": bool}`, behind its token): a pull runs in the background, a
  removal at once (the engine refuses it while a build uses the image; the next call retries).
  A pull reads the engine's progress stream to its end and checks the image is there afterwards,
  so a failure on the way is reported rather than taken for success.
- **Kept in step by the worker.** The job `sandbox.build_image` reads the features and calls the
  controller; the API queues it when an administrator changes them, and the worker every hour, so
  the image of a new version comes after an update and a removed image comes back.
- **Builds wait for the image.** The controller's health says builds work (`builds`) only once
  the image is there, and reports `build_image` with the state and the last error; a build asked
  before is refused with a reason (`422`), and `app_draft_build` tells the model the image is
  still downloading. The interface shows the state under the switch and asks again every few
  seconds while it changes.
- Tested: `crates/sandbox/tests/on_demand.rs` (against the engine: a present image is ready and
  removed when off, a build is refused without it, a pull of an image no registry has ends
  `failed` with the reason), unit tests of the pull stream in `crates/sandbox/src/docker.rs`,
  `scripts/test-install.sh` (the installer names the image).
