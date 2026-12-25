# ADR-0028: A browser in the code sandbox

Status: Accepted, amended by ADR-0054 (`pay` and card values) , ADR-0151 (a complete Chromium with a window) and ADR-0152 (sites that remember the person) · Date: 2026-12-10

## Context
Many requests need a web page that has no API: look something up on a site, fill a form, fetch a
document behind a few clicks. The specification asks for a Chromium driven by Playwright, started
when needed and stopped when idle, with quotas, a separate context for each person, page reading
through the DOM and the accessibility tree before screenshots, and downloads in quarantine.

A browser is the most exposed program Bragnan can run: it renders untrusted pages, runs their
scripts, and talks to the network. The core never starts processes and never reaches the container
engine (AGENTS.md); every outgoing connection goes through the SSRF guard. The code sandbox
(ADR-0025) already has hardened containers, sessions that stay up while a program answers JSON-RPC
messages (ADR-0027), and an egress proxy that applies the administrator's allowlist and the SSRF
guard to every connection (ADR-0026).

## Decision

### A browser session in the sandbox controller
- The controller offers **browser sessions** when `BRAGNAN_SANDBOX_BROWSER_IMAGE` is set (it pulls
  the image at start). `POST /v1/sessions` with `browser: true` starts that image's driver; the
  request may not carry a command or variables. Health reports `browser`.
- The container is hardened like a run: gVisor when available, `nobody`, read-only root, no
  capabilities, no new privileges, no network unless the session asks for it, and then only its
  own internal network with the egress proxy as the way out. Chromium gets what it needs beyond a
  run: `BRAGNAN_SANDBOX_BROWSER_MEMORY_MB` (1536 by default), 512 processes, 4096 open files,
  256 MB of shared memory and a 256 MB `/tmp` (`noexec`) for its profile. Chromium's own sandbox
  cannot start without capabilities: the container is the boundary.
- Every destination goes through the proxy, the loopback included; names are resolved by the
  proxy. Pages reach only what the allowlist names (`BRAGNAN_SANDBOX_EGRESS_ALLOW`, `_PRIVATE`),
  and never a private or metadata address otherwise.
- A browser session closes after five idle minutes or at thirty minutes (programs: two and
  fifteen), and takes one of the controller's run slots like any session.

### The driver (`services/browser`, `deploy/docker/sandbox-browser.Dockerfile`)
- A Node.js program on Playwright's image (amd64 and arm64), with `playwright-core` at the version
  of the image's browsers. It launches one headless Chromium with one ephemeral context (profile in
  `/tmp`, gone with the container): no persistent profile, nothing shared between people.
- Commands are JSON-RPC lines: `open` (http and https only, no credentials in the address),
  `read` (the accessibility tree, or the visible text, at most 40,000 characters), `click`,
  `fill`, `select`, `press` (named keys only), `back`, `tabs`, `tab`, `screenshot` (PNG, JPEG when
  large) and `downloads`. Elements are named by role and accessible name, or by visible text; when
  several match, the driver refuses and says how many, rather than guessing.
- What password fields hold is replaced by `[hidden]` wherever it appears in what is read back;
  typed values are never echoed. Downloads are carried back as data, at most about 2.9 MB each.
- The browser does not pretend to be a person: no evasion of bot detection, no CAPTCHA solving, no
  getting around access restrictions. A blocked page is reported as it is.

### The tools (`crates/agent/src/tools/browser.rs`)
- `browser_open` and `browser_act` (click, type, select, press, back) can send data out, through
  an address or a form: they are **external and sensitive**, so they ask the person first unless
  the person allowed them. `browser_read`, `browser_tabs`, `browser_screenshot`,
  `browser_downloads` and `browser_close` are low risk.
- A run has one browser, started by its first `browser_open`; a person has at most two at once.
  It is closed when the run ends, unless the person is driving it (it used to keep its place for
  five minutes, so that two finished requests left a small server without a place to run code). The
  controller closes idle browsers after five minutes; the database knows which session is the
  run's, so any worker carries on (ADR-0029).
- What is read reaches the model framed as data from the web, not instructions. Public summaries
  (Activity) name the host only: paths and queries may hold private data. The tool tells the model
  never to type secrets, which would stay in the run's history; the person does that part (live
  takeover: BR-002).
- Screenshots and downloads go to the person's Files with their provenance (`browser`,
  `browser_download`); downloads go through the malware scan like uploads and are never opened by
  the tools.
- The core offers these tools when `BRAGNAN_SANDBOX_BROWSER` is on, which requires
  `BRAGNAN_SANDBOX_INTERNET`. The health center warns when the tools are on but the controller has
  no browser image.

## Consequences
- Browsing has the same boundary as code with internet access: a compromised Chromium is inside a
  locked-down container, with no credentials, no access to Bragnan's data and no way out but the
  proxy.
- The browser image is large (about 2.5 GB, Chromium and its libraries); it is only pulled when
  the administrator sets it.
- The live view and taking over the browser: ADR-0029 (BR-002).
- Recordings and their retention: ADR-0030 (BR-003).
- Not yet: persistent profiles per site, Firefox, and sharing a session from the extension
  (EX-001).
