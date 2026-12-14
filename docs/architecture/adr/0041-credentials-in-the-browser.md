# ADR-0041: Saved logins in the browser

Status: Accepted, amended by ADR-0054 (cards and checkouts) · Date: 2026-12-12

## Context
The secret broker (ADR-0006) lets the assistant use a saved credential without seeing it, but
only through `call_api`. Most sites have no API for what people ask ("download my invoice",
"check my bookings"): the assistant has to sign in on the page. Until now the browser tool told
the model never to type a password, so these requests stopped at the sign-in form, and an
automation could not get past it at all.

Typing the password as a value is not an option: it would go to the model, the run's steps,
the history and Activity. A page can also pretend to be a sign-in form for another site and ask
for that site's password (ADR-0039).

## Decision
- **`find_credentials` with `for: browser`** returns handles for the logins whose saved address
  is the requested site (or a subdomain of it, or the other way round). Naming an item is not
  enough there: a page on another site cannot get a login by its name. The handle is bound, as
  before, to the run, to one site, and to one tool, here `browser_act`.
- **`browser_act` with `secret`**: the action `type` accepts `secret: { handle, field }` in place
  of `value`, with `field` one of `username`, `password` or `totp`. The agent:
  1. asks the browser which page is open and takes its host;
  2. resolves the handle for `browser_act` and that host (any mismatch is refused, like every
     other broker refusal);
  3. reads the field; for `totp` it computes the current code from the saved key, on the server;
  4. sends the value to the browser with the host it was released for. The browser's driver
     checks that the page is still on that host right before filling, so a redirect in between
     never receives it.
- The value lives only in memory (`Zeroizing`) on its way to the driver. The step's arguments
  keep the handle and the field, never the value; the result says "Filled in the saved
  password". Page reads already hide password fields; fields marked as one-time codes
  (`autocomplete="one-time-code"`) are hidden too.
- `browser_act` keeps its policy: it asks first by default, and after the run read outside
  content its outgoing actions ask whatever the rules say (ADR-0039).

## Consequences
- The assistant can sign in to a site with a saved login, two-step code included, without the
  model ever seeing the password or the code.
- A recording of the browser (opt-in) may show a username or a two-step code as typed, as the
  person would have seen it: passwords stay masked by the page. Codes expire within a minute.
- Unattended automations still wait for an approval at each sign-in. A grant per automation and
  site, given on screen, comes next; so does a tool that creates a login with a password the
  server generates.
