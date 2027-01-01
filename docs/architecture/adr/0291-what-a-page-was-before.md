# ADR-0291 — What a page was before it was changed

- Status: accepted
- Date: 2026-12-31

## Context

People ask the assistant for a page, like it, ask for a change, and do not like the change. Nothing kept what the page was: they had to
describe it again, and the assistant had to guess. A widget removed by mistake was gone with its text and what was ticked in it.

## Decision

**The page as it is gets kept just before something changes it** (`page_versions`): its name, its symbol, its colour, its picture, its widgets
with their places, and what is ticked in them. Every change of a page already went through one function, which now does it; nothing new can
change a page and forget it.

**One version is one intention, not one write.** All that one request of the assistant changes is one version, however many calls it took.
What a person does by hand joins the version before while less than ten minutes went by. A version that changed nothing is not listed.

**Going back is a change.** What the page was until then becomes a version too, so trying costs nothing, and "back" twice is "forth". Widgets
that are still there are written over, not made again: they keep their id, and what was ticked in them since. Those that come back do so with
the ticks and the votes they had.

**It is proposed where it is needed.** For a day after the assistant changed a page, the page says so with a button that takes it back, until
somebody changes the page. The whole list is in the settings of the page. The assistant does the same with `change_page` and `back_to`, and
asks first, as for any change, when others see the page.

**Who reads what.** The owner has every version. Somebody a page is shared with, who may change it, only has the versions before their own
changes: what the page held before it was shared is not theirs to read.

**An end.** A page keeps its last 30 versions, none longer than 90 days after its change; they go with the page. A picture stays for as long as
a version needs it, and never after its file is deleted. A member's backup leaves them out: going back to a backup does the same for everything at once.

## Consequences

- The data that widgets share (ADR-0285) is not part of a page: going back does not change what a number is worth. Data deleted since is
  shown as missing by the widget that names it.
- The rows of a table, a task or a file that a widget shows are not either: a widget says what to show, not what it holds.
- A page on the web that follows its page shows the earlier version as soon as the person goes back to it.
