# ADR-0158: An answer shared by a link

- Status: accepted
- Date: 2026-12-25
- Extends: ADR-0157 (one list of what an instance can do), ADR-0096 (what a role allows)

## Context

An answer could be copied as text or as a picture. Neither keeps its charts and tables, and a long conversation does not
fit in either. A file could already be given with a link; what Bragnan wrote could not.

## Decision

- **A link shows a copy, made when the link is.** The questions and the answers are written in the row of the link. What
  is asked, answered or corrected later is never behind it, and whoever opens it has no way to the account: the answer of
  the server names no request, no conversation and no person.
- **This answer, or its whole conversation** (the last 100 questions of its topic). The person chooses, and is told to read a
  whole conversation again first.
- **What the copy leaves out is said before it is made**: files and pictures, which are behind the account and are
  replaced by their description; and the views that read an API of the person, which are written out without the API nor what
  they ask (`bragnan_views::still`). Charts, tables and formulas stay as they are; a button that would send something is off.
- **The token is shown once and stored as a hash**, as for files. It is after the `#` of the address: the browser does not
  send it, so that no server on the way writes it in its journal. The page asks for the copy with a `POST`.
- **It ends.** 1, 7, 30 or 90 days, never without an end. Stopping a link, deleting the request or deactivating the account deletes
  the copy. A request deleted from the middle of a shared conversation leaves its copy, and the rest stays. One that expired is deleted by the daily purge. It opens only while the role of who made it has
  `share_links`, and while the feature is on.
- **A private conversation is refused**: the copy would outlive it.
- **On at first**, for the roles that already share files by link. Nothing leaves until a person presses the button: the
  assistant has no tool for it. An administrator turns it off for everyone in Administration, Features.

## Consequences

- An answer corrected after it was shared needs a new link. Refreshing the copy behind a link somebody already has was
  left out: they would read something else than what was given to them.
- The page is public: its rate limit is the one of the other pages without an account, and search engines are told not to index it.
- A picture made for the answer is not in the copy. Showing it would mean giving files with the link; it can be
  shared by itself, from Files.
