# ADR-0139: An answer that does something can become an app

- Status: accepted
- Date: 2026-12-24

## Context

Some answers are used more than once: a calculator with sliders, a shopping list with quantities, the orders of the
day read from an API, with a button to mark one as sent (ADR-0122, ADR-0138). They stay in the topic where they were
written, among everything else, and nobody else can have them. An app is where a tool belongs (ADR-0065), but the
assistant had to write it again as a program, with a screen in HTML: a long request, paid to a model, for something
that already worked.

An answer that reads an API goes through a connection of the person, with their key. An app goes to other people.
Nothing may let a package choose where somebody's key goes, nor carry what is personal in the answer.

## Decision

- **An app may be a page**: `page.entry` in the manifest is a Markdown file with views, the answer word for word. It has no
  code to run. It is drawn like an answer, by the same components, and its views read and send by the same routes and
  the same rules as those of an answer.
- **The code makes it, not a model.** "Make an app of this" appears when the answer has settings, quantities, or an API it reads
  or sends to; the web, the phone and the server decide it from the same cases (`contracts/answer-apps.json`). The
  assistant has the same way in a tool, and copies nothing by hand.
- **It starts as a draft** (ADR-0068), private, with its README, its changelog and its picture. Installing it, changing it with the
  assistant, reviewing it (ADR-0115) and publishing it are those of every other app.
- **A page names the APIs it needs, never a connection.** For each: a name, a title, and either a service of the
  catalog or an address and the way to sign in, without a key. The build writes what it reads and what it sends, taken from
  the views themselves; a manifest that says anything else is refused.
- **Each person chooses the connection** (`app_connections`), in "Configure", from their own: to the same API first. Another API is
  possible, after a window that says what it means. The assistant can choose too ("Ask Bragnan to configure it for me"), among connections to
  the same API only, and after the approval that such a tool asks for. The person who made the app keeps the connection of the answer.
- **What a page reads and sends is accepted once, at the installation**, line by line: "Read GET /orders from Shop". An update that
  asks for more has to be accepted again. A press then sends without another question, except a `DELETE`, which asks every time.
  A rule that forbids the assistant to reach APIs forbids it to a page too, and the connection must allow changes.
- **What an app says to the assistant is only put in the message box.** Its author may be a stranger: the person reads it and sends it.
- **Something personal is looked for before it is published**: an email address, a phone number, a bank account, the full name
  of the author, a link to one of their files. The person has it corrected by the assistant, or sends it as it is after ticking a
  box; the assistant can never tick it. The finding goes with the review, for the reviewers of the catalog.
- **Its picture has made-up values**: it is drawn from the page in words, without asking any API, since a picture of real orders would be
  published with the app.

## Consequences

- A useful answer is kept in two presses and costs no model.
- A page app has no tools: the assistant does not use it. An app that needs both a page and a program is written as before,
  with an HTML interface; a manifest has `page` or `ui`, not both.
- `answer_live` keeps what the views of an app read, with the installed app instead of a request.
- A catalog has to accept `page` and the topic `personal` of a review before an instance can publish such an app there.
- The code finds the personal data that has a form. A name of somebody else, or a story, is for the review by the model and
  for the person, who sees the page before they send it.

## Alternatives

- **The model writes an HTML app from the answer**: slow, paid, different each time, and code to review.
- **The key goes with the app, sealed**: it would leave the instance of its owner.
- **The app takes the first connection to the same address by itself**: an address in a package would choose where a key goes.
- **Approval of each press**: ADR-0138 has the reason not to.
