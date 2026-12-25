# ADR-0159: A morning brief that is an automation

- Status: accepted
- Date: 2026-12-25
- Amends: ADR-0068 (reminders and alerts are automations with a purpose)

## Context

People open their calendar, their tasks and their email each morning to know what the day holds. An automation could already ask the
assistant for it, but one had to think of it, write the request and know what to put in it.

## Decision

- **A brief is an automation with the purpose `brief`**, one for each person at most. The scheduler, the time zones, the days a
  server was off, the history, the budget and the way an answer reaches people are those of automations: nothing is written twice.
- **The person chooses the time, the days and what it looks at**: calendar, tasks, reminders, email, the inbox of Bragnan, and one
  thing more in their own words.
- **What is asked is written when it is sent**, from these choices and in the person's language. It asks to read and tell, and to change
  nothing; the tools keep their own approvals all the same.
- **The unread titles of the inbox are given with the request**, marked as data: they come from emails, pages and other people, and give no order.
  No tool reads the inbox, and none was added for this.
- **Nothing is sent before the person turns it on.** The first visit shows the card, with the brief off.
- **The general editor of automations does not change a brief**: it has a screen of its own, which the list opens. Pausing it, running it now and
  its history work as for any other.
- **A switch of the instance**, `feature_morning_brief`, on at first: it sends nothing by itself. Off, the briefs that are set up wait, and say why
  in their history.

## Consequences

- Each brief is a request to a model, with its cost. The card says it, and the budget of the person applies.
- The weather or the news come from the person's own words, and need the search on the web.
