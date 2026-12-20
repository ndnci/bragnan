# ADR-0095: The assistant learns from its requests, within bounds

Status: Accepted, amended by [ADR-0097](0097-modes.md) · Date: 2026-12-20 · Amends [ADR-0019](0019-skills.md)

## Context
A skill was written only when someone asked for one. The assistant could not correct a skill that led
it wrong, nothing looked back at a request once it was over, and nobody knew whether a skill was ever
followed or helped. What took ten tries one day took ten tries again the next. An assistant that
rewrites its own procedures is useful, and it is also a risk: a web page could teach it a habit, and
a skill could drift away from what its owner approved.

## Decision
- **Three moments to learn.** During a request, with `save_skill` and `improve_skill`. After a
  hard one, when a job looks back at it (`learning.reflect`). Once a week, when the skills it learned are
  looked over (`learning.review`): those nobody followed for sixty days, and two that look alike.
- **Only hard requests are looked back at**: eight actions or more, several failures it recovered from, a
  skill that led to a failure, or instructions given on the way. Most requests teach nothing, and each look
  back costs a model call: ten a day at most for each person, on the light model when there is one,
  counted in their budgets like the rest. Requests made in private mode, by automations or by helpers are
  never looked back at.
- **What it sees is small**: what was asked, the actions with their status and errors, the answer.
  Never what the tools returned. It may only read, save or improve a skill, and remember a short lesson.
- **The instance decides how far it goes** (`BRAGNAN_LEARNING`, in Administration): `off`, `propose`
  (default: nothing changes before the person approves) or `apply`. Each person may choose to be more
  careful than their instance, never less.
- **Three things are always proposed, even with `apply`**: a change to a skill the person wrote, changed,
  imported or installed; whatever was learned from a request that read outside content (a page, an email, a
  document), so that a page cannot teach it a habit; and turning off or merging skills.
- **Nothing is lost.** The database itself keeps each earlier text (the last fifty), with who wrote it and
  why. Putting one back makes it the latest version. A merged or unused skill is turned off, never deleted.
- **Uses are counted**: which requests followed a skill, and whether they got where they were going.
- **Nothing changes unseen**: what was learned or proposed is in the inbox, and Skills has a screen with
  what to decide, what is new this week and the differences line by line.
- **Conversations are searched by words and by meaning.** Messages get vectors like the rest of the
  memory, after it, so that an earlier solution is found when the words differ. Messages of private mode have
  none, and a deleted message takes its vector with it.

## Consequences
- ADR-0019 said that a proposal of the assistant always waits for a review. It still does by
  default; with `apply`, a skill the assistant wrote itself is used at once and can be undone.
- A skill grants nothing, learned or not: policies and approvals bound what it makes the assistant do, and
  scripts cannot be learned, only text.
- Whether a request "worked" is known from how it ended, not from what its owner thought of it. The weekly
  review therefore only proposes.
- The first start after this version computes the vectors of past messages in the background, after the
  memory and the documents.
