# ADR-0304: Habits, whose turn it is, and the pictures of this day

Status: Accepted · Date: 2027-01-02 · Completes [ADR-0260](0260-pages-people-arrange.md), [ADR-0270](0270-pages-shown-to-others.md), [ADR-0288](0288-maps-lists-votes-and-buttons-on-a-page.md)

## Context
A page shows what is there now. Three things people do at home and at work are about days that come back: what they want to do each day, who does a chore this week, and what they photographed on this day another year. A checklist or a note does none of them well:
someone has to untick the lines each morning, and to write the next name each Monday.

## Decision
- **The days of a habit belong to a person, not to the page.** What the habits are is in the widget, for everyone who sees it; the days somebody ticked are rows of `page_habits`, that row-level security gives back to that person alone. The owner of a shared page does not read them either, nor does
  the assistant of somebody else. Whoever sees the page may tick, since that changes nothing of it. A change is told to that person only.
- **A habit is for each day, or for some days of a week**: what is counted is then days in a row, or weeks that reached their number. A day can be corrected for a month, and days are kept a little more than a year.
- **Whose turn it is is computed, never written at midnight.** The widget keeps a first day, who had it, and the turns that were exchanged; the person of today follows from the date. No job has to run, and a server that was off for a week is right at once. The same cases
  (`contracts/turns.json`) are run by the server, which makes the change, and by the web and the phone, which draw it.
- **Skip, swap, done.** To skip moves the whole order on by one person; to swap exchanges two turns and leaves the others; done is for what has no rhythm. Each press says whose turn was on screen: when somebody else pressed first, it is refused instead of skipping two people.
  Going back in the history of a page leaves the turns where they are.
- **The people of an order are names, not accounts**: a child, a neighbour or a team takes a turn too.
- **The day of a picture is read once, by a job**: what the camera wrote in it, otherwise the day in the name that a phone gives. Only the beginning of the file is read, on the server, and nothing else of what the camera wrote is kept, above all not the place. A picture that says nothing has no
  day: the day it was sent to Bragnan is not the day it was taken. The job is optional on a server that suffers, and a picture that cannot be read is left after a few tries.
- **"On this day" shows at once what it has**: one indexed question to the database, with the rights of whoever looks. When nothing was taken that very day, it shows the days around it, and says so.

## Considered
- **Habits that everyone sees**, to encourage each other: what somebody does of their health or their evenings is theirs. A poll or a checklist is there for what is done together.
- **Reminding of a habit**: an automation does it already, at the hour one chooses. A widget that also notifies would be a second place for the same setting.
- **A turn kept as a row for each week**: a change of the rhythm or of the people would have to rewrite the weeks to come.
- **Reading the date of a picture when it is shown**: a folder of ten thousand pictures would be opened for each look.
