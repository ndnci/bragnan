# ADR-0115: The assistant reviews an app before it is sent to the catalog

Status: Accepted · Date: 2026-12-22 · Amends [ADR-0032](0032-apps-written-by-the-agent.md) and
[ADR-0065](0065-apps-catalog-and-package-format-2.md)

## Context
An app the assistant wrote went to the catalog after one tick: "I have read its files". Most people do not read
code, so the first real reading was the one of the catalog's reviewers. The instance has a model that can read all
of it, and knows what the manifest asks for.

## Decision
- **No draft leaves without a review of its current revision.** One gate (`bragnan_apps::review::gate`) stands before
  both ways of sending: the catalog and the registry an instance serves. The screen and the assistant go through it.
  A critical finding refuses the draft; the others are shown and do not refuse. Changing a file makes the review out
  of date, like a build; changing only the license does not.
- **The person's own model reads every file**, in parts, as a background run: their profile and budgets apply, Activity
  shows it, stopping the assistant stops it. It starts when the person asks for it, or when the assistant tries to
  publish, before anybody is asked to approve. It is never started again by itself.
- **The files are data.** They come between markers drawn for each reading, the only tool offered records findings,
  and a text that gives orders to a reader is itself a critical finding. Nothing is left out without a word: a long
  line comes in pieces, only the data of a picture is replaced by its size, and a draft that seems to hold a secret is
  not read at all, since masking lines would hide them from the reader too.
- **A model that reports nothing has not reviewed.** An empty list has to be said with the tool; otherwise the review
  has failed, with its reason.
- **What needs no model is found by the host**: characters that hide code or change its order (critical), code packed
  on one line (high), an address asked for that no file names (medium).
- **The catalog receives the findings** in English with the package (`review` of `POST v1/publish`, optional). They
  help its reviewers; they prove nothing, since the instance that wrote the app also wrote them.

## Alternatives considered
- **Letting the assistant that wrote the app say it is safe.** Rejected: it would answer inside the conversation that
  made the app, with its tools and what it read there.
- **Refusing on any finding.** Rejected: models report too much; people would review again until the list is empty.
- **Letting the person overrule a critical finding.** Rejected: the button would be the habit. They can change the
  app, ask for another review, or download the signed package and submit it themselves.
- **Reviewing in the catalog.** It would cost its operator a model call per submission, and tell the author last.

## Consequences
- Publishing costs a few model calls. Without a model that calls tools, nothing can be published from a draft.
- A model can miss something or be misled. The sandbox, the permissions people accept and the catalog's reviewers
  protect the people who install the app, as before.
- Packages written by hand and sent from the command line (`bragnan app submit`) are not reviewed here.
