# ADR-0161: The browser of helpers

- Status: accepted
- Date: 2026-12-25
- Amends: ADR-0028 (a browser in the code sandbox), ADR-0098 (deep research), ADR-0153 (the browser is chosen)

## Context

In deep research, the assistant hands parts of the work to helpers, four at once unless an administrator chose another number. Each
could open the browser of the instance: a complete Chromium takes about 1 GB. The server was protected, since a person had two
browsers at most and the sandbox two to four places, but the third helper got an error and worked without. Four helpers starting at the
same moment could also all find a place free, and take it.

## Decision

- **Helpers have a browser of their own**, the setting `helpers_browser`: `text` (Lightpanda, about 300 MB) unless an administrator
  chose, `light`, or `same` as their request. Helpers search and read; they cannot ask the person anything, so a live view or
  taking over is of no use to them.
- **What it cannot do goes back to the assistant.** On a page to look at, to sign in to, or that asks for a person, the tool tells the
  helper to give the page back in its answer, with its address: the main agent opens it in the browser of the instance.
- **Its image comes with the browser**, beside the chosen one (0.35 GB for Lightpanda). Until it is there, helpers use the browser of
  their request.
- **Somebody's own browser is for helpers too** (ADR-0154). Whoever chose that pages go out by another network does not find that some
  go out by the server's.
- **Places are counted by kind**: two for a person, and two for their helpers when these have a lighter one. A place is taken in
  the database before the browser starts, one asker at a time, and given back when it does not start.
- **A request waits for a place**, 45 seconds at most, then goes on without a browser and is told so. It looks every two seconds, starts
  nothing meanwhile, and ends (ADR-0127).
- **The installer and the first visit ask**, with the light one recommended.
- **The number of helpers at once** goes up to 50 instead of 16, for which no technical reason was found. The form says what suits the
  server, and warns above it: one helper for each 2 GB of memory, two for each processor at most, between 2 and 16. This is an
  estimate, not a measure: a helper mostly waits for its model.

## Considered

- **The complete browser for everybody, with more places.** Four of them take 4 GB: no server under 16 GB has that to spare.
- **Lightpanda without a setting.** Some sites do not work in it, and an administrator with a large server may prefer the same browser
  everywhere.
- **Starting the complete browser by itself when a page needs it.** Several helpers would do it at the same time, which is what this
  avoids; the main agent does it, one page after another.

## Consequences

- An instance whose browser is on downloads one more image at its next version.
- A helper may give back a page that a complete browser would have read: the request then takes one more step.
