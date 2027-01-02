# ADR-0303: Widgets that write in a table

Status: Accepted · Date: 2027-01-02 · Completes [ADR-0260](0260-pages-people-arrange.md), [ADR-0285](0285-data-that-widgets-share.md)

## Context
A page showed the rows of a table, and sent people to the table to add or to change one. A view in columns was shown as a plain list. And a number of the page was only ever a number, even when what matters is how far it is from a limit.

## Decision
- **The Table widget draws a view in columns as cards**, with the component of the tables themselves, and a card is moved from the page. There is no widget apart for it: the view already says by which column, and which columns are hidden.
- **A form is a widget** (`form`): a table, the columns it asks for and their order, the word of its button. A column that the table requires is asked for even when it is not in the list, otherwise no row could ever be added; a column that is
  computed is never asked for.
- **Nothing new writes.** Both go through the routes of tables, with the rights of whoever looks at the page. Sharing a page gives nobody the right to change a table, and the widget says so instead of failing. A visitor of a page on
  the web has no such right: they read the rows of a table, and a form is not there at all.
- **A gauge is a way to draw a number of the Data widget** (`gauges`), not a widget: it follows the same data, and what it should reach is an amount or another number of the page. That other number is then data the page uses, and whoever sees the
  page gets it.
- **What counts rows follows at once**: a change of a table also reads the data of pages again on the device that made it. The others are told as before.
- **A QR code is drawn on the device** with the library that Bragnan already used for pairing: no service is asked, and a visitor of a page on the web sees it too.
- **What the code shares is in `packages/client`** (`tableLanes`, `tableForm`, `gauge`): the web and the phone only draw.

## Considered
- **A board of its own, with its cards kept in the page**: a second place for the same things, without the filters, the history and the rights of tables.
- **A form that visitors of the web can fill in**: useful, but it opens writing to anyone. It would need limits, a check against robots and a place where what is received waits. Not part of this.
- **Dragging a card in the phone app**: a page already scrolls both ways under the finger. A button that asks where the card goes works for everyone, with a screen reader too.
