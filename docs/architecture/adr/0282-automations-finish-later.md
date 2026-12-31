# ADR-0282: An automation can finish its work later, and what a program found is never lost

Status: Accepted · Date: 2026-12-31 · Amends [ADR-0014](0014-automations.md), [ADR-0066](0066-automation-programs.md)

## Context
An automation watches the new versions of a project, writes the announcement of each and publishes it. The person asked that nothing leaves at
night: the assistant answered that it would prepare the text and publish it at nine. The program found a version at two in the morning and woke the assistant, which
wrote the text and then had no way to keep its word. A run of an automation may not create another automation, so that nothing multiplies without
the person, and a reminder only sends a sentence to a person.

At six, the program found the next version. It had already woken the assistant twice that day, its limit. The wake was skipped, and the program had
written in its state that this version was dealt with: it would never have been announced. The same happened when the assistant was busy at
that moment, when the budget of the month was spent, and when the person pressed Retry after a wake that failed: the program ran again and found nothing new.

## Decision
- **A run can put the rest of its work off**, with the tool `finish_later`: a time within 7 days, and a note for itself. At that time the same automation starts a request with the note
  and its own request. It is another run of the same automation: its budget, its pause, the answers given for it and the permissions of its program hold, and nothing else.
- **It is not a way to multiply**: it exists only in a request that an automation started, gives one later run for each run (said again, it
  replaces the first), three times in a row at most, and five may wait at once for one automation.
- **It carries its caution with it.** A request that read something from outside makes a later run that counts as having read it (ADR-0039). A
  request that met a trap cannot put anything off.
- **Nothing asks the person**, since nothing more is done than what they set up. They see what waits in the history of the automation and in
  the calendar, with the note, and can start it now or cancel it, in the app and in a terminal. Pausing the automation cancels it.
- **What a program found waits for its turn.** When the assistant cannot be woken (limit of the day, budget, busy), the finding is kept in a run that waits: for the next day where the
  automation lives, or a minute when the assistant is busy. What is found meanwhile joins it, twenty findings at most, for one wake. The person is told once a day, with what was found. Approving a
  version with a higher limit looks at it again at once.
- **Retry asks the same thing again** for a wake or a later run that failed, instead of running the program.
- The assistant is told, in each request that an automation starts, never to promise to do something later without that tool.

## Alternatives considered
- **Letting a run create an automation, with the person's approval.** Rejected: at two in the morning nobody approves, and one-time automations would pile up.
- **A request that sleeps until its time.** Rejected: it would hold a place among the requests at once, and lose its work with a restart.
- **Writing the state of a program only once its wake has begun.** Rejected: the program would act again on the same finding if the server stopped in between.
- **No limit on wakes.** Rejected: a page that changes at every visit would start a paid request each time.

## Consequences
- Both use the runs that exist, without a new table: `trigger` is `later`, and `input` holds the note or the findings.
- A finding that cannot be worked on is looked at once a day, and given up after 31 days, which its history says.
- The note is all that the later request knows: the assistant is asked to write in it everything that it will need.
