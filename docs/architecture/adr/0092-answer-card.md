# ADR-0092: The answer is a card that keeps its steps, and its text is laid out

Status: Accepted · Date: 2026-12-20 · Amends
[ADR-0082](0082-steps-of-a-request.md), which left the answer without a box

## Context
The answer was plain text on the page. Nothing said where it began, and its steps, useful while it
works, stayed above it forever. The text itself was shown as the model wrote it: a table was a wall
of bars, code had no button to copy it, and Telegram received asterisks. The phone app had the same
text, and nothing else could be done with an answer than read it in a narrow column.

## Decision
- **A card.** The answer has the background of the theme's surfaces. At its top, three buttons: its
  steps, all of the request (its details, ADR-0082, which the sphere offered beside its words until
  2026-12-22, with the mark of a whole window), and the whole window, at `/requests/<id>/answer`, with the same steps and the same answer.
- **The steps move in once the request is over.** While it works they are above, as ADR-0082 says.
  Then they are at the top of the card, put away until somebody asks for them. The choice holds for
  every answer, past and future, so it belongs to the account and not to a browser:
  `users.preferences`, a small JSON document the server reads into a typed structure and changes
  key by key (`PATCH /api/v1/me`). What is unknown in it is never shown nor sent back.
- **The end stays in view while it is written**, until the person points at the answer, selects some of
  it or scrolls away; coming back to the end goes on (2026-12-22). At its corner, a way to its start and to
  its end, each only when there is more on that side.
- **One reader for every screen.** `packages/client` turns Markdown into a tree: headings, lists,
  boxes, tables, code, formulas, links, pictures. It knows nothing of a screen. The web app draws the
  tree with React elements, the phone with native views. There is no HTML in between, so nothing an
  answer quotes can become a tag or a script.
- **Nothing is loaded by itself.** A picture of the web is a link: fetching it would tell its owner
  who reads what, and is a known way to leak what an assistant read. Only pictures of Files
  (`file:<id>`) are drawn, through the API and the person's own access.
- **Code is coloured by `lowlight`**, loaded with the first answer that has code, in the theme's own
  colours, and never guessed when the language is not named. **Formulas are MathML** made by
  `temml` and drawn with STIX Two Math, served by the app with the first formula: without a font
  made for mathematics, which most computers lack, a fraction is crushed. The phone has no MathML:
  there, a formula is written in plain characters (`a/b²`).
- **Chat apps get their own layout** (`crates/channels/src/format.rs`): Telegram receives plain text
  with entities beside it, so nothing in the text is interpreted, and WhatsApp its own marks. A table
  becomes a few lines per row.
- **Read aloud**, an answer has no marks nor addresses, and a word where code was, on the web and on
  the phone alike.

## Consequences
- Another component library would change the files that draw the tree, not the reader nor the
  answers already stored, which stay Markdown.
- Other choices of how the app shows things have a place: one field in `Preferences`, on both sides.
- READMEs and changelogs of shared apps and skills use the same reader; their hand-wrapped lines are
  joined, where an answer keeps its line breaks.
