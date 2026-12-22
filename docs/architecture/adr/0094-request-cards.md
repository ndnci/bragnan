# ADR-0094: A card per topic beside the sphere

Status: Accepted · Date: 2026-12-20 · Follows [ADR-0082](0082-steps-of-a-request.md) and [ADR-0092](0092-answer-card.md) · Amended by
[ADR-0119](0119-every-request.md) (how long the cards stay, and how many there are)

## Context
The home screen shows one request. Asking for something else meant losing sight of the first: it went
on, but only the list of recent requests and Activity knew of it, and nothing said that it was over or
that it was waiting for an approval. People who give work to an assistant give it several things at
once, and want to see at a glance where each one is.

## Decision
- **A card is a topic, not a request.** Each request is already filed in a topic (`runs.context_id`,
  found by the assistant). A question added to a topic joins its card. A request in no topic, as in
  private mode, has the card of its conversation.
- **A card shows the request that matters**: the one that waits for the person, else the one at
  work, else the latest. Its state is one of eight (waiting its turn, at work, waiting for you,
  paused, blocked, stopped, answered and not read, finished), worked out by the server so that every
  device says the same. A coloured point shows it, and words say it: on hover, with the keyboard and to
  screen readers.
- **Its steps in miniature** are those of the request (`packages/client/src/stages.ts`), computed the
  same way as above an answer.
- **The latest asked first**, and the order does not change when a request ends or is read: a card
  that moves by itself is a card one misses.
- **Cards leave, requests stay.** One that works or waits never leaves. An answer nobody read stays up to
  thirty days. Once read, a card leaves after a day, or after the time the person chose
  (one hour to one week), or when they put it away. Nothing is deleted: the history and Activity keep
  everything.
- **Opening a card brings its request back under the sphere**, at its own address. The next message goes on
  with that topic, whatever it says: a label above the message box shows it, and one press gives the
  choice back to the assistant. From the home screen nothing changes: the assistant files each message by
  itself.
- **Short titles.** A new topic is named by the light model while the answer starts, so it delays
  nothing. Without a light model, or when the person chose the model, the one that answered names it once
  its answer is there: before that, the call could take the end of a budget from the answer, or ask a
  provider that is failing. If naming fails, the first words of the question serve. The assistant renames the topic when asked
  (`rename_topic`): the card, the history and the details of the request follow at once.
- **One stream for all the cards** (`GET /runs/board/stream`): the whole list, sent again when it
  changed. It holds forty cards at most, so there are no differences to merge and nothing to catch up on
  after a break. It is open only while the page is in front, and ends after ten minutes: the client
  connects again, with a session checked again.
- **Where there is no room beside the sphere**, narrow windows and the phone app, the cards become a pill
  above the message box, with their points. It opens them from the bottom of the screen.
- **The column folds** down to its points. The choice is kept with the account (`users.preferences`), as
  for the steps of an answer.

## Consequences
- Leaving a request no longer stops anything on screen: the message box is free as soon as another
  request is opened.
- "Read" means shown on a screen in front of the person, for a request that is over. It is not a proof
  that it was read, and it serves nothing else than the cards.
- What automations and helpers do has no card: they have their own screens.
- Requests finished before this version count as read, so that an update does not fill the screen.
