# ADR-0029: Live view and takeover of the browser

Status: Accepted · Date: 2026-12-10

## Context
The assistant's browser (ADR-0028) runs headless in the code sandbox. Some steps are the person's
alone: signing in, a CAPTCHA, a payment, a choice the assistant should not make. The tools tell
the model never to type secrets, which would stay in the run's history. The person needs to see
what the browser shows, take it over, act, and hand it back, without the secret reaching the model,
the logs or the database.

The browser belongs to a run, and the run may move between workers (a run that waits for an answer
is picked up again by whichever worker is free). The web app reaches the API through Next.js
rewrites, which do not reliably pass WebSocket upgrades.

## Decision

### The run's browser is in the database
- `browser_sessions` holds, per run, the controller's session ID and who drives the page (`agent`
  or `person`, with `control_until`). Row-level security limits it to its owner. The tools record
  the session when `browser_open` starts it, any worker finds it again by ID
  (`SandboxClient::session`), and a session the controller closed is removed on next use (or
  started again by `browser_open`).
- The controller closes browsers after five idle minutes or at thirty minutes, as before. The
  per-person limit (two) counts sessions used in the last five minutes and younger than thirty.
- The worker's tools and the API talk to the same session; the controller serializes exchanges,
  and JSON-RPC request IDs are random below 2^53, so answers are never mixed up.

### Pictures, not a video stream
- The driver keeps a CDP screencast of the current tab (JPEG, quality 55, at most 1280×800) and
  answers `frame {after}` with the latest picture when it is newer, or a screenshot before the
  first one. The API polls it four times a second and sends changed pictures as Server-Sent Events
  (`GET /api/v1/runs/{id}/browser/frames`: `frame`, `control`, `end`), with the page's address and
  title. SSE goes through the same proxies and authentication as the run's own event stream.
- Pictures of the live view are not recorded or kept (recordings of the assistant's steps:
  ADR-0030).

### Taking over
- `POST /api/v1/runs/{id}/browser/control {take}` gives the page to the person, or back to the
  agent. The person's lock lasts ten minutes from their last input and lapses on its own. Both are
  audited (`browser.control.taken`, `browser.control.returned`).
- While the person holds control, every browser tool refuses to act and tells the model to wait or
  ask. `POST …/browser/input` accepts a click (or double click), a wheel turn, a named key or text
  (at most 1,000 characters), at the picture's coordinates, only from the person in control; the
  driver checks it again. Input is never logged, stored or sent anywhere but the page. The web
  form for text hides what is typed.
- API tokens cannot use these routes: a leaked script token must not watch or drive a page a person
  is signed in to.

### Handing over
- `browser_handover {reason}` is a **critical** tool: the person is asked every time, and their
  answer is the handover itself. The approval card says what the assistant asks, opens the live
  view, and answers "Done, continue" (the tool then gives control back to the agent and returns the
  page's accessibility tree, password fields hidden as always) or "Stop" (refused, as any
  approval).
- The result surface offers the live view whenever the run used the browser.

## Consequences
- A secret typed by the person goes from the browser to the API to the driver and into the page,
  and nowhere else; the model only sees the page afterwards, with password fields hidden.
- Watching costs about one picture exchange every 250 ms per viewer while the page changes; a long
  action of the agent delays pictures until it ends (the controller serializes exchanges).
- Not yet: several viewers driving at once (the last input wins), touch gestures beyond a tap.
- Files and pasted text from the person came with [ADR-0242](0242-files-given-in-the-live-view.md).
