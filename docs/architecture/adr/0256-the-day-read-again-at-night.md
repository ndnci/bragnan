# ADR-0256: The day read again at night

- Status: accepted
- Date: 2026-12-30
- Uses: ADR-0095 (a request of its own, on the light model), ADR-0118 (private conversations), ADR-0127 (nothing without an end),
  ADR-0157 (a switch for each feature), ADR-0227 (the person's time zone)
- Changes: ADR-0191 (the memory is tidied every night by default, not once a week)

## Context

The assistant notes a fact when it thinks of it, in the middle of an answer. Busy with a request, it misses some: "I moved to Lyon
last month, find me a doctor" gives a doctor, and no memory of Lyon. The person tells it again a week later.

## Decision

- **At night, where the person is, their messages of the day are read again** by a model without any tool, for what they said of
  themselves and was not noted. An instance that is off at night does it when it is back; nothing older than 7 days is read, and
  nothing from before the feature.
- **What counts is what the person wrote.** The end of the answer before a message is there to understand a "yes, that one".
  Private conversations, imports, and what programs or automations wrote are never read.
- **Each fact comes with the words it was read in, and the server checks them**: they are in that message, in that order, so are
  the numbers, and a secret is refused. How the assistant should behave is never a fact: a pasted text must not teach it a rule.
- **It is kept at once, and shown.** Memory has a card with each find, the person's words and the day; for 30 days a button takes it
  back, which also brings back the memory it had replaced, and it is not learned again. A message in the inbox says how many.
- **What is most private always waits for an answer** (health, beliefs, money troubles). Each person may have all of it wait, or
  turn it off. What contradicts something surer waits with the other contradictions.
- **It has a limit of its own**: 20 hundredths of the currency a day for each person by default, changed by the administrator, and
  lowered by each person. Four readings a night at most, on the light model when there is one, else on the main one. The limit is
  looked at before each reading, so the last one may go slightly over. A model without a known price counts for nothing.
- **A failure ends the night.** Nothing is tried again before the next one.
- **What the model answered is erased once used**: only the memory holds it, and forgetting it leaves nothing behind.
- The memory is tidied after the reading, every night, week or month as each person chooses. Without two memories alike, that still
  asks no model.

## Consequences

- One to four short requests a night for each person who wrote that day.
- A find is lost with the message it quotes. The memory stays.

## Considered

- **Asking for each find by default**: a list to answer every morning is soon not read. Taking back one mistake costs less.
- **Reading after each request**: more requests, and a fact is often clear only at the end of a conversation.
