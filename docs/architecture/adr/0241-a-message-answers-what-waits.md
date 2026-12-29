# ADR-0241: A message answers what waits for the person

- Status: Accepted (2026-12-29)
- Amends: ADR-0009 (approvals), ADR-0117 (approvals asked together), ADR-0164 (questions of a connected service)
- Uses: ADR-0032 (the browser handed to the person), ADR-0113 (the terminal)

## Context

A request that waits for the person offered buttons: allow, or refuse. To refuse and say why, or to ask for something else, took two steps: press
**Refuse**, wait for the assistant to go on, then write. A message written meanwhile was kept for later: the request still waited for a button, and
nobody saw why nothing happened.

## Decision

**What the person writes while a request waits answers it.** Everything that waits in that request is settled at once: nothing of it is done, the
cards go, and the request goes on with the message. It is the same on the web, in the phone app, in the terminal and in chat apps, since the
server decides it in the one place that takes a message for a request in progress (`runs::steer`).

**Words never allow anything**, not even "yes, go ahead". Who writes may be a chat left open, a voice that was misheard, or a text dictated by what
the assistant read; and a sentence does not say which of three actions it allows, nor for how long. Only a button allows. The model is told that
the person wrote instead, that nothing was done, and that it asks again if the message still wants it.

**The browser that was handed over comes back.** There, the message is no refusal: the assistant gets the page again with the message, and is told
that the person did not say that they were done.

**A question of a connected service is left without an answer**, as when it is declined, and the assistant reads the message.

**It is said before it is sent.** The field says "Or say what you want instead…" and its button "Send this instead: what waits is not done". A link under
the card, "Say something else", leads to the field. Afterwards, a notice says that what waited is not done.

## Consequences

- A chat app has one conversation for each place: a message sent there while a request waits answers it, and is not a request of its own. Files sent
  with it start one, since a request in progress takes words alone.
- The approval is kept as refused, with a mark that it was settled by a message (`approvals.in_words`). Refusals in words count for nothing in what the
  assistant learns of the person's habits: they may be about something else.
- The buttons of a card still on another screen say that it was answered already.

## Rejected

- *A field in the card for the reason of a refusal.* A second field beside the first one, for the same thing.
- *A message that is read to know whether it allows.* A model would decide what the person allowed.
- *Keeping what waits, and answering the message beside it.* Two conversations in one request, and an action done long after what was said about it.
