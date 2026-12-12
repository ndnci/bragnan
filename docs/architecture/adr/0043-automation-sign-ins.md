# ADR-0043: Sign-ins an automation may use

Status: Accepted · Date: 2026-12-12

## Context
With ADR-0041 the assistant signs in with a saved login, but finding a login and filling it are
sensitive: each asks the person first. That is right when the person is there. An automation that
runs at night ("download my invoices every month") then waits for an approval nobody gives
until morning, which defeats the automation.

A general "always allow" rule for `find_credentials` or `browser_act` would be far too wide: any
request, for any site, would sign in without asking. What the model writes must never widen its
own scope (ADR-0009), so the assistant cannot give itself this either.

## Decision
- **A sign-in** is one saved login, on one site, for one automation (`automation_sign_ins`, RLS
  per owner). The person gives it on the automation's screen; no tool reads or writes the table.
  The site must be the login's own (its saved address or a subdomain of it), as `find_credentials`
  requires for the browser. At most 20 per automation; each change is audited.
- **What it allows**, in a run started by that automation (or a helper of it), when the policy
  would ask:
  - `find_credentials` for the browser on that site;
  - `browser_act` filling that login from a handle given for that site. The broker still binds
    the handle to the run, the tool and the site, and the browser still checks the page's site
    right before filling (ADR-0041).
- Nothing else changes: clicks and other actions follow the person's rules, a blocked tool stays
  blocked, the kill switch still stops everything, and outside content still makes outgoing
  actions ask (ADR-0039). Removing a sign-in takes effect at the next call.

## Consequences
- An automation can sign in to the sites the person chose, unattended, and only there.
- Its other steps may still wait for approvals: the person allows them as usual (Permissions),
  knowing the automation's prompt.
- The run's steps show each sign-in like any other call, in Activity.
