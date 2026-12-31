# ADR-0285: Data that the widgets of pages share

- Status: Accepted (2026-12-31)
- Completes: ADR-0260 (pages people arrange)
- Amends: ADR-0189 (what changes comes by itself), ADR-0270 (pages shown to others)
- Uses: ADR-0182 (tables people make), the calculator of the answers (`crates/views/src/formula.rs`)

## Context

Each widget of a page knew only its own settings. On a page about one event, the number of guests was in a note, in a table and in a pinned answer, and
the day was in a countdown and in another note. When one of them changed, the person corrected every widget, or asked the assistant to write the page again,
which cost a request and could change what they had written.

## Decision

**A value has a name, and widgets use the name.** It is a number, a text, a date, a choice, a yes or no, a place or a list of places
(`page_values`). It belongs to a person, not to a page: the same one serves several pages. It is on all the pages of its owner, unless they choose some.

**It is typed, or computed.** A formula names other values, with the calculator that answers already use, so that the web, the phone and the server compute the same.
A date is a number of days in it. A number can also count the rows of a table, of one of its views, or add up a column. What is computed is never kept: it is
worked out each time it is read, so it cannot be out of date. A formula that needs itself, through others too, is refused when it is saved.

**The name never changes; what people read does.** `{{guests}}` in a note goes on working when "Guests" becomes "Guests and children".

**A widget keeps the name, not what it is worth.** A text or a title says `{{guests}}`; a table has conditions on its columns; the weather
and a countdown follow a place and a day; an answer says which of its formulas and controls follow. The "Data" widget shows some and lets people change them. Which widget uses which
value is written in `page_tile_values` when the widget is saved, through formulas too: the database needs it to decide who may read a value.

**Everything follows at once.** On screen, what is typed is in every widget before the server knows, formulas included; it is sent once the person stops for less than half a second.
On other devices it comes by the stream of changes (kind `values`), without anybody asking again and again.

**Whoever sees a page sees the values it uses, and no other.** Row security decides it with `page_tile_values`. Whoever may change the page may change what a
value is worth, and a trigger refuses the rest: its name, its formula, its table and its pages are for its owner. What a table comes to is read with the rights of
the person who looks: somebody who may not open the table is told so, and does not get the number.

**Visitors of the web get a copy**, made with the page, of the values that its public widgets name. A table that follows a value nobody filled in is left out: without the
condition, visitors would see every row.

**The assistant changes the value, not the widgets** (`change_page_data`). When others see a page that shows it, it asks first, as for the page itself (ADR-0270): text it read elsewhere
cannot make it tell something to other people.

**The settings of a page are one window**: its name and looks, its data, and who sees it.

## Limits

200 values for a person, 200 places in a list, 2 000 characters of text, 50 choices, 40 names in one widget. A page reads its values in one request.

## Consequences

- A new kind of widget that depends on something people change names a value for it, instead of having a setting of its own.
- A formula computes numbers, dates and yes-or-no, never texts.
- Deleting a value that a formula needs is refused. Deleting one that widgets use is allowed, after a question that says how many pages use it: those widgets say that it is gone.
- Values read from a service (ADR-0138) are not here yet: they need the rules of live views on who asks, how often, and when it stops.
