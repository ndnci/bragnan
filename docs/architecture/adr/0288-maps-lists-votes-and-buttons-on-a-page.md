# ADR-0288: Maps, lists, votes and buttons on a page

- Status: Accepted (2026-12-31)
- Completes: ADR-0260 (pages people arrange), ADR-0285 (data that widgets share)
- Amended by: [ADR-0295](0295-sites-and-code-on-pages.md): a player is shown at once, and a chart is of ten kinds
- Uses: ADR-0280 (maps with streets and real places), ADR-0270 (pages shown to others), ADR-0180 (players of other sites)

## Context

The widgets of a page showed what Bragnan already had: tasks, files, the weather. A page that people prepare together, for a trip or a party, also needs a map of the places, a list that
several people tick, a question put to everyone, and a way to act without opening a form.

## Decision

**A map is the map of the answers**, with the same drawing, the same streets and the same links to other maps. Its places are its own, or those of data that other widgets follow. People look for an address with the service
that the assistant uses; it wants few questions, so it is asked once, when the person presses the line that offers it, never while they type. 100 of the 500 questions of a day are for that.

**Where the person is stays on their device.** The browser or the phone gives the position to the map on screen, after the person pressed a button and the device asked them. No request carries it, the server has
no field for it, and a copy of the page on the web has no such button. The dot is told to the page of the streets by itself, so the map is not drawn again when it moves.

**A timeline puts in one order what is written in several places**: steps of its own, the dates and the dated places of data that other widgets follow, and the rows of a table that has a column with a day. The apps
read the rows with the rights of the person, as for a table, so a shared page shows nobody a table that is not shared with them. Two questions are asked of the table, for the closest rows to come and for the last
ones behind, because the first rows of a long table say nothing of today. A copy on the web holds steps only: the day, what happens and the note, without the name of the table nor its other columns. A step
that comes from a row keeps its instant, and each visitor reads it in their own zone.

**The calendar on a timeline is that of the person who looks.** The widget only says that it shows one, never whose: the apps ask for the events with the session of the person, 60 days ahead. The person who made
the page gives nothing of their calendar away by sharing it. A copy on the web has no event, and a timeline that holds nothing else stays out of it.

**A chart of a table is a widget, not only a view.** A view of a table could already be a chart, and the Table widget drew it, but nobody found it there. The widget chooses the table, what its rows are put together
by and what is counted, without a view to make first. The rules are those of the views: one file for the apps (`packages/client/src/tableChart.ts`), and one for what visitors see (`crates/pages/src/chart.rs`), which
gives them the counts and never the rows.

**A video or a sound is a file, or an address of a site that is trusted to play here.** The players are those of the answers (ADR-0180): nothing is asked of the other site before the person presses, and an
address without a player stays a link. A file is read with the rights of the person. The widget stays out of the web, where a visitor has no session for the file and never agreed to another site. The phone
plays files with `expo-video`, for videos and sounds alike, only while the app is open.

**What is ticked and voted is beside the page, not in it** (`page_marks`: a widget, a line, a person). Two people who tick two lines at once both keep their tick, which one document saved
whole would not allow. A line has a name of its own: its words can change, and it stays ticked. Ticking needs the right to change the page. Voting needs only to see it, each person writes their own vote
alone, and row security checks both.

**Votes have names.** A poll of a page is between people who know each other, and the widget shows who chose what. There is no secret vote, and none on the web: an anonymous visitor could vote as often as they like.

**A button is a shortcut of the person who presses it, never of the person who made it.** It opens a page they can open, runs an automation of theirs, changes data they may change. What they may not do is off, with the reason. Its
tooltip says what it does before it is pressed.

**A button that asks Bragnan only writes the question.** Its text may come from somebody else who changes the page, or from the assistant after it read something on the web. It is put in the message box,
the person reads it, and sends it or not.

**An album is a folder.** Files keep their own rights: sharing a page shares no picture.

**An amount in other currencies uses the reference rates of the European Central Bank.** They are free to reuse with their source, published once each working day, and one file has all of them: the server
reads it for everybody and keeps it in memory for two hours, so neither the amounts nor the currencies of anyone leave it. When the bank does not answer, the last rates stay with their day, and it is asked again after five
minutes. The list of currencies is that of the bank (`rates` in `contracts/page-tiles.json`). Rates by the minute need a paid service or a key, for a difference that a page does not need.

## Limits

200 places on a map, 60 written steps in a timeline with 40 rows to come and 20 behind, 100 lines in a checklist, 20 choices in a poll, 12 buttons in a widget. 60 pictures of an album are drawn, 30 on the phone.

## Consequences

- On the web, visitors see maps, timelines, charts and checklists, with what is ticked and never by whom. Polls, buttons, albums and media stay out.
- The way between places is still a straight line, as in ADR-0280.
- The page asks the browser for the position, so the instance allows it for its own pages only (`Permissions-Policy: geolocation=(self)`).
