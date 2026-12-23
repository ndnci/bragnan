# ADR-0047: A static demo that answers from a recording of a real instance

Status: Accepted, amended by [ADR-0058](0058-pull-request-screenshots-as-attachments.md) (a pull request's capture is reused from its run's artifact) and [ADR-0129](0129-phone-demo-and-official-builds.md) (the phone app has it too) · Date: 2026-12-12

## Context
People want to see Bragnan before they install it. A public instance in demo mode would be the
most faithful, but it needs a server, regular resets, abuse protection and moderation of what
visitors type, all for something that runs no real model anyway (`BRAGNAN_MODE=demo` answers with
the offline model). GitHub Pages already serves the documentation and costs nothing, but it only
serves files.

Every screen of the web app reads and writes through one client (`@bragnan/sdk`) to
`/api/v1/*`, plus one `EventSource` per run. A demo can therefore reuse the real interface
unchanged if something in the browser answers those requests.

## Decision
- **The same web app, exported statically.** `BRAGNAN_DEMO_BUILD=1` makes `next build` export
  static files under a base path (`BRAGNAN_DEMO_BASE_PATH`, `/demo` by default) and sets
  `NEXT_PUBLIC_BRAGNAN_DEMO`. The three places that need a server step aside in that build: the
  server-side preload returns "unknown" (the client loads instead), the page is rendered once in
  English, and there is no proxy, so no per-request nonce. A real instance never renders any of
  the demo code.
- **Answers are recorded, never written by hand.** The Screenshots workflow already starts a
  fresh instance in demo mode with fictional data (`scripts/screenshots.sh`). At its end,
  `apps/web/screenshots/record.ts` opens every screen and tab as two accounts, the one with
  history and a person invited a moment ago, and keeps the API's answers to the page's reads. It
  also runs the requests the screenshots send and keeps each run's creation and whole event
  stream. When the API changes, the next capture records it again; there is no second backend to
  maintain.
- **Nothing private goes in.** The instance is throwaway and its data fictional. The recorder
  still leaves out every `/auth/` answer, file contents and live streams, and stops if an answer
  holds anything shaped like one of the instance's tokens or a private key.
- **`@bragnan/demo` answers in the browser.** It replaces `window.fetch` for same-origin
  `/api/`, `/healthz` and `/readyz` requests, and `window.EventSource`. Reads come from the
  recording; dates move by the whole days since it was recorded, so "due in two days" stays true.
  Writes change the recorded resource and the lists that hold it, in memory, until the page is
  reloaded. A request typed in the chat replays a recorded run when its text matches one, at a
  reading pace and a few words at a time; any other gets a localized answer saying it is a demo
  and how to install Bragnan. The SDK now looks up `fetch` on each call instead of when the
  client is made, so the replacement applies.
- **A write answers what the API promises.** The app keeps the answer of a write as the server's and
  its screens read every field of it, so an answer of another shape is a page that does not load.
  The demo therefore reads the API's OpenAPI document (`packages/demo/src/contract.ts`): an answer
  is the recorded resource with the change applied, or a new one with every field the contract
  requires. `effects.ts` says what a write does when its fields are not those of the resource (a
  permission, a pause, a due date). A write the demo cannot show, because it needs a real instance
  (a sign-in, a key, a file, a mail server), is refused and the page says why, rather than accepted
  for nothing. A test makes every write of the document and checks its answer and every read after
  it. Files, which the app sends with `XMLHttpRequest`, are answered the same way: they never leave
  the page.
- **Why not a service worker.** A worker would intercept without touching `fetch`, but the
  browser stops an idle worker whenever it likes, which would drop the writes kept in memory, and
  the first page load is not controlled by a worker that is still installing, so the first
  requests would race it. Replacing `fetch` before the app renders has neither problem.
- **What the visitor sees.** A banner says the data is fictional and changes are lost, switches
  between the two accounts (a reload, kept for the tab), suggests the recorded requests (they fill
  the composer) and links to the installation guide. Its close button makes it a round button that
  opens it again; it starts that way in a frame of another site, whose page already says what the
  demo is, and on a small screen. The demo opens in the browser's language; choosing another in
  Settings applies at once.
- **Every language.** The recording is in English. The texts of the fictional account are catalogs of
  their own (`packages/i18n/messages/demo`), loaded only by the demo, and every answer is shown
  through them: a text of the account, or one quoted in a sentence, is replaced by its translation,
  and the search looks in the words shown. A unit test keeps the English catalog word for word
  equal to what the recorder creates (`apps/web/screenshots/history.ts`). People keep their names.
- **Where it lives.** The recording is published with the screenshots: `publish.py` stores
  `demo-data.json` on the `screenshots` branch (`current/` for main, the PR preview for a branch of
  this repository, never a fork's) after checking its shape and size. The Docs workflow builds the
  demo with the Pages base path and publishes it under `demo/` of the documentation site. The
  README, the documentation's home page, its navigation and both quickstart pages link to it, with
  relative links in the documentation so no domain is written in it.
- **Its own tests.** `apps/web/demo-e2e` runs against the built demo, served under `/demo` as on
  the site (`scripts/demo-test.sh`, `make test-demo`, the CI job "Static demo"): the pointer, the
  section names in every language, the card and the sphere. They need no server, so they check
  what every language looks like at little cost.

## Consequences
- The demo matches the interface of main after each capture, with no server to run.
- Nothing really works: a demo run never calls a model or a tool, and screens the recorder did not
  open (a file's preview, a draft's details) show the interface's usual "not found".
- Requests are recorded in English. The card offers them in the page's language, and the offline
  model's reply is shown in it too (`packages/demo/src/words.ts`, the `demo.requests`
  texts). A text the recorder adds without its catalog entry would stay in English: the unit test
  and the demo's tests in every language catch it.
- The demo's build carries the OpenAPI document (about 100 KB compressed), loaded with the recording.
- A subdomain of its own (`demo.<domain>`) would need a second Pages site that receives the same
  build; `/demo/` comes first.
