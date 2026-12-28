# ADR-0093: An answer shows more than text, in a format that belongs to no component library

Status: Accepted · Date: 2026-12-20 · Follows [ADR-0092](0092-answer-card.md) · Amended by [ADR-0122](0122-cards-to-use.md) and [ADR-0180](0180-players-of-other-sites.md)

## Context
An answer laid out is still text. Costs over a year, three hotels to compare, a route, a decision to
make: people read a paragraph where a chart, cards, a map or two buttons would say it at once. The
answer should also be something to use: move a slider and see every figure follow, fill in a form,
press a choice.

Two ways were open. The model could write interface code, run in a frame: it can draw anything, but it
is a program from a model in the person's session, different at every answer, unusable by a screen
reader, and nothing a phone or Telegram can show. Or it could name the components of our library: then
every stored answer would depend on Mantine, and the phone app has no Mantine.

## Decision
- **A fenced block named after what it shows**, `view:chart`, with a JSON body. The answer stays
  Markdown, stored as before. `contracts/answer-views.json` describes the views, with what each is
  for, its JSON Schema and an example. It says what is shown (a series, a step that is done), never how:
  no component, no colour of the theme, no size.
- **One contract, four readers.** Rust and TypeScript both read that file. The web maps each name to a
  component in one table (`components/answer/views/index.tsx`), the phone in another
  (`ui/answer/ViewBlock.tsx`), typed so that a view without a component does not compile. Changing
  library is changing one table. What they compute (sort, search, shares of a circle, layout of a diagram,
  frame of a map) is shared, in `packages/client`.
- **Formulas, not code.** A number may be `= price * people`, and any text may hold
  `{= price * people | EUR}`. A small evaluator reads arithmetic, comparisons and nineteen functions,
  and nothing else: no property, no loop, no call to anything. Sliders, fields, switches and lists of
  `controls` give the values; everything of the same answer follows, on the device, without the model.
  The evaluator exists in TypeScript and in Rust, held together by shared cases
  (`contracts/answer-formulas.json`).
- **An answer to a view is a message.** A form or a choice sends plain text in the same conversation,
  which the person reads as their own. It approves nothing and grants nothing: approvals stay where
  they are.
- **A question can advise, and leaves room for other words.** An answer may be `recommended`: it comes first
  everywhere, with that word. `other` adds an answer in the person's own words (chat apps always take one). In a
  form, `radio` and `many` show up to six options in view; past that they are lists to open, like `select`. The
  model says which it advises, never that it is chosen: nothing is ticked in advance.
- **A view never breaks an answer.** One being written shows that it is being drawn. One that does not
  fit is shown as the code it is. Details that do not fit (an unknown colour word, an empty
  field) are dropped rather than losing the whole. Before an answer is kept, the server checks its views; those
  that do not fit go back to the model once, alone, with what is wrong, for a few tokens. If that fails,
  the answer stays as written.
- **The model learns them cheaply.** Its instructions hold one line per view, in the part providers
  cache (under 4,500 characters); `view_help` gives the full schema when that is not enough.
- **Where nothing can be drawn, the same thing in text** (`crates/views`). Telegram and WhatsApp get a
  chart as a picture drawn by the server, choices as buttons of the app, and the rest as text: a table,
  lines, dates. Emails and notifications get text. Sliders are said with the values they start with.
- **Pictures of charts are drawn in Rust**: SVG made by us, turned into PNG by `resvg` with Noto fonts
  built into the program, so that no system font or external service is needed. A chart with letters
  these fonts lack (Chinese, Japanese, Korean) is sent as a table: those fonts weigh more than the
  server itself.
- **Maps are ours too**: the shapes of countries of Natural Earth (public domain), 110 kB, loaded with
  the first map. No map service learns what is looked at. A place has a link to OpenStreetMap, opened
  only if pressed.
- **Colours of charts are data** (`contracts/answer-colors.json`): eight, in a fixed order, for light and
  dark, checked for contrast and for people who confuse some colours. A ninth series has no colour: the
  rest is grouped as "Others". Every chart can be read as a table.

## Consequences
- What the model cannot say with these views, it says in text. A new view is an entry in the contract,
  and the compiler and tests then ask for its components, its text form and its place in the guide.
- Web pages and emails the assistant reads may contain such a block. It is only ever drawn inside an
  answer, can load nothing by itself, and its links are links: it is worth no more than the text it
  replaces.
- Answers with views cost more tokens than a sentence; the instructions say that a short answer needs none.

## Addendum (2026-12-28): a proposed answer asks for what it needs
A choice such as "I give you my email" sent its own words and nothing else: the person thought they would be asked, the assistant waited for an address. A choice
now says what it needs (`asks`, the fields of a form). They open under it once it is pressed, all of them needed unless it says otherwise, and the message holds
the words and what was given. A model may still forget it: its instructions tell it to ask with a form when a message gives something that is not there.
Buttons of chat apps open no field: there, that second way is the one.
