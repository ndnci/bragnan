# ADR-0081: Every screen has its address

Status: Accepted · Date: 2026-12-19

## Context
The app was one page: whatever was open, the address bar said `/`. Reloading or closing the browser
lost the place, its back button left the app, and no screen could be shared. A button could lead
from one window to another (My Bragnan → Voice to Administration → Voice models) with no way back.
Emails and notifications opened a task through `/?task=<id>`, and most other subjects opened the
home page.

Screens are windows over the presence screen. The sphere, a reply being written and the composer
must stay in place while they open and close, and opening one must not ask the server for a page.

## Decision
- **One table, both ways**: `apps/web/src/lib/routes.ts` gives the screen of a path and the path of
  a screen. A place has one address; `/account` or an old link become the address they mean.
  Identifiers are in the path. What was typed (searches, forms) never is.
- **The address is the truth.** The store keeps the route and is changed only through `go`, which
  writes the address too; back, forward and reload are read back. Addresses change through the
  History API, which Next.js follows, so nothing is fetched or mounted again.
- **The presence screen is a layout** of an optional catch-all page. The page only answers whether
  the address exists: an unknown one is a 404, before the API is asked anything.
- **A way back**: a screen opened by a button of another one has a back button in its title, kept in
  the history entry, so it survives a reload. It goes back over every step made since.
- **Signing in returns to the address asked for**, in `?next=`. The value is read into a route and
  written again from it, so it can only be one of the app's addresses. Single sign-on keeps it in
  the tab's storage for fifteen minutes.
- **The server links to screens** through `bragnan_core::app_links`: notifications, emails, and the
  return from another service (`/account/email#oauth=connected`). Outcomes stay in the fragment.
  Links of the previous form are redirected by the web app.
- **No dead links.** `contracts/app-routes.json` is written from the table. A test of each side
  checks it, and `scripts/check-app-links.mjs` checks in CI the addresses quoted by the
  documentation, the code and the translations, and the pages of the documentation the app names.
- **The static demo** (ADR-0047) has a file per address that does not depend on its account. Others
  reach the 404 page of the documentation site, which hands them to the demo.

## Consequences
- Adding a screen, a tab or a section means adding its line to the table, or its test fails; then
  `pnpm --filter @bragnan/web routes:write` and, for the server's links, `app_links`.
- An address shows what the person may see: the API decides, as before. Administration opened by
  someone else says it is for administrators.
- Forms in progress are not in the address: a reload closes them.
- An address names a section as the code does (`/admin/github-app`), in English in every language,
  so that it can be shared between people who use different ones.
