# ADR-0189: What changes comes by itself

- Status: accepted
- Date: 2026-12-26
- Amends: ADR-0094 (the cards of the requests, and their stream)

## Context

Requests and their cards were live: PostgreSQL tells the API of each event (`LISTEN/NOTIFY`, one connection for the whole process), and
the API sends it to the page over Server-Sent Events. Everything else was asked for again and again while it was on screen: a table every
10 seconds, computers every 5, members every 15, the inbox and the automations every 30. A change was seen late, and the server answered
the same thing to everyone who had a page open, whether something had changed or not.

## Decision

- **The change says that it happened.** Triggers send a word on one channel, `bragnan_changes`: a kind (`inbox`, `automations`,
  `computers`, `people`, `tables`), whom it concerns (a person or a space), and the id of a table. Never what changed. Several changes of
  one transaction are one word, and going back to a backup says nothing.
- **It comes over the stream the page already has**, the one of the cards, as an event `changed`. No connection more. The API passes a word
  on to the person it names, or to those who are in the space it names, and looks at who that is again when somebody joins or leaves.
- **What is on screen is read again then**, by the ordinary addresses, under the rights of the person. The stream carries no content, so it
  has nothing to check twice nor to leak.
- **At most once a second for each page.** A table filled row after row is read again now and then, not for each row.
- **After a cut, everything on screen is read again**: nobody knows what was missed. The stream ends every ten minutes, and closes while
  the page is hidden.
- **One slow reading stays** beside what is told, every two minutes (`LIVE_REREAD_MS`), for a proxy that holds streams back.
- **The phone app follows the same stream**, for all its screens rather than for the conversation alone.
- **Intervals are refused by a test** (`apps/web/src/lib/rereads.test.ts`), on the web and on the phone. One is accepted when it follows
  some work and ends with it (it is decided from what was read), when it is the slow one, or when it is listed there with why nothing can
  tell of it: the load of the processor, a clock, a browser in another service.

## Not chosen

- **WebSockets**: they serve two sides that both talk all the time. Here the server talks and the page calls its ordinary addresses, which
  already have their rights, their limits and their errors. Server-Sent Events also cross more proxies, and come back by themselves.
- **Sending what changed**: every kind of thing would need its rights checked a second time, for each person, in the stream.

## Consequences

- A computer that falls asleep says nothing. Its screen still asks every 30 seconds, while one is connected.
- A new kind of thing on screen needs its trigger, its kind in `packages/client/src/changes.ts`, and what is read again for it in
  `apps/web/src/lib/changes.ts` and `apps/mobile/src/board.ts`.
- What a server at work does (an installation, an import) is still asked for every few seconds, and only until it ends.
