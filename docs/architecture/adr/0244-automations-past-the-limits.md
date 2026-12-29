# ADR-0244: Automations go past the limits of one request

Status: Accepted · Date: 2026-12-29 · Amends [ADR-0223](0223-fewer-stops-at-a-limit.md),
[ADR-0068](0068-subjects-reminders-and-alerts.md)

## Context
The limits of one request (steps, actions, tokens, time) protect against a request that goes round in circles. In the app, a request at a limit waits,
and its person gives it more (ADR-0098). An automation has nobody there. A daily watch read two million tokens with a cheap model, for less than
a cent, and stopped: its person got one English sentence instead of the news, twice, and the history called it a success. The choice of
ADR-0223, going on alone, existed, but it is off by default and nobody thinks of it for work that runs at night.

The same message showed raw `##` and `**` in Telegram and in the inbox: notifications were sent as plain text, whatever wrote them.

## Decision
1. **What an automation starts goes on by itself at a limit of the instance, unless its person turns this off for it.** So does the morning brief.
   As many times as the administrators allow (`BRAGNAN_GO_ON_ALONE`, 10 unless changed, `off` for never), counted on the request as before.
   Nothing is without an end (ADR-0127).
   - The budgets stop it in every case: the person's, the role's, the instance's, and the monthly one of the automation. So does the time
     somebody gave it.
   - The choice belongs to the automation (`past_limits` in its settings), not to the person's own requests, which still wait.
2. **Stopped all the same, it gives what it found.** The model is asked once more, without tools, for the result first and then why it stopped. This is
   now true of the limit of tokens too: the call is one of the hundreds it already made, and the budgets still count it. Only a budget
   the person gave the request asks nothing more of a model. When the model says nothing, the sentence is written in the person's language.
3. **The history says which limit stopped it**, and the message opens the request, where the person asks for the rest.
4. **What the assistant writes is Markdown everywhere** (`bragnan_notify::is_markdown`, by the kind of message). A chat app and the inbox show it as they
   show an answer; a push, an email and a line of a digest have the words without the marks. The text of an app stays as it is: it never
   gets a link of its own making.
5. **A message says its name once**, and a failure says its reason in words: a chat has no label for a kind of message, as the inbox does.

## Alternatives considered
- **Higher limits for automations.** Rejected: another setting to understand, for what going on again already does.
- **Off by default, with a proposal after the first stop.** Rejected: the first morning is lost, and the budgets already say how much may be spent.
- **No number of times.** Rejected: a request that goes round in circles would only end with the money.
- **Marks removed everywhere.** Rejected: a report with titles, lists and links is hard to read without them.
